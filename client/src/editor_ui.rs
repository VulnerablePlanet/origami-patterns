//! Adaptador Bevy del modo editor 2D (Fase 4.1): systems FINOS sobre el
//! estado puro de `editor`.
//!
//! Misma regla que `app`/`ui`: aquí NO vive lógica. El documento del editor
//! ([`editor::EditorSketch`]), el snap, el borrado por proximidad, la
//! conversión a `CreasePattern` y el feedback de construcción son puros; estos
//! systems solo traducen input (teclas, rayo del cursor contra el plano del
//! papel) a operaciones del sketch y vuelcan el resultado en gizmos y cámara.
//!
//! Mapa de teclas del MODO EDITOR (elegidas por no colisionar con el mapa
//! existente — G, H, F, Tab, Space, 1, 2, F1-F3, RePág/AvPág, flechas,
//! Ctrl+Z/Y — ver la tabla de `input_map`):
//! - `E` alterna el modo editor: fuerza la vista 2D existente (misma máquina
//!   de `view_transition` que Tab) con la cámara cenital encuadrando el
//!   PAPEL del sketch en vez del layout del CP. Salir con `E` vuelve SIEMPRE
//!   a 3D (simplificación documentada). `Tab` se ignora mientras el editor
//!   está activo (la vista es del editor, no del documento plegable).
//! - Arrastre con botón izquierdo sobre el papel: nuevo trazo con la pluma
//!   activa (preview YA SNAPEADA durante el arrastre — enseña exactamente lo
//!   que se guardará; al soltar se añade).
//! - `M` / `V` eligen la PLUMA activa (montaña roja / valle azul). Decisión
//!   de UX: la pluma es más simple de explicar que "la tecla cambia el trazo
//!   bajo el cursor" como acción primaria — se elige el color ANTES de
//!   dibujar, como con rotuladores reales.
//! - `C` cambia (montaña↔valle) el trazo más cercano al cursor: la corrección
//!   puntual de un trazo ya dibujado no obliga a borrar y redibujar.
//! - Botón derecho: borra el trazo más cercano al cursor (dentro del radio
//!   [`editor::DELETE_RADIUS_RATIO`] · lado). Sin conflicto: los gestos de
//!   cámara con RMB (Maya) solo existen asentado en 3D.
//! - `Ctrl+Z` / `Ctrl+Y`: undo/redo del SKETCH sobre su historial separado
//!   (ver la decisión documentada en `editor`); el de plegado 3D queda
//!   inactivo en 2D por su propio gate, así que no compiten.
//! - `Enter` (o el botón "Construir 3D"): `to_crease_pattern` → validación
//!   local OBLIGATORIA (`validate_crease_pattern`, principio nº 1) → mismo
//!   camino de documento-nuevo que candidatos/presets. Si algo falla, el
//!   sketch queda INTACTO y el motivo queda consultable en
//!   [`EditorFeedbackRes`] (log + color del botón en 4.1; feedback fino en
//!   4.2).
//!
//! Validación EN VIVO (4.2): overlay por vértice SIEMPRE activo en modo
//! editor, sin tecla propia (no hay acción nueva que mapear, así que el
//! contrato de 4.4 no cambia). El estado puro vive en `editor_validation`;
//! aquí solo se recalcula al cambiar el sketch ([`editor_live_validation`],
//! caché por comparación exacta) y se pinta en [`draw_editor`]. El límite
//! honesto (checks locales OK ≠ patrón construible: el detector 1-GDL solo
//! certifica tiras) está documentado en `editor_validation` y en la ayuda.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::app::{
    perspective_params, pick_ray_at, CollisionHighlightRes, DragFeedbackRes, FoldAnimationRes,
    FoldModelRes, HistoryRes, OrbitRes, PaperSurface, SavedOrbitRes, SelectionRes,
    ViewTransitionRes,
};
use crate::editor::{self, BuildFeedback, EditorSketch};
use crate::editor_validation::{self, LiveValidation};
use crate::fold_animation::FoldAnimation;
use crate::fold_model::FoldModel;
use crate::gizmo_arc;
use crate::history::{History, DEFAULT_CAPACITY};
use crate::selection::SelectionState;
use crate::ui::{self, UiActionMsg};
use crate::ui_panel::UiAction;
use crate::view_transition::{self, ViewMode};
use engine::planar::SegmentAssignment;
use engine::validate::{validate_crease_pattern, ValidationConfig};

