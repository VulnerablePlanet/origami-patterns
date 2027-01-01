//! Qué PANTALLA está activa: la lista de proyectos o el editor.
//!
//! Son dos «habitaciones» de la misma casa. Mientras se está en una, la otra NO
//! debe oírse: los atajos del editor (`E`, Ctrl+Z, Supr…) no pueden actuar sobre
//! un documento que la pantalla de proyectos ni enseña (R-6). Por eso todo el
//! trabajo del editor cuelga de [`ScreenSet::Editor`], que solo corre con
//! [`in_editor`], y el de proyectos de [`ScreenSet::Projects`] con
//! [`in_projects`]. Lo que sirve a las dos (recoger las respuestas del almacén)
//! va fuera de ambos conjuntos.
//!
//! Las transiciones son PETICIONES (`AppScreenRes::request`) que un sistema
//! EXCLUSIVO aplica entre frames ([`apply_screen_transition`]): al entrar en un
//! proyecto se vacían los recursos de sesión del anterior, para que no se cuele
//! nada de A en B (R-7), salvo el portapapeles, que es del usuario y no del
//! proyecto (copiar en A y pegar en B es un gesto legítimo).
//!
//! # Arranque (hasta que exista la pantalla de proyectos)
//!
//! El estado inicial es `Editor(None)`: el editor de siempre, sin proyecto del
//! almacén. Cuando llegue la pantalla de proyectos (L14), el arranque pasará a
//! `Projects` y entrar en un proyecto dará `Editor(Some(id))`.

use bevy::ecs::schedule::SystemSet;
use bevy::prelude::*;
use bevy_egui::EguiPrimaryContextPass;
use project_store::ProjectId;

use crate::app::{FoldAnimationRes, GestureRes, PhysicsSessionRes, SelectionRes};
use crate::build_task::{Built3dRes, EditorBuildTaskRes};
use crate::editor_panels::EditorMenusRes;
use crate::editor_ui::{
    EditorAxiomToolRes, EditorConstraintStateRes, EditorContextMenuRes, EditorCursorRes,
    EditorDocumentRes, EditorFeedbackRes, EditorFocusRes, EditorGestureRes, EditorGridViewRes,
    EditorGuideGestureRes, EditorHistoryRes, EditorLiveValidationRes, EditorPanGestureRes,
    EditorPenRes, EditorRejectionRes, EditorSelectGestureRes, EditorSelectionRes, EditorStageRes,
    EditorToolRes, EditorViewRes,
};
use crate::file_io::{
    AutosaveRes, FileActionRes, FileStatusRes, NewProjectConfirmRes, PasteImportRes,
};
use crate::final_figure::FinalFigureRes;
use crate::final_figure_ui::MarksVisibleRes;
use crate::generators_ui::EditorGeneratorRes;
use crate::mv_assign_ui::MvAssignRes;
use crate::project_session::ProjectSessionRes;
use crate::project_store::{poll_store_replies, StoreReplyMsg};
use crate::projects_ui::{adopt_opened, PendingOpenRes};
use crate::tree_design::TreeDesignRes;
use crate::tree_view::EditorTreeRes;
use crate::ui::UiHoverRes;

/// La pantalla activa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppScreen {
    /// La lista de proyectos.
    Projects,
    /// El editor. `None` = el editor «de siempre», sin proyecto del almacén
    /// (el arranque actual hasta que exista la pantalla de proyectos).
    Editor(Option<ProjectId>),
}

/// Un cambio de pantalla pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    /// Entrar en el editor con ESE proyecto, sin residuos del anterior.
    OpenProject(ProjectId),
    /// Volver a la lista. (Guardar antes es cosa de quien lo pide: L13.)
    BackToProjects,
}

#[derive(Resource, Debug)]
pub struct AppScreenRes {
    screen: AppScreen,
    pending: Vec<Transition>,
}

impl Default for AppScreenRes {
    fn default() -> Self {
        AppScreenRes { screen: AppScreen::Editor(None), pending: Vec::new() }
    }
}

impl AppScreenRes {
    /// Una app que arranca en esta pantalla.
    pub fn starting_at(screen: AppScreen) -> Self {
        AppScreenRes { screen, pending: Vec::new() }
    }

    pub fn screen(&self) -> AppScreen {
        self.screen
    }

    /// Pide un cambio; se aplica entre frames, en el orden pedido.
    pub fn request(&mut self, transition: Transition) {
        self.pending.push(transition);
    }

    /// Pasa a la lista de proyectos AHORA, sin esperar al próximo fotograma. Lo usa
    /// la despedida del proyecto: en cuanto la sesión queda vacía el editor debe
    /// dejar de correr en ese mismo fotograma (los sistemas de `ScreenSet::Editor`
    /// que van después ya no se ejecutan), o un gesto de edición caería en el hueco
    /// sin proyecto y no iría a ninguno. Volver NO limpia el documento: quien guarda
    /// al salir ya lo hizo.
    pub fn show_projects_now(&mut self) {
        self.screen = AppScreen::Projects;
    }

    /// ¿Hay cambios por aplicar? (para que la UI no dibuje a medias)
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }
}

/// Condición: la pantalla activa es el editor.
pub fn in_editor(screen: Res<AppScreenRes>) -> bool {
    matches!(screen.screen, AppScreen::Editor(_))
}

/// Condición: la pantalla activa es la lista de proyectos.
pub fn in_projects(screen: Res<AppScreenRes>) -> bool {
    screen.screen == AppScreen::Projects
}

/// Conjuntos de systems por pantalla.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum ScreenSet {
    Editor,
    Projects,
}

/// Los recursos de SESIÓN del editor: todo lo que pertenece al proyecto abierto
/// y no debe sobrevivir al siguiente. Una sola lista que usan el reinicio y los
/// tests. Quedan FUERA a propósito: `EditorClipboardRes` (es del usuario, no del
/// proyecto) y la cámara/vista 3D (`OrbitRes`, `ViewTransitionRes`,
/// `SavedOrbitRes`: estado de la ventana, que gobierna el camino de adopción).
macro_rules! for_each_session_resource {
    ($callback:ident) => {
        $callback!(
            // Documento y su historia.
            EditorDocumentRes,
            EditorHistoryRes,
            EditorSelectionRes,
            EditorToolRes,
            EditorAxiomToolRes,
            crate::round_ui::RoundToolsRes,
            crate::curve_ui::CurveToolRes,
            crate::shape_ui::ShapeToolRes,
            EditorTreeRes,
            TreeDesignRes,
            EditorStageRes,
            EditorConstraintStateRes,
            EditorGridViewRes,
            MarksVisibleRes,
            EditorGeneratorRes,
            // Gestos y menús a medias.
            EditorSelectGestureRes,
            EditorContextMenuRes,
            EditorMenusRes,
            crate::fold_view::FoldToolsRes,
            EditorRejectionRes,
            EditorFocusRes,
            EditorViewRes,
            EditorGuideGestureRes,
            EditorPanGestureRes,
            EditorCursorRes,
            EditorGestureRes,
            EditorPenRes,
            EditorFeedbackRes,
            EditorLiveValidationRes,
            // El 3D construido desde este documento.
            EditorBuildTaskRes,
            Built3dRes,
            // La figura final calculada de ESTE documento (y su cálculo en vuelo).
            FinalFigureRes,
            // El cálculo de montes y valles de ESTE documento (y su aviso).
            MvAssignRes,
            PhysicsSessionRes,
            FoldAnimationRes,
            SelectionRes,
            GestureRes,
            // Estado de archivos y avisos.
            AutosaveRes,
            FileActionRes,
            FileStatusRes,
            NewProjectConfirmRes,
            PasteImportRes,
            UiHoverRes,
            // El proyecto del almacén al que pertenece todo lo anterior.
            ProjectSessionRes,
        )
    };
}

/// Deja cada recurso de sesión como recién arrancado.
fn reset_session_resources(world: &mut World) {
    macro_rules! reset_all {
        ($($res:ty),* $(,)?) => {
            $( let fresh = <$res as FromWorld>::from_world(world); world.insert_resource(fresh); )*
        };
    }
    for_each_session_resource!(reset_all);
}

