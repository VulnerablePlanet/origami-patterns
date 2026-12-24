//! Sistemas de Bevy que pintan la apariencia del 3D (cambio `color-y-sombreado-3d`). Adaptadores
//! finos sobre [`crate::appearance`], que es donde está la lógica pura y probada.
//!
//! Cada superficie (el papel animado y la figura final de los modos de capas) tiene DOS entidades «de lado», cada una
//! con su malla, un material SIN iluminación y color por vértice: una con culling `Back` (enseña
//! el lado de la normal) y otra con culling `Front` (el opuesto). La GPU elige qué lado ve la
//! cámara, así que el color depende de la orientación real y no del índice de la cara, y sirve
//! igual en nativo y en WebGL2. El color ya trae la luz de Lambert horneada (la calcula
//! [`crate::appearance::lambert`]), y por eso la cámara pasa a `Tonemapping::None` mientras un
//! modo propio está activo: sin ello el mapa de tonos desplazaría los hex de la leyenda.
//!
//! Ninguno de estos sistemas pide `ResMut` de la sesión ni del documento: pintar no modifica.

use bevy::asset::RenderAssetUsages;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::render_resource::Face;

use crate::app::{PaperMesh, PaperSurface};
use crate::appearance::{
    apply_opacity, clamp_opacity, figure_side_buffers, is_translucent, paper_side_colors_into,
    RenderAppearance, SideBuffers, ViewMode,
};
use crate::editor_ui::EditorModeRes;
use crate::final_figure::FinalFigureRes;
use crate::layer_shading::{density_colors_into, DensityLut};
use crate::layer_steps::{LayerSteps, StepBlend};
use crate::track_systems::TrackCache;

/// Marca de las dos entidades de lado del papel animado.
#[derive(Component)]
pub struct PaperSide;

/// Marca de las dos entidades de lado de la figura final.
#[derive(Component)]
pub struct FigureSide;

/// Las mallas de lado: `[0]` = culling `Back` (lado de la normal), `[1]` = culling `Front`.
#[derive(Resource)]
pub struct AppearanceMeshes {
    pub paper: [Handle<Mesh>; 2],
    pub figure: [Handle<Mesh>; 2],
}

/// Los materiales de las entidades de lado (comparten los dos lados del papel y de la figura).
#[derive(Resource)]
pub struct AppearanceMaterials {
    pub toward: Handle<StandardMaterial>,
    pub away: Handle<StandardMaterial>,
}

/// Sistema: aplica la «Opacidad del papel» al material del papel natural y a los de los lados.
/// Solo toca los materiales cuando la opacidad CAMBIA (no hay trabajo por fotograma), y al volver
/// al 100 % los deja como estaban sin translucidez.
pub fn apply_paper_opacity(
    appearance: Res<RenderAppearance>,
    sides: Res<AppearanceMaterials>,
    natural: Query<&MeshMaterial3d<StandardMaterial>, With<PaperSurface>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut status: ResMut<AppearanceStatus>,
) {
    let opacity = clamp_opacity(appearance.paper_opacity);
    if status.opacity_applied == Some(opacity.to_bits()) {
        return;
    }
    // Al arrancar (nada aplicado) y al 100 % no hay nada que cambiar: el material es el de
    // siempre. Se anota igual para no volver a mirar.
    let first_and_opaque = status.opacity_applied.is_none() && !is_translucent(opacity);
    if !first_and_opaque {
        let handles = natural.iter().map(|m| &m.0).chain([&sides.toward, &sides.away]);
        for handle in handles {
            if let Some(material) = materials.get_mut(handle) {
                apply_opacity(material, opacity);
            }
        }
    }
    status.opacity_applied = Some(opacity.to_bits());
}

/// La textura de grano del papel (una imagen pequeña generada en código, ver `paper_grain`).
#[derive(Resource)]
pub struct PaperGrain(pub Handle<Image>);

/// Sistema: pone o quita la textura de grano en el material del papel NATURAL. Solo con el modo
/// natural a la vista y «Textura de papel» activada; los modos de colores no la llevan (sus
/// colores son los de la leyenda). Solo toca el material cuando la decisión cambia.
pub fn apply_paper_texture(
    appearance: Res<RenderAppearance>,
    figure: Res<FinalFigureRes>,
    grain: Res<PaperGrain>,
    natural: Query<&MeshMaterial3d<StandardMaterial>, With<PaperSurface>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut status: ResMut<AppearanceStatus>,
) {
    let want =
        appearance.paper_texture && appearance.effective_mode(figure.layers) == ViewMode::Natural;
    if status.texture_applied == Some(want) {
        return;
    }
    // Al arrancar sin textura que poner no hay nada que cambiar: el material es el de siempre.
    if want || status.texture_applied.is_some() {
        for handle in natural.iter().map(|m| &m.0) {
            if let Some(material) = materials.get_mut(handle) {
                material.base_color_texture = want.then(|| grain.0.clone());
            }
        }
    }
    status.texture_applied = Some(want);
}

