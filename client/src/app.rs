//! Adaptadores Bevy: systems FINOS sobre los módulos puros.
//!
//! Regla de arquitectura: aquí no vive lógica de negocio. Los systems leen
//! input/ventana, llaman a `camera_controller`/`input_map`/`fold_model` y
//! vuelcan resultados en transforms, assets y gizmos. Todo lo testeable está
//! en esos módulos; este archivo solo enchufa el ECS.

use bevy::asset::RenderAssetUsages;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::camera_controller::OrbitState;
use crate::fold_model::{self, FoldModel, MeshBuffers};
use crate::gizmo_arc::{self, HingeArc};
use crate::input_map::{self, CameraDragAction, InputPreset, PointerState};
use crate::picking::{self, PickRadii, PickRay, PickScene, PickTarget};
use crate::selection::SelectionState;

/// Sensibilidad de la órbita en radianes por píxel.
const ORBIT_SENSITIVITY: f32 = 0.005;
/// Velocidad del zoom exponencial por "línea" de rueda.
const ZOOM_SPEED: f32 = 0.15;
/// Píxeles de rueda que equivalen a una línea (trackpads reportan píxeles).
const PIXELS_PER_LINE: f32 = 60.0;
/// Radio de las esferas de los vértices en los gizmos.
const VERTEX_GIZMO_RADIUS: f32 = 0.03;
/// Radios de captura del picking en unidades de mundo (el Miura 3×3 mide
/// ~2.3 de lado: un vértice se "pesca" a 0.06 y una crease a 0.04).
const PICK_RADII: PickRadii = PickRadii { vertex: 0.06, crease: 0.04 };
/// Fov/aspect de reserva si la proyección no es perspectiva (no ocurre hoy).
const FALLBACK_FOV: f32 = std::f32::consts::FRAC_PI_4;
const FALLBACK_ASPECT: f32 = 16.0 / 9.0;
/// Radio del anillo del gizmo de rotación relativo a la longitud de la crease.
const ARC_RADIUS_FACTOR: f32 = 0.45;
/// Radio mínimo del anillo (creases muy cortas seguirían siendo agarrables).
const ARC_MIN_RADIUS: f32 = 0.15;
/// Segmentos de la polilínea del anillo (render y hit-test).
const ARC_SEGMENTS: usize = 64;
/// Distancia rayo-anillo (unidades de mundo) que cuenta como agarre del gizmo.
const ARC_PICK_TOLERANCE: f32 = 0.06;

/// Recursos: wrappers `Resource` sobre los tipos puros (los módulos puros no
/// derivan nada de Bevy ECS para seguir siendo testeables sin `App`).
#[derive(Resource)]
pub struct FoldModelRes(pub FoldModel);

#[derive(Resource)]
pub struct OrbitRes(pub OrbitState);

#[derive(Resource)]
pub struct PresetRes(pub InputPreset);

/// Handle de la malla del papel, para reescribir sus atributos al cambiar de frame.
#[derive(Resource)]
pub struct PaperMesh(pub Handle<Mesh>);

/// Selección/hover actual (estado puro en `selection`, wrapper para el ECS).
#[derive(Resource, Default)]
pub struct SelectionRes(pub SelectionState);

/// Gesto de interacción en curso (arrastre con LMB). Mientras hay un gesto
/// activo, los clicks NO cambian la selección y los arrastres NO orbitan.
#[derive(Debug, Clone, Copy, Default)]
pub enum ActiveGesture {
    #[default]
    None,
    /// Arrastre sobre el anillo del gizmo de rotación (2.3): acumula el ángulo
    /// diédrico OBJETIVO de la crease y lo materializa vía lookup inverso en
    /// la trayectoria 1-GDL. `last_hit` es el último impacto sobre el plano
    /// del anillo (el δángulo se mide entre impactos sucesivos).
    Arc { crease: usize, target_angle: f64, last_hit: Vec3 },
}

#[derive(Resource, Default)]
pub struct GestureRes(pub ActiveGesture);

pub struct ClientPlugin;

impl Plugin for ClientPlugin {
    fn build(&self, app: &mut App) {
        // `chain()`: orden determinista input → gestos → cámara → picking →
        // malla → overlay, para que el hover y los gestos se calculen y se
        // dibujen en el mismo frame.
        app.init_resource::<SelectionRes>()
            .init_resource::<GestureRes>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    switch_preset,
                    step_frame,
                    interaction_input,
                    camera_input,
                    sync_camera_transform,
                    update_picking,
                    sync_paper_mesh,
                    draw_overlay,
                )
                    .chain(),
            );
    }
}