/// Colores del modo editor. Los trazos usan LOS MISMOS tonos montaña/valle
/// que `fold_model::crease_base_color` (coherencia visual con la vista 2D del
/// CP); el preview aclara el tono de la pluma para distinguir "en curso" de
/// "guardado" y la rejilla es deliberadamente tenue.
const PAPER_OUTLINE_COLOR: Color = Color::srgb(0.75, 0.73, 0.68);
const GRID_COLOR: Color = Color::srgb(0.22, 0.22, 0.25);
const MOUNTAIN_COLOR: Color = Color::srgb(0.85, 0.25, 0.20);
const VALLEY_COLOR: Color = Color::srgb(0.20, 0.45, 0.90);
const MOUNTAIN_PREVIEW_COLOR: Color = Color::srgb(1.0, 0.55, 0.50);
const VALLEY_PREVIEW_COLOR: Color = Color::srgb(0.55, 0.72, 1.0);

/// Colores del overlay de validación en vivo (4.2). Rojo = viola Kawasaki
/// (fallo DURO también en el veredicto completo); naranja = viola solo
/// Maekawa (AVISO según ADR-0001: condición de plegado plano, no invalida en
/// el pipeline por defecto); verde discreto = ambos checks locales pasan.
/// Si un vértice viola ambos, manda el rojo (la severidad mayor).
const VERTEX_KAWASAKI_COLOR: Color = Color::srgb(0.95, 0.15, 0.10);
/// Ámbar: el vértice pasa Kawasaki pero su asignación M/V NO pliega plano —
/// por Maekawa o por Big-Little-Big/crimp (5.1). Es AVISO, no fallo duro
/// (ADR-0001: los CPs de este proyecto son rígidamente plegables, no
/// necesariamente plano-plegados), y por eso no comparte el rojo de Kawasaki.
const VERTEX_NOT_FLAT_COLOR: Color = Color::srgb(1.0, 0.60, 0.10);
const VERTEX_LOCAL_OK_COLOR: Color = Color::srgb(0.25, 0.72, 0.35);
/// Contorno del papel cuando el sketch NO planariza (colgantes, islas…):
/// indicador simple y no intrusivo de "trazado incompleto" — un dibujo a
/// medias está colgante casi siempre, así que es ámbar informativo, nunca un
/// bloqueo (decisión de UX documentada; el motivo textual llega por
/// `BuildFeedback` al intentar construir).
const PAPER_OUTLINE_NOT_PLANAR_COLOR: Color = Color::srgb(0.85, 0.62, 0.22);

/// Radios de los marcadores por vértice, en unidades de mundo (misma escala
/// que `VERTEX_GIZMO_RADIUS` del overlay 3D). La violación es mayor que el
/// OK: lo que hay que corregir debe dominar visualmente.
const MARKER_VIOLATION_RADIUS: f32 = 0.045;
const MARKER_OK_RADIUS: f32 = 0.02;

/// `true` mientras el MODO EDITOR está activo (tecla `E` / botón). Estado
/// mínimo sin semántica propia: toda la lógica del documento vive en
/// [`EditorSketchRes`]; este flag solo dirige los gates de los systems.
#[derive(Resource, Default)]
pub struct EditorModeRes(pub bool);

/// Documento del editor (puro en `editor`, wrapper para el ECS).
#[derive(Resource, Default)]
pub struct EditorSketchRes(pub EditorSketch);

/// Historial de undo/redo del sketch: SEPARADO del historial de plegado 3D
/// (decisión documentada en `editor`), misma granularidad de gesto vía
/// `push_if_changed` y misma capacidad.
#[derive(Resource)]
pub struct EditorHistoryRes(pub History<EditorSketch>);

