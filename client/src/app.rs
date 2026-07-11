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
use crate::input_map::{self, CameraDragAction, InputPreset, PointerState};

/// Sensibilidad de la órbita en radianes por píxel.
const ORBIT_SENSITIVITY: f32 = 0.005;
/// Velocidad del zoom exponencial por "línea" de rueda.
const ZOOM_SPEED: f32 = 0.15;
/// Píxeles de rueda que equivalen a una línea (trackpads reportan píxeles).
const PIXELS_PER_LINE: f32 = 60.0;
/// Radio de las esferas de los vértices en los gizmos.
const VERTEX_GIZMO_RADIUS: f32 = 0.03;
/// Fov/aspect de reserva si la proyección no es perspectiva (no ocurre hoy).
const FALLBACK_FOV: f32 = std::f32::consts::FRAC_PI_4;
const FALLBACK_ASPECT: f32 = 16.0 / 9.0;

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

pub struct ClientPlugin;

impl Plugin for ClientPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(
            Update,
            (
                switch_preset,
                step_frame,
                camera_input,
                sync_camera_transform.after(camera_input),
                draw_overlay,
            ),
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

/// ←/→ retroceden/avanzan un frame de la trayectoria y reescriben la malla.
fn step_frame(
    keys: Res<ButtonInput<KeyCode>>,
    mut model: ResMut<FoldModelRes>,
    paper: Res<PaperMesh>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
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
    let triangles = fold_model::triangulate_fan(&model.0.cp);
    let buffers = fold_model::build_mesh_buffers(&triangles, &model.0.current_positions());
    if let Some(mesh) = meshes.get_mut(&paper.0) {
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, buffers.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, buffers.normals);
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
) {
    let (camera, camera_transform, projection) = *camera;
    let (fov_y, aspect) = perspective_params(projection);
    let pointer = pointer_state(&buttons, &keys);

    // Arrastres según el preset activo.
    if motion.delta != Vec2::ZERO {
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

    // Rueda: zoom-to-cursor. El anchor es el punto bajo el cursor sobre el
    // plano perpendicular a la vista que pasa por el target (2.2 lo refina
    // con el raycast contra la malla cuando hay impacto).
    if scroll.delta.y != 0.0 {
        let lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / PIXELS_PER_LINE,
        };
        let anchor = zoom_anchor(&orbit.0, camera, camera_transform, &window);
        orbit.0.zoom_about(anchor, lines, ZOOM_SPEED);
    }

    // F: encuadra el modelo completo (2.2 prioriza la selección si existe).
    if keys.just_pressed(KeyCode::KeyF) {
        let points = model.0.current_positions();
        orbit.0.frame_points(&points, fov_y, aspect, 0.5);
    }
}

/// Punto de mundo bajo el cursor a la profundidad del target (fallback del
/// zoom-to-cursor cuando no hay impacto contra la malla).
fn zoom_anchor(
    orbit: &OrbitState,
    camera: &Camera,
    camera_transform: &GlobalTransform,
    window: &Window,
) -> Vec3 {
    let Some(cursor) = window.cursor_position() else {
        return orbit.target;
    };
    let Ok(ray) = camera.viewport_to_world(camera_transform, cursor) else {
        return orbit.target;
    };
    let forward = camera_transform.forward();
    let denom = ray.direction.dot(*forward);
    if denom.abs() < 1e-6 {
        return orbit.target;
    }
    let t = (orbit.target - ray.origin).dot(*forward) / denom;
    if t.is_finite() && t > 0.0 {
        ray.origin + *ray.direction * t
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

/// Dibuja creases (montaña/valle/borde con colores distintos) y vértices.
fn draw_overlay(model: Res<FoldModelRes>, mut gizmos: Gizmos) {
    let positions = model.0.current_positions();
    for crease in &model.0.cp.creases {
        let Some([r, g, b]) = fold_model::crease_base_color(crease.assignment) else {
            continue;
        };
        gizmos.line(positions[crease.v0], positions[crease.v1], Color::srgb(r, g, b));
    }
    for p in &positions {
        gizmos.sphere(*p, VERTEX_GIZMO_RADIUS, Color::srgb(0.15, 0.15, 0.15));
    }
}