/// Aplica, en orden, las transiciones pedidas. Sistema EXCLUSIVO: toca muchos
/// recursos a la vez y no debe correr a la vez que nadie que los lea.
pub fn apply_screen_transition(world: &mut World) {
    let pending = std::mem::take(&mut world.resource_mut::<AppScreenRes>().pending);
    for transition in pending {
        match transition {
            Transition::OpenProject(id) => {
                // Con la pantalla de proyectos montada, solo se entra con el proyecto
                // ya leído que coincide: una petición duplicada o vieja no reinicia
                // el editor sin una sesión que adoptar.
                let sin_pendiente = world
                    .get_resource::<PendingOpenRes>()
                    .is_some_and(|p| p.0.as_ref().is_none_or(|o| o.id != id));
                if sin_pendiente {
                    continue;
                }
                // Entrar SIEMPRE parte de cero, también viniendo de otro proyecto.
                reset_session_resources(world);
                world.resource_mut::<AppScreenRes>().screen = AppScreen::Editor(Some(id));
                // El proyecto leído por la pantalla de proyectos entra en el editor ya
                // limpio, y su sesión se abre DESPUÉS del reinicio.
                let pending =
                    world.get_resource_mut::<PendingOpenRes>().and_then(|mut p| p.0.take());
                if let Some(opened) = pending.filter(|o| o.id == id) {
                    adopt_opened(world, opened);
                }
            }
            // Volver NO limpia: quien guarda al salir aún necesita el documento.
            Transition::BackToProjects => {
                world.resource_mut::<AppScreenRes>().screen = AppScreen::Projects;
            }
        }
    }
}

/// Cablea las pantallas: el recurso, los conjuntos y lo que corre en las dos.
pub struct AppScreenPlugin;