impl Default for EditorHistoryRes {
    fn default() -> Self {
        Self(History::new(EditorSketch::default(), DEFAULT_CAPACITY))
    }
}

/// Gesto de dibujo en curso: extremos CRUDOS del arrastre (el snap es del
/// modelo — se aplica en el preview y al añadir, nunca se guarda aquí).
#[derive(Debug, Clone, Copy)]
pub struct DrawGesture {
    pub start: (f64, f64),
    pub current: (f64, f64),
}

#[derive(Resource, Default)]
pub struct EditorGestureRes(pub Option<DrawGesture>);

/// Pluma activa con la que se dibuja (`M`/`V`). Nace en montaña: el rojo es
/// el primer color de cualquier diagrama de origami.
#[derive(Resource)]
pub struct EditorPenRes(pub SegmentAssignment);

impl Default for EditorPenRes {
    fn default() -> Self {
        Self(SegmentAssignment::Mountain)
    }
}

/// Veredicto del último "Construir 3D", consultable (puro en `editor`).
#[derive(Resource, Default)]
pub struct EditorFeedbackRes(pub BuildFeedback);

/// Estado de la validación EN VIVO (4.2), cacheado junto al sketch para el
/// que se calculó: [`editor_live_validation`] solo recalcula cuando el
/// documento cambia de verdad (comparación exacta contra la copia — un
/// `DerefMut` sin cambio real, p. ej. un gesto degenerado, no recalcula ni
/// invalida nada), NUNCA por frame.
#[derive(Resource, Default)]
pub struct EditorLiveValidationRes {
    /// Copia del sketch para el que `state` es válido (`None` = nunca
    /// calculado).
    computed_for: Option<EditorSketch>,
    /// Estado puro (ver el límite honesto documentado en `editor_validation`:
    /// checks locales OK NO significa patrón construible).
    pub state: LiveValidation,
}

/// Recalcula la validación en vivo SOLO cuando el sketch difiere de la copia
/// cacheada (la comparación por frame es O(trazos), trivial a escala de
/// editor; el recálculo — planarizar + checks — solo ocurre al mutar el
/// documento: dibujar, borrar, reasignar, undo/redo). Con el editor inactivo
/// no hace nada: el overlay solo se pinta en modo editor y la caché sigue
/// siendo válida al volver.
pub fn editor_live_validation(
    mode: Res<EditorModeRes>,
    sketch: Res<EditorSketchRes>,
    mut live: ResMut<EditorLiveValidationRes>,
) {
    if !mode.0 {
        return;
    }
    if live.computed_for.as_ref() == Some(&sketch.0) {
        return;
    }
    live.state = editor_validation::live_validation(&sketch.0);
    live.computed_for = Some(sketch.0.clone());
}

/// Tecla `E` (o botón "Editor") alterna el modo editor. Entrar fuerza la
/// vista 2D reutilizando la MISMA máquina de estados que Tab (guardando la
/// cámara 3D una vez por excursión, como `view_toggle`); salir vuelve siempre
/// a 3D. Con un gesto 3D en curso la conmutación se ignora (política simple:
/// sin estados a medio morir, mismo criterio que el resto de gates).
#[allow(clippy::too_many_arguments)]
pub fn editor_toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: MessageReader<UiActionMsg>,
    gesture_3d: Res<crate::app::GestureRes>,
    orbit: Res<OrbitRes>,
    mut mode: ResMut<EditorModeRes>,
    mut transition: ResMut<ViewTransitionRes>,
    mut saved: ResMut<SavedOrbitRes>,
    mut draw_gesture: ResMut<EditorGestureRes>,
) {
    // El reader se drena SIEMPRE (aunque el gate descarte la conmutación):
    // mismo criterio que `cycle_candidates`.
    let button = actions.read().any(|msg| msg.0 == UiAction::ToggleEditor);
    if !(keys.just_pressed(KeyCode::KeyE) || button) {
        return;
    }
    if !matches!(gesture_3d.0, crate::app::ActiveGesture::None) {
        return;
    }
    if !mode.0 {
        mode.0 = true;
        // Cámara 3D guardada UNA vez por excursión (idéntico a Tab: si ya se
        // estaba en 2D, la excursión sigue siendo la misma y no se pisa).
        if saved.0.is_none() {
            saved.0 = Some(orbit.0);
        }
        if transition.0.target() == ViewMode::ThreeD {
            transition.0.toggle();
        }
    } else {
        mode.0 = false;
        draw_gesture.0 = None;
        if transition.0.target() == ViewMode::TwoD {
            transition.0.toggle();
        }
    }
}