/// Carga el fixture, resuelve la trayectoria y monta escena + cámara + luces.
fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let model = FoldModel::from_json(fold_model::MIURA_3X3_JSON)
        .expect("el fixture miura_3x3 debe cargar y resolver");

    let positions = model.current_positions();
    let triangles = fold_model::triangulate_fan(&model.cp);
    let buffers = fold_model::build_mesh_buffers(&triangles, &positions);
    let mesh_handle = meshes.add(mesh_from_buffers(&buffers));

    // Papel: material doble cara (un CP plegado se ve por ambos lados).
    commands.spawn((
        Mesh3d(mesh_handle.clone()),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.93, 0.91, 0.86),
            perceptual_roughness: 0.9,
            cull_mode: None,
            double_sided: true,
            ..default()
        })),
    ));

    // Dos luces direccionales sin sombras (suficiente para leer el plegado;
    // evita depender del recurso de luz ambiente).
    commands.spawn((
        DirectionalLight { illuminance: 9_000.0, shadows_enabled: false, ..default() },
        Transform::from_xyz(4.0, 8.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight { illuminance: 3_000.0, shadows_enabled: false, ..default() },
        Transform::from_xyz(-5.0, 3.0, -6.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // Cámara orbital: el estado de verdad es OrbitState; el Transform se
    // sincroniza cada frame en `sync_camera_transform`.
    let mut orbit = OrbitState { yaw: 0.6, ..OrbitState::default() };
    orbit.frame_points(&positions, FALLBACK_FOV, FALLBACK_ASPECT, 0.5);
    commands.spawn((Camera3d::default(), Transform::default()));

    commands.insert_resource(OrbitRes(orbit));
    commands.insert_resource(FoldModelRes(model));
    commands.insert_resource(PaperMesh(mesh_handle));
    commands.insert_resource(PresetRes(InputPreset::default()));
}

/// Construye el `Mesh` de Bevy desde los buffers puros.
fn mesh_from_buffers(buffers: &MeshBuffers) -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, buffers.positions.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, buffers.normals.clone())
        .with_inserted_indices(Indices::U32(buffers.indices.clone()))
}

/// F1/F2/F3 conmutan el preset de input (ver tabla en `input_map`).
fn switch_preset(keys: Res<ButtonInput<KeyCode>>, mut preset: ResMut<PresetRes>) {
    if keys.just_pressed(KeyCode::F1) {
        preset.0 = InputPreset::Blender;
    } else if keys.just_pressed(KeyCode::F2) {
        preset.0 = InputPreset::Maya;
    } else if keys.just_pressed(KeyCode::F3) {
        preset.0 = InputPreset::Cad;
    }
}

/// ←/→ retroceden/avanzan un frame de la trayectoria (desde una posición
/// fraccional del gizmo/slider re-alinean con la rejilla; ver `fold_fraction`).
fn step_frame(keys: Res<ButtonInput<KeyCode>>, mut model: ResMut<FoldModelRes>) {
    let mut delta = 0isize;
    if keys.just_pressed(KeyCode::ArrowRight) {
        delta += 1;
    }
    if keys.just_pressed(KeyCode::ArrowLeft) {
        delta -= 1;
    }
    if delta == 0 {
        return;
    }
    model.0.step(delta);
}

/// Reescribe la malla del papel cuando el modelo cambió (flechas, gizmo de
/// arco, slider o drag proyectado): ÚNICO punto que vuelca `FoldModel` en el
/// asset de render.
fn sync_paper_mesh(
    model: Res<FoldModelRes>,
    paper: Res<PaperMesh>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    if !model.is_changed() {
        return;
    }
    let triangles = fold_model::triangulate_fan(&model.0.cp);
    let buffers = fold_model::build_mesh_buffers(&triangles, &model.0.current_positions());
    if let Some(mesh) = meshes.get_mut(&paper.0) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, buffers.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, buffers.normals);
    }
}

/// Anillo del gizmo de rotación de la crease seleccionada (si la selección es
/// exactamente una crease plegable y su geometría actual no es degenerada).
fn selected_hinge_arc(
    model: &FoldModel,
    selection: &SelectionState,
    positions: &[Vec3],
) -> Option<(usize, HingeArc)> {
    let crease = selection.single_selected_crease()?;
    let c = &model.cp.creases[crease];
    if !c.assignment.is_fold() {
        return None;
    }
    let (p0, p1) = (positions[c.v0], positions[c.v1]);
    let radius = ((p1 - p0).length() * ARC_RADIUS_FACTOR).max(ARC_MIN_RADIUS);
    gizmo_arc::hinge_arc(p0, p1, radius).map(|arc| (crease, arc))
}

