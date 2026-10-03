//! DIAGNÓSTICO DE PLEGADO en el visor y su ENLACE con el editor (2a + 2c).
//!
//! - 2a: con el diagnóstico activo, cada pliegue del papel en física se pinta
//!   por lo que HACE frente a lo que pide el mando (`engine::diagnostics`):
//!   alcanzado, corto o al revés.
//! - 2c: pulsar un pliegue en el visor lo FIJA; «Ver en el patrón» abre el
//!   editor centrado en su trazo y resaltado. Al revés, los trazos que se
//!   seleccionan en el editor se resaltan en el visor. La correspondencia es
//!   geométrica: ver `crate::crease_link`.
//!
//! Un origamista arregla el PATRÓN: el diagnóstico solo sirve si lleva al trazo.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use engine::diagnostics::{diagnose_folds, CreaseDiagnosis, FoldStatus};

use crate::app::{LeftDragRes, PhysicsSessionRes, ViewTransitionRes};
use crate::crease_link::{crease_on_segment, nearest_segment_px, PaperSegment, ScreenSegment};
use crate::editor_ui::{EditorDocumentRes, EditorModeRes, EditorViewRes};
use crate::fold_model::engine_to_render;

/// Radio, en píxeles de pantalla, dentro del cual un clic coge un pliegue.
pub const PICK_RADIUS_PX: f32 = 10.0;

/// Tolerancia, relativa al lado del papel, para decidir que un pliegue del 3D
/// cae sobre un trazo del editor (los dos viven en coordenadas de papel).
pub const LINK_TOLERANCE_RATIO: f64 = 1e-6;

/// El pliegue que tiene el FOCO: el que se pulsó en el visor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CreaseFocus {
    /// Extremos en coordenadas de PAPEL (las del editor).
    pub a: (f64, f64),
    pub b: (f64, f64),
    /// Su diagnóstico en el momento de pulsarlo.
    pub diagnosis: CreaseDiagnosis,
}

/// Estado del diagnóstico de plegado.
#[derive(Resource, Debug, Default)]
pub struct FoldDiagnosisRes {
    /// ¿Se pintan los pliegues por estado?
    pub enabled: bool,
    pub focus: Option<CreaseFocus>,
    /// Al entrar al editor, centrar la vista en el foco (lo pide «Ver en el
    /// patrón»; se consume una vez).
    pub center_on_enter: bool,
}

/// El color de un pliegue según su estado. `base` es el de montaña o valle,
/// que se conserva atenuado para los pliegues que no se juzgan.
pub fn status_color(status: FoldStatus, base: [f32; 3]) -> [f32; 3] {
    match status {
        FoldStatus::Reached => [0.25, 0.80, 0.35],
        FoldStatus::Short => [1.00, 0.65, 0.10],
        FoldStatus::Reversed => [0.75, 0.35, 0.95],
        FoldStatus::Idle => [base[0] * 0.6, base[1] * 0.6, base[2] * 0.6],
    }
}

/// Un texto corto para el usuario sobre un diagnóstico.
pub fn status_text(d: &CreaseDiagnosis) -> String {
    match d.status {
        FoldStatus::Idle => "aún no se le pide plegarse".to_string(),
        FoldStatus::Reached => format!("alcanza el {:.0} % de lo pedido", d.achieved() * 100.0),
        FoldStatus::Short => format!("solo el {:.0} % de lo pedido", d.achieved() * 100.0),
        FoldStatus::Reversed => "se dobla AL REVÉS de lo pedido".to_string(),
    }
}

/// El diagnóstico de la sesión de física activa, si la hay.
pub fn current_diagnoses(physics: &PhysicsSessionRes) -> Option<Vec<CreaseDiagnosis>> {
    let view = physics.0.as_ref()?;
    let s = &view.session;
    Some(diagnose_folds(&view.cp, &s.hinges, s.positions(), s.fold_progress))
}

/// Clic en el visor con física: fija el pliegue más cercano (o suelta el foco
/// si no hay ninguno cerca). Un ARRASTRE no cuenta: es para mover la cámara.
#[allow(clippy::too_many_arguments)]
pub fn physics_crease_pick(
    buttons: Res<ButtonInput<MouseButton>>,
    drag: Res<LeftDragRes>,
    ui_hover: Res<crate::ui::UiHoverRes>,
    editor_mode: Res<EditorModeRes>,
    transition: Res<ViewTransitionRes>,
    physics: Res<PhysicsSessionRes>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut diag: ResMut<FoldDiagnosisRes>,
) {
    if editor_mode.0 || !transition.0.is_settled_3d() || ui_hover.0 {
        return;
    }
    if !buttons.just_released(MouseButton::Left)
        || drag.claimed_by_gesture
        || drag.travel > crate::input_map::CLICK_TRAVEL_THRESHOLD_PX
    {
        return;
    }
    let Some(view) = physics.0.as_ref() else {
        return;
    };
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let (camera, camera_transform) = *camera;
    let positions = view.session.positions();
    // Solo los PLIEGUES (montaña/valle): son los que se diagnostican.
    let candidatos: Vec<usize> =
        (0..view.cp.creases.len()).filter(|&k| view.cp.creases[k].assignment.is_fold()).collect();
    let en_pantalla: Vec<Option<ScreenSegment>> = candidatos
        .iter()
        .map(|&k| {
            let c = &view.cp.creases[k];
            let pa = camera
                .world_to_viewport(camera_transform, engine_to_render(&positions[c.v0]))
                .ok()?;
            let pb = camera
                .world_to_viewport(camera_transform, engine_to_render(&positions[c.v1]))
                .ok()?;
            Some(((pa.x, pa.y), (pb.x, pb.y)))
        })
        .collect();
    // Los que no se proyectan (detrás de la cámara) quedan fuera, conservando
    // el índice para volver a la crease.
    let visibles: Vec<(usize, ScreenSegment)> =
        candidatos.iter().zip(&en_pantalla).filter_map(|(&k, s)| s.map(|s| (k, s))).collect();
    let segmentos: Vec<_> = visibles.iter().map(|&(_, s)| s).collect();
    let Some(i) = nearest_segment_px((cursor.x, cursor.y), &segmentos, PICK_RADIUS_PX) else {
        diag.focus = None;
        return;
    };
    let crease = visibles[i].0;
    let diagnosis =
        current_diagnoses(&physics).and_then(|ds| ds.into_iter().find(|d| d.crease == crease));
    let c = &view.cp.creases[crease];
    let (pa, pb) = (view.cp.vertices[c.v0].position, view.cp.vertices[c.v1].position);
    diag.focus =
        diagnosis.map(|diagnosis| CreaseFocus { a: (pa.x, pa.y), b: (pb.x, pb.y), diagnosis });
}