/// Cámara del modo editor: cenital encuadrando el PAPEL del sketch (no el
/// layout del CP, que es lo que encuadra `view_toggle`). Corre DESPUÉS de
/// `view_toggle` y sobreescribe su órbita mientras el editor está activo,
/// con el mismo contrato de mezcla (blend 0 ⇒ cámara 3D guardada exacta).
pub fn editor_camera(
    mode: Res<EditorModeRes>,
    transition: Res<ViewTransitionRes>,
    saved: Res<SavedOrbitRes>,
    sketch: Res<EditorSketchRes>,
    camera: Single<&Projection, With<Camera3d>>,
    mut orbit: ResMut<OrbitRes>,
) {
    if !mode.0 {
        return;
    }
    let base = saved.0.unwrap_or(orbit.0);
    let (fov_y, aspect) = perspective_params(&camera);
    let corners = editor::paper_corners_layout(sketch.0.paper_size());
    let top = view_transition::top_down_orbit(&corners, base.yaw, fov_y, aspect);
    orbit.0 = view_transition::blend_orbit(&base, &top, transition.0.blend());
}

/// Punto de papel bajo el cursor: rayo de picking contra el plano y = 0 del
/// render (donde vive el papel del editor), llevado a coordenadas del engine.
fn cursor_paper_point(
    window: &Window,
    camera: &Camera,
    camera_transform: &GlobalTransform,
) -> Option<(f64, f64)> {
    let cursor = window.cursor_position()?;
    let ray = pick_ray_at(camera, camera_transform, cursor)?;
    let hit = gizmo_arc::ray_plane_hit(&ray, Vec3::ZERO, Vec3::Y)?;
    Some(editor::paper_point_from_hit(hit))
}

