//! Los sistemas de Bevy de la PISTA de plegado (cambio `estado-plano-con-capas`, lote «barra»):
//! adoptar la pista en la barra, pintarla en la malla del papel y marcar en rojo el traspaso.
//!
//! La pista NO es otra superficie: escribe en la MISMA malla del papel que el plegado de siempre
//! (`PaperMesh`), igual que la física, y mientras gobierna ([`FinalFigureRes::drives`]) el
//! plegado de siempre calla (`sync_paper_mesh`, `sync_physics_mesh`). Así el papel es uno solo y
//! los modos de apariencia (anverso/reverso, orientación) funcionan en todo el recorrido.
//!
//! Nada de aquí pide `ResMut` del documento ni de la sesión: el visor no marca nada como
//! modificado.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::fold_track::FoldTrack;

use crate::app::{
    crease_line, FoldAnimationRes, FoldModelRes, PaperMesh, PhysicsSessionRes, ViewTransitionRes,
};
use crate::appearance::RenderAppearance;
use crate::appearance_render::{set_float3, set_sequential_indices, side_visibility, FigureSide};
use crate::editor_ui::{EditorDocumentRes, EditorModeRes};
use crate::final_figure::{layer_support, FigureState, FinalFigureRes};
use crate::fold_model::{crease_base_color, fill_smooth_shaded, MeshBuffers};
use crate::track_layers::TrackLayers;
use crate::track_view::{self, Adoption};
use figure_protocol::FigureMesh;

/// Cuánto se separan, a cada lado del papel, los triángulos rojos del traspaso (fracción de la
/// diagonal del papel).
const PENETRATION_LIFT_RATIO: f32 = 0.002;

/// La entidad que pinta en rojo los triángulos que se atraviesan.
#[derive(Component)]
pub struct PenetrationOverlay;

/// Malla de la entidad [`PenetrationOverlay`].
#[derive(Resource)]
pub struct PenetrationMeshRes(pub Handle<Mesh>);

/// ¿La pista gobierna el papel del 3D ahora? Solo con una pista recorrible (completa o el tramo
/// parcial de una etapa que no salió) del patrón de ahora, en la vista 3D y ya asentada (durante
/// la transición 2D↔3D manda el plegado de siempre, que es el que sabe mezclarse con el patrón
/// plano).
///
/// `shows_document` es `false` cuando lo que se ve es un modelo AJENO al documento (un preset, un
/// candidato, la IA): la pista es del documento y taparía lo que se ve.
pub fn drives_paper(
    figure: &FinalFigureRes,
    in_editor_2d: bool,
    settled_3d: bool,
    shows_document: bool,
) -> bool {
    !in_editor_2d && settled_3d && shows_document && figure.playable_track().is_some()
}

/// ¿Se pinta el rojo del traspaso? Con algo que se atraviesa en el fotograma que se ve Y la
/// casilla «Resaltar los cruces» activada.
pub fn overlay_visible(penetrating: usize, mark_penetration: bool) -> bool {
    penetrating > 0 && mark_penetration
}

/// Adopta la pista en la barra la primera vez que hay una completa para este patrón: la barra
/// CONSERVA su valor ([`track_view::adoption`]). Devuelve la adopción hecha, si la hubo.
pub fn adopt(
    figure: &mut FinalFigureRes,
    engine_fraction: f64,
    engine_playing: bool,
) -> Option<Adoption> {
    let hash = figure.current_hash?;
    if figure.playable_track().is_none() || figure.adopted == Some(hash) {
        return None;
    }
    let adoption = track_view::adoption(engine_fraction, engine_playing);
    figure.adopted = Some(hash);
    figure.bar = adoption.bar;
    Some(adoption)
}

/// Triángulos rojos del traspaso: cada uno de `tris` (índices de la malla) dos veces, subido
/// `lift` por cada lado de su normal (una copia con el devanado invertido), para que se vean
/// desde los dos lados del papel y no peleen en profundidad con él.
pub fn penetration_buffers(tris: &[[usize; 3]], positions: &[Vec3], lift: f32) -> MeshBuffers {
    let mut out = MeshBuffers {
        positions: Vec::with_capacity(tris.len() * 6),
        normals: Vec::with_capacity(tris.len() * 6),
        indices: Vec::with_capacity(tris.len() * 6),
    };
    for tri in tris {
        let [a, b, c] = tri.map(|i| positions[i]);
        let n = (b - a).cross(c - a).normalize_or_zero();
        for (sign, corners) in [(1.0, [a, b, c]), (-1.0, [a, c, b])] {
            for p in corners {
                out.indices.push(out.positions.len() as u32);
                out.positions.push((p + n * (sign * lift)).to_array());
                out.normals.push((n * sign).to_array());
            }
        }
    }
    out
}

/// Arranque: la entidad (oculta) y su material rojo sin iluminación.
pub fn setup_track_view(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let handle =
        meshes.add(Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()));
    commands.spawn((
        PenetrationOverlay,
        Mesh3d(handle.clone()),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.92, 0.12, 0.10),
            unlit: true,
            cull_mode: None,
            double_sided: true,
            ..default()
        })),
        Visibility::Hidden,
    ));
    commands.insert_resource(PenetrationMeshRes(handle));
}

/// Sistema: la primera vez que hay pista completa para el patrón, la barra la adopta (y la
/// reproducción que hubiera pasa a ella). Después del sondeo del cálculo y antes de pintar.
pub fn adopt_track_bar(
    mut figure: ResMut<FinalFigureRes>,
    model: Res<FoldModelRes>,
    mut physics: ResMut<PhysicsSessionRes>,
    mut anim: ResMut<FoldAnimationRes>,
) {
    // Sin pista nueva que adoptar no se pide acceso mutable: la barra no se marca cada fotograma.
    if figure.playable_track().is_none() || figure.adopted == figure.current_hash {
        return;
    }
    let (fraction, physics_playing) = match physics.0.as_ref() {
        Some(view) => (view.session.fold_progress, view.session.is_animating()),
        None => (model.0.fraction(), false),
    };
    let playing = physics_playing || anim.0.is_playing();
    if let Some(adoption) = adopt(&mut figure, fraction, playing) {
        anim.0.seek(adoption.bar);
        if adoption.play {
            anim.0.play();
        }
        if let Some(view) = physics.0.as_mut() {
            view.session.set_animating(false);
        }
    }
}

/// Lo que NO cambia mientras se mueve la barra, calculado UNA vez por pista: los triángulos como
/// índices, los pliegues del documento sobre la malla de la pista y las posiciones del fotograma
/// mostrado (un solo búfer reusado, sin reservar memoria por fotograma).
#[derive(Resource, Default)]
pub struct TrackCache {
    /// Huella del patrón al que pertenece (`None` = vacío).
    pub hash: Option<u64>,
    /// La pista de ese patrón de la que sale ([`FinalFigureRes::revision`]).
    pub revision: u64,
    pub triangles: Vec<[usize; 3]>,
    pub creases: Vec<track_view::CreaseEdge>,
    /// Un triángulo de la malla por cada tramo de `creases` (su hoja: de él sale el lado del
    /// anverso en que se dibuja la línea). `NO_TRIANGLE` si no hay.
    pub edge_tris: Vec<u32>,
    /// Cuánto se levantan las líneas sobre su hoja (una fracción del grosor del papel; ver
    /// [`crate::pattern_lines`]).
    pub line_lift: f32,
    /// Los tramos ya levantados del fotograma que se ve. Los reescribe [`TrackCache::refresh_lines`]
    /// SOLO cuando cambia el fotograma; los fotogramas quietos solo los dibujan.
    pub lines: Vec<(CreaseAssignment, Vec3, Vec3)>,
    /// Datos de capas de cada triángulo (modos «Número de capas por color» y «Densidad»). NO los
    /// calcula `build`: son trabajo opcional que se hace bajo demanda y en segundo plano
    /// ([`crate::layers_job`]); vacío mientras `layers_done` sea falso.
    pub layers: TrackLayers,
    /// ¿Ya están calculados los datos de capas de ESTA pista?
    pub layers_done: bool,
    /// Coordenadas de textura (papel sin plegar), tres por triángulo; no cambian con la barra.
    pub uvs: Vec<[f32; 2]>,
    /// Posiciones de render del fotograma que se ve (las escribe `sync_track_view`).
    pub positions: Vec<Vec3>,
    /// Búferes de trabajo del sombreado plano (se reusan en cada fotograma).
    pub(crate) scratch_positions: Vec<[f32; 3]>,
    pub(crate) scratch_normals: Vec<[f32; 3]>,
    /// Grupos de SUAVIZADO del papel (aristas duras solo en los pliegues reales del patrón: ver
    /// [`crate::fold_model::smooth_groups`]); vacíos sin patrón (sombreado plano).
    pub smooth: crate::fold_model::SmoothGroups,
    /// Búfer de trabajo del sombreado suave (se reusa en cada fotograma).
    pub(crate) scratch_acc: Vec<Vec3>,
}