/// Lo que la última pasada construyó (para no repintar si nada cambió) y el dato que la leyenda
/// necesita: el máximo real de capas de la figura.
#[derive(Resource, Default)]
pub struct AppearanceStatus {
    /// Máximo de capas por región de la figura mostrada (`None` si no hay figura a la vista).
    pub max_layers: Option<u32>,
    /// Máximo real de capas del papel de la pista en «Capas por color» y «Sombreado por capas»
    /// (`None` = no se está pintando).
    pub layer_color_max: Option<u32>,
    /// La opacidad (bits de f32) ya aplicada a los materiales; `None` = ninguna todavía.
    opacity_applied: Option<u32>,
    /// Si la textura de grano está puesta en el material natural (`None` = aún no se decidió).
    texture_applied: Option<bool>,
    /// Lo que se pintó en el papel: modo y ajustes, y (abajo) las posiciones y normales con que se
    /// pintó y los colores resultantes. Son búferes que se REUSAN: recolorear no reserva memoria.
    paper_key: Option<(ViewMode, RenderAppearance)>,
    /// La mezcla de escalones con que se pintó el papel (`None` en los modos sin capas). Dentro
    /// de un tramo fuera de la ventana no cambia: sin geometría nueva no se recolorea.
    paper_blend: Option<StepBlend>,
    /// Tabla de color de la densidad y el color base con que se hizo.
    density_lut: Option<([u8; 3], DensityLut)>,
    paper_positions: Vec<[f32; 3]>,
    paper_normals: Vec<[f32; 3]>,
    paper_colors_toward: Vec<[f32; 4]>,
    paper_colors_away: Vec<[f32; 4]>,
    figure_key: Option<(u64, ViewMode, RenderAppearance)>,
}

fn empty_mesh() -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
}

/// Arranque: las cuatro mallas y las cuatro entidades (ocultas hasta que un modo las pida).
pub fn setup_appearance_surfaces(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    commands.insert_resource(PaperGrain(images.add(crate::paper_grain::paper_grain_image())));
    let material = |cull: Face| StandardMaterial {
        base_color: Color::WHITE,
        unlit: true,
        cull_mode: Some(cull),
        double_sided: false,
        ..default()
    };
    let toward = materials.add(material(Face::Back));
    let away = materials.add(material(Face::Front));
    let paper = [meshes.add(empty_mesh()), meshes.add(empty_mesh())];
    let figure = [meshes.add(empty_mesh()), meshes.add(empty_mesh())];
    for (handles, is_paper) in [(&paper, true), (&figure, false)] {
        for (mesh, mat) in handles.iter().zip([&toward, &away]) {
            let bundle = (Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Visibility::Hidden);
            if is_paper {
                commands.spawn((PaperSide, bundle));
            } else {
                commands.spawn((FigureSide, bundle));
            }
        }
    }
    commands.insert_resource(AppearanceMeshes { paper, figure });
    commands.insert_resource(AppearanceMaterials { toward, away });
}

/// Vuelca `buffers` en las dos mallas de lado.
fn write_side_meshes(meshes: &mut Assets<Mesh>, handles: &[Handle<Mesh>; 2], b: &SideBuffers) {
    for (handle, colors) in handles.iter().zip([&b.colors_toward, &b.colors_away]) {
        if let Some(mesh) = meshes.get_mut(handle) {
            set_float3(mesh, Mesh::ATTRIBUTE_POSITION, &b.positions);
            set_float3(mesh, Mesh::ATTRIBUTE_NORMAL, &b.normals);
            set_float4(mesh, Mesh::ATTRIBUTE_COLOR, colors);
            set_sequential_indices(mesh, b.positions.len());
        }
    }
}

/// Escribe `data` en el atributo `id` de `mesh` REUSANDO el búfer que ya tiene (sin reservar memoria
/// si el largo cabe); si no existe o no es de este tipo, lo inserta.
pub(crate) fn set_float3(mesh: &mut Mesh, id: bevy::mesh::MeshVertexAttribute, data: &[[f32; 3]]) {
    if let Some(VertexAttributeValues::Float32x3(buffer)) = mesh.attribute_mut(id.id) {
        buffer.clear();
        buffer.extend_from_slice(data);
    } else {
        mesh.insert_attribute(id, data.to_vec());
    }
}

/// Como [`set_float3`] para colores `[f32; 4]`.
pub(crate) fn set_float4(mesh: &mut Mesh, id: bevy::mesh::MeshVertexAttribute, data: &[[f32; 4]]) {
    if let Some(VertexAttributeValues::Float32x4(buffer)) = mesh.attribute_mut(id.id) {
        buffer.clear();
        buffer.extend_from_slice(data);
    } else {
        mesh.insert_attribute(id, data.to_vec());
    }
}

/// Índices `0..count` (sombreado plano: tres vértices por triángulo). Si la malla ya los tiene con
/// ese largo NO se reescriben: nunca cambian mientras el número de vértices sea el mismo.
pub(crate) fn set_sequential_indices(mesh: &mut Mesh, count: usize) {
    if matches!(mesh.indices(), Some(Indices::U32(v)) if v.len() == count) {
        return;
    }
    mesh.insert_indices(Indices::U32((0..count as u32).collect()));
}