/// Gestos de interacción con LMB (por ahora: arrastre del gizmo de arco).
/// Semántica: el press agarra el anillo si el rayo lo roza; mientras dura el
/// arrastre, cada impacto sobre el plano del anillo aporta un δángulo firmado
/// que acumula el ángulo diédrico OBJETIVO de la crease; el objetivo se acota
/// al rango de la trayectoria y se materializa vía lookup inverso + estado
/// interpolado (NUNCA rotaciones libres sobre transforms).
#[allow(clippy::too_many_arguments)]
fn interaction_input(
    preset: Res<PresetRes>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut model: ResMut<FoldModelRes>,
    selection: Res<SelectionRes>,
    mut gesture: ResMut<GestureRes>,
) {
    if buttons.just_released(MouseButton::Left) {
        if !matches!(gesture.0, ActiveGesture::None) {
            gesture.0 = ActiveGesture::None;
        }
        return;
    }
    let (camera, camera_transform) = *camera;
    let Some(ray) = cursor_pick_ray(camera, camera_transform, &window) else {
        return;
    };
    let pointer = pointer_state(&buttons, &keys);

    // Inicio de gesto: mismo gate que la selección (LMB sin Alt ni MMB) para
    // no competir con los gestos de cámara de ningún preset.
    if buttons.just_pressed(MouseButton::Left)
        && input_map::selection_click_allowed(preset.0, pointer)
    {
        let positions = model.0.current_positions();
        if let Some((crease, arc)) = selected_hinge_arc(&model.0, &selection.0, &positions) {
            if gizmo_arc::ring_pick_distance(&ray, &arc, ARC_SEGMENTS) <= ARC_PICK_TOLERANCE {
                if let Some(hit) = gizmo_arc::ray_plane_hit(&ray, arc.center, arc.axis) {
                    gesture.0 = ActiveGesture::Arc {
                        crease,
                        target_angle: model.0.current_fold_state().fold_angles[crease],
                        last_hit: hit,
                    };
                }
            }
        }
        return;
    }

    // Continuación del gesto de arco.
    if buttons.pressed(MouseButton::Left) {
        if let ActiveGesture::Arc { crease, target_angle, last_hit } = gesture.0 {
            let positions = model.0.current_positions();
            let c = &model.0.cp.creases[crease];
            let (p0, p1) = (positions[c.v0], positions[c.v1]);
            let radius = ((p1 - p0).length() * ARC_RADIUS_FACTOR).max(ARC_MIN_RADIUS);
            let Some(arc) = gizmo_arc::hinge_arc(p0, p1, radius) else {
                return;
            };
            let Some(hit) = gizmo_arc::ray_plane_hit(&ray, arc.center, arc.axis) else {
                return;
            };
            let delta = gizmo_arc::drag_delta_angle(arc.axis, arc.center, last_hit, hit) as f64;
            let (new_target, new_position) = {
                let frames = &model.0.trajectory.frames;
                let dir = gizmo_arc::fold_direction_sign(frames, crease);
                let (lo, hi) = gizmo_arc::crease_angle_range(frames, crease);
                let target = (target_angle + dir * delta).clamp(lo, hi);
                (target, gizmo_arc::position_for_crease_angle(frames, crease, target))
            };
            if (new_position - model.0.position()).abs() > 1e-12 {
                model.0.set_position(new_position);
            }
            gesture.0 =
                ActiveGesture::Arc { crease, target_angle: new_target, last_hit: hit };
        }
    }
}

/// Lee el estado real de botones/modificadores para `input_map`.
fn pointer_state(buttons: &ButtonInput<MouseButton>, keys: &ButtonInput<KeyCode>) -> PointerState {
    PointerState {
        left: buttons.pressed(MouseButton::Left),
        middle: buttons.pressed(MouseButton::Middle),
        right: buttons.pressed(MouseButton::Right),
        shift: keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight),
        alt: keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight),
        ctrl: keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight),
    }
}

/// (fov_y, aspecto) de la proyección de la cámara.
fn perspective_params(projection: &Projection) -> (f32, f32) {
    match projection {
        Projection::Perspective(p) => (p.fov, p.aspect_ratio),
        _ => (FALLBACK_FOV, FALLBACK_ASPECT),
    }
}