impl TrackCache {
    /// Lo derivado de `track`; `cp` es el patrón del documento (sin él no hay pliegues que
    /// dibujar, pero el papel se pinta igual) y `figure` la figura certificada (de ella sale el
    /// grosor del papel). NO calcula las capas: son trabajo bajo demanda ([`crate::layers_job`]).
    pub fn build(
        hash: u64,
        track: &FoldTrack,
        cp: Option<&CreasePattern>,
        figure: Option<&FigureMesh>,
    ) -> TrackCache {
        let triangles = track_view::triangle_indices(track);
        let creases: Vec<_> = cp.map(|cp| track_view::crease_edges(track, cp)).unwrap_or_default();
        // El grosor del papel: el de la figura certificada si está; si no, el del patrón (la
        // misma fórmula del motor). Sin patrón no hay líneas que levantar.
        // Aristas duras del sombreado: los pliegues que se pliegan o cortan (no los bordes, de un
        // solo triángulo, ni las auxiliares). Sin patrón no se sabe dónde están: sombreado plano.
        let smooth = match cp {
            Some(_) => {
                let hard: Vec<(usize, usize)> = creases
                    .iter()
                    .filter(|e| e.assignment != CreaseAssignment::Border)
                    .map(|e| (e.a as usize, e.b as usize))
                    .collect();
                crate::fold_model::smooth_groups(&triangles, &hard)
            }
            None => crate::fold_model::SmoothGroups::default(),
        };
        let thickness = match (figure, cp) {
            (Some(mesh), _) => mesh.thickness,
            (None, Some(cp)) => engine::flat_figure::paper_thickness(cp),
            (None, None) => 0.0,
        };
        TrackCache {
            hash: Some(hash),
            revision: 0,
            uvs: crate::paper_grain::grain_uvs(track, &triangles),
            edge_tris: crate::pattern_lines::edge_triangles(&triangles, &creases),
            line_lift: crate::pattern_lines::lift_distance(thickness),
            lines: Vec::with_capacity(creases.len()),
            triangles,
            creases,
            layers: TrackLayers::default(),
            layers_done: false,
            positions: Vec::with_capacity(track.node_count()),
            scratch_positions: Vec::new(),
            scratch_normals: Vec::new(),
            smooth,
            scratch_acc: Vec::new(),
        }
    }

    /// Rehace [`TrackCache::lines`] para el fotograma que se ve: los extremos (posición de
    /// render) de cada tramo de pliegue con su asignación, levantados `line_lift` por el lado del
    /// ANVERSO de su triángulo (ver [`crate::pattern_lines`]). Salta los tramos con un nodo fuera
    /// de rango (caché de otra pista); sin triángulo conocido el tramo va sin levantar. Reusa el
    /// búfer: coste de un producto vectorial por tramo, y solo al cambiar el fotograma.
    pub fn refresh_lines(&mut self) {
        self.lines.clear();
        for (i, e) in self.creases.iter().enumerate() {
            let (Some(&a), Some(&b)) =
                (self.positions.get(e.a as usize), self.positions.get(e.b as usize))
            else {
                continue;
            };
            let normal = self
                .edge_tris
                .get(i)
                .and_then(|&t| self.triangles.get(t as usize))
                .and_then(|tri| {
                    let [p, q, r] = tri.map(|n| self.positions.get(n).copied());
                    Some(crate::pattern_lines::front_normal(p?, q?, r?))
                })
                .unwrap_or(Vec3::ZERO);
            let (a, b) = crate::pattern_lines::lifted(a, b, normal, self.line_lift);
            self.lines.push((e.assignment, a, b));
        }
    }
}

/// Sistema: construye la [`TrackCache`] la primera vez que hay pista completa para el patrón de
/// ahora. Antes de `sync_track_view`. Lee el documento sin marcarlo.
pub fn build_track_cache(
    figure: Res<FinalFigureRes>,
    document: Res<EditorDocumentRes>,
    mut cache: ResMut<TrackCache>,
) {
    let Some((track, _)) = figure.playable_track() else { return };
    let Some(hash) = figure.current_hash else { return };
    if cache.hash == Some(hash) && cache.revision == figure.revision {
        return;
    }
    let cp = document.0.to_crease_pattern().ok();
    // Del grosor de la figura certificada salen las líneas levantadas; las capas NO se calculan
    // aquí (`layers_job`): la barra no espera por ellas.
    let mesh = match &figure.state {
        FigureState::Ready { hash: h, mesh } if *h == hash && !figure.is_partial() => Some(mesh),
        _ => None,
    };
    *cache = TrackCache::build(hash, track, cp.as_ref(), mesh.map(|m| &**m));
    cache.revision = figure.revision;
}

/// Sistema: los pliegues (montaña continua, valle discontinuo) sobre el papel del fotograma que
/// se ve, con los mismos colores y trazos que en el plegado de siempre, pero finos
/// ([`crate::pattern_lines::PATTERN_LINE_WIDTH`]) y solo en el ANVERSO, con prueba de profundidad
/// real: las tapa cualquier hoja que tengan delante. Después de `sync_track_view`. Con la pista
/// al mando el overlay de siempre calla (`draw_overlay`). Solo envía a la GPU lo ya calculado
/// (`TrackCache::lines`): no mira la cámara ni calcula nada por fotograma.
pub fn draw_track_creases(
    figure: Res<FinalFigureRes>,
    cache: Res<TrackCache>,
    mut gizmos: Gizmos<crate::pattern_lines::PatternGizmos>,
) {
    if !figure.drives || cache.hash != figure.current_hash {
        return;
    }
    for &(assignment, a, b) in &cache.lines {
        let Some(base) = crease_base_color(assignment) else { continue };
        crease_line(&mut gizmos, assignment, a, b, Color::srgb(base[0], base[1], base[2]));
    }
}

/// Qué se pintó la última vez (para no reconstruir si nada cambió).
#[derive(Default, PartialEq)]
pub struct PaintKey {
    hash: u64,
    revision: u64,
    bar: u64,
    /// La casilla «Resaltar los cruces»: al cambiarla se vuelve a decidir qué se marca.
    mark: bool,
}