/// Pinta el papel ANIMADO (modelo rígido o física) en los modos propios. Lee la malla que ya
/// escriben `sync_paper_mesh`/`sync_physics_mesh` — por eso corre DESPUÉS de ellos — y solo
/// reconstruye cuando cambian las posiciones o los ajustes.
#[allow(clippy::too_many_arguments)]
pub fn sync_paper_appearance(
    appearance: Res<RenderAppearance>,
    figure: Res<FinalFigureRes>,
    editor: Res<EditorModeRes>,
    paper: Res<PaperMesh>,
    handles: Res<AppearanceMeshes>,
    cache: Res<TrackCache>,
    mut status: ResMut<AppearanceStatus>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let mode = appearance.effective_mode(figure.layers);
    if mode == ViewMode::Natural || editor.0 || figure.displayed {
        if status.paper_key.is_some() {
            status.paper_key = None;
        }
        if status.layer_color_max.is_some() {
            status.layer_color_max = None;
        }
        return;
    }
    // Los datos de capas de la pista, calculados bajo demanda una vez (`layers_job`, en
    // `TrackCache`): solo valen si la pista gobierna y la caché es del patrón de ahora.
    let track_ready = figure.drives && cache.hash == figure.current_hash && cache.layers_done;
    // Los escalones de capas de la pista (la cuenta de cada hito) y la mezcla de la barra.
    let steps = (matches!(mode, ViewMode::LayerColor | ViewMode::LayerDensity) && track_ready)
        .then_some(&cache.layers.steps);
    let density = mode == ViewMode::LayerDensity;
    let layer_max = steps.map(LayerSteps::max);
    if status.layer_color_max != layer_max {
        status.layer_color_max = layer_max;
    }
    let Some(source) = meshes.get(&paper.0) else {
        return;
    };
    let (
        Some(VertexAttributeValues::Float32x3(positions)),
        Some(VertexAttributeValues::Float32x3(normals)),
    ) = (source.attribute(Mesh::ATTRIBUTE_POSITION), source.attribute(Mesh::ATTRIBUTE_NORMAL))
    else {
        return;
    };
    // La mezcla de escalones (no la barra) es lo que entra en la huella: parado, o dentro de un
    // tramo fuera de la ventana, es una comparación de memoria y ya.
    let blend = steps.map(|s| s.blend(figure.bar));
    let same_geometry = status.paper_key.is_some() && status.paper_positions == *positions;
    if same_geometry
        && status.paper_key.as_ref().is_some_and(|(m, a)| *m == mode && *a == *appearance)
        && status.paper_blend == blend
    {
        return;
    }
    let st = &mut *status;
    // Cambiar solo el color (o la barra con la pista quieta) recolorea: la geometría ya está.
    if !same_geometry {
        st.paper_positions.clone_from(positions);
        st.paper_normals.clone_from(normals);
    }
    if density {
        density_colors_into(
            &mut st.paper_colors_toward,
            &mut st.paper_colors_away,
            &st.paper_normals,
            density_lut(&mut st.density_lut, appearance.layer_base),
            steps,
            figure.bar,
        );
    } else {
        paper_side_colors_into(
            &mut st.paper_colors_toward,
            &mut st.paper_colors_away,
            &st.paper_normals,
            &appearance,
            mode,
            steps.zip(blend),
        );
    }
    st.paper_key = Some((mode, appearance.clone()));
    st.paper_blend = blend;
    for (handle, colors) in
        handles.paper.iter().zip([&st.paper_colors_toward, &st.paper_colors_away])
    {
        if let Some(mesh) = meshes.get_mut(handle) {
            if !same_geometry {
                set_float3(mesh, Mesh::ATTRIBUTE_POSITION, &st.paper_positions);
                set_float3(mesh, Mesh::ATTRIBUTE_NORMAL, &st.paper_normals);
                set_sequential_indices(mesh, st.paper_positions.len());
            }
            set_float4(mesh, Mesh::ATTRIBUTE_COLOR, colors);
        }
    }
}

/// La tabla de color de la densidad para `base`: se rehace solo si el color cambió.
fn density_lut(slot: &mut Option<([u8; 3], DensityLut)>, base: [u8; 3]) -> &DensityLut {
    if slot.as_ref().is_some_and(|(b, _)| *b != base) {
        *slot = None;
    }
    &slot.get_or_insert_with(|| (base, DensityLut::new(base))).1
}

/// Pinta la FIGURA FINAL en los modos propios y publica su máximo real de capas.
pub fn sync_figure_appearance(
    appearance: Res<RenderAppearance>,
    figure: Res<FinalFigureRes>,
    editor: Res<EditorModeRes>,
    handles: Res<AppearanceMeshes>,
    mut status: ResMut<AppearanceStatus>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let hash = figure.current_hash.unwrap_or(0);
    // Solo los modos que cuentan capas pintan la figura; los demás pintan la malla del papel.
    let painted = appearance.mode.needs_figure() && !editor.0;
    let Some((mesh, pose)) = figure.layers_figure().filter(|_| painted) else {
        status.max_layers = None;
        status.figure_key = None;
        return;
    };
    let mode = appearance.effective_mode(figure.layers);
    let key = (hash, mode, appearance.clone());
    if status.figure_key.as_ref() == Some(&key) {
        return;
    }
    let (buffers, max_layers) = figure_side_buffers(mesh, pose, &appearance, mode);
    write_side_meshes(&mut meshes, &handles.figure, &buffers);
    status.max_layers = Some(max_layers);
    status.figure_key = Some(key);
}

/// Sin mapa de tonos mientras un modo propio está a la vista (3D): los colores ya llevan su luz y
/// la leyenda cita hex exactos. Con el modo natural se restituye el de siempre.
pub fn apply_tonemapping(
    appearance: Res<RenderAppearance>,
    figure: Res<FinalFigureRes>,
    editor: Res<EditorModeRes>,
    mut cameras: Query<&mut Tonemapping, With<Camera3d>>,
) {
    let own = !editor.0 && appearance.effective_mode(figure.layers) != ViewMode::Natural;
    let target = if own { Tonemapping::None } else { Tonemapping::TonyMcMapface };
    for mut tonemapping in &mut cameras {
        if *tonemapping != target {
            *tonemapping = target;
        }
    }
}

