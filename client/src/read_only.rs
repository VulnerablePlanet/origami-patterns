//! SOLO LECTURA (T17.1 / PS-LOCK-1 / R-8): un proyecto abierto en otra ventana se
//! mira, no se toca.
//!
//! Tres capas, de la más fina a la más gruesa (como un edificio con puerta, cerradura
//! y vigilante):
//!
//! 1. [`editor_writable`] es la condición de ejecución (`run_if`) de los sistemas
//!    que MUTAN el documento: en solo lectura ni se ejecutan.
//! 2. Los paneles se pintan desactivados (`ui.disable()`), para que el usuario VEA
//!    que no puede.
//! 3. [`enforce_read_only`] es la red de seguridad: si un mutador olvidado cambia el
//!    documento igualmente, se restaura lo que había en disco y se avisa en el log.
//!    Es lo que hace que «se me olvidó el `run_if`» sea un aviso y no una pérdida.

use bevy::prelude::*;

use crate::editor_ui::{EditorDocumentRes, EditorHistoryRes};
use crate::history::{History, DEFAULT_CAPACITY};
use crate::project_session::ProjectSessionRes;

/// Condición de ejecución de los sistemas que mutan el documento.
pub fn editor_writable(session: Res<ProjectSessionRes>) -> bool {
    session.allows_edits()
}

/// Red de seguridad: en solo lectura el documento ES el que se abrió.
pub fn enforce_read_only(
    session: Res<ProjectSessionRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut history: ResMut<EditorHistoryRes>,
) {
    if session.allows_edits() {
        return;
    }
    let Some(saved) = session.last_saved() else { return };
    // Se compara por `Deref` (sin marcar el recurso como cambiado): el caso normal,
    // sin nadie tocando nada, no debe despertar a los sistemas que miran cambios.
    if document.0 == *saved {
        return;
    }
    warn!("un sistema modificó un proyecto de solo lectura: se restaura el documento abierto");
    document.0 = saved.clone();
    history.0 = History::new(saved.clone(), DEFAULT_CAPACITY);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_session::ProjectSessionRes;
    use editor_core::document::EditorDocument;
    use engine::planar::SegmentAssignment;
    use project_store::{Fingerprint, IdSource, ProjectId, RandomIdsForTests};

    fn id() -> ProjectId {
        RandomIdsForTests::new(3).new_id()
    }

    fn con_pliegue() -> EditorDocument {
        let mut doc = EditorDocument::default();
        doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain).unwrap().unwrap();
        doc
    }

    fn sesion(writable: bool, doc: &EditorDocument) -> ProjectSessionRes {
        ProjectSessionRes::begin(id(), writable, Fingerprint::of(b"abierto"), doc.clone(), None)
    }

    #[test]
    fn sin_proyecto_y_con_proyecto_escribible_se_puede_editar() {
        assert!(ProjectSessionRes::default().allows_edits(), "sin proyecto: el editor de siempre");
        assert!(sesion(true, &EditorDocument::default()).allows_edits());
    }

    #[test]
    fn con_un_proyecto_de_solo_lectura_no_se_puede_editar() {
        assert!(!sesion(false, &EditorDocument::default()).allows_edits());
    }

    /// Un mutador que NO sabe que existe el solo lectura: añade un pliegue cada fotograma.
    fn mutador(mut doc: ResMut<EditorDocumentRes>) {
        let _ = doc.0.add_crease((0.2, 0.3), (0.8, 0.7), SegmentAssignment::Valley);
    }

    fn app_con(session: ProjectSessionRes, doc: EditorDocument) -> App {
        let mut app = App::new();
        app.insert_resource(session)
            .insert_resource(EditorDocumentRes(doc.clone()))
            .insert_resource(EditorHistoryRes(History::new(doc, DEFAULT_CAPACITY)))
            .add_systems(Update, (mutador, enforce_read_only).chain());
        app
    }

    /// El test central de T17.1: un mutador simulado no logra cambiar el documento.
    #[test]
    fn un_mutador_olvidado_no_logra_cambiar_un_proyecto_de_solo_lectura() {
        let original = con_pliegue();
        let mut app = app_con(sesion(false, &original), original.clone());
        app.update();
        app.update();
        assert_eq!(app.world().resource::<EditorDocumentRes>().0, original);
        // Y el historial vuelve a empezar desde lo restaurado: no se puede «deshacer»
        // hacia un estado que nunca debió existir.
        let history = app.world().resource::<EditorHistoryRes>();
        assert_eq!(history.0.current(), &original);
        assert!(!history.0.can_undo());
    }

    /// Sin la red de seguridad el test anterior no probaría nada: con el proyecto
    /// escribible el mismo mutador SÍ cambia el documento.
    #[test]
    fn en_un_proyecto_escribible_la_red_de_seguridad_no_interviene() {
        let original = con_pliegue();
        let mut app = app_con(sesion(true, &original), original.clone());
        app.update();
        assert_ne!(app.world().resource::<EditorDocumentRes>().0, original);
    }

    #[test]
    fn sin_proyecto_la_red_de_seguridad_no_interviene() {
        let original = con_pliegue();
        let mut app = app_con(ProjectSessionRes::default(), original.clone());
        app.update();
        assert_ne!(app.world().resource::<EditorDocumentRes>().0, original);
    }

    #[test]
    fn la_condicion_de_ejecucion_apaga_a_los_mutadores_en_solo_lectura() {
        fn cuenta(mut n: ResMut<Cuenta>) {
            n.0 += 1;
        }
        #[derive(Resource, Default)]
        struct Cuenta(u32);
        for (writable, esperado) in [(true, 2), (false, 0)] {
            let doc = EditorDocument::default();
            let mut app = App::new();
            app.insert_resource(sesion(writable, &doc))
                .init_resource::<Cuenta>()
                .add_systems(Update, cuenta.run_if(editor_writable));
            app.update();
            app.update();
            assert_eq!(app.world().resource::<Cuenta>().0, esperado, "writable={writable}");
        }
    }
}