/// Entrada de dibujo del modo editor (solo ASENTADO en 2D, mismo criterio que
/// la interacción 3D con `is_settled_3d`): arrastre LMB = nuevo trazo, RMB =
/// borrar cercano, `M`/`V` = pluma, `C` = reasignar cercano. Cada mutación
/// efectiva del sketch es UN gesto de historial (`push_if_changed`) e
/// invalida el veredicto de construcción anterior (el feedback describe el
/// dibujo actual o no describe nada).
#[allow(clippy::too_many_arguments)]
pub fn editor_draw_input(
    mode: Res<EditorModeRes>,
    transition: Res<ViewTransitionRes>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    ui_buttons: Query<&Interaction, With<Button>>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut sketch: ResMut<EditorSketchRes>,
    mut gesture: ResMut<EditorGestureRes>,
    mut pen: ResMut<EditorPenRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
) {
    if !mode.0 || !transition.0.is_settled_2d() {
        // Un arrastre no puede sobrevivir a un cambio de modo/vista.
        if gesture.0.is_some() {
            gesture.0 = None;
        }
        return;
    }
    // Pluma activa: se elige ANTES de dibujar (ver el mapa del módulo).
    if keys.just_pressed(KeyCode::KeyM) {
        pen.0 = SegmentAssignment::Mountain;
    }
    if keys.just_pressed(KeyCode::KeyV) {
        pen.0 = SegmentAssignment::Valley;
    }

    let (camera, camera_transform) = *camera;
    let cursor = cursor_paper_point(&window, camera, camera_transform);
    let radius = sketch.0.paper_size() * editor::DELETE_RADIUS_RATIO;
    let over_ui = ui::pointer_over_ui(&ui_buttons);

    // `C`: reasignar el trazo más cercano al cursor (corrección puntual).
    if keys.just_pressed(KeyCode::KeyC) {
        if let Some(p) = cursor {
            if sketch.0.toggle_assignment_near(p, radius).is_some() {
                history.0.push_if_changed(sketch.0.clone());
                feedback.0 = BuildFeedback::Idle;
            }
        }
    }

    // RMB: borrar el trazo más cercano (un click destinado a la UI es de la
    // UI, igual que en los gestos 3D).
    if buttons.just_pressed(MouseButton::Right) && !over_ui {
        if let Some(p) = cursor {
            if sketch.0.remove_near(p, radius).is_some() {
                history.0.push_if_changed(sketch.0.clone());
                feedback.0 = BuildFeedback::Idle;
            }
        }
    }

    // LMB: inicio / continuación / fin del arrastre de dibujo. Los extremos
    // crudos viven en el gesto; el snap es del modelo (preview y add).
    if buttons.just_pressed(MouseButton::Left) && !over_ui {
        if let Some(p) = cursor {
            gesture.0 = Some(DrawGesture { start: p, current: p });
        }
        return;
    }
    if buttons.pressed(MouseButton::Left) {
        if let (Some(g), Some(p)) = (gesture.0.as_mut(), cursor) {
            g.current = p;
        }
        return;
    }
    if buttons.just_released(MouseButton::Left) {
        if let Some(g) = gesture.0.take() {
            // Degenerado tras snap ⇒ gesto sin efecto (click suelto): ni
            // trazo ni entrada de historial.
            if sketch.0.add_stroke(g.start, g.current, pen.0).is_some() {
                history.0.push_if_changed(sketch.0.clone());
                feedback.0 = BuildFeedback::Idle;
            }
        }
    }
}

/// Ctrl+Z / Ctrl+Y (o Ctrl+Shift+Z) sobre el historial del SKETCH, solo con
/// el editor activo y sin arrastre en curso. El undo/redo de plegado 3D
/// (`app::undo_redo`) queda inactivo fuera de la vista 3D asentada por su
/// propio gate: ambos historiales nunca compiten por la misma pulsación.
pub fn editor_undo_redo(
    mode: Res<EditorModeRes>,
    keys: Res<ButtonInput<KeyCode>>,
    gesture: Res<EditorGestureRes>,
    mut sketch: ResMut<EditorSketchRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
) {
    if !mode.0 || gesture.0.is_some() {
        return;
    }
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    if !ctrl {
        return;
    }
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let z = keys.just_pressed(KeyCode::KeyZ);
    let y = keys.just_pressed(KeyCode::KeyY);
    let restored = if z && !shift {
        history.0.undo().cloned()
    } else if y || (z && shift) {
        history.0.redo().cloned()
    } else {
        None
    };
    if let Some(snapshot) = restored {
        sketch.0 = snapshot;
        feedback.0 = BuildFeedback::Idle;
    }
}