/// Visibilidad de una superficie `(natural, de lados)` según si se enseña y el modo efectivo.
pub fn side_visibility(shown: bool, mode: ViewMode) -> (Visibility, Visibility) {
    let own = mode != ViewMode::Natural;
    let vis = |on: bool| if on { Visibility::Inherited } else { Visibility::Hidden };
    (vis(shown && !own), vis(shown && own))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::PaperSurface;
    use crate::fold_model;
    use bevy::ecs::system::RunSystemOnce;
    use editor_core::generators;
    use nalgebra::Point3;

    fn colors_len(meshes: &Assets<Mesh>, h: &Handle<Mesh>) -> usize {
        match meshes.get(h).and_then(|m| m.attribute(Mesh::ATTRIBUTE_COLOR)) {
            Some(VertexAttributeValues::Float32x4(v)) => v.len(),
            _ => 0,
        }
    }

    /// GARANTIZA: el patrón plano mira hacia ARRIBA con su devanado (la normal de cada triángulo
    /// del abanico es +Y de render), que es lo que da por supuesto el culling `Back` = anverso.
    #[test]
    fn a_flat_pattern_faces_up_so_back_culling_shows_the_front() {
        let cp = generators::miura(3, 3, 0.9, 0.6, 0.5).unwrap().to_crease_pattern().unwrap();
        let positions: Vec<Vec3> = cp
            .vertices
            .iter()
            .map(|v| fold_model::engine_to_render(&Point3::new(v.position.x, v.position.y, 0.0)))
            .collect();
        let tris = fold_model::triangulate_fan(&cp);
        let b = fold_model::build_mesh_buffers(&tris, &positions);
        assert!(!b.normals.is_empty());
        for n in &b.normals {
            assert!((Vec3::from(*n) - Vec3::Y).length() < 1e-4, "normal {n:?}");
        }
    }

    /// GARANTIZA: con un modo propio, el papel animado se pinta en las DOS mallas de lado, el
    /// natural se esconde y los lados se enseñan; con el natural, al revés. Y pintar no
    /// reconstruye si nada cambió.
    #[test]
    fn own_modes_swap_which_paper_is_visible_and_paint_both_sides() {
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut paper_mesh = empty_mesh();
        paper_mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
        );
        paper_mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 3]);
        let paper = PaperMesh(meshes.add(paper_mesh));
        let handles = AppearanceMeshes {
            paper: [meshes.add(empty_mesh()), meshes.add(empty_mesh())],
            figure: [meshes.add(empty_mesh()), meshes.add(empty_mesh())],
        };
        let sides = handles.paper.clone();
        world.insert_resource(meshes);
        world.insert_resource(paper);
        world.insert_resource(handles);
        world.insert_resource(AppearanceStatus::default());
        world.insert_resource(crate::editor_ui::EditorModeRes(false));
        world.insert_resource(FinalFigureRes::default());
        world.insert_resource(RenderAppearance::default());
        world.init_resource::<TrackCache>();
        let mut built = crate::build_task::Built3dRes::default();
        built.show_foreign(crate::build_task::ForeignModel::Preset);
        world.insert_resource(built);
        let natural = world.spawn((PaperSurface, Visibility::Inherited)).id();
        let side = world.spawn((PaperSide, Visibility::Hidden)).id();

        let step = |world: &mut World| {
            world.run_system_once(sync_paper_appearance).unwrap();
            world.run_system_once(crate::editor_ui::editor_visibility).unwrap();
        };
        step(&mut world);
        assert_eq!(colors_len(world.resource::<Assets<Mesh>>(), &sides[0]), 0, "natural: no pinta");
        assert_eq!(*world.get::<Visibility>(natural).unwrap(), Visibility::Inherited);
        assert_eq!(*world.get::<Visibility>(side).unwrap(), Visibility::Hidden);

        world.resource_mut::<RenderAppearance>().mode = ViewMode::FrontBack;
        step(&mut world);
        let meshes = world.resource::<Assets<Mesh>>();
        assert_eq!(colors_len(meshes, &sides[0]), 3);
        assert_eq!(colors_len(meshes, &sides[1]), 3);
        assert_eq!(*world.get::<Visibility>(natural).unwrap(), Visibility::Hidden);
        assert_eq!(*world.get::<Visibility>(side).unwrap(), Visibility::Inherited);

        // Un modo que pide la figura, sin figura a la vista: vuelve el papel natural.
        world.resource_mut::<RenderAppearance>().mode = ViewMode::LayerDensity;
        step(&mut world);
        assert_eq!(*world.get::<Visibility>(natural).unwrap(), Visibility::Inherited);
        assert_eq!(*world.get::<Visibility>(side).unwrap(), Visibility::Hidden);
    }

    /// GARANTIZA: el ejemplo del arranque NO se enseña como si fuera el patrón del usuario. El
    /// papel aparece cuando se construye uno, o cuando la pista del suyo está al mando.
    #[test]
    fn el_papel_de_ejemplo_no_se_ve() {
        use crate::build_task::{Built3dRes, ForeignModel};
        let mut world = World::new();
        world.insert_resource(crate::editor_ui::EditorModeRes(false));
        world.insert_resource(FinalFigureRes::default());
        world.insert_resource(RenderAppearance::default());
        world.init_resource::<Built3dRes>();
        let paper = world.spawn((PaperSurface, Visibility::Inherited)).id();
        let seen = |world: &mut World| {
            world.run_system_once(crate::editor_ui::editor_visibility).unwrap();
            *world.get::<Visibility>(paper).unwrap() != Visibility::Hidden
        };
        assert!(!seen(&mut world), "recién abierto: el ejemplo");
        world.resource_mut::<FinalFigureRes>().drives = true;
        assert!(seen(&mut world), "la pista del documento");
        world.resource_mut::<FinalFigureRes>().drives = false;
        assert!(!seen(&mut world));
        world.resource_mut::<Built3dRes>().show_foreign(ForeignModel::Preset);
        assert!(seen(&mut world), "algo que se pidió ver");
        world.resource_mut::<Built3dRes>().invalidate();
        assert!(seen(&mut world), "olvidar el origen (F5) no borra el papel");
    }

    /// GARANTIZA, con el sistema real: «Capas por color» pinta el papel de la pista con el color de
    /// la capa de cada triángulo (el dato de la caché) aunque la barra NO esté al 100 %, publica el
    /// máximo real para la leyenda, y sin la pista al mando no pinta nada.
    #[test]
    fn layer_color_paints_the_track_paper_by_the_cached_layer_before_the_end() {
        use crate::appearance::{layer_color, vertex_color, LayerSupport};
        use crate::track_layers::TrackLayers;
        use crate::track_systems::TrackCache;
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut paper_mesh = empty_mesh();
        paper_mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
        );
        paper_mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 3]);
        let paper = PaperMesh(meshes.add(paper_mesh));
        let handles = AppearanceMeshes {
            paper: [meshes.add(empty_mesh()), meshes.add(empty_mesh())],
            figure: [meshes.add(empty_mesh()), meshes.add(empty_mesh())],
        };
        let sides = handles.paper.clone();
        world.insert_resource(meshes);
        world.insert_resource(paper);
        world.insert_resource(handles);
        world.insert_resource(AppearanceStatus::default());
        world.insert_resource(crate::editor_ui::EditorModeRes(false));
        world.insert_resource(RenderAppearance {
            mode: ViewMode::LayerColor,
            ..RenderAppearance::default()
        });
        let mut figure = FinalFigureRes::default();
        figure.drives = true;
        figure.current_hash = Some(7);
        figure.layers = LayerSupport::NeedsBarAtEnd; // a medias: sigue disponible
        figure.bar = 1.0;
        world.insert_resource(figure);
        world.insert_resource(TrackCache {
            hash: Some(7),
            layers: TrackLayers {
                per_triangle: vec![3],
                counts: vec![4],
                max: 4,
                steps: steps_1_2_4(),
            },
            layers_done: true,
            ..Default::default()
        });

        world.run_system_once(sync_paper_appearance).unwrap();
        let color = |w: &World, side: usize| match w
            .resource::<Assets<Mesh>>()
            .get(&sides[side])
            .and_then(|m| m.attribute(Mesh::ATTRIBUTE_COLOR))
        {
            Some(VertexAttributeValues::Float32x4(v)) => v.first().copied(),
            _ => None,
        };
        // Con la barra en la figura, el color es el del NÚMERO de capas de la región (4), no el de
        // la capa que ocupa (3), y es el mismo por los dos lados del papel.
        assert_eq!(color(&world, 0), Some(vertex_color(layer_color(4, 4), 1.0)));
        assert_eq!(color(&world, 1), color(&world, 0), "simétrico: igual por el reverso");
        assert_eq!(world.resource::<AppearanceStatus>().layer_color_max, Some(4));

        // Sin la pista al mando el modo cae a natural: no se pinta y no se publica máximo.
        world.resource_mut::<FinalFigureRes>().layers = LayerSupport::NeedsCompleteFold;
        world.run_system_once(sync_paper_appearance).unwrap();
        assert_eq!(world.resource::<AppearanceStatus>().layer_color_max, None);
    }

    /// GARANTIZA, con el sistema real: mientras los datos de capas se calculan (soporte
    /// «calculando») los modos de capas NO pintan nada —el papel sigue en modo básico— y no
    /// publican máximo.
    #[test]
    fn layer_modes_paint_nothing_while_their_data_is_being_calculated() {
        use crate::appearance::LayerSupport;
        use crate::track_systems::TrackCache;
        for mode in [ViewMode::LayerColor, ViewMode::LayerDensity] {
            let mut world = World::new();
            let mut meshes = Assets::<Mesh>::default();
            let mut paper_mesh = empty_mesh();
            paper_mesh.insert_attribute(
                Mesh::ATTRIBUTE_POSITION,
                vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
            );
            paper_mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 3]);
            let paper = PaperMesh(meshes.add(paper_mesh));
            let handles = AppearanceMeshes {
                paper: [meshes.add(empty_mesh()), meshes.add(empty_mesh())],
                figure: [meshes.add(empty_mesh()), meshes.add(empty_mesh())],
            };
            let sides = handles.paper.clone();
            world.insert_resource(meshes);
            world.insert_resource(paper);
            world.insert_resource(handles);
            world.insert_resource(AppearanceStatus::default());
            world.insert_resource(crate::editor_ui::EditorModeRes(false));
            world.insert_resource(RenderAppearance { mode, ..RenderAppearance::default() });
            let mut figure = FinalFigureRes::default();
            figure.drives = true;
            figure.current_hash = Some(7);
            figure.layers = LayerSupport::Calculating;
            world.insert_resource(figure);
            world.insert_resource(TrackCache { hash: Some(7), ..Default::default() });

            world.run_system_once(sync_paper_appearance).unwrap();
            let painted = world
                .resource::<Assets<Mesh>>()
                .get(&sides[0])
                .and_then(|m| m.attribute(Mesh::ATTRIBUTE_COLOR))
                .is_some();
            assert!(!painted, "{mode:?}: no pinta mientras calcula");
            assert_eq!(world.resource::<AppearanceStatus>().layer_color_max, None, "{mode:?}");
        }
    }

    /// GARANTIZA, con el sistema real: «Sombreado por capas» pinta el papel de la pista MIENTRAS se
    /// mueve la barra (no solo al final): el tono sube de 1 capa (barra en 0) a la cuenta final
    /// de la región (barra en 1) con la política documentada, publica el máximo real, y cambiar
    /// el color base RECOLOREA sin reescribir las posiciones (la geometría no se reconstruye).
    #[test]
    fn layer_density_paints_the_track_paper_in_motion_and_a_new_color_only_recolors() {
        // Hitos en 0 / 0,4 / 1 con 1, 2 y 4 capas.
        use crate::appearance::LayerSupport;
        use crate::layer_shading::{density_face_colors, DensityLut};
        use crate::track_layers::TrackLayers;
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut paper_mesh = empty_mesh();
        paper_mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
        );
        paper_mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 3]);
        let paper = PaperMesh(meshes.add(paper_mesh));
        let handles = AppearanceMeshes {
            paper: [meshes.add(empty_mesh()), meshes.add(empty_mesh())],
            figure: [meshes.add(empty_mesh()), meshes.add(empty_mesh())],
        };
        let sides = handles.paper.clone();
        world.insert_resource(meshes);
        world.insert_resource(paper);
        world.insert_resource(handles);
        world.insert_resource(AppearanceStatus::default());
        world.insert_resource(crate::editor_ui::EditorModeRes(false));
        world.insert_resource(RenderAppearance {
            mode: ViewMode::LayerDensity,
            ..RenderAppearance::default()
        });
        let mut figure = FinalFigureRes::default();
        figure.drives = true;
        figure.current_hash = Some(7);
        figure.layers = LayerSupport::NeedsBarAtEnd;
        figure.bar = 0.5;
        world.insert_resource(figure);
        world.insert_resource(TrackCache {
            hash: Some(7),
            layers: TrackLayers {
                per_triangle: vec![3],
                counts: vec![4],
                max: 4,
                steps: steps_1_2_4(),
            },
            layers_done: true,
            ..Default::default()
        });
        let first_color = |w: &World| match w
            .resource::<Assets<Mesh>>()
            .get(&sides[0])
            .and_then(|m| m.attribute(Mesh::ATTRIBUTE_COLOR))
        {
            Some(VertexAttributeValues::Float32x4(v)) => v.first().copied(),
            _ => None,
        };
        let first_position = |w: &World| match w
            .resource::<Assets<Mesh>>()
            .get(&sides[0])
            .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
        {
            Some(VertexAttributeValues::Float32x3(v)) => v.first().copied(),
            _ => None,
        };
        let expected = |app: &RenderAppearance, layers: f32| {
            density_face_colors(&DensityLut::new(app.layer_base), layers, Vec3::Y)[0]
        };

        world.run_system_once(sync_paper_appearance).unwrap();
        let app = world.resource::<RenderAppearance>().clone();
        assert_eq!(first_color(&world), Some(expected(&app, 2.0)), "a medias: la cuenta del hito");
        assert_eq!(world.resource::<AppearanceStatus>().layer_color_max, Some(4));

        // Mover la barra recolorea (aunque las posiciones fueran las mismas).
        world.resource_mut::<FinalFigureRes>().bar = 0.0;
        world.run_system_once(sync_paper_appearance).unwrap();
        assert_eq!(first_color(&world), Some(expected(&app, 1.0)), "barra en 0: 1 capa");

        // Otro color base: cambian los colores y NO se reescriben las posiciones.
        world.resource_mut::<FinalFigureRes>().bar = 1.0;
        world.run_system_once(sync_paper_appearance).unwrap();
        let before = first_color(&world);
        // Un centinela en la posición del lado: si el cambio de color reescribiera la geometría,
        // lo borraría.
        {
            let mut meshes = world.resource_mut::<Assets<Mesh>>();
            let mesh = meshes.get_mut(&sides[0]).unwrap();
            set_float3(mesh, Mesh::ATTRIBUTE_POSITION, &[[9.0, 9.0, 9.0]; 3]);
        }
        world.resource_mut::<RenderAppearance>().layer_base = [0xD0, 0x30, 0x30];
        world.run_system_once(sync_paper_appearance).unwrap();
        let app = world.resource::<RenderAppearance>().clone();
        assert_eq!(first_color(&world), Some(expected(&app, 4.0)));
        assert_ne!(first_color(&world), before, "el color cambió");
        assert_eq!(first_position(&world), Some([9.0, 9.0, 9.0]), "la geometría no se toca");

        // Con la figura final a la vista (barra al 100 %) el papel de la pista no pinta.
        world.resource_mut::<FinalFigureRes>().displayed = true;
        world.run_system_once(sync_paper_appearance).unwrap();
        assert_eq!(world.resource::<AppearanceStatus>().layer_color_max, None);
    }

    /// Los escalones de las pruebas: hitos en 0 / 0,4 / 1 con 1, 2 y 4 capas (un triángulo).
    fn steps_1_2_4() -> crate::layer_steps::LayerSteps {
        use crate::layer_steps::{LayerStep, LayerSteps};
        LayerSteps::new(vec![
            LayerStep { u: 0.0, counts: vec![1] },
            LayerStep { u: 0.4, counts: vec![2] },
            LayerStep { u: 1.0, counts: vec![4] },
        ])
    }

    /// Un mundo con un triángulo de papel, la pista al mando y los escalones dados.
    fn paper_world(
        mode: ViewMode,
        bar: f64,
        steps: crate::layer_steps::LayerSteps,
        max: u32,
    ) -> (World, [Handle<Mesh>; 2]) {
        use crate::appearance::LayerSupport;
        use crate::track_layers::TrackLayers;
        use crate::track_systems::TrackCache;
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut paper_mesh = empty_mesh();
        paper_mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
        );
        paper_mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 3]);
        let paper = PaperMesh(meshes.add(paper_mesh));
        let handles = AppearanceMeshes {
            paper: [meshes.add(empty_mesh()), meshes.add(empty_mesh())],
            figure: [meshes.add(empty_mesh()), meshes.add(empty_mesh())],
        };
        let sides = handles.paper.clone();
        world.insert_resource(meshes);
        world.insert_resource(paper);
        world.insert_resource(handles);
        world.insert_resource(AppearanceStatus::default());
        world.insert_resource(crate::editor_ui::EditorModeRes(false));
        world.insert_resource(RenderAppearance { mode, ..RenderAppearance::default() });
        let mut figure = FinalFigureRes::default();
        figure.drives = true;
        figure.current_hash = Some(7);
        figure.layers = LayerSupport::NeedsBarAtEnd;
        figure.bar = bar;
        world.insert_resource(figure);
        world.insert_resource(TrackCache {
            hash: Some(7),
            layers: TrackLayers { per_triangle: vec![1], counts: vec![4], max, steps },
            layers_done: true,
            ..Default::default()
        });
        (world, sides)
    }

    fn first_side_color(world: &World, side: &Handle<Mesh>) -> Option<[f32; 4]> {
        match world
            .resource::<Assets<Mesh>>()
            .get(side)
            .and_then(|m| m.attribute(Mesh::ATTRIBUTE_COLOR))
        {
            Some(VertexAttributeValues::Float32x4(v)) => v.first().copied(),
            _ => None,
        }
    }

    /// GARANTIZA, con el sistema real: «Número de capas por color» sigue la barra por escalones
    /// (la cuenta del hito anterior entre hitos, la del hito en él) y recolorea al moverla.
    #[test]
    fn capas_por_color_se_recolorea_al_mover_la_barra() {
        use crate::appearance::{layer_color, vertex_color};
        let (mut world, sides) = paper_world(ViewMode::LayerColor, 0.0, steps_1_2_4(), 4);
        for (bar, layers) in [(0.0, 1), (0.2, 1), (0.5, 2), (0.4, 2), (1.0, 4), (0.2, 1)] {
            world.resource_mut::<FinalFigureRes>().bar = bar;
            world.run_system_once(sync_paper_appearance).unwrap();
            assert_eq!(
                first_side_color(&world, &sides[0]),
                Some(vertex_color(layer_color(layers, 4), 1.0)),
                "barra {bar}"
            );
        }
    }

    /// GARANTIZA, con el sistema real: la leyenda publica el máximo de los ESCALONES (no el de la
    /// figura) en los dos modos de capas.
    #[test]
    fn la_leyenda_publica_el_maximo_de_los_escalones() {
        use crate::layer_steps::{LayerStep, LayerSteps};
        for mode in [ViewMode::LayerColor, ViewMode::LayerDensity] {
            let steps = LayerSteps::new(vec![
                LayerStep { u: 0.0, counts: vec![1] },
                LayerStep { u: 1.0, counts: vec![5] },
            ]);
            let (mut world, _) = paper_world(mode, 0.5, steps, 4);
            world.run_system_once(sync_paper_appearance).unwrap();
            assert_eq!(world.resource::<AppearanceStatus>().layer_color_max, Some(5), "{mode:?}");
        }
    }

    /// GARANTIZA, con el sistema real: la opacidad llega al material del papel natural y a los dos
    /// de los lados; solo se toca cuando CAMBIA (con el mismo valor no se reescribe nada); y al
    /// volver al 100 % los tres quedan opacos con alfa 1.
    #[test]
    fn opacity_reaches_all_three_materials_only_when_it_changes_and_restores_at_full() {
        use bevy::color::Alpha;
        let mut world = World::new();
        let mut materials = Assets::<StandardMaterial>::default();
        let natural = materials.add(StandardMaterial::default());
        let toward = materials.add(StandardMaterial::default());
        let away = materials.add(StandardMaterial::default());
        world.insert_resource(materials);
        world.insert_resource(AppearanceMaterials { toward: toward.clone(), away: away.clone() });
        world.insert_resource(RenderAppearance::default());
        world.insert_resource(AppearanceStatus::default());
        world.spawn((PaperSurface, MeshMaterial3d(natural.clone())));
        let alphas = |w: &World| {
            let m = w.resource::<Assets<StandardMaterial>>();
            [&natural, &toward, &away].map(|h| {
                let mat = m.get(h).unwrap();
                (mat.base_color.alpha(), mat.alpha_mode)
            })
        };

        world.run_system_once(apply_paper_opacity).unwrap();
        assert_eq!(alphas(&world), [(1.0, AlphaMode::Opaque); 3], "al 100 % nada cambia");

        world.resource_mut::<RenderAppearance>().paper_opacity = 0.4;
        world.run_system_once(apply_paper_opacity).unwrap();
        for (alpha, mode) in alphas(&world) {
            assert!((alpha - 0.4).abs() < 1e-6);
            assert_eq!(mode, AlphaMode::Blend);
        }

        // Con el mismo valor no se vuelve a escribir: un valor puesto a mano sobrevive.
        world
            .resource_mut::<Assets<StandardMaterial>>()
            .get_mut(&natural)
            .unwrap()
            .base_color
            .set_alpha(0.9);
        world.run_system_once(apply_paper_opacity).unwrap();
        assert!((alphas(&world)[0].0 - 0.9).abs() < 1e-6, "sin cambios no se toca");

        world.resource_mut::<RenderAppearance>().paper_opacity = 1.0;
        world.run_system_once(apply_paper_opacity).unwrap();
        assert_eq!(
            alphas(&world),
            [(1.0, AlphaMode::Opaque); 3],
            "de vuelta al material de siempre"
        );
    }

    /// GARANTIZA: escribir atributos e índices en una malla REUSA sus búferes (nada de reservar
    /// memoria por fotograma al mover la barra), inserta si faltan y reemplaza si cambia el largo.
    #[test]
    fn mesh_writers_reuse_the_buffers() {
        let mut mesh = empty_mesh();
        let ptr3 = |m: &Mesh| match m.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(v)) => (v.as_ptr() as usize, v.len()),
            _ => (0, 0),
        };
        let a = [[1.0, 2.0, 3.0]; 6];
        set_float3(&mut mesh, Mesh::ATTRIBUTE_POSITION, &a);
        let (p0, n0) = ptr3(&mesh);
        assert_eq!(n0, 6);
        let b = [[4.0, 5.0, 6.0]; 6];
        set_float3(&mut mesh, Mesh::ATTRIBUTE_POSITION, &b);
        assert_eq!(ptr3(&mesh), (p0, 6), "mismo búfer");
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(v)) => assert_eq!(v[0], [4.0, 5.0, 6.0]),
            _ => panic!("sin atributo"),
        }
        set_float3(&mut mesh, Mesh::ATTRIBUTE_POSITION, &b[..3]);
        assert_eq!(ptr3(&mesh).1, 3, "cambia el largo");

        set_float4(&mut mesh, Mesh::ATTRIBUTE_COLOR, &[[0.5; 4]; 3]);
        set_float4(&mut mesh, Mesh::ATTRIBUTE_COLOR, &[[0.25; 4]; 3]);
        match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
            Some(VertexAttributeValues::Float32x4(v)) => assert_eq!(v, &vec![[0.25; 4]; 3]),
            _ => panic!("sin colores"),
        }

        set_sequential_indices(&mut mesh, 3);
        let idx = |m: &Mesh| match m.indices() {
            Some(Indices::U32(v)) => (v.as_ptr() as usize, v.clone()),
            _ => (0, vec![]),
        };
        let (i0, v0) = idx(&mesh);
        assert_eq!(v0, vec![0, 1, 2]);
        set_sequential_indices(&mut mesh, 3);
        assert_eq!(idx(&mesh).0, i0, "mismo largo: no se reescribe");
        set_sequential_indices(&mut mesh, 6);
        assert_eq!(idx(&mesh).1, vec![0, 1, 2, 3, 4, 5]);
    }

    /// GARANTIZA, con el sistema real: la textura de grano se pone SOLO con el modo natural a la
    /// vista y «Textura de papel» activada; en un modo de colores (o desactivada) se quita, y no
    /// se reescribe el material si la decisión no cambia.
    #[test]
    fn the_grain_texture_is_only_on_the_natural_material_with_the_option_on() {
        let mut world = World::new();
        let mut materials = Assets::<StandardMaterial>::default();
        let natural = materials.add(StandardMaterial::default());
        world.insert_resource(materials);
        let mut images = Assets::<Image>::default();
        let grain = images.add(crate::paper_grain::paper_grain_image());
        world.insert_resource(images);
        world.insert_resource(PaperGrain(grain.clone()));
        world.insert_resource(RenderAppearance::default());
        world.insert_resource(FinalFigureRes::default());
        world.insert_resource(AppearanceStatus::default());
        world.spawn((PaperSurface, MeshMaterial3d(natural.clone())));
        let texture = |w: &World| {
            w.resource::<Assets<StandardMaterial>>()
                .get(&natural)
                .unwrap()
                .base_color_texture
                .clone()
        };

        world.run_system_once(apply_paper_texture).unwrap();
        assert_eq!(texture(&world), Some(grain.clone()), "natural + opcion activa por defecto");

        world.resource_mut::<RenderAppearance>().mode = ViewMode::FrontBack;
        world.run_system_once(apply_paper_texture).unwrap();
        assert_eq!(texture(&world), None, "un modo de colores no lleva textura");

        world.resource_mut::<RenderAppearance>().mode = ViewMode::Natural;
        world.resource_mut::<RenderAppearance>().paper_texture = false;
        world.run_system_once(apply_paper_texture).unwrap();
        assert_eq!(texture(&world), None, "desactivada");

        // Un modo que cae a natural por no estar disponible SÍ lleva textura (se ve natural).
        world.resource_mut::<RenderAppearance>().paper_texture = true;
        world.resource_mut::<RenderAppearance>().mode = ViewMode::LayerColor;
        world.run_system_once(apply_paper_texture).unwrap();
        assert_eq!(texture(&world), Some(grain.clone()), "sin pista el modo cae a natural");

        // Misma decision: no se reescribe (un valor puesto a mano sobrevive).
        world
            .resource_mut::<Assets<StandardMaterial>>()
            .get_mut(&natural)
            .unwrap()
            .base_color_texture = None;
        world.run_system_once(apply_paper_texture).unwrap();
        assert_eq!(texture(&world), None, "sin cambios no se toca");
    }

    /// GARANTIZA: el mapa de tonos solo se quita mientras un modo propio está a la vista.
    #[test]
    fn tonemapping_is_off_only_while_an_own_mode_is_shown() {
        let mut world = World::new();
        world.insert_resource(crate::editor_ui::EditorModeRes(false));
        world.insert_resource(FinalFigureRes::default());
        world.insert_resource(RenderAppearance::default());
        let cam = world.spawn((Camera3d::default(), Tonemapping::TonyMcMapface)).id();
        world.run_system_once(apply_tonemapping).unwrap();
        assert_eq!(*world.get::<Tonemapping>(cam).unwrap(), Tonemapping::TonyMcMapface);
        world.resource_mut::<RenderAppearance>().mode = ViewMode::FaceOrientation;
        world.run_system_once(apply_tonemapping).unwrap();
        assert_eq!(*world.get::<Tonemapping>(cam).unwrap(), Tonemapping::None);
        world.insert_resource(crate::editor_ui::EditorModeRes(true));
        world.run_system_once(apply_tonemapping).unwrap();
        assert_eq!(
            *world.get::<Tonemapping>(cam).unwrap(),
            Tonemapping::TonyMcMapface,
            "2D intacto"
        );
    }
}
