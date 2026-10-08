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
use crate::editor_ui::{
    EditorAxiomToolRes, EditorConstraintStateRes, EditorContextMenuRes, EditorCursorRes,
    EditorDocumentRes, EditorFeedbackRes, EditorFocusRes, EditorGestureRes, EditorGridViewRes,
    EditorGuideGestureRes, EditorHistoryRes, EditorLiveValidationRes, EditorPanGestureRes,
    EditorPenRes, EditorRejectionRes, EditorRotateGestureRes, EditorSelectGestureRes,
    EditorSelectionRes, EditorStageRes, EditorToolRes, EditorTreeRes, EditorViewRes,
};
use crate::file_io::{
    AutosaveRes, FileActionRes, FileStatusRes, NewProjectConfirmRes, PasteImportRes,
};
use crate::generators_ui::EditorGeneratorRes;
use crate::project_session::ProjectSessionRes;
use crate::project_store::{poll_store_replies, StoreReplyMsg};
use crate::projects_ui::{adopt_opened, PendingOpenRes};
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
            EditorTreeRes,
            EditorStageRes,
            EditorConstraintStateRes,
            EditorGridViewRes,
            EditorGeneratorRes,
            // Gestos y menús a medias.
            EditorSelectGestureRes,
            EditorContextMenuRes,
            EditorRejectionRes,
            EditorFocusRes,
            EditorViewRes,
            EditorGuideGestureRes,
            EditorRotateGestureRes,
            EditorPanGestureRes,
            EditorCursorRes,
            EditorGestureRes,
            EditorPenRes,
            EditorFeedbackRes,
            EditorLiveValidationRes,
            // El 3D construido desde este documento.
            EditorBuildTaskRes,
            Built3dRes,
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
mod tests {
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
    fn app() -> App {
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
            w.resource_mut::<EditorTreeRes>().selected = Some(3);
            w.resource_mut::<EditorTreeRes>().last_error = Some("error de A".into());
            w.resource_mut::<EditorFocusRes>().0 = Some((0.5, 0.5));
            w.resource_mut::<FileStatusRes>().0 = Some("Cargado A".into());
            w.resource_mut::<NewProjectConfirmRes>().0 = true;
            w.resource_mut::<EditorGridViewRes>().show = false;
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
        assert_eq!(w.resource::<EditorTreeRes>().selected, None, "arbol de A");
        assert_eq!(w.resource::<EditorTreeRes>().last_error, None);
        assert_eq!(w.resource::<EditorFocusRes>().0, None);
        assert_eq!(w.resource::<FileStatusRes>().0, None, "aviso de A");
        assert!(!w.resource::<NewProjectConfirmRes>().0);
        assert!(w.resource::<EditorGridViewRes>().show, "vuelve al valor de arranque");
        assert!(!w.resource::<EditorClipboardRes>().0.is_empty(), "el portapapeles se CONSERVA");
        assert_eq!(w.resource::<AppScreenRes>().screen(), AppScreen::Editor(Some(b)));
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
                .map(|e| match e.result {
                    Ok(StoreReply::Created(m)) => m.id,
                    other => panic!("Created, no {other:?}"),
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
}