/// `Enter` (o el botón "Construir 3D"): sketch → `to_crease_pattern` →
/// validación local OBLIGATORIA → `FoldModel::from_cp`, por el MISMO camino
/// de documento-nuevo que candidatos (2.8) y presets (3.3): selección,
/// feedback, resaltado, historial 3D y animación desde cero, reencuadre de
/// cámara y salida del modo editor hacia 3D. Cualquier rechazo deja el sketch
/// INTACTO y el motivo consultable en [`EditorFeedbackRes`] (más log; el
/// color del botón lo pinta `ui::button_visuals`).
#[allow(clippy::too_many_arguments)]
pub fn editor_build(
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: MessageReader<UiActionMsg>,
    sketch: Res<EditorSketchRes>,
    camera: Single<&Projection, With<Camera3d>>,
    mut mode: ResMut<EditorModeRes>,
    mut transition: ResMut<ViewTransitionRes>,
    mut saved: ResMut<SavedOrbitRes>,
    mut draw_gesture: ResMut<EditorGestureRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    mut model: ResMut<FoldModelRes>,
    mut history_3d: ResMut<HistoryRes>,
    mut selection: ResMut<SelectionRes>,
    mut drag_feedback: ResMut<DragFeedbackRes>,
    mut highlight: ResMut<CollisionHighlightRes>,
    mut anim: ResMut<FoldAnimationRes>,
) {
    // Drenado incondicional del reader, mismo criterio que el resto.
    let button = actions.read().any(|msg| msg.0 == UiAction::BuildFromSketch);
    if !mode.0 {
        return;
    }
    if !(keys.just_pressed(KeyCode::Enter) || button) {
        return;
    }
    // 1. Planarización (geometría del engine; el error es explicable en
    //    términos del trazado y NO cambia de documento).
    let cp = match sketch.0.to_crease_pattern() {
        Ok(cp) => cp,
        Err(err) => {
            warn!("construir 3D: el trazado no planariza: {err}");
            feedback.0 = BuildFeedback::Rejected(err.to_string());
            return;
        }
    };
    // 2. Validación local OBLIGATORIA (principio nº 1: NADA se muestra
    //    plegado sin `validate_crease_pattern`; misma puerta que candidatos
    //    y presets). El informe completo queda en el motivo consultable —
    //    la 4.2 lo convertirá en feedback por vértice.
    let report = validate_crease_pattern(&cp, &ValidationConfig::default());
    if !report.is_valid {
        warn!("construir 3D: el patrón no valida: {report:?}");
        feedback.0 = BuildFeedback::Rejected(format!("el patrón no valida: {report:?}"));
        return;
    }
    // 3. Trayectoria + documento nuevo (mismo camino que 2.8/3.3).
    match FoldModel::from_cp(cp) {
        Ok(new_model) => {
            info!("construir 3D: sketch de {} trazos cargado como documento", sketch.0.len());
            selection.0 = SelectionState::default();
            drag_feedback.0 = None;
            highlight.0.clear();
            history_3d.0 = History::new(new_model.snapshot(), DEFAULT_CAPACITY);
            anim.0 = FoldAnimation::default();
            // Reencuadre diferido: `view_toggle` restaura `saved` al asentarse
            // en 3D, así que el encuadre del documento nuevo se guarda AHÍ
            // (conservando el yaw del usuario), no en la órbita actual (que
            // sigue siendo la cenital del editor durante la transición).
            let (fov_y, aspect) = perspective_params(&camera);
            let mut framed = saved.0.unwrap_or(orbit_fallback());
            framed.frame_points(&new_model.current_positions(), fov_y, aspect, 0.5);
            saved.0 = Some(framed);
            model.0 = new_model;
            feedback.0 = BuildFeedback::Built;
            // Salida del modo editor hacia 3D (mismo camino que la tecla E).
            mode.0 = false;
            draw_gesture.0 = None;
            if transition.0.target() == ViewMode::TwoD {
                transition.0.toggle();
            }
        }
        Err(err) => {
            // Defensivo: un CP validado debe resolver trayectoria; si no, se
            // rechaza explicando, sin panic ni documento a medias.
            warn!("construir 3D: el patrón validó pero no resolvió trayectoria: {err}");
            feedback.0 = BuildFeedback::Rejected(err);
        }
    }
}

/// Órbita de reserva si no había cámara guardada (imposible en la práctica:
/// entrar al editor siempre guarda una; defensivo, no camino real).
fn orbit_fallback() -> crate::camera_controller::OrbitState {
    crate::camera_controller::OrbitState { yaw: 0.6, ..Default::default() }
}

/// La malla del documento plegable se OCULTA en modo editor (la escena del
/// editor es el papel del sketch, no el CP del documento) y se restaura al
/// salir. Solo escribe si difiere, para no invalidar render en frames quietos.
pub fn editor_visibility(
    mode: Res<EditorModeRes>,
    mut papers: Query<&mut Visibility, With<PaperSurface>>,
) {
    let target = if mode.0 { Visibility::Hidden } else { Visibility::Inherited };
    for mut visibility in &mut papers {
        if *visibility != target {
            *visibility = target;
        }
    }
}