/// Traduce ratón/teclado a operaciones del controlador de cámara puro.
#[allow(clippy::too_many_arguments)]
fn camera_input(
    preset: Res<PresetRes>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform, &Projection)>,
    mut orbit: ResMut<OrbitRes>,
    model: Res<FoldModelRes>,
    selection: Res<SelectionRes>,
    gesture: Res<GestureRes>,
) {
    let (camera, camera_transform, projection) = *camera;
    let (fov_y, aspect) = perspective_params(projection);
    let pointer = pointer_state(&buttons, &keys);

    // Arrastres según el preset activo (suspendidos durante un gesto de
    // interacción: mover la cámara bajo un arrastre del gizmo lo rompería).
    if motion.delta != Vec2::ZERO && matches!(gesture.0, ActiveGesture::None) {
        match input_map::drag_action(preset.0, pointer) {
            CameraDragAction::Orbit => orbit.0.orbit(motion.delta, ORBIT_SENSITIVITY),
            CameraDragAction::Pan => orbit.0.pan(motion.delta, window.height(), fov_y),
            CameraDragAction::ZoomDrag => {
                // Zoom por arrastre vertical (Maya): ancla en el target.
                let anchor = orbit.0.target;
                orbit.0.zoom_about(anchor, -motion.delta.y * 0.02, ZOOM_SPEED);
            }
            CameraDragAction::None => {}
        }
    }

    // Rueda: zoom-to-cursor. El anchor es el impacto del rayo del cursor
    // contra la malla (Möller–Trumbore) y, si no hay impacto, el punto bajo
    // el cursor sobre el plano perpendicular a la vista que pasa por el target.
    if scroll.delta.y != 0.0 {
        let lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / PIXELS_PER_LINE,
        };
        let anchor = cursor_pick_ray(camera, camera_transform, &window)
            .and_then(|ray| surface_hit(&ray, &model.0))
            .unwrap_or_else(|| plane_anchor(&orbit.0, camera, camera_transform, &window));
        orbit.0.zoom_about(anchor, lines, ZOOM_SPEED);
    }

    // F: encuadra la selección si existe; si no, el modelo completo.
    if keys.just_pressed(KeyCode::KeyF) {
        let positions = model.0.current_positions();
        let selected: Vec<Vec3> = selection_points(&selection.0, &model.0.cp, &positions);
        let points = if selected.is_empty() { positions } else { selected };
        orbit.0.frame_points(&points, fov_y, aspect, 0.5);
    }
}

/// Rayo de picking bajo el cursor, en espacio mundo.
fn cursor_pick_ray(
    camera: &Camera,
    camera_transform: &GlobalTransform,
    window: &Window,
) -> Option<PickRay> {
    let cursor = window.cursor_position()?;
    let ray = camera.viewport_to_world(camera_transform, cursor).ok()?;
    Some(PickRay { origin: ray.origin, dir: *ray.direction })
}

/// Impacto más cercano del rayo contra la malla del papel, si existe.
fn surface_hit(ray: &PickRay, model: &FoldModel) -> Option<Vec3> {
    let positions = model.current_positions();
    fold_model::triangulate_fan(&model.cp)
        .iter()
        .filter_map(|tri| {
            picking::moller_trumbore(
                ray,
                positions[tri[0]],
                positions[tri[1]],
                positions[tri[2]],
            )
        })
        .map(|hit| hit.t)
        .min_by(f32::total_cmp)
        .map(|t| ray.origin + ray.dir * t)
}

/// Puntos de mundo de la selección actual (vértices + extremos de creases).
fn selection_points(
    selection: &SelectionState,
    cp: &engine::cp::CreasePattern,
    positions: &[Vec3],
) -> Vec<Vec3> {
    let mut points = Vec::new();
    for target in selection.iter() {
        match target {
            PickTarget::Vertex(v) => points.push(positions[v]),
            PickTarget::Crease(c) => {
                let crease = &cp.creases[c];
                points.push(positions[crease.v0]);
                points.push(positions[crease.v1]);
            }
        }
    }
    points
}

/// Punto de mundo bajo el cursor a la profundidad del target (fallback del
/// zoom-to-cursor cuando el rayo no impacta la malla).
fn plane_anchor(
    orbit: &OrbitState,
    camera: &Camera,
    camera_transform: &GlobalTransform,
    window: &Window,
) -> Vec3 {
    let Some(ray) = cursor_pick_ray(camera, camera_transform, window) else {
        return orbit.target;
    };
    let forward = camera_transform.forward();
    let denom = ray.dir.dot(*forward);
    if denom.abs() < 1e-6 {
        return orbit.target;
    }
    let t = (orbit.target - ray.origin).dot(*forward) / denom;
    if t.is_finite() && t > 0.0 {
        ray.origin + ray.dir * t
    } else {
        orbit.target
    }
}