/// Sistema: con la pista al mando, vuelca el fotograma de la barra en la malla del papel y marca
/// en rojo el traspaso; al soltar el mando, devuelve el papel al plegado de siempre.
#[allow(clippy::too_many_arguments)]
pub fn sync_track_view(
    mode: Res<EditorModeRes>,
    transition: Res<ViewTransitionRes>,
    paper: Res<PaperMesh>,
    overlay: Res<PenetrationMeshRes>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut model: ResMut<FoldModelRes>,
    mut figure: ResMut<FinalFigureRes>,
    mut overlays: Query<&mut Visibility, (With<PenetrationOverlay>, Without<FigureSide>)>,
    mut sides: Query<&mut Visibility, (With<FigureSide>, Without<PenetrationOverlay>)>,
    appearance: Res<RenderAppearance>,
    mut cache: ResMut<TrackCache>,
    mut painted: Local<Option<PaintKey>>,
    built: Res<crate::build_task::Built3dRes>,
) {
    let drives =
        drives_paper(&figure, mode.0, transition.0.is_settled_3d(), built.shows_document());
    if figure.drives != drives {
        figure.drives = drives;
        *painted = None;
        if !drives {
            // El modelo rígido solo reescribe la malla si cambió: se le hace saber que la
            // malla ya no es suya.
            model.set_changed();
            // Y se retiran las coordenadas de textura de la pista: el modelo rígido y la física
            // escriben otra cantidad de vértices, y unas UV de más largo distinto invalidarían
            // la malla.
            if let Some(mesh) = meshes.get_mut(&paper.0) {
                if mesh.attribute(Mesh::ATTRIBUTE_UV_0).is_some() {
                    mesh.remove_attribute(Mesh::ATTRIBUTE_UV_0);
                }
            }
        }
    }
    // Modos de capas: la figura certificada sustituye al papel solo con la barra al 100 %. Si el
    // modo elegido espera datos de capas que aún se calculan (`layers_job`), el papel se ve en
    // modo básico entretanto: la barra nunca espera por ellos.
    let pending = appearance.mode.needs_track_layers()
        && !(cache.hash == figure.current_hash && cache.layers_done);
    // La pista con escalones: la completa o una parcial por etapas (cada hito da una cuenta).
    let mut layers = layer_support(drives && figure.layered_track().is_some(), figure.bar, pending);
    // «Transparencia» solo sabe pintar la figura certificada, que exige pista completa.
    if appearance.mode.needs_figure()
        && !appearance.mode.needs_track_layers()
        && figure.complete_track().is_none()
    {
        layers = crate::appearance::LayerSupport::NeedsCompleteFold;
    }
    if figure.layers != layers {
        figure.layers = layers;
    }
    let displayed = appearance.mode.needs_figure() && figure.layers_figure().is_some();
    if figure.displayed != displayed {
        figure.displayed = displayed;
    }
    let (_, own) = side_visibility(displayed, appearance.effective_mode(figure.layers));
    for mut visibility in &mut sides {
        if *visibility != own {
            *visibility = own;
        }
    }
    let hide =
        |overlays: &mut Query<&mut Visibility, (With<PenetrationOverlay>, Without<FigureSide>)>| {
            for mut visibility in overlays {
                if *visibility != Visibility::Hidden {
                    *visibility = Visibility::Hidden;
                }
            }
        };
    let Some((track, pose)) = figure.playable_track().filter(|_| drives) else {
        hide(&mut overlays);
        if figure.penetrating != 0 {
            figure.penetrating = 0;
        }
        return;
    };
    let (track, pose, bar) = (track.clone(), *pose, figure.bar);
    let hash = figure.current_hash.unwrap_or_default();
    let revision = figure.revision;
    let key = PaintKey { hash, revision, bar: bar.to_bits(), mark: figure.mark_penetration };
    if painted.as_ref() != Some(&key) {
        // Otro patrón con igual número de vértices tendría UV de la misma longitud pero ajenas.
        let new_pattern = painted.as_ref().map(|k| (k.hash, k.revision)) != Some((hash, revision));
        *painted = Some(key);
        // Los triángulos no cambian con la barra: se calculan una vez por pista (`build_track_cache`).
        if cache.hash != Some(hash) || cache.revision != revision {
            *cache = TrackCache::build(hash, &track, None, None);
            cache.revision = revision;
        }
        let cache = &mut *cache;
        if !track_view::frame_positions_into(&track, &pose, bar, &mut cache.positions) {
            return;
        }
        // Posiciones y normales por fotograma, en búferes que se reusan; los índices
        // (0..3n) y las UV no dependen de la barra y solo se escriben si faltan.
        // Normales suavizadas dentro de cada cara del patrón (duras solo en los pliegues reales):
        // la malla de la pista tiene aristas que no son pliegue y el sombreado plano las dibujaba
        fill_smooth_shaded(
            &cache.triangles,
            &cache.positions,
            &cache.smooth,
            &mut cache.scratch_acc,
            &mut cache.scratch_positions,
            &mut cache.scratch_normals,
        );
        // Las líneas del patrón del fotograma nuevo (levantadas sobre su hoja), una vez por cambio.
        cache.refresh_lines();
        if let Some(mesh) = meshes.get_mut(&paper.0) {
            set_float3(mesh, Mesh::ATTRIBUTE_POSITION, &cache.scratch_positions);
            set_float3(mesh, Mesh::ATTRIBUTE_NORMAL, &cache.scratch_normals);
            set_sequential_indices(mesh, cache.scratch_positions.len());
            if new_pattern
                || mesh.attribute(Mesh::ATTRIBUTE_UV_0).map(|a| a.len()) != Some(cache.uvs.len())
            {
                mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, cache.uvs.clone());
            }
        }
        // El traspaso: casi siempre no hay ninguno, y entonces no se toca la malla roja.
        // fuera de los tramos aproximados (ya avisados): ver `track_view::marked_at`
        // Por defecto NO se marca nada (la marca es de diagnóstico): ni se consulta el traspaso.
        let hit_ids: &[u32] =
            if figure.mark_penetration { track_view::marked_at(&track, bar) } else { &[] };
        if !(hit_ids.is_empty() && figure.penetrating == 0 && !new_pattern) {
            let hit: Vec<[usize; 3]> =
                hit_ids.iter().filter_map(|&t| cache.triangles.get(t as usize).copied()).collect();
            let lift = PENETRATION_LIFT_RATIO * track.diagonal as f32;
            let red = penetration_buffers(&hit, &cache.positions, lift);
            if let Some(mesh) = meshes.get_mut(&overlay.0) {
                mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, red.positions);
                mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, red.normals);
                mesh.insert_indices(Indices::U32(red.indices));
            }
            if figure.penetrating != hit.len() {
                figure.penetrating = hit.len();
            }
        }
    }
    let target = if overlay_visible(figure.penetrating, figure.mark_penetration) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut visibility in &mut overlays {
        if *visibility != target {
            *visibility = target;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::final_figure::TrackState;
    use crate::track_view::TrackPose;
    use engine::fold_track::{FoldTrack, TrackStatus};
    use std::sync::Arc;

    fn one_frame_track() -> FoldTrack {
        FoldTrack {
            status: TrackStatus::Complete,
            metrics: Default::default(),
            diagonal: 1.0,
            paper: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            triangles: vec![[0, 1, 2]],
            tri_face: vec![0],
            frames: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            fold_t: vec![1.0],
            arc: vec![1.0],
            pen_offsets: vec![],
            pen_tris: vec![],
        }
    }

    fn with_track(hash: u64) -> FinalFigureRes {
        let track = one_frame_track();
        let pose = TrackPose::of(&track).unwrap();
        let mut figure = FinalFigureRes::default();
        figure.track = TrackState::Complete { hash, track: Arc::new(track), pose, approx: None };
        figure.current_hash = Some(hash);
        figure
    }

    // ------------------------------------------------------------ quién gobierna

    /// GARANTIZA: la pista gobierna solo con una pista completa DEL PATRÓN DE AHORA, en 3D y ya
    /// asentado; en el 2D, en una transición o con el patrón cambiado manda el plegado de siempre.
    #[test]
    fn the_track_drives_only_when_complete_current_3d_and_settled() {
        let mut figure = with_track(7);
        assert!(drives_paper(&figure, false, true, true));
        assert!(!drives_paper(&figure, true, true, true), "editor 2D");
        assert!(!drives_paper(&figure, false, false, true), "transicion en curso");
        assert!(!drives_paper(&figure, false, true, false), "se ve un modelo ajeno: no lo tapa");
        figure.current_hash = Some(8);
        assert!(!drives_paper(&figure, false, true, true), "patron cambiado");
        let mut approx = FinalFigureRes::default();
        approx.current_hash = Some(7);
        assert!(!drives_paper(&approx, false, true, true), "sin pista");
    }

    /// La Miura 4x4 plegada solo hasta su hito de 12 pliegues: 3 etapas SIMPLES forzadas con
    /// `StageMode::Always` (~0,1 s). Devuelve el patrón del documento, la pista por etapas y la
    /// figura certificada.
    fn staged_miura() -> (engine::cp::CreasePattern, FoldTrack, FigureMesh) {
        use engine::flat_figure::{
            FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus,
        };
        use engine::flat_milestones::{MilestoneJob, MilestoneParams, MilestoneStep};
        use engine::fold_track::{FoldTrackParams, StageMode};
        use figure_protocol::{
            run_job_and_track, FigureRequest, FigureVerdict, TrackRequest, PROTOCOL,
        };
        let base = editor_core::generators::miura(4, 4, 0.9, 0.6, 0.5)
            .unwrap()
            .to_crease_pattern()
            .unwrap();
        let mut job = FinalFigureJob::new(&base, FinalFigureParams::default());
        while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
        let (convex, fig) = match (job.convex_input().cloned(), job.into_outcome()) {
            (Some(c), Some(FinalFigureOutcome::Figure(f))) => (c, *f),
            _ => panic!("la Miura tiene figura"),
        };
        let mut chain = MilestoneJob::new(&convex, &fig, MilestoneParams::default()).unwrap();
        while let MilestoneStep::Running { .. } = chain.step(u64::MAX) {}
        let chain = chain.into_outcome().unwrap();
        let mut cp = base.clone();
        for (c, a) in cp.creases.iter_mut().zip(&chain.milestones[3].assignment) {
            c.assignment = *a;
            c.target_fold_angle = match a {
                CreaseAssignment::Mountain => -std::f64::consts::PI,
                CreaseAssignment::Valley => std::f64::consts::PI,
                _ => 0.0,
            };
        }
        let req = TrackRequest {
            figure: FigureRequest {
                protocol: PROTOCOL,
                job: 1,
                cp: cp.clone(),
                work_cap: None,
                thickness: None,
            },
            track: FoldTrackParams { staged: StageMode::Always, ..FoldTrackParams::default() },
        };
        let mut mesh = None;
        let out = run_job_and_track(
            &req,
            |report| {
                if let FigureVerdict::Figure(m) = &report.verdict {
                    mesh = Some((**m).clone());
                }
            },
            |_| {},
            || true,
        )
        .expect("sin cancelar");
        (cp, out.track.expect("hay pista"), mesh.expect("hay figura"))
    }

    /// GARANTIZA (punto 6): una pista de VARIAS etapas (misma forma de `FoldTrack`) funciona con
    /// todo lo que cuelga de la pista: el caché (triángulos, pliegues del documento sobre la
    /// pista, UV de la textura, capas por color), los fotogramas de la barra y el rojo del
    /// traspaso; y sus marcas de etapa caen EXACTAMENTE en el fotograma del hito.
    #[test]
    fn a_staged_track_works_with_every_view_mode() {
        use crate::track_stages::milestone_marks;
        let (cp, track, mesh) = staged_miura();
        assert_eq!(track.status, TrackStatus::Complete);
        assert_eq!(track.metrics.stages, 3, "pista de tres etapas");
        let pose = TrackPose::of(&track).expect("pista con fotogramas");
        let cache = TrackCache::build(1, &track, Some(&cp), Some(&mesh));
        // aspecto «natural» + pliegues: triángulos, pliegues del documento y UV de textura
        assert_eq!(cache.triangles.len(), track.triangles.len());
        assert_eq!(cache.uvs.len(), 3 * track.triangles.len(), "textura: 3 UV por triángulo");
        assert!(!cache.creases.is_empty(), "las líneas de pliegue caen sobre la pista");
        // las capas NO se calculan al construir la caché: son trabajo bajo demanda (`layers_job`)
        assert!(cache.layers.per_triangle.is_empty() && !cache.layers_done);
        let on_demand = crate::track_layers::track_layers(&track, &pose, &mesh);
        assert_eq!(on_demand.per_triangle.len(), track.triangles.len());
        assert!(on_demand.max >= 1);
        // la barra: en cualquier punto hay una posición por nodo; al 100 % es la figura exacta
        for u in [0.0, 0.37, 1.0] {
            let shown = track_view::frame_positions(&track, &pose, u).expect("fotograma");
            assert_eq!(shown.len(), track.node_count());
        }
        assert_eq!(track_view::penetrating_at(&track, 1.0).len(), 0, "al 100 % nunca hay rojo");
        // las marcas de etapa: crecientes, dos interiores, y en ellas la barra enseña el hito
        let marks = milestone_marks(&track);
        assert_eq!(marks.len(), 4, "papel, dos hitos intermedios y la figura");
        assert!(marks.windows(2).all(|w| w[0].u < w[1].u), "{marks:?}");
        assert_eq!(marks.iter().filter(|m| m.is_interior()).count(), 2);
        for (mark, ms) in marks.iter().zip(&track.metrics.milestones) {
            let at_mark = track_view::frame_positions(&track, &pose, mark.u).unwrap();
            let at_frame = track.frame(ms.frame as usize);
            for (i, p) in at_mark.iter().enumerate() {
                let expect = pose.render([
                    f64::from(at_frame[3 * i]),
                    f64::from(at_frame[3 * i + 1]),
                    f64::from(at_frame[3 * i + 2]),
                ]);
                assert!((*p - expect).length() < 1e-4, "hito {}", mark.index);
            }
        }
    }

    /// GARANTIZA: el tramo parcial de una etapa que no salió TAMBIÉN gobierna el papel (la barra
    /// lo recorre), pero no habilita los modos de capas (no es la figura completa).
    #[test]
    fn a_partial_track_also_drives_the_paper_but_not_the_layer_modes() {
        let track = one_frame_track();
        let mut figure = FinalFigureRes::default();
        figure.track = TrackState::Partial {
            hash: 7,
            pose: TrackPose::identity(),
            track: Arc::new(track),
            why: crate::final_figure::Approximation { summary: "s".into(), items: vec![] },
        };
        figure.current_hash = Some(7);
        assert!(drives_paper(&figure, false, true, true));
        assert!(!drives_paper(&figure, true, true, true), "en el editor 2D no");
        assert!(figure.complete_track().is_none());
        assert_eq!(
            layer_support(figure.complete_track().is_some(), 1.0, false),
            crate::appearance::LayerSupport::NeedsCompleteFold
        );
        // y la barra la adopta como a cualquier pista recorrible
        assert!(adopt(&mut figure, 0.3, false).is_some());
    }

    /// GARANTIZA: el rojo del traspaso se pinta solo con algo que se atraviesa Y la casilla
    /// «Resaltar los cruces» activada.
    #[test]
    fn the_red_shows_only_with_penetration_and_the_checkbox_on() {
        assert!(overlay_visible(3, true));
        assert!(!overlay_visible(3, false), "casilla apagada");
        assert!(!overlay_visible(0, true), "nada que marcar");
        assert!(!overlay_visible(0, false));
    }

    // ------------------------------------------------------------ adoptar

    /// GARANTIZA: al llegar la pista la barra la ADOPTA una sola vez por patrón y conserva el
    /// valor (y la reproducción) que marcaba el plegado de siempre; sin pista no adopta.
    #[test]
    fn the_bar_adopts_the_track_once_keeping_its_value() {
        let mut none = FinalFigureRes::default();
        none.current_hash = Some(7);
        assert_eq!(adopt(&mut none, 0.4, false), None, "sin pista");
        let mut figure = with_track(7);
        let a = adopt(&mut figure, 0.4, true).expect("adopta");
        assert_eq!(a, Adoption { bar: 0.4, play: true });
        assert_eq!(figure.bar, 0.4);
        assert_eq!(figure.adopted, Some(7));
        figure.bar = 0.9; // el usuario mueve la barra
        assert_eq!(adopt(&mut figure, 0.4, false), None, "una vez por patron");
        assert_eq!(figure.bar, 0.9, "no pisa lo que el usuario hizo");
        figure.track = with_track(8).track.clone();
        figure.current_hash = Some(8);
        assert!(adopt(&mut figure, 0.1, false).is_some(), "otro patron: adopta de nuevo");
        assert_eq!(figure.bar, 0.1);
    }

    // ------------------------------------------------------------ el rojo

    /// GARANTIZA: cada triángulo del traspaso sale dos veces (una a cada lado), subido `lift` por
    /// su normal y con el devanado invertido en la copia de abajo.
    #[test]
    fn each_penetrating_triangle_is_painted_on_both_sides_lifted_off_the_paper() {
        let pos = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 0.0, -1.0)];
        // devanado a-b-c con normal +Y
        let b = penetration_buffers(&[[0, 1, 2]], &pos, 0.01);
        assert_eq!(b.positions.len(), 6);
        assert_eq!(b.indices, (0..6).collect::<Vec<u32>>());
        assert!((b.positions[0][1] - 0.01).abs() < 1e-6, "arriba");
        assert!((b.positions[3][1] + 0.01).abs() < 1e-6, "abajo");
        assert_eq!(Vec3::from(b.normals[0]), Vec3::Y);
        assert_eq!(Vec3::from(b.normals[3]), -Vec3::Y);
        assert!(penetration_buffers(&[], &pos, 0.01).positions.is_empty());
    }

    /// GARANTIZA: la caché de la pista se construye UNA vez por patrón (no por fotograma), con los
    /// pliegues del documento sobre la malla; solo se rehace si cambia la huella.
    #[test]
    fn the_cache_is_built_once_per_pattern_with_the_documents_creases() {
        use bevy::ecs::system::RunSystemOnce;
        use editor_core::generators;
        let doc = generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap();
        let track = crate::track_view::tests::track_of(&doc);
        let pose = TrackPose::of(&track).unwrap();
        let nodes = track.node_count();
        let mut figure = with_track(7);
        figure.track = TrackState::Complete { hash: 7, track: Arc::new(track), pose, approx: None };
        let mut world = World::new();
        world.insert_resource(figure);
        world.insert_resource(EditorDocumentRes(doc));
        world.init_resource::<TrackCache>();

        world.run_system_once(build_track_cache).unwrap();
        let cache = world.resource::<TrackCache>();
        assert_eq!(cache.hash, Some(7));
        assert!(!cache.triangles.is_empty());
        assert!(cache.creases.len() >= 20, "pliegues del Miura: {}", cache.creases.len());
        assert!(cache.creases.iter().all(|e| (e.a as usize) < nodes && (e.b as usize) < nodes));

        // Una marca en la caché sobrevive: con la misma huella no se rehace.
        world.resource_mut::<TrackCache>().positions.push(Vec3::ONE);
        world.run_system_once(build_track_cache).unwrap();
        assert_eq!(world.resource::<TrackCache>().positions.len(), 1, "no se rehizo");

        // Otro patrón (otra huella): se rehace.
        world.resource_mut::<FinalFigureRes>().current_hash = Some(8);
        world.run_system_once(build_track_cache).unwrap();
        assert_eq!(
            world.resource::<TrackCache>().hash,
            Some(7),
            "sin pista de esa huella no se toca"
        );
    }

    /// GARANTIZA: construir la caché de la pista NUNCA calcula las capas (ni con la figura lista):
    /// son trabajo opcional que no puede retrasar la barra. Quedan vacías y sin marcar como hechas
    /// hasta que `layers_job` las entregue.
    #[test]
    fn building_the_cache_never_computes_the_layers() {
        use crate::final_figure::FigureState;
        use bevy::ecs::system::RunSystemOnce;
        use editor_core::generators;
        let doc = generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap();
        let (mesh, track) = crate::track_layers::tests::real(doc.clone());
        let pose = TrackPose::of(&track).unwrap();
        let mut figure = with_track(7);
        figure.track = TrackState::Complete { hash: 7, track: Arc::new(track), pose, approx: None };
        let mut world = World::new();
        world.insert_resource(figure);
        world.insert_resource(EditorDocumentRes(doc));
        world.init_resource::<TrackCache>();

        world.run_system_once(build_track_cache).unwrap();
        assert!(world.resource::<TrackCache>().layers.per_triangle.is_empty(), "sin figura lista");

        world.insert_resource(TrackCache::default());
        world.resource_mut::<FinalFigureRes>().state =
            FigureState::Ready { hash: 7, mesh: Arc::new(mesh) };
        world.run_system_once(build_track_cache).unwrap();
        let cache = world.resource::<TrackCache>();
        assert_eq!(cache.hash, Some(7), "la caché de la pista sí se construye");
        assert!(cache.layers.per_triangle.is_empty(), "con la figura lista tampoco hay capas");
        assert!(!cache.layers_done);
    }

    /// MEDIDA (no es una puerta): CPU por fotograma al mover la barra sobre una pista real, con
    /// el papel natural y con un modo de colores, frente al camino anterior (reservar y rehacer
    /// todo cada fotograma). Es un build DEBUG (los tests no corren en release en este crate): el
    /// release es un orden de magnitud menor. Se lanza a mano:
    /// `cargo test -p client -j 2 --lib measure_track_frame_cost -- --ignored --nocapture`.
    #[test]
    #[ignore = "medida de rendimiento, se lanza a mano"]
    fn measure_track_frame_cost() {
        use crate::appearance::ViewMode;
        use crate::appearance_render::{sync_paper_appearance, AppearanceMeshes, AppearanceStatus};
        use crate::final_figure::FigureState;
        use crate::fold_model::{FoldModel, MIURA_3X3_JSON};
        use crate::view_transition::ViewTransition;
        use editor_core::generators;
        use std::time::Instant;

        // Una pista SINTÉTICA de malla grande (rejilla n×n que se ondula): las reales de los
        // generadores tienen pocos nodos; la grulla o un waterbomb grande llegan a 900–2000.
        let grid = |n: usize| {
            let at = |i: usize, j: usize| (j * n + i) as u32;
            let paper: Vec<[f32; 2]> = (0..n * n)
                .map(|k| [(k % n) as f32 / (n - 1) as f32, (k / n) as f32 / (n - 1) as f32])
                .collect();
            let mut triangles = Vec::new();
            for j in 0..n - 1 {
                for i in 0..n - 1 {
                    triangles.push([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
                    triangles.push([at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
                }
            }
            let flat: Vec<f32> = paper.iter().flat_map(|p| [p[0], p[1], 0.0]).collect();
            let folded: Vec<f32> = paper
                .iter()
                .flat_map(|p| [p[0], p[1], 0.2 * (p[0] * 9.0).sin() * (p[1] * 7.0).cos()])
                .collect();
            FoldTrack {
                status: TrackStatus::Complete,
                metrics: Default::default(),
                diagonal: std::f64::consts::SQRT_2,
                tri_face: vec![0; triangles.len()],
                triangles,
                paper,
                frames: [flat, folded].concat(),
                fold_t: vec![0.0, 1.0],
                arc: vec![0.0, 1.0],
                pen_offsets: vec![],
                pen_tris: vec![],
            }
        };
        let mut cases: Vec<(String, figure_protocol::FigureMesh, FoldTrack)> = Vec::new();
        for (name, doc) in [
            ("miura 4x4", generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap()),
            ("waterbomb 3", generators::waterbomb(3, 1.0).unwrap()),
            ("waterbomb 5", generators::waterbomb(5, 1.0).unwrap()),
        ] {
            let (mesh, track) = crate::track_layers::tests::real(doc);
            cases.push((name.to_string(), mesh, track));
        }
        let empty_figure = || figure_protocol::FigureMesh {
            thickness: 0.01,
            points: vec![],
            nodes: vec![],
            triangles: vec![],
            face_flipped: vec![],
            notes: vec![],
            stats: Default::default(),
            bar_strain: None,
        };
        for n in [30, 45] {
            cases.push((format!("sintetica {n}x{n}"), empty_figure(), grid(n)));
        }
        for (name, mesh, track) in cases {
            if track.status != TrackStatus::Complete {
                println!("{name}: sin pista completa ({:?}), se omite", track.status);
                continue;
            }
            let pose = TrackPose::of(&track).unwrap();
            let (nodes, tris) = (track.node_count(), track.triangles.len());

            // Camino ANTERIOR (el de antes de este lote): posiciones, triángulos y búferes nuevos
            // en cada fotograma, insertados por valor, y el traspaso rehecho siempre.
            let new_mesh =
                || Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
            let (mut old_mesh, mut old_overlay) = (new_mesh(), new_mesh());
            let frames = 300;
            let started = Instant::now();
            for i in 0..frames {
                let u = f64::from(i) / f64::from(frames - 1);
                let positions = crate::track_view::frame_positions(&track, &pose, u).unwrap();
                let tris = crate::track_view::triangle_indices(&track);
                let b = crate::fold_model::build_mesh_buffers(&tris, &positions);
                old_mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, b.positions);
                old_mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, b.normals);
                old_mesh.insert_indices(Indices::U32(b.indices));
                let hit: Vec<[usize; 3]> = crate::track_view::penetrating_at(&track, u)
                    .iter()
                    .filter_map(|&t| tris.get(t as usize).copied())
                    .collect();
                let red = penetration_buffers(&hit, &positions, 0.002 * track.diagonal as f32);
                old_overlay.insert_attribute(Mesh::ATTRIBUTE_POSITION, red.positions);
                old_overlay.insert_attribute(Mesh::ATTRIBUTE_NORMAL, red.normals);
                old_overlay.insert_indices(Indices::U32(red.indices));
            }
            let before = started.elapsed().as_secs_f64() * 1e6 / f64::from(frames);

            let mut world = World::new();
            let mut meshes = Assets::<Mesh>::default();
            let new_mesh =
                || Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
            let paper = PaperMesh(meshes.add(new_mesh()));
            world.insert_resource(PenetrationMeshRes(meshes.add(new_mesh())));
            world.insert_resource(AppearanceMeshes {
                paper: [meshes.add(new_mesh()), meshes.add(new_mesh())],
                figure: [meshes.add(new_mesh()), meshes.add(new_mesh())],
            });
            world.insert_resource(meshes);
            world.insert_resource(paper);
            world.insert_resource(EditorModeRes(false));
            world.insert_resource(ViewTransitionRes(ViewTransition::new(0.3)));
            world.insert_resource(RenderAppearance::default());
            world.insert_resource(AppearanceStatus::default());
            world.insert_resource(FoldModelRes(FoldModel::from_json(MIURA_3X3_JSON).unwrap()));
            let mut figure = FinalFigureRes::default();
            figure.current_hash = Some(7);
            figure.state = FigureState::Ready { hash: 7, mesh: Arc::new(mesh) };
            figure.track =
                TrackState::Complete { hash: 7, track: Arc::new(track), pose, approx: None };
            world.insert_resource(figure);
            world.init_resource::<TrackCache>();
            world.init_resource::<crate::build_task::Built3dRes>();
            let paint = world.register_system(sync_track_view);
            let recolor = world.register_system(sync_paper_appearance);

            let time = |world: &mut World, name: &str, with_modes: bool| {
                let mut spent = Vec::with_capacity(frames as usize);
                for i in 0..frames {
                    world.resource_mut::<FinalFigureRes>().bar =
                        f64::from(i) / f64::from(frames - 1);
                    let started = Instant::now();
                    world.run_system(paint).unwrap();
                    if with_modes {
                        world.run_system(recolor).unwrap();
                    }
                    spent.push(started.elapsed().as_secs_f64() * 1e6);
                }
                spent.sort_by(f64::total_cmp);
                let mean = spent.iter().sum::<f64>() / spent.len() as f64;
                println!(
                    "{name}: media {mean:.0} us, p95 {:.0} us, max {:.0} us",
                    spent[spent.len() * 95 / 100],
                    spent[spent.len() - 1]
                );
                mean
            };
            println!("== {name}: {nodes} nodos, {tris} triangulos (build debug) ==");
            println!("camino anterior (solo posiciones + malla): media {before:.0} us");
            world.run_system(paint).unwrap(); // primer fotograma: construye la caché
            let natural = time(&mut world, "papel natural        ", false);
            world.resource_mut::<RenderAppearance>().mode = ViewMode::FrontBack;
            let colored = time(&mut world, "anverso/reverso      ", true);
            // Parado (la barra no cambia): no debe hacer nada.
            let started = Instant::now();
            for _ in 0..1000 {
                world.run_system(paint).unwrap();
                world.run_system(recolor).unwrap();
            }
            println!(
                "parado (barra quieta): {:.1} us por fotograma",
                started.elapsed().as_secs_f64() * 1e6 / 1000.0
            );
            println!("mejora del natural frente al camino anterior: x{:.1}", before / natural);
            let _ = colored;
        }
    }

    /// Una caché de un triángulo con un tramo de valle (nodos 0-1) y otro con un nodo que no
    /// existe (caché de otra pista), con la separación `lift`.
    fn one_triangle_cache(positions: Vec<Vec3>, lift: f32) -> TrackCache {
        use crate::track_view::CreaseEdge;
        TrackCache {
            positions,
            triangles: vec![[0, 1, 2]],
            creases: vec![
                CreaseEdge { a: 0, b: 1, assignment: CreaseAssignment::Valley },
                CreaseEdge { a: 0, b: 9, assignment: CreaseAssignment::Mountain },
            ],
            edge_tris: vec![0, 0],
            line_lift: lift,
            ..Default::default()
        }
    }

    /// GARANTIZA: los tramos de pliegue salen en las posiciones del fotograma mostrado, levantados
    /// por el lado del ANVERSO de su triángulo (hacia `+Y` con el papel plano), y los que apuntan a
    /// un nodo que no existe (caché de otra pista) se saltan sin pánico.
    #[test]
    fn crease_lines_use_the_shown_frame_lifted_on_the_front_side() {
        // Papel plano del visor: (x, y) -> (x, 0, -y).
        let flat = vec![Vec3::ZERO, Vec3::X, -Vec3::Z];
        let mut cache = one_triangle_cache(flat, 0.01);
        cache.refresh_lines();
        assert_eq!(
            cache.lines,
            vec![(CreaseAssignment::Valley, Vec3::new(0.0, 0.01, 0.0), Vec3::new(1.0, 0.01, 0.0))]
        );
    }

    /// GARANTIZA: con el papel VUELTO (el anverso mira hacia abajo, como las capas de atrás de la
    /// figura plegada) la línea se levanta hacia abajo: sigue en el anverso de SU hoja, así que
    /// desde el otro lado la tapa la propia hoja. Sin triángulo conocido o sin separación la línea
    /// no se mueve; y la lista se REEMPLAZA (no crece) en cada refresco.
    #[test]
    fn crease_lines_follow_the_front_side_when_the_sheet_is_flipped() {
        let flipped = vec![Vec3::ZERO, Vec3::X, Vec3::Z];
        let mut cache = one_triangle_cache(flipped, 0.01);
        cache.refresh_lines();
        let (_, a, b) = cache.lines[0];
        assert_eq!((a, b), (Vec3::new(0.0, -0.01, 0.0), Vec3::new(1.0, -0.01, 0.0)));
        cache.refresh_lines();
        assert_eq!(cache.lines.len(), 1, "se reemplaza, no se acumula");
        cache.edge_tris = vec![crate::pattern_lines::NO_TRIANGLE; 2];
        cache.refresh_lines();
        assert_eq!(cache.lines[0].1, Vec3::ZERO, "sin triángulo no hay lado: no se mueve");
    }

    /// GARANTIZA, con la Miura real por etapas: al construir la caché cada tramo del documento
    /// conoce un triángulo de la malla y la separación sale del GROSOR de la figura certificada
    /// (0,25 de él), con lo que las líneas caben en el hueco entre dos hojas.
    #[test]
    fn the_cache_knows_a_triangle_per_crease_edge_and_the_lift_from_the_paper_thickness() {
        let (cp, track, mesh) = staged_miura();
        let cache = TrackCache::build(1, &track, Some(&cp), Some(&mesh));
        assert!(!cache.creases.is_empty());
        assert_eq!(cache.edge_tris.len(), cache.creases.len());
        assert!(cache.edge_tris.iter().all(|&t| (t as usize) < cache.triangles.len()));
        let want = crate::pattern_lines::lift_distance(mesh.thickness);
        assert!(want > 0.0);
        assert_eq!(cache.line_lift, want);
        // Sin figura el grosor sale del patrón: es el mismo número (misma fórmula del motor).
        let no_figure = TrackCache::build(1, &track, Some(&cp), None);
        let from_pattern =
            crate::pattern_lines::lift_distance(engine::flat_figure::paper_thickness(&cp));
        assert_eq!(no_figure.line_lift, from_pattern);
    }

    /// Dos fotogramas de un triángulo; en el primero (barra a 0) el triángulo 0 se atraviesa.
    fn two_frame_track() -> FoldTrack {
        FoldTrack {
            frames: vec![
                0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, // fotograma 0: plano
                0.0, 0.0, 0.0, 1.0, 0.0, 0.5, 0.0, 1.0, 0.0, // fotograma 1: figura
            ],
            fold_t: vec![0.0, 1.0],
            arc: vec![0.0, 1.0],
            pen_offsets: vec![0, 1, 1],
            pen_tris: vec![0],
            ..one_frame_track()
        }
    }

    /// GARANTIZA: en un tramo APROXIMADO (ya avisado: «el papel puede atravesarse») no se marca
    /// el traspaso triángulo a triángulo; fuera de él, sí. MEDIDO (`medida_rojo_aproximado`): en
    /// los tramos aproximados de Bookman y GenericMan16 el rojo sale en el 68-80 % de los
    /// fotogramas y cubre de media un tercio del papel (hasta el 87 %), sin agujas ni estirados
    /// que lo expliquen: es ruido constante; en las etapas físicas, 0,2 triángulos por fotograma.
    #[test]
    fn approximate_spans_are_not_marked_triangle_by_triangle() {
        let mut track = two_frame_track();
        assert_eq!(track_view::marked_at(&track, 0.0), &[0], "etapa física: se marca");
        track.metrics.approximate = vec![engine::fold_track::ApproxSegment {
            stage: 1,
            stages: 1,
            frame_first: 0,
            frame_last: 1,
            op: None,
            creases: vec![],
            faces: vec![],
            kind: engine::fold_track::StageFailKind::Blocked,
            limit: engine::fold_track::TrackLimit::BudgetExhausted { t_reached: 0.5 },
            strain_p99: 0.1,
            disp_max: 0.005,
            by_face: true,
            physical_units: 0,
        }];
        assert_eq!(track_view::penetrating_at(&track, 0.0), &[0], "el traspaso sigue medido");
        assert!(track_view::marked_at(&track, 0.0).is_empty(), "tramo aproximado: sin rojo");
    }

    /// GARANTIZA, con el sistema real: con la pista al mando la malla del papel es el fotograma
    /// de la barra, el rojo aparece solo donde hay traspaso (nunca con la barra al 100 %) y al
    /// soltar el mando el overlay se esconde y el modelo rígido vuelve a escribir.
    #[test]
    fn the_system_paints_the_bar_frame_and_marks_penetration_only_in_flight() {
        use crate::app::{FoldModelRes, PaperMesh, ViewTransitionRes};
        use crate::fold_model::{FoldModel, MIURA_3X3_JSON};
        use crate::view_transition::ViewTransition;
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let new_mesh = || Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        let paper = PaperMesh(meshes.add(new_mesh()));
        let paper_handle = paper.0.clone();
        world.insert_resource(PenetrationMeshRes(meshes.add(new_mesh())));
        world.insert_resource(meshes);
        world.insert_resource(paper);
        world.insert_resource(EditorModeRes(false));
        world.insert_resource(ViewTransitionRes(ViewTransition::new(0.3)));
        world.insert_resource(RenderAppearance::default());
        world.init_resource::<TrackCache>();
        world.init_resource::<crate::build_task::Built3dRes>();
        world.insert_resource(FoldModelRes(FoldModel::from_json(MIURA_3X3_JSON).unwrap()));
        let mut figure = with_track(7);
        let track = two_frame_track();
        let pose = TrackPose::of(&track).unwrap();
        figure.track = TrackState::Complete { hash: 7, track: Arc::new(track), pose, approx: None };
        figure.bar = 0.0;
        figure.mark_penetration = true; // la marca de diagnóstico, activada a propósito
        world.insert_resource(figure);
        let overlay = world.spawn((PenetrationOverlay, Visibility::Hidden)).id();

        world.run_system_once(sync_track_view).unwrap();
        let vertices =
            |w: &World| w.resource::<Assets<Mesh>>().get(&paper_handle).unwrap().count_vertices();
        assert!(world.resource::<FinalFigureRes>().drives);
        assert_eq!(vertices(&world), 3, "la malla del papel es la de la pista");
        let has_uv = |w: &World| {
            w.resource::<Assets<Mesh>>()
                .get(&paper_handle)
                .unwrap()
                .attribute(Mesh::ATTRIBUTE_UV_0)
                .map(|a| a.len())
        };
        assert_eq!(has_uv(&world), Some(3), "coordenadas de textura del papel sin plegar");
        assert_eq!(world.resource::<FinalFigureRes>().penetrating, 1);
        assert_eq!(
            *world.get::<Visibility>(overlay).unwrap(),
            Visibility::Inherited,
            "rojo en vuelo"
        );

        world.resource_mut::<FinalFigureRes>().bar = 1.0;
        world.run_system_once(sync_track_view).unwrap();
        assert_eq!(world.resource::<FinalFigureRes>().penetrating, 0);
        assert_eq!(
            *world.get::<Visibility>(overlay).unwrap(),
            Visibility::Hidden,
            "al 100 % nunca rojo"
        );

        world.resource_mut::<FinalFigureRes>().current_hash = Some(99); // otro patron
        world.clear_trackers();
        world.run_system_once(sync_track_view).unwrap();
        assert!(!world.resource::<FinalFigureRes>().drives);
        assert!(world.resource_ref::<FoldModelRes>().is_changed(), "el rigido recupera la malla");
        assert_eq!(
            has_uv(&world),
            None,
            "sin la pista la malla es de otro dueño: unas UV viejas la romperian"
        );
    }

    /// GARANTIZA, con el sistema real: por defecto NINGÚN triángulo se pinta de traspaso aunque la
    /// pista tenga fotogramas marcados (ni se construye la malla roja); con la casilla activada
    /// sí, y al apagarla de nuevo el rojo se esconde.
    #[test]
    fn by_default_no_triangle_is_painted_red_even_if_the_track_penetrates() {
        use crate::app::{FoldModelRes, PaperMesh, ViewTransitionRes};
        use crate::fold_model::{FoldModel, MIURA_3X3_JSON};
        use crate::view_transition::ViewTransition;
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let new_mesh = || Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        let paper = PaperMesh(meshes.add(new_mesh()));
        let overlay_mesh = PenetrationMeshRes(meshes.add(new_mesh()));
        let overlay_handle = overlay_mesh.0.clone();
        world.insert_resource(overlay_mesh);
        world.insert_resource(meshes);
        world.insert_resource(paper);
        world.insert_resource(EditorModeRes(false));
        world.insert_resource(ViewTransitionRes(ViewTransition::new(0.3)));
        world.insert_resource(RenderAppearance::default());
        world.init_resource::<TrackCache>();
        world.init_resource::<crate::build_task::Built3dRes>();
        world.insert_resource(FoldModelRes(FoldModel::from_json(MIURA_3X3_JSON).unwrap()));
        let mut figure = with_track(7);
        let track = two_frame_track();
        let pose = TrackPose::of(&track).unwrap();
        figure.track = TrackState::Complete { hash: 7, track: Arc::new(track), pose, approx: None };
        figure.bar = 0.0;
        world.insert_resource(figure);
        let overlay = world.spawn((PenetrationOverlay, Visibility::Hidden)).id();
        let red_vertices =
            |w: &World| w.resource::<Assets<Mesh>>().get(&overlay_handle).unwrap().count_vertices();

        world.run_system_once(sync_track_view).unwrap();
        assert_eq!(world.resource::<FinalFigureRes>().penetrating, 0, "nada marcado por defecto");
        assert_eq!(red_vertices(&world), 0, "ni se construye la malla roja");
        assert_eq!(*world.get::<Visibility>(overlay).unwrap(), Visibility::Hidden);

        world.resource_mut::<FinalFigureRes>().mark_penetration = true;
        world.run_system_once(sync_track_view).unwrap();
        assert_eq!(world.resource::<FinalFigureRes>().penetrating, 1, "con la casilla, sí");
        assert_eq!(*world.get::<Visibility>(overlay).unwrap(), Visibility::Inherited);

        world.resource_mut::<FinalFigureRes>().mark_penetration = false;
        world.run_system_once(sync_track_view).unwrap();
        assert_eq!(world.resource::<FinalFigureRes>().penetrating, 0);
        assert_eq!(*world.get::<Visibility>(overlay).unwrap(), Visibility::Hidden);
    }

    /// GARANTIZA, con el sistema real: un modo de capas pinta la figura certificada (y esconde el
    /// papel) SOLO con la barra al 100 % de una pista completa; a medias, o con un modo que no
    /// cuenta capas, el papel sigue siendo la malla de la pista.
    #[test]
    fn layer_modes_show_the_figure_only_with_the_bar_at_the_end() {
        use crate::app::{FoldModelRes, PaperMesh, ViewTransitionRes};
        use crate::appearance::{LayerSupport, ViewMode};
        use crate::final_figure::FigureState;
        use crate::fold_model::{FoldModel, MIURA_3X3_JSON};
        use crate::view_transition::ViewTransition;
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let new_mesh = || Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        let paper = PaperMesh(meshes.add(new_mesh()));
        world.insert_resource(PenetrationMeshRes(meshes.add(new_mesh())));
        world.insert_resource(meshes);
        world.insert_resource(paper);
        world.insert_resource(EditorModeRes(false));
        world.insert_resource(ViewTransitionRes(ViewTransition::new(0.3)));
        world.init_resource::<crate::build_task::Built3dRes>();
        world.insert_resource(FoldModelRes(FoldModel::from_json(MIURA_3X3_JSON).unwrap()));
        // Los datos de capas ya calculados (si no, el modo espera: ver el test de «calculando»).
        world.insert_resource(TrackCache {
            hash: Some(7),
            layers_done: true,
            ..Default::default()
        });
        world.insert_resource(RenderAppearance {
            mode: ViewMode::LayerDensity,
            ..Default::default()
        });
        let mut figure = with_track(7);
        figure.state = FigureState::Ready {
            hash: 7,
            mesh: Arc::new(figure_protocol::FigureMesh {
                thickness: 0.01,
                points: vec![],
                nodes: vec![],
                triangles: vec![],
                face_flipped: vec![],
                notes: vec![],
                stats: Default::default(),
                bar_strain: None,
            }),
        };
        figure.bar = 0.5;
        world.insert_resource(figure);
        let side = world.spawn((FigureSide, Visibility::Hidden)).id();

        world.run_system_once(sync_track_view).unwrap();
        let f = world.resource::<FinalFigureRes>();
        assert_eq!((f.layers, f.displayed), (LayerSupport::NeedsBarAtEnd, false));
        assert_eq!(*world.get::<Visibility>(side).unwrap(), Visibility::Hidden);

        world.resource_mut::<FinalFigureRes>().bar = 1.0;
        world.run_system_once(sync_track_view).unwrap();
        let f = world.resource::<FinalFigureRes>();
        assert_eq!((f.layers, f.displayed), (LayerSupport::Available, true));
        assert_eq!(*world.get::<Visibility>(side).unwrap(), Visibility::Inherited);

        world.resource_mut::<RenderAppearance>().mode = ViewMode::FrontBack;
        world.run_system_once(sync_track_view).unwrap();
        assert!(!world.resource::<FinalFigureRes>().displayed, "ese modo pinta el papel");
        assert_eq!(*world.get::<Visibility>(side).unwrap(), Visibility::Hidden);
    }

    /// GARANTIZA, con el sistema real: con un modo que espera los datos de capas y esos datos aún
    /// sin calcular, el soporte es «calculando» en cualquier punto de la barra, NO se muestra la
    /// figura de capas y la barra sigue pintando el papel de la pista; en cuanto los datos llegan,
    /// el modo se activa solo.
    #[test]
    fn a_layer_mode_waits_for_its_data_while_the_bar_keeps_painting_the_paper() {
        use crate::app::{FoldModelRes, PaperMesh, ViewTransitionRes};
        use crate::appearance::{LayerSupport, ViewMode};
        use crate::fold_model::{FoldModel, MIURA_3X3_JSON};
        use crate::view_transition::ViewTransition;
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let new_mesh = || Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        let paper = PaperMesh(meshes.add(new_mesh()));
        let paper_handle = paper.0.clone();
        world.insert_resource(PenetrationMeshRes(meshes.add(new_mesh())));
        world.insert_resource(meshes);
        world.insert_resource(paper);
        world.insert_resource(EditorModeRes(false));
        world.insert_resource(ViewTransitionRes(ViewTransition::new(0.3)));
        world.init_resource::<crate::build_task::Built3dRes>();
        world.insert_resource(FoldModelRes(FoldModel::from_json(MIURA_3X3_JSON).unwrap()));
        world.init_resource::<TrackCache>();
        world.insert_resource(RenderAppearance {
            mode: ViewMode::LayerDensity,
            ..Default::default()
        });
        let mut figure = with_track(7);
        let track = two_frame_track();
        let pose = TrackPose::of(&track).unwrap();
        figure.track = TrackState::Complete { hash: 7, track: Arc::new(track), pose, approx: None };
        figure.bar = 1.0;
        world.insert_resource(figure);
        world.spawn((PenetrationOverlay, Visibility::Hidden));

        world.run_system_once(sync_track_view).unwrap();
        let f = world.resource::<FinalFigureRes>();
        assert_eq!(f.layers, LayerSupport::Calculating, "sin datos de capas, a la espera");
        assert!(!f.displayed, "la figura de capas no se muestra todavía");
        let vertices =
            world.resource::<Assets<Mesh>>().get(&paper_handle).unwrap().count_vertices();
        assert_eq!(vertices, 3, "la barra ya pinta el papel de la pista");

        world.resource_mut::<TrackCache>().layers_done = true;
        world.run_system_once(sync_track_view).unwrap();
        assert_eq!(world.resource::<FinalFigureRes>().layers, LayerSupport::Available);

        // Con un modo que no usa esos datos nunca se espera.
        world.resource_mut::<TrackCache>().layers_done = false;
        world.resource_mut::<RenderAppearance>().mode = ViewMode::FrontBack;
        world.run_system_once(sync_track_view).unwrap();
        assert_eq!(world.resource::<FinalFigureRes>().layers, LayerSupport::Available);
    }
}
