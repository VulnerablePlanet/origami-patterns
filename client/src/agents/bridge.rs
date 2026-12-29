//! Lo que pide un agente, atendido en el hilo de la ventana.
//!
//! Aquí NO se calcula nada: se copia el documento, se compara con el que leyó el agente y se
//! sustituye. Las reglas son las del propio editor: una escritura = UNA entrada de deshacer, nada
//! en solo lectura, y nunca en mitad de un gesto del usuario.

use agent_tools::tree::PictureFrame;
use agent_tools::{ErrorCode, ToolError};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use mcp_server::{BuildState, Commit, Request, Session, Snapshot, View};

use super::{fold, AgentsRes};
use crate::app_screen::{AppScreen, AppScreenRes};
use crate::chat::ChatRes;
use crate::editor::BuildFeedback;
use crate::editor_ui::{
    view_after_history, EditorDocumentRes, EditorFeedbackRes, EditorGestureRes,
    EditorGuideGestureRes, EditorHistoryRes, EditorModeRes, EditorSelectGestureRes,
    EditorSelectionRes, EditorStageRes, EditorViewRes,
};
use crate::final_figure::FinalFigureRes;
use crate::project_session::ProjectSessionRes;
use crate::tree_view::EditorTreeRes;
use crate::ui::UiActionMsg;
use crate::ui_panel::UiAction;
use editor_core::document::EditorDocument;
use editor_core::stage::DesignStage;

/// Peticiones por fotograma: una ráfaga no debe congelar la ventana.
const PER_FRAME: usize = 16;

/// «Simular en 3D» pedido por un agente. Va por el MISMO mensaje que el botón, que solo se oye
/// en el editor 2D: desde la vista 3D hay que volver antes, y eso tarda un fotograma.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimulationRequestRes {
    #[default]
    None,
    /// Esperando a estar en el editor 2D.
    Wanted,
    /// Mensaje enviado en este fotograma; el editor aún no lo ha leído.
    Sent,
}

#[derive(SystemParam)]
pub struct Editor<'w> {
    screen: Res<'w, AppScreenRes>,
    session: Res<'w, ProjectSessionRes>,
    mode: Res<'w, EditorModeRes>,
    document: ResMut<'w, EditorDocumentRes>,
    history: ResMut<'w, EditorHistoryRes>,
    selection: ResMut<'w, EditorSelectionRes>,
    view: ResMut<'w, EditorViewRes>,
    feedback: ResMut<'w, EditorFeedbackRes>,
    draw: Res<'w, EditorGestureRes>,
    select: Res<'w, EditorSelectGestureRes>,
    guide: Res<'w, EditorGuideGestureRes>,
    tree: Res<'w, EditorTreeRes>,
    stage: ResMut<'w, EditorStageRes>,
    simulation: ResMut<'w, SimulationRequestRes>,
    figure: Option<Res<'w, FinalFigureRes>>,
    actions: MessageWriter<'w, UiActionMsg>,
}

pub fn serve_agents(agents: Res<AgentsRes>, chat: Option<ResMut<ChatRes>>, mut editor: Editor) {
    editor.drive_simulation();
    let mut chat = chat;
    if let Some(chat) = chat.as_mut().filter(|_| editor.in_editor()) {
        chat.bypass_change_detection().follow(editor.session.id());
    }
    // Con un gesto a medias el documento está a medio cambiar: la cola espera a que suelte (el
    // servidor tiene su plazo y sabe decir que no respondió).
    if editor.in_gesture() {
        return;
    }
    let jobs = agents.running.as_ref().and_then(|r| r.jobs.lock().ok());
    let next = || {
        jobs.as_ref().and_then(|j| j.next()).or_else(|| chat.as_ref().and_then(|c| c.next_job()))
    };
    for _ in 0..PER_FRAME {
        let Some(job) = next() else { break };
        job.answer(|request| editor.serve(request));
    }
}