/// Escena del modo editor con gizmos (mismo camino de render que la vista 2D
/// del CP): contorno del papel, rejilla de snap tenue, trazos guardados con
/// los colores montaña/valle canónicos, preview snapeado del trazo en curso
/// (aclarado con el color de la pluma; ausente si soltarlo sería degenerado)
/// y el overlay de validación EN VIVO (4.2), SIEMPRE activo en modo editor
/// (decisión de UX: sin tecla nueva — el overlay es la razón de ser del
/// editor, apagarlo solo escondería información; el contrato de 4.4 de "un
/// camino por acción" no se toca porque no hay acción nueva): un marcador
/// esférico por vértice interior (verde discreto = checks locales OK, rojo =
/// viola Kawasaki, naranja = viola Maekawa) y contorno ámbar si el trazado no
/// planariza todavía.
pub fn draw_editor(
    mode: Res<EditorModeRes>,
    sketch: Res<EditorSketchRes>,
    gesture: Res<EditorGestureRes>,
    pen: Res<EditorPenRes>,
    live: Res<EditorLiveValidationRes>,
    mut gizmos: Gizmos,
) {
    if !mode.0 {
        return;
    }
    let size = sketch.0.paper_size();
    // Rejilla tenue debajo de todo.
    for (a, b) in editor::grid_lines_layout(size, sketch.0.grid_divisions()) {
        gizmos.line(a, b, GRID_COLOR);
    }
    // Contorno del papel: ámbar informativo si el trazado aún no planariza
    // (ver la decisión documentada en los colores del módulo).
    let outline = match live.state {
        LiveValidation::NotPlanar { .. } => PAPER_OUTLINE_NOT_PLANAR_COLOR,
        LiveValidation::Planar { .. } => PAPER_OUTLINE_COLOR,
    };
    let corners = editor::paper_corners_layout(size);
    for i in 0..4 {
        gizmos.line(corners[i], corners[(i + 1) % 4], outline);
    }
    // Overlay por vértice interior (los de borde no llevan marcador: los
    // teoremas no aplican ahí). Rojo primero: Kawasaki es el fallo DURO y
    // manda sobre cualquier otro. Ámbar cubre "no pliega plano con esta
    // asignación", sea por Maekawa o por Big-Little-Big/crimp (5.1): ambos
    // son la misma noticia para el usuario y el mismo Warning del ADR-0001.
    for marker in live.state.markers() {
        let (radius, color) = if !marker.kawasaki_ok {
            (MARKER_VIOLATION_RADIUS, VERTEX_KAWASAKI_COLOR)
        } else if !marker.maekawa_ok || !marker.flat_fold_ok {
            (MARKER_VIOLATION_RADIUS, VERTEX_NOT_FLAT_COLOR)
        } else {
            (MARKER_OK_RADIUS, VERTEX_LOCAL_OK_COLOR)
        };
        gizmos.sphere(editor::paper_point_to_render(marker.position), radius, color);
    }
    // Trazos guardados.
    for stroke in sketch.0.strokes() {
        let color = match stroke.assignment {
            SegmentAssignment::Mountain => MOUNTAIN_COLOR,
            SegmentAssignment::Valley => VALLEY_COLOR,
        };
        gizmos.line(
            editor::paper_point_to_render(stroke.p1),
            editor::paper_point_to_render(stroke.p2),
            color,
        );
    }
    // Preview del arrastre en curso, ya snapeado (lo que se guardará).
    if let Some(g) = gesture.0 {
        if let Some((a, b)) = sketch.0.preview_stroke(g.start, g.current) {
            let color = match pen.0 {
                SegmentAssignment::Mountain => MOUNTAIN_PREVIEW_COLOR,
                SegmentAssignment::Valley => VALLEY_PREVIEW_COLOR,
            };
            gizmos.line(
                editor::paper_point_to_render(a),
                editor::paper_point_to_render(b),
                color,
            );
        }
    }
}