/// Al ENTRAR al editor desde «Ver en el patrón»: centra la vista en el trazo
/// del pliegue con foco, conservando el zoom y el giro.
pub fn editor_center_on_focus(
    editor_mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    mut view: ResMut<EditorViewRes>,
    mut diag: ResMut<FoldDiagnosisRes>,
) {
    if !editor_mode.0 || !diag.center_on_enter {
        return;
    }
    diag.center_on_enter = false;
    let Some(f) = diag.focus else {
        return;
    };
    let medio = ((f.a.0 + f.b.0) * 0.5, (f.a.1 + f.b.1) * 0.5);
    let v =
        view.0.unwrap_or_else(|| crate::editor_view::EditorView::reset(document.0.paper_extent()));
    let delta = (medio.0 - v.center.0, medio.1 - v.center.1);
    view.0 = Some(v.pan(delta, document.0.paper_extent()));
}

/// En el editor: resalta el pliegue con foco (y los extremos, para que se vea
/// aunque caiga sobre otro trazo).
pub fn draw_crease_focus_2d(
    editor_mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    diag: Res<FoldDiagnosisRes>,
    time: Res<Time>,
    mut gizmos: Gizmos,
) {
    if !editor_mode.0 {
        return;
    }
    let Some(f) = diag.focus else {
        return;
    };
    // Late, para que el ojo lo encuentre entre cientos de trazos.
    let pulso = 0.6 + 0.4 * (time.elapsed_secs() * 4.0).sin().abs();
    let color = Color::srgb(pulso, pulso, pulso);
    let (a, b) =
        (crate::editor::paper_point_to_render(f.a), crate::editor::paper_point_to_render(f.b));
    let alto = Vec3::Y * (document.0.paper_size() as f32 * 0.002);
    gizmos.line(a + alto, b + alto, color);
    let r = document.0.paper_size() as f32 * 0.006;
    for p in [a, b] {
        gizmos.sphere(p + alto, r, color);
    }
}

/// ¿Cae el pliegue `a → b` (papel) sobre alguno de los trazos seleccionados en
/// el editor? Para resaltarlo en el visor (el enlace del patrón al 3D).
pub fn on_selected_stroke(
    a: (f64, f64),
    b: (f64, f64),
    strokes: &[PaperSegment],
    paper_size: f64,
) -> bool {
    let tol = paper_size * LINK_TOLERANCE_RATIO;
    strokes.iter().any(|&(p1, p2)| crease_on_segment(a, b, p1, p2, tol))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA: los tres estados juzgados tienen colores DISTINTOS entre sí y
    /// distintos de montaña y valle; lo no juzgado conserva su tono, atenuado.
    #[test]
    fn status_colors_are_distinct_and_idle_keeps_its_hue() {
        let montana = [0.85, 0.25, 0.20];
        let valle = [0.20, 0.45, 0.90];
        let juzgados = [FoldStatus::Reached, FoldStatus::Short, FoldStatus::Reversed]
            .map(|s| status_color(s, montana));
        for (i, c) in juzgados.iter().enumerate() {
            assert_ne!(*c, montana);
            assert_ne!(*c, valle);
            for d in &juzgados[i + 1..] {
                assert_ne!(c, d);
            }
        }
        let idle = status_color(FoldStatus::Idle, valle);
        assert!(idle[2] > idle[0] && idle[2] > idle[1], "un valle sin juzgar sigue siendo azul");
    }

    /// GARANTIZA el enlace del patrón al 3D: un pliegue que es un TROZO de un
    /// trazo seleccionado se resalta; uno de otro trazo, no.
    #[test]
    fn a_crease_on_a_selected_stroke_is_linked() {
        let trazos = [((0.0, 0.0), (2.0, 2.0))];
        assert!(on_selected_stroke((0.5, 0.5), (1.0, 1.0), &trazos, 2.0));
        assert!(!on_selected_stroke((0.0, 2.0), (1.0, 1.0), &trazos, 2.0));
    }
}