impl Plugin for AppScreenPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AppScreenRes>()
            .add_message::<StoreReplyMsg>()
            .configure_sets(PreUpdate, ScreenSet::Editor.run_if(in_editor))
            .configure_sets(PreUpdate, ScreenSet::Projects.run_if(in_projects))
            .configure_sets(Update, ScreenSet::Editor.run_if(in_editor))
            .configure_sets(Update, ScreenSet::Projects.run_if(in_projects))
            .configure_sets(EguiPrimaryContextPass, ScreenSet::Editor.run_if(in_editor))
            .configure_sets(EguiPrimaryContextPass, ScreenSet::Projects.run_if(in_projects))
            .add_systems(First, apply_screen_transition)
            // Las respuestas del almacén se recogen en CUALQUIER pantalla.
            .add_systems(Update, poll_store_replies);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app::{OrbitRes, SavedOrbitRes, ViewTransitionRes};
    use crate::camera_controller::OrbitState;
    use crate::editor_ui::{editor_toggle, editor_undo_redo, EditorClipboardRes, EditorModeRes};
    use crate::ui::UiActionMsg;
    use bevy::ecs::system::RunSystemOnce;
    use editor_core::document::EditorDocument;
    use engine::planar::SegmentAssignment;
    use project_store::{IdSource, RandomIdsForTests};

    fn ids() -> (ProjectId, ProjectId) {
        let src = RandomIdsForTests::new(5);
        (src.new_id(), src.new_id())
    }

    /// Un `App` sin ventana con el cableado de pantallas y todos los recursos de
    /// sesión inicializados (la misma lista que usa el reinicio).
    pub(crate) fn app() -> App {
        let mut app = App::new();
        app.add_plugins(AppScreenPlugin);
        macro_rules! init_all {
            ($($res:ty),* $(,)?) => { $( app.init_resource::<$res>(); )* };
        }
        for_each_session_resource!(init_all);
        app.init_resource::<EditorClipboardRes>();
        app
    }

    fn screen(app: &App) -> AppScreen {
        app.world().resource::<AppScreenRes>().screen()
    }

    fn request(app: &mut App, t: Transition) {
        app.world_mut().resource_mut::<AppScreenRes>().request(t);
    }

    fn conditions(app: &mut App) -> (bool, bool) {
        let w = app.world_mut();
        (w.run_system_once(in_editor).unwrap(), w.run_system_once(in_projects).unwrap())
    }

    /// PM-NAV-1: abrir lleva al editor con ese proyecto; volver, a la lista.
    #[test]
    fn abrir_da_editor_con_el_id_y_volver_da_proyectos() {
        let (a, _) = ids();
        let mut app = app();
        request(&mut app, Transition::OpenProject(a));
        assert_eq!(screen(&app), AppScreen::Editor(None), "no se aplica hasta el frame");
        app.update();
        assert_eq!(screen(&app), AppScreen::Editor(Some(a)));
        assert!(!app.world().resource::<AppScreenRes>().has_pending());
        request(&mut app, Transition::BackToProjects);
        app.update();
        assert_eq!(screen(&app), AppScreen::Projects);
        // Volver estando ya en la lista no cambia nada.
        request(&mut app, Transition::BackToProjects);
        app.update();
        assert_eq!(screen(&app), AppScreen::Projects);
    }

    #[test]
    fn varias_peticiones_en_un_frame_se_aplican_en_orden() {
        let (a, b) = ids();
        let mut app = app();
        request(&mut app, Transition::OpenProject(a));
        request(&mut app, Transition::BackToProjects);
        request(&mut app, Transition::OpenProject(b));
        app.update();
        assert_eq!(screen(&app), AppScreen::Editor(Some(b)));
    }

    #[test]
    fn las_condiciones_siguen_a_la_pantalla() {
        let (a, _) = ids();
        let mut app = app();
        assert_eq!(conditions(&mut app), (true, false));
        request(&mut app, Transition::BackToProjects);
        app.update();
        assert_eq!(conditions(&mut app), (false, true));
        request(&mut app, Transition::OpenProject(a));
        app.update();
        assert_eq!(conditions(&mut app), (true, false));
    }

    /// PM-OPEN-1 / R-7: abrir A (con de todo) -> volver -> abrir B => nada de A,
    /// salvo el portapapeles.
    #[test]
    fn entrar_en_b_no_arrastra_nada_de_a_salvo_el_portapapeles() {
        let (a, b) = ids();
        let mut app = app();
        request(&mut app, Transition::OpenProject(a));
        app.update();

        // Estado de A: documento con pliegues, historia, seleccion, arbol, aviso,
        // portapapeles y un foco a medias.
        {
            let w = app.world_mut();
            let mut doc = EditorDocument::default();
            let id = doc
                .add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain)
                .unwrap()
                .unwrap();
            w.resource_mut::<EditorHistoryRes>().0.push_if_changed(doc.clone());
            w.resource_mut::<EditorClipboardRes>().0 = doc.copy_elements(&[id]);
            w.resource_mut::<EditorSelectionRes>().0.select_exact(&[id]);
            w.resource_mut::<EditorDocumentRes>().0 = doc;
            w.resource_mut::<EditorTreeRes>().selected = vec![3];
            w.resource_mut::<EditorTreeRes>().last_error = Some("error de A".into());
            w.resource_mut::<EditorFocusRes>().0 = Some((0.5, 0.5));
            w.resource_mut::<FileStatusRes>().0 = Some("Cargado A".into());
            w.resource_mut::<NewProjectConfirmRes>().0 = true;
            w.resource_mut::<EditorGridViewRes>().show = false;
            *w.resource_mut::<MarksVisibleRes>() = MarksVisibleRes { visible: false, good: true };
        }

        // Volver NO limpia: quien guarda (L13) aun necesita el documento de A.
        request(&mut app, Transition::BackToProjects);
        app.update();
        assert!(!app.world().resource::<EditorDocumentRes>().0.is_empty(), "A sigue en memoria");

        request(&mut app, Transition::OpenProject(b));
        app.update();
        let w = app.world();
        assert!(w.resource::<EditorDocumentRes>().0.is_empty(), "documento de A");
        assert!(!w.resource::<EditorHistoryRes>().0.can_undo(), "historia de A");
        assert!(w.resource::<EditorSelectionRes>().0.is_empty(), "seleccion de A");
        assert!(w.resource::<EditorTreeRes>().selected.is_empty(), "arbol de A");
        assert_eq!(w.resource::<EditorTreeRes>().last_error, None);
        assert_eq!(w.resource::<EditorFocusRes>().0, None);
        assert_eq!(w.resource::<FileStatusRes>().0, None, "aviso de A");
        assert!(!w.resource::<NewProjectConfirmRes>().0);
        assert!(w.resource::<EditorGridViewRes>().show, "vuelve al valor de arranque");
        let marks = *w.resource::<MarksVisibleRes>();
        assert_eq!(marks, MarksVisibleRes::default(), "las marcas vuelven a como nacen");
        assert!(!w.resource::<EditorClipboardRes>().0.is_empty(), "el portapapeles se CONSERVA");
        assert_eq!(w.resource::<AppScreenRes>().screen(), AppScreen::Editor(Some(b)));
    }

    /// Abre `document` por el camino del gestor (el proyecto ya leido + transicion) y
    /// devuelve lo que queda en el editor: el documento y la raiz de su historial.
    fn abrir_por_el_gestor(document: EditorDocument) -> (EditorDocument, EditorDocument) {
        let (a, _) = ids();
        let mut app = app();
        app.init_resource::<PendingOpenRes>()
            .init_resource::<ViewTransitionRes>()
            .init_resource::<SavedOrbitRes>();
        app.world_mut().resource_mut::<PendingOpenRes>().0 =
            Some(crate::projects_ui::PendingOpen {
                id: a,
                name: "P".into(),
                writable: true,
                fingerprint: project_store::Fingerprint::of(b"x"),
                document,
                view: None,
                message: None,
            });
        request(&mut app, Transition::OpenProject(a));
        app.update();
        let w = app.world();
        (
            w.resource::<EditorDocumentRes>().0.clone(),
            w.resource::<EditorHistoryRes>().0.current().clone(),
        )
    }

    /// Lineas interiores que pintaria el lienzo (las mismas cuentas que `draw_editor`).
    fn lineas_de_rejilla(doc: &EditorDocument) -> usize {
        let s = doc.grid_steps();
        let mut n =
            crate::editor::grid_lines_layout_extent(doc.paper_extent(), s.vertical, s.horizontal)
                .len();
        if let Some(sd) = s.diag45 {
            n += crate::editor::grid_diagonals_layout_extent(doc.paper_extent(), sd).len();
        }
        n
    }

    fn con_pliegues(papel: f64, divisiones: u32) -> EditorDocument {
        let mut doc = EditorDocument::new(papel, divisiones).unwrap();
        for i in 1..4 {
            let x = papel * f64::from(i) / 8.0;
            doc.add_crease((x, 0.0), (x, papel), SegmentAssignment::Mountain).unwrap();
        }
        doc
    }

    /// LA MALLA DEL PATRON NO DESAPARECE NUNCA al entrar desde el gestor: ni la
    /// heredada de 1x1 (clase a: los proyectos que salieron del import antiguo), ni la
    /// guardada como apagada, ni la que pinta una mancha.
    #[test]
    fn entrar_desde_el_gestor_siempre_deja_la_rejilla_a_la_vista() {
        use editor_core::document::{GridFamilies, GridSpec};
        let mut a = con_pliegues(1.0, 1);
        assert_eq!(lineas_de_rejilla(&a), 0, "punto de partida: invisible");
        let mut b = con_pliegues(1.0, 16);
        b.set_grid_spec(GridSpec::Off);
        let mut c = con_pliegues(1.0, 16);
        c.set_grid_spec(GridSpec::Explicit(GridFamilies {
            vertical: 200,
            horizontal: 200,
            diag45: 0,
        }));
        for (nombre, doc) in [("1x1", &mut a), ("apagada", &mut b), ("densa", &mut c)] {
            let (en_editor, raiz) = abrir_por_el_gestor(doc.clone());
            let lineas = lineas_de_rejilla(&en_editor);
            assert!(lineas > 0, "{nombre}: la rejilla desaparecio: {:?}", en_editor.grid_steps());
            assert!(lineas <= 2 * 64, "{nombre}: la rejilla es una mancha ({lineas} lineas)");
            assert_eq!(raiz, en_editor, "{nombre}: deshacer no debe devolver la rejilla invisible");
        }
    }

    /// PM-NAV-2: entrar en B suelta la sesión de A. Si no, el documento de B
    /// (vacío tras el reinicio) parecería «cambiado» respecto de lo guardado de A
    /// y el autoguardado escribiría un VACÍO sobre A.
    #[test]
    fn entrar_en_b_suelta_la_sesion_de_a_y_el_autosave_no_escribe_un_vacio_sobre_a() {
        use crate::project_session::{ProjectSessionPlugin, AUTOSAVE_PERIOD_SECS};
        use crate::project_store::{StoreClientRes, StoreReply, StoreRequest};
        use project_store::block_on::block_on;
        use project_store::ThumbPolicy;
        use std::time::Duration;

        let (_, b) = ids();
        let mut app = app();
        app.init_resource::<Time>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_non_send_resource(StoreClientRes::inline())
            .add_plugins(ProjectSessionPlugin);

        // A existe en disco con un pliegue guardado.
        let mut guardado = EditorDocument::default();
        guardado.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain).unwrap().unwrap();
        let (a, fingerprint) = {
            let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
            client.submit(StoreRequest::Create { name: Some("A".into()) });
            let Ok(StoreReply::Created(meta)) = client.drain().remove(0).result else {
                panic!("Create")
            };
            let store = client.inline_store().unwrap();
            let saved = block_on(store.save(meta.id, &guardado, None, None, ThumbPolicy::Skip))
                .unwrap()
                .unwrap();
            (meta.id, saved.fingerprint)
        };
        // Se esta editando A (con un cambio mas, sin guardar)...
        *app.world_mut().resource_mut::<ProjectSessionRes>() =
            ProjectSessionRes::begin(a, true, fingerprint, guardado.clone(), None);
        let mut editado = guardado.clone();
        editado.add_crease((0.2, 0.8), (0.8, 0.2), SegmentAssignment::Valley).unwrap().unwrap();
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = editado;
        // ...y se pasa a B sin que nadie haya cerrado la sesion de A.
        request(&mut app, Transition::BackToProjects);
        request(&mut app, Transition::OpenProject(b));
        app.update();
        assert!(!app.world().resource::<ProjectSessionRes>().is_active(), "sesion de A suelta");
        assert!(app.world().resource::<EditorDocumentRes>().0.is_empty());

        // Pasan varios periodos de autoguardado en B.
        for _ in 0..5 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_secs_f32(AUTOSAVE_PERIOD_SECS + 1.0));
            app.update();
        }
        let client = app.world().non_send_resource::<StoreClientRes>();
        let en_disco = block_on(client.inline_store().unwrap().open(a)).unwrap().unwrap();
        assert_eq!(en_disco.file.document, guardado, "A conserva su ultimo guardado, no un vacio");
        assert_eq!(en_disco.fingerprint, fingerprint, "y nadie lo reescribio");
    }

    /// Pasar de un proyecto a otro sin pasar por la lista tambien limpia.
    #[test]
    fn abrir_otro_directamente_tambien_limpia() {
        let (a, b) = ids();
        let mut app = app();
        request(&mut app, Transition::OpenProject(a));
        app.update();
        app.world_mut().resource_mut::<FileStatusRes>().0 = Some("de A".into());
        request(&mut app, Transition::OpenProject(b));
        app.update();
        assert_eq!(app.world().resource::<FileStatusRes>().0, None);
    }

    /// Prepara un documento con una operacion que Ctrl+Z puede deshacer.
    fn preparar_deshacer(app: &mut App) {
        let mut doc = EditorDocument::default();
        app.world_mut().resource_mut::<EditorHistoryRes>().0.push_if_changed(doc.clone());
        doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Valley).unwrap().unwrap();
        app.world_mut().resource_mut::<EditorHistoryRes>().0.push_if_changed(doc.clone());
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = doc;
        app.world_mut().resource_mut::<EditorModeRes>().0 = true;
    }

    fn pulsar_ctrl_z(app: &mut App) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release_all();
        keys.clear();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::KeyZ);
    }

    /// R-6 (humo): en `Projects` los atajos del editor NO actuan y recoger las
    /// respuestas del almacen SI; en `Editor` el MISMO sistema si actua (si no,
    /// el test no probaria nada).
    #[test]
    fn en_proyectos_los_atajos_del_editor_no_actuan_y_las_respuestas_si_llegan() {
        use crate::project_store::{StoreClientRes, StoreRequest};
        let (a, _) = ids();
        let mut app = app();
        app.add_message::<UiActionMsg>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<EditorModeRes>()
            .init_resource::<ViewTransitionRes>()
            .init_resource::<SavedOrbitRes>()
            .insert_resource(OrbitRes(OrbitState::default()))
            .insert_non_send_resource(StoreClientRes::inline())
            .add_systems(Update, (editor_toggle, editor_undo_redo).in_set(ScreenSet::Editor));

        // En proyectos: Ctrl+Z no deshace.
        request(&mut app, Transition::BackToProjects);
        app.update();
        preparar_deshacer(&mut app);
        pulsar_ctrl_z(&mut app);
        app.update();
        assert!(
            !app.world().resource::<EditorDocumentRes>().0.is_empty(),
            "Ctrl+Z actuo en Projects"
        );

        // `poll_store_replies` si corre en proyectos: la cola queda vacia.
        app.world_mut().non_send_resource_mut::<StoreClientRes>().submit(StoreRequest::List);
        app.update();
        let pendientes = app.world_mut().non_send_resource_mut::<StoreClientRes>().drain();
        assert!(pendientes.is_empty(), "poll_store_replies debio vaciar la cola en Projects");

        // En el editor, el MISMO atajo si deshace. Entrar vacia el documento y la
        // historia (R-7), asi que se vuelve a preparar.
        request(&mut app, Transition::OpenProject(a));
        app.update();
        preparar_deshacer(&mut app);
        pulsar_ctrl_z(&mut app);
        app.update();
        assert!(app.world().resource::<EditorDocumentRes>().0.is_empty(), "en Editor si deshace");
    }

    // ---- La pantalla de proyectos de extremo a extremo (T14.2) ----

    use crate::project_session::{view_prefs, ProjectSessionPlugin};
    use crate::project_store::{StoreClientRes, StoreReply, StoreRequest};
    use crate::projects_ui::{Intent, ProjectsPlugin, ProjectsScreenRes};

    /// Una app en la pantalla de proyectos, con el almacen en memoria.
    fn app_en_proyectos() -> App {
        let mut app = app();
        app.init_resource::<Time>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ViewTransitionRes>()
            .init_resource::<SavedOrbitRes>()
            .insert_non_send_resource(StoreClientRes::inline())
            .add_plugins((ProjectSessionPlugin, ProjectsPlugin));
        request(&mut app, Transition::BackToProjects);
        app.update();
        app
    }

    fn pedir(app: &mut App, intent: Intent) {
        app.world_mut().resource_mut::<ProjectsScreenRes>().request(intent);
    }

    /// Fotogramas hasta que la pantalla deja de ser `Projects` (o se agota).
    fn hasta_el_editor(app: &mut App) {
        for _ in 0..30 {
            app.update();
            if matches!(screen(app), AppScreen::Editor(_)) {
                return;
            }
        }
    }

    fn almacen(app: &mut App) -> Mut<'_, StoreClientRes> {
        app.world_mut().non_send_resource_mut::<StoreClientRes>()
    }

    /// PM-NEW-1 / PM-OPEN-1: «Nuevo proyecto» deja el editor abierto con
    /// «Sin título 1», un documento vacío, la sesión abierta sobre lo cargado
    /// (nada «sin guardar») y la vista asentada en el editor 2D.
    #[test]
    fn nuevo_proyecto_desde_la_pantalla_entra_al_editor_con_la_sesion_abierta() {
        let mut app = app_en_proyectos();
        // Un resto de la visita anterior que NO debe sobrevivir.
        app.world_mut().resource_mut::<FileStatusRes>().0 = Some("resto".into());
        pedir(&mut app, Intent::New);
        hasta_el_editor(&mut app);

        let AppScreen::Editor(Some(id)) = screen(&app) else { panic!("{:?}", screen(&app)) };
        let w = app.world();
        let sesion = w.resource::<ProjectSessionRes>();
        assert_eq!(
            (sesion.id(), sesion.writable(), sesion.name()),
            (Some(id), true, "Sin título 1")
        );
        assert!(w.resource::<EditorDocumentRes>().0.is_empty());
        let vista = view_prefs(w.resource::<EditorViewRes>());
        assert!(
            !sesion.is_dirty(&w.resource::<EditorDocumentRes>().0, vista),
            "lo recien abierto no consta como cambiado"
        );
        assert!(!w.resource::<EditorHistoryRes>().0.can_undo());
        assert!(w.resource::<ViewTransitionRes>().0.is_settled_2d(), "editor 2D asentado");
        assert_eq!(w.resource::<FileStatusRes>().0, None);
    }

    /// De extremo a extremo: «Eliminar» en la pantalla de proyectos manda el proyecto a
    /// la papelera SIN diálogo, deja el aviso y «Deshacer» lo devuelve.
    #[test]
    fn eliminar_y_deshacer_desde_la_pantalla_de_proyectos() {
        let mut app = app_en_proyectos();
        let a = {
            let mut c = almacen(&mut app);
            c.submit(StoreRequest::Create { name: Some("A".into()) });
            let StoreReply::Created(meta) = c
                .drain()
                .into_iter()
                .find_map(|e| e.result.ok().filter(|r| matches!(r, StoreReply::Created(_))))
                .expect("Created")
            else {
                unreachable!()
            };
            meta.id
        };
        // La visita ya pidió su lista (vacía) antes de crear A: se vuelve a pedir.
        app.world_mut().resource_mut::<ProjectsScreenRes>().leave_visit();
        for _ in 0..3 {
            app.update();
        }
        let en_la_lista =
            app.world().resource::<ProjectsScreenRes>().cards(project_store::UtcMillis(0));
        assert_eq!(en_la_lista.len(), 1, "A está en la lista antes de eliminar");
        pedir(&mut app, Intent::Delete(a));
        app.update();
        app.update();
        let (avisos, ofrece) = {
            let state = app.world().resource::<ProjectsScreenRes>();
            (state.toasts.items().len(), state.toasts.items().first().map(|t| t.id))
        };
        assert_eq!(avisos, 1, "un aviso con Deshacer");
        assert!(app
            .world()
            .resource::<ProjectsScreenRes>()
            .cards(project_store::UtcMillis(0))
            .is_empty());
        pedir(&mut app, Intent::UndoToast(ofrece.unwrap()));
        for _ in 0..4 {
            app.update();
        }
        let state = app.world().resource::<ProjectsScreenRes>();
        assert_eq!(state.cards(project_store::UtcMillis(0)).len(), 1, "vuelve a la lista");
        assert!(state.toasts.items().is_empty());
    }
    /// Doble clic en «Nuevo proyecto»: UN proyecto en el almacen.
    #[test]
    fn dos_clics_en_nuevo_proyecto_crean_uno_solo() {
        let mut app = app_en_proyectos();
        pedir(&mut app, Intent::New);
        pedir(&mut app, Intent::New);
        hasta_el_editor(&mut app);
        for _ in 0..5 {
            app.update();
        }
        almacen(&mut app).submit(StoreRequest::List);
        let respuestas = almacen(&mut app).drain();
        let Ok(StoreReply::Listed(lista)) = &respuestas.last().unwrap().result else {
            panic!("Listed")
        };
        assert_eq!(lista.len(), 1, "un solo proyecto");
    }

    /// Abrir uno que ya existe con trazos lo carga tal cual, y abrir otro despues
    /// no arrastra nada del primero.
    #[test]
    fn abrir_un_proyecto_existente_carga_su_documento_y_el_siguiente_no_arrastra_nada() {
        use project_store::block_on::block_on;
        use project_store::ThumbPolicy;
        let mut app = app_en_proyectos();
        let mut con_trazo = EditorDocument::default();
        con_trazo.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain).unwrap().unwrap();
        let (a, b) = {
            let mut c = almacen(&mut app);
            c.submit(StoreRequest::Create { name: Some("A".into()) });
            c.submit(StoreRequest::Create { name: Some("B".into()) });
            let ids: Vec<_> = c
                .drain()
                .into_iter()
                .filter_map(|e| match e.result {
                    Ok(StoreReply::Created(m)) => Some(m.id),
                    _ => None,
                })
                .collect();
            block_on(c.inline_store().unwrap().save(
                ids[0],
                &con_trazo,
                None,
                None,
                ThumbPolicy::Skip,
            ))
            .unwrap()
            .unwrap();
            (ids[0], ids[1])
        };
        // La pantalla pide su lista al entrar: un fotograma antes de pulsar.
        app.update();
        pedir(&mut app, Intent::Open(a));
        hasta_el_editor(&mut app);
        assert_eq!(screen(&app), AppScreen::Editor(Some(a)));
        assert_eq!(app.world().resource::<EditorDocumentRes>().0, con_trazo);

        // Volver a la lista (sin pasar por la despedida) y abrir B.
        request(&mut app, Transition::BackToProjects);
        app.update();
        app.update();
        pedir(&mut app, Intent::Open(b));
        hasta_el_editor(&mut app);
        assert_eq!(screen(&app), AppScreen::Editor(Some(b)));
        assert!(app.world().resource::<EditorDocumentRes>().0.is_empty(), "nada de A en B");
        assert_eq!(app.world().resource::<ProjectSessionRes>().id(), Some(b));
    }

    // ---- «Proyecto nuevo» con un proyecto abierto (T14.5): guarda y crea ----
    //
    // Sustituye a la confirmación «¿Empezar un proyecto nuevo?» de !31. Aquel
    // diálogo existía para que el autoguardado no escribiera un vacío encima del
    // trabajo; con proyectos, el trabajo se GUARDA en su proyecto y el nuevo es
    // otro proyecto, así que no hay nada que descartar ni que confirmar.

    use crate::file_io::{FileAction, FileActionRes, FilePickRes};
    use crate::project_session::{AfterLeave, LeaveStep, AUTOSAVE_PERIOD_SECS};
    use project_store::block_on::block_on;
    use project_store::{Fault, Op, ThumbPolicy};
    use std::time::Duration;

    fn app_editando() -> App {
        let mut app = app_en_proyectos();
        app.init_resource::<FilePickRes>()
            .init_resource::<crate::import_alert::ImportAlertRes>()
            .add_systems(Update, crate::file_io::handle_file_actions.in_set(ScreenSet::Editor));
        app
    }

    fn trazo(doc: &mut EditorDocument, a: (f64, f64), b: (f64, f64)) {
        doc.add_crease(a, b, SegmentAssignment::Mountain).unwrap().unwrap();
    }

    /// Un proyecto «A» con un pliegue guardado, abierto en el editor con un segundo
    /// pliegue SIN guardar. Devuelve su id y el documento que hay en pantalla.
    fn editando_a(app: &mut App) -> (ProjectId, EditorDocument) {
        let mut guardado = EditorDocument::default();
        trazo(&mut guardado, (0.1, 0.1), (0.9, 0.9));
        let a = {
            let mut c = almacen(app);
            c.submit(StoreRequest::Create { name: Some("A".into()) });
            // Entre las respuestas pueden colarse la lista y la sesión que la pantalla
            // pidió al entrar (el orden entre sistemas de un mismo fotograma no está fijado).
            let meta = c
                .drain()
                .into_iter()
                .find_map(|e| match e.result {
                    Ok(StoreReply::Created(m)) => Some(m),
                    _ => None,
                })
                .expect("Created");
            block_on(c.inline_store().unwrap().save(
                meta.id,
                &guardado,
                None,
                None,
                ThumbPolicy::Skip,
            ))
            .unwrap()
            .unwrap();
            meta.id
        };
        app.update(); // la pantalla pide su lista
        pedir(app, Intent::Open(a));
        hasta_el_editor(app);
        assert_eq!(screen(app), AppScreen::Editor(Some(a)));
        let mut editado = guardado;
        trazo(&mut editado, (0.2, 0.8), (0.8, 0.2));
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = editado.clone();
        (a, editado)
    }

    /// T16.4 (revisado por #16): la miniatura se regenera al crear, al salir y en el
    /// autoguardado SOLO en el primero de la sesion y despues como mucho una vez por minuto.
    #[test]
    fn la_miniatura_se_regenera_al_crear_al_salir_y_en_el_autoguardado_con_tope() {
        let mut app = app_en_proyectos();
        let miniaturas =
            |app: &mut App| almacen(app).inline_store().unwrap().vfs().write_count("thumb.png");
        let guardados = |app: &mut App| {
            almacen(app).inline_store().unwrap().vfs().write_count("project.origami")
        };
        pedir(&mut app, Intent::New);
        hasta_el_editor(&mut app);
        avanzar(&mut app, 3);
        assert_eq!(miniaturas(&mut app), 1, "al crear");

        // Se dibuja y el autoguardado corre cuatro rondas, con un trazo nuevo en cada una. El
        // `Time` de este test no se reinicia entre los dos `update`, asi que cada ronda aporta
        // 2 x 21 s: regenera en la primera (miniatura nueva), no a los 42 s, otra vez a los
        // 84 s (>= 1 min) y no a los 42 s siguientes.
        let antes = guardados(&mut app);
        let mut doc = EditorDocument::default();
        let mut despues_de_cada_ronda = Vec::new();
        for ronda in 0..4 {
            let y = 0.2 + 0.1 * f64::from(ronda);
            trazo(&mut doc, (0.1, y), (0.9, y));
            app.world_mut().resource_mut::<EditorDocumentRes>().0 = doc.clone();
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_secs_f32(AUTOSAVE_PERIOD_SECS + 1.0));
            app.update();
            app.update();
            despues_de_cada_ronda.push(miniaturas(&mut app));
        }
        assert!(guardados(&mut app) >= antes + 4, "el autoguardado guardo cada ronda");
        assert_eq!(despues_de_cada_ronda, vec![2, 2, 3, 3], "primero y luego al minuto");

        // Al volver a la lista, tambien.
        app.world_mut().resource_mut::<ProjectSessionRes>().begin_leave(AfterLeave::ToProjects);
        avanzar(&mut app, 10);
        assert_eq!(screen(&app), AppScreen::Projects);
        assert_eq!(miniaturas(&mut app), 4, "al salir");
    }

    /// P4, de extremo a extremo: abrir un proyecto y volver sin tocar nada NO es una
    /// edicion. El primer ciclo puede escribir la vista (bytes distintos); el segundo,
    /// con el mismo documento y la misma vista, no mueve `revision` ni `modified_at`.
    #[test]
    fn abrir_y_volver_sin_cambios_no_toca_la_revision_ni_la_fecha() {
        let mut app = app_en_proyectos();
        pedir(&mut app, Intent::New);
        hasta_el_editor(&mut app);
        let AppScreen::Editor(Some(id)) = screen(&app) else { panic!("{:?}", screen(&app)) };
        let meta_en_disco = |app: &App| {
            let c = app.world().non_send_resource::<StoreClientRes>();
            block_on(c.inline_store().unwrap().open(id)).unwrap().unwrap().meta
        };
        let volver = |app: &mut App| {
            app.world_mut().resource_mut::<ProjectSessionRes>().begin_leave(AfterLeave::ToProjects);
            avanzar(app, 10);
            assert_eq!(screen(app), AppScreen::Projects);
        };

        volver(&mut app); // primer ciclo: puede escribir la vista
        let tras_el_primero = meta_en_disco(&app);

        pedir(&mut app, Intent::Open(id));
        hasta_el_editor(&mut app);
        assert_eq!(screen(&app), AppScreen::Editor(Some(id)));
        volver(&mut app); // segundo ciclo: sin ningun cambio
        let tras_el_segundo = meta_en_disco(&app);

        assert_eq!(tras_el_segundo.revision, tras_el_primero.revision, "la revision no sube");
        assert_eq!(tras_el_segundo.modified_at, tras_el_primero.modified_at, "ni la fecha");
    }

    fn nuevo_proyecto(app: &mut App) {
        app.world_mut().resource_mut::<FileActionRes>().0 = Some(FileAction::NewProject);
    }

    fn avanzar(app: &mut App, fotogramas: usize) {
        for _ in 0..fotogramas {
            app.update();
        }
    }

    fn en_disco(app: &App, id: ProjectId) -> EditorDocument {
        let c = app.world().non_send_resource::<StoreClientRes>();
        block_on(c.inline_store().unwrap().open(id)).unwrap().unwrap().file.document
    }

    fn proyectos_en_el_almacen(app: &mut App) -> usize {
        let mut c = almacen(app);
        c.submit(StoreRequest::List);
        let Ok(StoreReply::Listed(lista)) = c.drain().pop().unwrap().result else { panic!("List") };
        lista.len()
    }

    /// INV-2 / PM-NEW-1: guarda el actual y abre uno vacío; el anterior conserva
    /// sus pliegues y no hay ningún diálogo.
    #[test]
    fn proyecto_nuevo_guarda_el_actual_y_abre_uno_vacio_y_el_anterior_conserva_sus_pliegues() {
        let mut app = app_editando();
        let (a, editado) = editando_a(&mut app);
        nuevo_proyecto(&mut app);
        avanzar(&mut app, 30);

        let AppScreen::Editor(Some(b)) = screen(&app) else { panic!("{:?}", screen(&app)) };
        assert_ne!(b, a, "es OTRO proyecto");
        let w = app.world();
        assert!(w.resource::<EditorDocumentRes>().0.is_empty(), "el nuevo empieza vacio");
        assert_eq!(w.resource::<ProjectSessionRes>().id(), Some(b));
        assert!(!w.resource::<NewProjectConfirmRes>().0, "sin dialogo de confirmacion");
        assert_eq!(en_disco(&app, a), editado, "A conserva TODO, tambien lo no guardado antes");
        assert_eq!(proyectos_en_el_almacen(&mut app), 2);
    }

    /// Si el guardado falla no se crea nada y A sigue siendo el proyecto abierto.
    #[test]
    fn proyecto_nuevo_si_falla_el_guardado_no_crea_nada() {
        let mut app = app_editando();
        let (a, editado) = editando_a(&mut app);
        almacen(&mut app).inline_store().unwrap().vfs().inject(
            Op::Write,
            "project.origami",
            Fault::Quota,
            None,
        );
        nuevo_proyecto(&mut app);
        avanzar(&mut app, 30);

        assert_eq!(screen(&app), AppScreen::Editor(Some(a)), "se queda en A");
        let w = app.world();
        let sesion = w.resource::<ProjectSessionRes>();
        assert_eq!(sesion.id(), Some(a));
        assert!(sesion.leaving().is_some_and(|l| l.failed().is_some()), "con el aviso del fallo");
        assert_eq!(w.resource::<EditorDocumentRes>().0, editado, "el trabajo sigue en pantalla");
        assert_eq!(proyectos_en_el_almacen(&mut app), 1, "NO se creo el proyecto nuevo");
    }

    /// El autoguardado jamas escribe un vacio sobre el anterior (ni durante el
    /// salto de A a B ni despues).
    #[test]
    fn proyecto_nuevo_el_autoguardado_nunca_escribe_un_vacio_sobre_el_anterior() {
        let mut app = app_editando();
        let (a, editado) = editando_a(&mut app);
        nuevo_proyecto(&mut app);
        avanzar(&mut app, 30);
        let tras_la_despedida = {
            let c = app.world().non_send_resource::<StoreClientRes>();
            block_on(c.inline_store().unwrap().open(a)).unwrap().unwrap().fingerprint
        };
        for _ in 0..5 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_secs_f32(AUTOSAVE_PERIOD_SECS + 1.0));
            app.update();
        }
        let c = app.world().non_send_resource::<StoreClientRes>();
        let ahora = block_on(c.inline_store().unwrap().open(a)).unwrap().unwrap();
        assert_eq!(ahora.file.document, editado, "A sigue con sus pliegues");
        assert_eq!(ahora.fingerprint, tras_la_despedida, "y nadie lo reescribio");
    }

    /// Con el proyecto actual vacío también crea otro (sin preguntar).
    #[test]
    fn proyecto_nuevo_con_el_actual_vacio_crea_otro() {
        let mut app = app_editando();
        pedir(&mut app, Intent::New);
        hasta_el_editor(&mut app);
        let AppScreen::Editor(Some(a)) = screen(&app) else { panic!("editor") };
        nuevo_proyecto(&mut app);
        avanzar(&mut app, 30);
        let AppScreen::Editor(Some(b)) = screen(&app) else { panic!("editor") };
        assert_ne!(a, b);
        assert_eq!(proyectos_en_el_almacen(&mut app), 2);
    }

    /// Un proyecto en solo lectura no se guarda al salir, pero el nuevo se crea.
    #[test]
    fn proyecto_nuevo_desde_solo_lectura_crea_otro_sin_guardar_el_ajeno() {
        let mut app = app_editando();
        let (a, ajeno) = editando_a(&mut app);
        // Se pasa A a solo lectura (otra ventana lo tiene).
        *app.world_mut().resource_mut::<ProjectSessionRes>() = ProjectSessionRes::begin(
            a,
            false,
            project_store::Fingerprint::of(b"x"),
            EditorDocument::default(),
            None,
        );
        nuevo_proyecto(&mut app);
        avanzar(&mut app, 30);
        let AppScreen::Editor(Some(b)) = screen(&app) else { panic!("editor") };
        assert_ne!(a, b);
        assert_eq!(proyectos_en_el_almacen(&mut app), 2);
        assert_ne!(en_disco(&app, a), ajeno, "lo que estaba en pantalla de un ajeno no se guarda");
    }

    // ---- T15.0: ningun gesto de edicion cae en el hueco entre A y B ----
    //
    // Entre el guardado de despedida de A y la apertura de B la sesion del almacen
    // esta VACIA. Si el editor siguiera activo, lo dibujado ahi no iria a ningun
    // proyecto. El cierre es estructural: en cuanto la despedida termina, la
    // pantalla deja de ser el editor en ESE MISMO fotograma, y los sistemas que
    // editan (todos del conjunto `ScreenSet::Editor`) dejan de correr.

    #[derive(Resource, Default)]
    struct EdicionesSinSesion(usize);

    /// Un gesto de dibujo simulado: cada fotograma en que el editor corre, intenta
    /// editar. Si lo hace sin proyecto en la sesion, esa edicion se perderia.
    fn gesto_de_dibujo(
        session: Res<ProjectSessionRes>,
        mut perdidas: ResMut<EdicionesSinSesion>,
        mut doc: ResMut<EditorDocumentRes>,
    ) {
        if session.id().is_none() {
            perdidas.0 += 1;
            trazo(&mut doc.0, (0.3, 0.3), (0.6, 0.7));
        }
    }

    fn con_gesto(app: &mut App) {
        app.init_resource::<EdicionesSinSesion>()
            .add_systems(Update, gesto_de_dibujo.in_set(ScreenSet::Editor));
    }

    #[test]
    fn t15_0_proyecto_nuevo_no_deja_editar_entre_a_y_b() {
        let mut app = app_editando();
        con_gesto(&mut app);
        let (_a, _) = editando_a(&mut app);
        nuevo_proyecto(&mut app);
        avanzar(&mut app, 30);
        assert!(matches!(screen(&app), AppScreen::Editor(Some(_))), "llego a B");
        assert_eq!(
            app.world().resource::<EdicionesSinSesion>().0,
            0,
            "ninguna edicion en el hueco sin proyecto"
        );
    }

    #[test]
    fn t15_0_volver_a_la_lista_no_deja_editar_con_la_sesion_vacia() {
        let mut app = app_editando();
        con_gesto(&mut app);
        let (_a, _) = editando_a(&mut app);
        app.world_mut().resource_mut::<ProjectSessionRes>().begin_leave(AfterLeave::ToProjects);
        avanzar(&mut app, 30);
        assert_eq!(screen(&app), AppScreen::Projects);
        assert_eq!(app.world().resource::<EdicionesSinSesion>().0, 0);
    }

    /// Lo que corre DESPUES de la despedida en el mismo fotograma (el pintado de
    /// egui es otro schedule y comprueba la pantalla al ejecutarse) tampoco ve el
    /// editor con la sesion vacia: la pantalla cambia en el acto.
    #[test]
    fn t15_0_lo_que_corre_tras_la_despedida_en_el_mismo_fotograma_ya_no_es_editor() {
        let mut app = app_editando();
        app.init_resource::<EdicionesSinSesion>().add_systems(
            Update,
            gesto_de_dibujo
                .run_if(crate::app_screen::in_editor)
                .after(crate::project_session::project_leave_driver),
        );
        let (_a, _) = editando_a(&mut app);
        nuevo_proyecto(&mut app);
        avanzar(&mut app, 30);
        assert_eq!(app.world().resource::<EdicionesSinSesion>().0, 0);
    }

    /// El orden es parte del arreglo: la despedida corre tras TODO el editor, de modo
    /// que un sistema del editor que pretenda ir despues de ella es un ciclo (y Bevy
    /// lo rechaza al construir el horario).
    #[test]
    #[should_panic]
    fn t15_0_ningun_sistema_del_editor_puede_ir_despues_de_la_despedida() {
        let mut app = app_editando();
        app.init_resource::<EdicionesSinSesion>().add_systems(
            Update,
            gesto_de_dibujo
                .in_set(ScreenSet::Editor)
                .after(crate::project_session::project_leave_driver),
        );
        app.update();
    }

    /// Lo que se edita MIENTRAS se guarda la despedida no se pierde: el guardado se
    /// repite hasta que lo guardado coincide con lo que hay en pantalla.
    #[test]
    fn t15_0_lo_editado_durante_la_despedida_se_guarda_en_a() {
        let mut app = app_editando();
        let (a, mut editado) = editando_a(&mut app);
        app.world_mut().resource_mut::<ProjectSessionRes>().begin_leave(AfterLeave::ToProjects);
        app.update(); // sale el primer guardado, queda en vuelo
        trazo(&mut editado, (0.5, 0.1), (0.5, 0.9));
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = editado.clone();
        avanzar(&mut app, 30);
        assert_eq!(screen(&app), AppScreen::Projects);
        assert_eq!(en_disco(&app, a), editado, "el trazo hecho al despedirse esta en A");
    }
    #[test]
    fn la_despedida_hacia_proyecto_nuevo_termina_con_ese_destino() {
        let mut s = ProjectSessionRes::begin(
            RandomIdsForTests::new(2).new_id(),
            true,
            project_store::Fingerprint::of(b"x"),
            EditorDocument::default(),
            None,
        );
        assert!(s.begin_leave(AfterLeave::NewProject));
        let doc = EditorDocument::default();
        let LeaveStep::Submit(_) = s.leave_step(0.016, &doc, None) else { panic!("Save") };
        assert_eq!(s.leaving().map(|l| l.then()), Some(AfterLeave::NewProject));
        // Un cierre de ventana durante la despedida manda: se sale.
        assert!(s.begin_leave(AfterLeave::Exit));
        assert_eq!(s.leaving().map(|l| l.then()), Some(AfterLeave::Exit));
    }

    /// Sin proyecto del almacén se conserva el comportamiento
    /// de !31: con trazos pide confirmación y no descarta.
    #[test]
    fn sin_proyecto_del_almacen_proyecto_nuevo_conserva_la_confirmacion_de_31() {
        let mut app = app_editando();
        // Un editor sin sesion del almacen (no hay proyecto leido que adoptar).
        app.world_mut().resource_mut::<AppScreenRes>().screen = AppScreen::Editor(Some(ids().0));
        app.update();
        let mut doc = EditorDocument::default();
        trazo(&mut doc, (0.1, 0.1), (0.4, 0.3));
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = doc.clone();
        nuevo_proyecto(&mut app);
        avanzar(&mut app, 3);
        assert!(app.world().resource::<NewProjectConfirmRes>().0, "pregunta antes de descartar");
        assert_eq!(app.world().resource::<EditorDocumentRes>().0, doc, "no descarta");
    }

    // ---- «Exportar .origami…» de extremo a extremo (T14.6) ----

    use crate::project_session::{ExportReady, ExportReadyRes};

    /// PM-EXP-1: exportar desde el editor con cambios sin guardar FUERZA el
    /// guardado y entrega exactamente los bytes del archivo guardado.
    #[test]
    fn exportar_con_cambios_sin_guardar_fuerza_el_guardado_y_entrega_el_archivo() {
        let mut app = app_editando();
        app.init_resource::<ExportReadyRes>();
        let (a, editado) = editando_a(&mut app);
        assert_ne!(en_disco(&app, a), editado, "partimos de un cambio sin guardar");
        app.world_mut().resource_mut::<FileActionRes>().0 = Some(FileAction::ExportProject);
        avanzar(&mut app, 20);

        assert_eq!(en_disco(&app, a), editado, "se guardó antes de exportar");
        let ExportReady { file_name, bytes } =
            app.world().resource::<ExportReadyRes>().0.clone().expect("hay export listo");
        assert_eq!(file_name, "A.origami");
        let en_el_almacen = {
            let mut c = almacen(&mut app);
            c.submit(StoreRequest::Export { id: a });
            let Ok(StoreReply::Exported(b)) = c.drain().pop().unwrap().result else {
                panic!("Exported")
            };
            b
        };
        assert_eq!(bytes, en_el_almacen, "byte a byte lo que hay guardado");
    }

    /// W2: si el guardado forzado falla, «Exportar .origami» entrega IGUAL lo que
    /// hay en pantalla (desde memoria): justo cuando el disco falla es cuando hace falta.
    #[test]
    fn exportar_con_el_guardado_fallido_entrega_la_version_en_memoria() {
        let mut app = app_editando();
        app.init_resource::<ExportReadyRes>();
        let (_a, editado) = editando_a(&mut app);
        almacen(&mut app).inline_store().unwrap().vfs().inject(
            Op::Write,
            "project.origami",
            Fault::Quota,
            None,
        );
        app.world_mut().resource_mut::<FileActionRes>().0 = Some(FileAction::ExportProject);
        avanzar(&mut app, 20);
        let listo = app.world().resource::<ExportReadyRes>().0.clone().expect("entrega el archivo");
        let texto = std::str::from_utf8(&listo.bytes).unwrap();
        let archivo = formats::project::load_project(texto).unwrap();
        assert_eq!(archivo.document, editado, "es la version de la pantalla, no la del disco");
    }

    /// Sin proyecto abierto no hay nada que exportar y se dice.
    #[test]
    fn exportar_sin_proyecto_abierto_avisa() {
        let mut app = app_editando();
        app.init_resource::<ExportReadyRes>();
        app.world_mut().resource_mut::<AppScreenRes>().screen = AppScreen::Editor(Some(ids().0));
        app.update();
        app.world_mut().resource_mut::<FileActionRes>().0 = Some(FileAction::ExportProject);
        avanzar(&mut app, 3);
        assert!(app
            .world()
            .resource::<FileStatusRes>()
            .0
            .as_deref()
            .unwrap_or("")
            .contains("ningún"));
    }

    /// «Importar…» desde la pantalla de proyectos pide el selector de archivos (que
    /// abre otro sistema; aquí no hay diálogos).
    #[test]
    fn importar_desde_la_pantalla_de_proyectos_pide_el_selector() {
        let mut app = app_en_proyectos();
        pedir(&mut app, Intent::Import);
        app.update();
        assert!(app.world_mut().resource_mut::<ProjectsScreenRes>().take_import_request());
    }

    // ---- W3: arrastrar y soltar para importar (PM-IMP-1) ----

    const FOLD_SOLTADO: &str = r#"{"vertices_coords":[[0,0],[1,0],[1,1],[0,1]],"edges_vertices":[[0,1],[1,2],[2,3],[3,0],[0,2]],"edges_assignment":["B","B","B","B","V"]}"#;

    fn con_arrastre(mut app: App) -> App {
        app.add_plugins(crate::file_drop::FileDropPlugin);
        app
    }

    fn soltar(app: &mut App, rutas: &[std::path::PathBuf]) {
        let window = app.world_mut().spawn_empty().id();
        for path_buf in rutas {
            app.world_mut().write_message(bevy::window::FileDragAndDrop::DroppedFile {
                window,
                path_buf: path_buf.clone(),
            });
        }
    }

    fn proyectos_en_disco(app: &mut App) -> usize {
        let c = almacen(app);
        block_on(c.inline_store().unwrap().list()).unwrap().unwrap().len()
    }

    /// Fotogramas (con una espera corta: el archivo se lee en un hilo) hasta que `listo`.
    fn hasta(app: &mut App, listo: impl Fn(&mut App) -> bool) -> bool {
        for _ in 0..400 {
            app.update();
            if listo(app) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    // ---- P2: el resumen de un archivo de arranque llega a la barra del editor ----

    /// Una app en la lista que arranca con `rutas` como argumentos (escritorio: el
    /// plugin de argumentos no existe en la web).
    #[cfg(not(target_arch = "wasm32"))]
    fn app_con_archivos_de_arranque(rutas: Vec<std::path::PathBuf>, dir: &std::path::Path) -> App {
        use crate::folder_settings::{FolderEnv, FolderSettingsRes};
        use crate::launch_args::{LaunchArgsPlugin, LaunchArgsRes};
        let env = FolderEnv {
            current_root: dir.join("raiz"),
            default_dir: None,
            config_dir: None,
            install_dir: std::path::PathBuf::new(),
        };
        let mut app = con_arrastre(app_en_proyectos());
        app.insert_resource(FolderSettingsRes::new(env, None))
            .insert_resource(LaunchArgsRes::new(rutas))
            .add_plugins(LaunchArgsPlugin);
        app
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn un_archivo_de_arranque_deja_su_resumen_en_la_barra_de_estado_del_editor() {
        let dir = tempfile::tempdir().unwrap();
        let archivo = dir.path().join("externo.fold");
        std::fs::write(&archivo, FOLD_SOLTADO).unwrap();
        let mut app = app_con_archivos_de_arranque(vec![archivo], dir.path());
        assert!(
            hasta(&mut app, |a| matches!(screen(a), AppScreen::Editor(_))),
            "un archivo y un proyecto: se abre solo"
        );
        avanzar(&mut app, 5);
        let estado = app.world().resource::<FileStatusRes>().0.clone().unwrap_or_default();
        assert!(estado.contains("Se importó una copia de «externo.fold»"), "{estado}");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn dos_archivos_de_arranque_se_quedan_en_la_lista_sin_filtrar_nada_al_editor() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.fold"), dir.path().join("b.fold"));
        std::fs::write(&a, FOLD_SOLTADO).unwrap();
        std::fs::write(&b, FOLD_SOLTADO).unwrap();
        let mut app = app_con_archivos_de_arranque(vec![a, b], dir.path());
        assert!(hasta(&mut app, |app| proyectos_en_disco(app) == 2), "se importan los dos");
        avanzar(&mut app, 5);
        assert_eq!(screen(&app), AppScreen::Projects, "no se abre ninguno");
        assert_eq!(app.world().resource::<FileStatusRes>().0, None);
        let state = app.world().resource::<ProjectsScreenRes>();
        assert!(state.notices().iter().any(|n| n.text.contains("Se importaron 2")));
    }

    #[test]
    fn soltar_archivos_en_la_lista_importa_los_buenos_sin_abrirlos_y_avisa_de_los_fallidos() {
        let mut app = con_arrastre(app_en_proyectos());
        let dir = tempfile::tempdir().unwrap();
        let bueno = dir.path().join("cuadrado.fold");
        let malo = dir.path().join("roto.fold");
        std::fs::write(&bueno, FOLD_SOLTADO).unwrap();
        std::fs::write(&malo, "no es un patron").unwrap();
        soltar(&mut app, &[bueno, malo]);
        assert!(hasta(&mut app, |app| proyectos_en_disco(app) == 1), "el archivo bueno se importo");
        avanzar(&mut app, 5);
        assert_eq!(screen(&app), AppScreen::Projects, "importar NUNCA abre el proyecto");
        let state = app.world().resource::<ProjectsScreenRes>();
        let errores: Vec<_> = state
            .notices()
            .iter()
            .filter(|n| n.level == crate::projects_ui::Level::Error)
            .collect();
        assert_eq!(errores.len(), 1, "UN solo aviso: {:?}", state.notices());
        assert!(errores[0].text.contains("roto.fold"), "{}", errores[0].text);
        assert_eq!(
            app.world().resource::<FileStatusRes>().0,
            None,
            "en la lista los avisos son los suyos; la barra de estado del editor no se toca"
        );
    }

    /// DECISION: en el editor soltar importa como proyecto NUEVO y no toca el
    /// documento abierto.
    #[test]
    fn soltar_un_archivo_en_el_editor_lo_importa_como_proyecto_nuevo_sin_tocar_el_documento() {
        let mut app = con_arrastre(app_en_proyectos());
        pedir(&mut app, Intent::New);
        hasta_el_editor(&mut app);
        let mut abierto = EditorDocument::default();
        trazo(&mut abierto, (0.2, 0.2), (0.8, 0.8));
        app.world_mut().resource_mut::<EditorDocumentRes>().0 = abierto.clone();
        let antes = proyectos_en_disco(&mut app);
        let dir = tempfile::tempdir().unwrap();
        let archivo = dir.path().join("grulla.fold");
        std::fs::write(&archivo, FOLD_SOLTADO).unwrap();
        soltar(&mut app, &[archivo]);
        assert!(hasta(&mut app, |app| proyectos_en_disco(app) == antes + 1));
        avanzar(&mut app, 3);
        assert!(matches!(screen(&app), AppScreen::Editor(_)), "sigue en el editor");
        assert_eq!(app.world().resource::<EditorDocumentRes>().0, abierto, "documento intacto");
        let estado = app.world().resource::<FileStatusRes>().0.clone().unwrap_or_default();
        assert!(
            estado.contains("Se importó «grulla.fold»"),
            "se dice en la barra de estado: {estado}"
        );
    }

    #[test]
    fn la_indicacion_sigue_al_arrastre_encima_de_la_ventana() {
        use crate::file_drop::DropRes;
        use bevy::window::FileDragAndDrop;
        let mut app = con_arrastre(app_en_proyectos());
        let window = app.world_mut().spawn_empty().id();
        app.world_mut()
            .write_message(FileDragAndDrop::HoveredFile { window, path_buf: "x.fold".into() });
        app.update();
        assert!(app.world().resource::<DropRes>().hovering());
        app.world_mut().write_message(FileDragAndDrop::HoveredFileCanceled { window });
        app.update();
        assert!(!app.world().resource::<DropRes>().hovering());
    }

    // ---- S1: el proyecto nuevo entra SIN el titulo en edicion; se renombra con un clic ----

    #[test]
    fn un_proyecto_nuevo_entra_sin_el_nombre_en_edicion_y_escape_conserva_sin_titulo() {
        use crate::project_session::ProjectSessionRes;
        let mut app = app_en_proyectos();
        pedir(&mut app, Intent::New);
        hasta_el_editor(&mut app);
        {
            let s = app.world().resource::<ProjectSessionRes>();
            assert!(!s.is_renaming(), "el titulo no roba el foco: los atajos funcionan ya");
            assert_eq!(s.name(), "Sin título 1");
        }
        // El clic en el titulo empieza a renombrar; Escape conserva el nombre por defecto.
        assert!(app.world_mut().resource_mut::<ProjectSessionRes>().begin_rename());
        app.world_mut().resource_mut::<ProjectSessionRes>().cancel_rename();
        let s = app.world().resource::<ProjectSessionRes>();
        assert!(!s.is_renaming());
        assert_eq!(s.name(), "Sin título 1", "Escape conserva el nombre por defecto");
    }

    #[test]
    fn abrir_un_proyecto_existente_no_pone_el_nombre_en_edicion() {
        use crate::project_session::ProjectSessionRes;
        let mut app = app_en_proyectos();
        let a = {
            let mut c = almacen(&mut app);
            c.submit(StoreRequest::Create { name: Some("Grulla".into()) });
            c.drain()
                .into_iter()
                .find_map(|e| match e.result {
                    Ok(StoreReply::Created(m)) => Some(m.id),
                    _ => None,
                })
                .expect("Created")
        };
        app.update();
        pedir(&mut app, Intent::Open(a));
        hasta_el_editor(&mut app);
        assert!(!app.world().resource::<ProjectSessionRes>().is_renaming());
    }
}