impl Editor<'_> {
    fn in_editor(&self) -> bool {
        matches!(self.screen.screen(), AppScreen::Editor(_)) && !self.screen.has_pending()
    }

    fn in_gesture(&self) -> bool {
        self.in_editor()
            && (self.draw.0.is_some()
                || self.select.0.is_some()
                || self.guide.0.is_some()
                || self.tree.in_gesture())
    }

    fn serve(&mut self, request: Request) -> Result<Snapshot, ToolError> {
        if !self.in_editor() {
            return Err(ToolError::new(
                ErrorCode::NoProject,
                "no hay ningún proyecto abierto: pide al usuario que abra o cree uno",
            ));
        }
        match request {
            Request::Read => {}
            Request::Commit(commit) => {
                let Commit { base, mut next } = *commit;
                self.writable(&base)?;
                // Un patrón con otra rejilla se deja como al generarlo desde el editor.
                if next.grid_families() != self.document.0.grid_families() {
                    crate::file_io::ensure_usable_grid(&mut next);
                }
                self.show(next);
                self.history.0.push_if_changed(self.document.0.clone());
            }
            Request::Undo { base } => {
                self.writable(&base)?;
                let previous = self.history.0.undo().cloned();
                self.show(previous.ok_or_else(|| ToolError::invalid("no hay nada que deshacer"))?);
            }
            Request::Redo { base } => {
                self.writable(&base)?;
                let next = self.history.0.redo().cloned();
                self.show(next.ok_or_else(|| ToolError::invalid("no hay nada que rehacer"))?);
            }
            Request::Simulate { base } => {
                self.unchanged(&base)?;
                *self.simulation = SimulationRequestRes::Wanted;
                self.send_simulation();
            }
        }
        Ok(self.snapshot())
    }

    fn unchanged(&self, base: &EditorDocument) -> Result<(), ToolError> {
        if self.document.0 == *base {
            return Ok(());
        }
        Err(ToolError::conflict(&agent_tools::view::revision(&self.document.0)))
    }

    /// Se puede escribir sobre `base`. De paso cierra la edición del usuario que aún no estuviera
    /// en el historial (un campo del inspector a medias), para que no se funda con la del agente.
    fn writable(&mut self, base: &EditorDocument) -> Result<(), ToolError> {
        if !self.session.allows_edits() {
            return Err(ToolError::new(
                ErrorCode::ReadOnly,
                "el proyecto está abierto en solo lectura",
            ));
        }
        // La despedida ya guardó su copia: lo que se escribiera ahora podría no llegar al disco.
        if self.session.leaving().is_some() {
            return Err(ToolError::new(ErrorCode::Busy, "el usuario está cerrando el proyecto"));
        }
        self.unchanged(base)?;
        self.history.0.push_if_changed(self.document.0.clone());
        Ok(())
    }

    /// Pone `next` en el lienzo, como hacen Ctrl+Z y el inspector.
    fn show(&mut self, next: EditorDocument) {
        self.view.0 =
            view_after_history(self.view.0, self.document.0.paper_extent(), next.paper_extent());
        // Un patrón nuevo numera sus líneas desde el principio: el mismo número puede ser otra línea.
        let ends = |doc: &EditorDocument, id| doc.element(id).map(|e| e.kind.endpoints());
        self.selection.0.retain_existing(|id| {
            ends(&next, id).is_some_and(|e| ends(&self.document.0, id) == Some(e))
        });
        // Con la pestaña Árbol delante no se verían los pliegues nuevos.
        if self.stage.0.current() == DesignStage::Tree
            && next.elements() != self.document.0.elements()
        {
            self.stage.0.go(DesignStage::Pattern);
        }
        self.document.0 = next;
        self.feedback.0 = BuildFeedback::Idle;
        // El 3D enseña el patrón que se construyó, no este: sin volver al editor el usuario no
        // vería el cambio. Repetir el mensaje en un fotograma es inocuo: el editor lo lee una vez.
        if !self.mode.0 {
            self.actions.write(UiActionMsg(UiAction::ToggleEditor));
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            document: self.document.0.clone(),
            session: Session {
                project: self.session.name().to_string(),
                read_only: !self.session.allows_edits(),
                can_undo: self.history.0.can_undo(),
                can_redo: self.history.0.can_redo(),
                view: if self.mode.0 { View::Flat } else { View::Folded },
                simulation: self.simulation_state(),
                fold: self.figure.as_ref().and_then(|f| fold::report(f, &self.document.0)),
                selected: self
                    .selection
                    .0
                    .selected()
                    .iter()
                    .copied()
                    .take(agent_tools::view::MAX_LIMIT)
                    .collect(),
                tree_picture: self
                    .tree
                    .picture
                    .as_ref()
                    .map(|p| PictureFrame { center: [p.center.x, p.center.y], size: p.size() }),
            },
        }
    }

    fn simulation_state(&self) -> BuildState {
        if *self.simulation != SimulationRequestRes::None {
            return BuildState::Computing;
        }
        match &self.feedback.0 {
            BuildFeedback::Idle | BuildFeedback::EditNote(_) => BuildState::Idle,
            BuildFeedback::Computing => BuildState::Computing,
            BuildFeedback::Built => BuildState::Built,
            BuildFeedback::Warning(why) => BuildState::Warning(why.clone()),
            BuildFeedback::Rejected(why) => BuildState::Rejected(why.clone()),
            BuildFeedback::NeedsAssignment => BuildState::NeedsAssignment,
        }
    }

    fn drive_simulation(&mut self) {
        match *self.simulation {
            SimulationRequestRes::None => {}
            // El editor ya leyó el mensaje en el fotograma anterior.
            SimulationRequestRes::Sent => *self.simulation = SimulationRequestRes::None,
            SimulationRequestRes::Wanted if !self.in_editor() => {
                *self.simulation = SimulationRequestRes::None;
            }
            SimulationRequestRes::Wanted => self.send_simulation(),
        }
    }

    fn send_simulation(&mut self) {
        if self.mode.0 {
            self.actions.write(UiActionMsg(UiAction::BuildFromSketch));
            *self.simulation = SimulationRequestRes::Sent;
        } else {
            self.actions.write(UiActionMsg(UiAction::ToggleEditor));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_screen::Transition;
    use bevy::ecs::system::RunSystemOnce;
    use editor_core::document::EditorDocument;
    use engine::planar::SegmentAssignment;
    use project_store::{Fingerprint, IdSource, RandomIdsForTests};

    fn app() -> App {
        let mut app = crate::app_screen::tests::app();
        app.insert_resource(EditorModeRes(true))
            .init_resource::<SimulationRequestRes>()
            .add_message::<UiActionMsg>();
        app
    }

    fn ask(app: &mut App, request: Request) -> Result<Snapshot, ToolError> {
        let mut request = Some(request);
        app.world_mut()
            .run_system_once(move |mut e: Editor| e.serve(request.take().unwrap()))
            .unwrap()
    }

    fn doc(app: &App) -> EditorDocument {
        app.world().resource::<EditorDocumentRes>().0.clone()
    }

    fn with_fold(mut doc: EditorDocument, x: f64) -> EditorDocument {
        doc.add_crease((x, 0.0), (x, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
        doc
    }

    fn commit(app: &mut App, base: EditorDocument, next: EditorDocument) -> Option<ErrorCode> {
        ask(app, Request::Commit(Box::new(Commit { base, next }))).err().map(|e| e.code)
    }

    /// GARANTIZA que lo de un agente es UNA entrada de deshacer, y que generar un patrón entero
    /// (otro papel) también se deshace, con la vista reencuadrada.
    #[test]
    fn una_escritura_es_una_entrada_de_deshacer() {
        let mut app = app();
        let start = doc(&app);
        assert_eq!(commit(&mut app, start.clone(), with_fold(start.clone(), 0.5)), None);
        let drawn = doc(&app);
        app.world_mut().resource_mut::<EditorViewRes>().0 =
            Some(crate::editor_view::EditorView::reset(drawn.paper_extent()));
        let sheet = EditorDocument::new(7.0, 8).unwrap();
        assert_eq!(commit(&mut app, drawn.clone(), sheet.clone()), None);
        assert!(app.world().resource::<EditorViewRes>().0.is_none(), "se reencuadra");

        let undone = ask(&mut app, Request::Undo { base: Box::new(sheet) }).unwrap();
        assert_eq!(undone.document, drawn);
        assert!(undone.session.can_redo);
        let undone = ask(&mut app, Request::Undo { base: Box::new(drawn) }).unwrap();
        assert_eq!(undone.document, start);
        let err = ask(&mut app, Request::Undo { base: Box::new(start) }).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidInput);
    }

    /// GARANTIZA que un patrón nuevo no hereda la selección del anterior (numera sus líneas desde el
    /// principio, y saldrían marcadas otras), y que retocar otras líneas la conserva.
    #[test]
    fn un_patron_nuevo_llega_sin_seleccion() {
        let mut app = app();
        let sheet = doc(&app);
        let old = with_fold(with_fold(sheet.clone(), 0.25), 0.5);
        assert_eq!(commit(&mut app, sheet.clone(), old.clone()), None);
        let ids: Vec<_> = old.elements().iter().map(|e| e.id).collect();
        app.world_mut().resource_mut::<EditorSelectionRes>().0.select_exact(&ids);
        let selected =
            |app: &App| app.world().resource::<EditorSelectionRes>().0.selected().to_vec();

        let more = with_fold(old.clone(), 0.75);
        assert_eq!(commit(&mut app, old, more.clone()), None);
        assert_eq!(selected(&app), ids, "añadir una línea no la toca");

        let new = with_fold(with_fold(sheet, 0.3), 0.6);
        assert!(ids.iter().all(|&id| new.element(id).is_some()), "los números se repiten");
        assert_eq!(commit(&mut app, more, new), None);
        assert!(selected(&app).is_empty(), "nadie eligió esas líneas");
    }

    /// GARANTIZA que con la pestaña Árbol delante un patrón nuevo se VE, que un cambio solo del
    /// árbol no mueve al usuario de sitio, y que la rejilla del patrón se puede usar.
    #[test]
    fn un_patron_nuevo_pasa_a_su_pestana() {
        let mut app = app();
        let stage = |app: &App| app.world().resource::<EditorStageRes>().0.current();
        app.world_mut().resource_mut::<EditorStageRes>().0.go(DesignStage::Tree);
        let start = doc(&app);
        let mut tree_only = start.clone();
        tree_only.set_tree(editor_core::tree_templates::TreeTemplate::Star(4).build());
        assert_eq!(commit(&mut app, start, tree_only.clone()), None);
        assert_eq!(stage(&app), DesignStage::Tree);
        let mut next = with_fold(tree_only.clone(), 0.5);
        next.set_grid_divisions(4 * crate::file_io::MAX_PRACTICAL_GRID_DIVISIONS).unwrap();
        assert_eq!(commit(&mut app, tree_only, next), None);
        assert_eq!(stage(&app), DesignStage::Pattern);
        let now = doc(&app).grid_divisions();
        assert!(now <= crate::file_io::MAX_PRACTICAL_GRID_DIVISIONS, "{now}");
    }

    /// GARANTIZA que el agente no pisa lo que el usuario dibujó mientras tanto.
    #[test]
    fn si_el_usuario_edito_entre_medias_hay_conflicto() {
        let mut app = app();
        let read = doc(&app);
        let users = with_fold(read.clone(), 0.25);
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = users.clone();
        let late = with_fold(read.clone(), 0.75);
        assert_eq!(commit(&mut app, read, late), Some(ErrorCode::Conflict));
        assert_eq!(doc(&app), users);
        // Y una edición del usuario aún sin cerrar no se funde con la del agente.
        assert_eq!(commit(&mut app, users.clone(), with_fold(users.clone(), 0.75)), None);
        let base = Box::new(doc(&app));
        assert_eq!(ask(&mut app, Request::Undo { base }).unwrap().document, users);
    }

    /// GARANTIZA que en solo lectura se lee pero no se escribe.
    #[test]
    fn en_solo_lectura_se_lee_y_no_se_escribe() {
        let mut app = app();
        let open = doc(&app);
        let id = RandomIdsForTests::new(1).new_id();
        let print = Fingerprint::of(b"x");
        app.insert_resource(ProjectSessionRes::begin(id, false, print, open.clone(), None));
        assert!(ask(&mut app, Request::Read).unwrap().session.read_only);
        let next = with_fold(open.clone(), 0.5);
        assert_eq!(commit(&mut app, open.clone(), next), Some(ErrorCode::ReadOnly));
        assert_eq!(doc(&app), open);
    }

    /// GARANTIZA que mientras se guarda para salir no entra una escritura que se perdería.
    #[test]
    fn mientras_se_cierra_el_proyecto_no_se_escribe() {
        let mut app = app();
        let open = doc(&app);
        let id = RandomIdsForTests::new(1).new_id();
        let print = Fingerprint::of(b"x");
        let mut session = ProjectSessionRes::begin(id, true, print, open.clone(), None);
        session.begin_leave(crate::project_session::AfterLeave::ToProjects);
        app.insert_resource(session);
        let next = with_fold(open.clone(), 0.5);
        assert_eq!(commit(&mut app, open.clone(), next), Some(ErrorCode::Busy));
        assert_eq!(doc(&app), open);
    }

    /// GARANTIZA que en la lista de proyectos se contesta, y no con un documento que nadie ve.
    #[test]
    fn sin_proyecto_abierto_se_dice() {
        let mut app = app();
        app.world_mut().resource_mut::<AppScreenRes>().request(Transition::BackToProjects);
        assert_eq!(ask(&mut app, Request::Read).unwrap_err().code, ErrorCode::NoProject);
        app.update();
        assert_eq!(ask(&mut app, Request::Read).unwrap_err().code, ErrorCode::NoProject);
    }

    /// GARANTIZA que la conversación del chat no sigue en OTRO proyecto (lo editaría creyendo que es
    /// el suyo), y que volver a la lista y al mismo proyecto no la pierde.
    #[test]
    fn el_chat_empieza_de_cero_en_otro_proyecto() {
        let mut app = app();
        app.init_resource::<AgentsRes>().init_resource::<ChatRes>();
        let ids = RandomIdsForTests::new(1);
        let (a, b) = (ids.new_id(), ids.new_id());
        let open = |app: &mut App, id| {
            let session = ProjectSessionRes::begin(id, true, Fingerprint::of(b"x"), doc(app), None);
            app.insert_resource(session);
            app.world_mut().run_system_once(serve_agents).unwrap();
        };
        open(&mut app, a);
        let route = agent_chat::Provider::anthropic().first().unwrap();
        let ask = agent_chat::Command::Send { text: "hola".into(), files: vec![], route };
        app.world_mut().resource_mut::<ChatRes>().send(ask);
        open(&mut app, a);
        assert!(!app.world().resource::<ChatRes>().view.is_empty());
        open(&mut app, b);
        assert!(app.world().resource::<ChatRes>().view.is_empty());
    }

    fn sent(app: &mut App) -> Vec<UiAction> {
        let mut messages = app.world_mut().resource_mut::<Messages<UiActionMsg>>();
        messages.drain().map(|m| m.0).collect()
    }

    /// GARANTIZA que un cambio hecho con el 3D delante se VE: se vuelve al editor. Una lectura no
    /// mueve la vista.
    #[test]
    fn escribir_desde_el_3d_vuelve_al_editor() {
        let mut app = app();
        app.insert_resource(EditorModeRes(false));
        ask(&mut app, Request::Read).unwrap();
        assert!(sent(&mut app).is_empty());
        let open = doc(&app);
        let next = with_fold(open.clone(), 0.5);
        assert_eq!(commit(&mut app, open, next.clone()), None);
        assert_eq!(sent(&mut app), [UiAction::ToggleEditor]);
        ask(&mut app, Request::Undo { base: Box::new(next) }).unwrap();
        assert_eq!(sent(&mut app), [UiAction::ToggleEditor]);
    }

    /// GARANTIZA que simular desde la vista 3D vuelve antes al editor, y que mientras tanto el
    /// agente ve «calculando» y no el veredicto ANTERIOR.
    #[test]
    fn simular_desde_el_3d_pasa_por_el_editor() {
        let mut app = app();
        app.insert_resource(EditorModeRes(false));
        app.world_mut().resource_mut::<EditorFeedbackRes>().0 = BuildFeedback::Built;
        let base = Box::new(doc(&app));
        let now = ask(&mut app, Request::Simulate { base }).unwrap();
        assert_eq!(now.session.simulation, BuildState::Computing);
        assert_eq!(sent(&mut app), [UiAction::ToggleEditor]);

        app.insert_resource(EditorModeRes(true));
        let drive = |mut e: Editor| e.drive_simulation();
        app.world_mut().run_system_once(drive).unwrap();
        assert_eq!(sent(&mut app), [UiAction::BuildFromSketch]);
        let now = ask(&mut app, Request::Read).unwrap();
        assert_eq!(now.session.simulation, BuildState::Computing);
        app.world_mut().run_system_once(drive).unwrap();
        assert!(sent(&mut app).is_empty(), "se pide UNA vez");
        assert_eq!(ask(&mut app, Request::Read).unwrap().session.simulation, BuildState::Built);
    }
}