/// Único punto que escribe el `Transform` de la cámara (desde el estado puro).
fn sync_camera_transform(
    orbit: Res<OrbitRes>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
) {
    for mut transform in &mut cameras {
        *transform = Transform::from_translation(orbit.0.eye()).with_rotation(orbit.0.rotation());
    }
}

/// Actualiza el hover con el rayo del cursor y aplica los clicks de selección
/// (Shift = multiselección; click en vacío deselecciona). Toda la semántica
/// vive en `picking`/`selection`; aquí solo se traduce el input.
#[allow(clippy::too_many_arguments)]
fn update_picking(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    preset: Res<PresetRes>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    model: Res<FoldModelRes>,
    mut selection: ResMut<SelectionRes>,
    gesture: Res<GestureRes>,
) {
    // Durante un gesto de interacción el cursor está "ocupado": ni hover ni
    // clicks de selección (evita deseleccionar la crease al agarrar su gizmo).
    if !matches!(gesture.0, ActiveGesture::None) {
        if selection.0.hovered().is_some() {
            selection.0.set_hover(None);
        }
        return;
    }
    let (camera, camera_transform) = *camera;
    let target = cursor_pick_ray(camera, camera_transform, &window).and_then(|ray| {
        let positions = model.0.current_positions();
        let creases = model.0.foldable_creases();
        let triangles = fold_model::triangulate_fan(&model.0.cp);
        let scene =
            PickScene { positions: &positions, creases: &creases, triangles: &triangles };
        picking::pick(&ray, &scene, PICK_RADII)
    });
    selection.0.set_hover(target);

    let pointer = pointer_state(&buttons, &keys);
    if buttons.just_pressed(MouseButton::Left)
        && input_map::selection_click_allowed(preset.0, pointer)
    {
        selection.0.click(target, pointer.shift);
    }
}

/// Color de una crease según su estado de interacción.
fn crease_color(base: [f32; 3], hovered: bool, selected: bool) -> Color {
    if hovered {
        Color::srgb(1.0, 0.9, 0.2)
    } else if selected {
        Color::srgb(1.0, 0.55, 0.1)
    } else {
        Color::srgb(base[0], base[1], base[2])
    }
}

/// Dibuja creases (montaña/valle/borde con colores distintos) y vértices,
/// con highlight de hover (amarillo) y selección (naranja), más el anillo del
/// gizmo de rotación de la crease seleccionada (2.3).
fn draw_overlay(
    model: Res<FoldModelRes>,
    selection: Res<SelectionRes>,
    gesture: Res<GestureRes>,
    mut gizmos: Gizmos,
) {
    let positions = model.0.current_positions();
    for (i, crease) in model.0.cp.creases.iter().enumerate() {
        let Some(base) = fold_model::crease_base_color(crease.assignment) else {
            continue;
        };
        let target = PickTarget::Crease(i);
        let hovered = selection.0.hovered() == Some(target);
        let selected = selection.0.is_selected(target);
        let color = crease_color(base, hovered, selected);
        gizmos.line(positions[crease.v0], positions[crease.v1], color);
    }
    for (i, p) in positions.iter().enumerate() {
        let target = PickTarget::Vertex(i);
        let hovered = selection.0.hovered() == Some(target);
        let selected = selection.0.is_selected(target);
        let (radius, color) = if hovered {
            (VERTEX_GIZMO_RADIUS * 1.8, Color::srgb(1.0, 0.9, 0.2))
        } else if selected {
            (VERTEX_GIZMO_RADIUS * 1.5, Color::srgb(1.0, 0.55, 0.1))
        } else {
            (VERTEX_GIZMO_RADIUS, Color::srgb(0.15, 0.15, 0.15))
        };
        gizmos.sphere(*p, radius, color);
    }

    // Gizmo de rotación restringido al eje de la bisagra: anillo perpendicular
    // a la crease seleccionada, resaltado mientras se arrastra.
    if let Some((crease, arc)) = selected_hinge_arc(&model.0, &selection.0, &positions) {
        let active = matches!(gesture.0, ActiveGesture::Arc { crease: c, .. } if c == crease);
        let color = if active {
            Color::srgb(1.0, 0.85, 0.15)
        } else {
            Color::srgb(0.25, 0.8, 0.8)
        };
        gizmos.linestrip(gizmo_arc::ring_points(&arc, ARC_SEGMENTS), color);
    }
}
