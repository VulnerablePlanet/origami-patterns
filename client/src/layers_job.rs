//! Los datos de capas de la pista, BAJO DEMANDA (cambio `capas-bajo-demanda`).
//!
//! Calcular qué capa es cada triángulo de la pista ([`crate::track_layers::track_layers`]) es
//! trabajo OPCIONAL: solo lo necesitan los modos «Número de capas por color» y «Densidad de
//! capas». Antes se hacía en el hilo de la ventana, en el mismo fotograma en que llegaba la pista
//! (6,6 ms con la grulla y 16 ms con GenericMan16 en una compilación de desarrollo). Ahora:
//!
//! * La barra se adopta y pinta el papel básico SIN esperar a las capas.
//! * Las capas se piden cuando un modo que las necesita está activo o el usuario pulsa «Calcular
//!   capas» ([`LayersJob::request`]): una sola vez por pista, en una tarea del
//!   `AsyncComputeTaskPool` (en la web esa piscina corre en el hilo principal, pero fuera del
//!   fotograma y en el orden de ms medido) y cacheadas en [`TrackCache`].
//! * Mientras se calculan, el soporte de capas es [`LayerSupport::Calculating`]: el papel se ve en
//!   modo básico y el panel dice «Calculando capas…».

use std::sync::Arc;

use bevy::prelude::*;
use bevy::tasks::{futures::check_ready, AsyncComputeTaskPool, Task};
use engine::fold_track::{FoldTrack, TrackStatus};

use crate::appearance::{RenderAppearance, ViewMode};
use crate::final_figure::{FigureState, FinalFigureRes};
use crate::layer_steps::{flat_frame_counts, step_frames, LayerStep, LayerSteps};
use crate::track_layers::{self, TrackLayers};
use crate::track_systems::TrackCache;

/// Lo que entrega una tarea: la cuenta final de la figura o la de UN hito.
enum Piece {
    Final(TrackLayers),
    Step(Option<Vec<u32>>),
}

/// Una tarea de capas en vuelo y la huella del patrón al que pertenece.
struct Running {
    hash: u64,
    task: Task<Piece>,
}

/// Los escalones que se van acumulando de una pista (un hito por tarea), con lo que hace falta
/// para lanzar el siguiente. Lleva la huella de su patrón: otra huella lo descarta entero.
struct Building {
    hash: u64,
    track: Arc<FoldTrack>,
    thickness: f64,
    max_stack: u32,
    /// La cuenta final (la de la figura): es también el último escalón.
    layers: TrackLayers,
    /// `(fotograma, u)` de cada hito.
    frames: Vec<(usize, f64)>,
    steps: Vec<Option<LayerStep>>,
}

/// Qué piden las capas y qué se está calculando (recurso de la APP, no de la sesión: todo lo que
/// guarda lleva la huella del patrón, así que otro patrón lo ignora).
#[derive(Resource, Default)]
pub struct LayersJob {
    /// El patrón para el que el usuario pulsó «Calcular capas».
    requested: Option<u64>,
    running: Option<Running>,
    building: Option<Building>,
    /// La pista a la que pertenece lo que hay en curso ([`FinalFigureRes::revision`]).
    revision: u64,
    /// Tareas lanzadas hasta ahora (la cuenta final y una por hito que se calcula).
    spawned: u32,
}

/// En qué punto están los datos de capas de la pista de ahora (lo que enseña el panel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerData {
    /// Nadie los ha pedido.
    NotCalculated,
    /// Se calculan en segundo plano.
    Calculating,
    /// Listos.
    Ready,
}

impl LayersJob {
    /// «Calcular capas»: pide los datos del patrón `hash` aunque ningún modo los use.
    pub fn request(&mut self, hash: u64) {
        self.requested = Some(hash);
    }

    /// ¿Hay trabajo en curso (una tarea en vuelo o escalones a medio hacer)?
    pub fn is_running(&self) -> bool {
        self.running.is_some() || self.building.is_some()
    }

    /// Tareas lanzadas hasta ahora: cada una calcula UN hito (más la de la cuenta final).
    pub fn spawned(&self) -> u32 {
        self.spawned
    }

    /// ¿Pidió el usuario las capas del patrón `hash`?
    pub fn is_requested(&self, hash: u64) -> bool {
        self.requested == Some(hash)
    }

    /// El estado de los datos de la pista `hash` (`cache` es la de ahora).
    pub fn status(&self, cache: &TrackCache, hash: Option<u64>) -> LayerData {
        if hash.is_some() && cache.hash == hash && cache.layers_done {
            LayerData::Ready
        } else if self.running.as_ref().is_some_and(|r| Some(r.hash) == hash)
            || self.building.as_ref().is_some_and(|b| Some(b.hash) == hash)
        {
            LayerData::Calculating
        } else {
            LayerData::NotCalculated
        }
    }
}

/// ¿Hay que calcular las capas? Sí si un modo que las usa está activo o el usuario las pidió.
pub fn layers_wanted(mode: ViewMode, requested: bool) -> bool {
    requested || mode.needs_track_layers()
}

/// «Calcular capas» del panel: pide los datos del patrón `hash` y, si el papel está en un modo
/// que no es de capas (donde el cálculo no se vería), enciende «Sombrear por capas» para que el
/// resultado se vea al llegar. En un modo de capas solo pide.
pub fn press_calculate(appearance: &mut RenderAppearance, job: &mut LayersJob, hash: u64) {
    job.request(hash);
    let is_layer_mode = appearance.mode.needs_track_layers() || appearance.mode.needs_figure();
    if !is_layer_mode {
        appearance.set_layer_shading(true);
    }
}

/// Sistema: lanza (después de que la barra ya pinte el papel de la pista) y recoge el cálculo de
/// las capas. Después de `build_track_cache`, antes de `sync_track_view`. No marca nada como
/// modificado mientras no haya nada que hacer.
///
/// Es una SECUENCIA de tareas de la misma huella: primero la cuenta final de la figura y luego un
/// hito por tarea (el coste de cada una está acotado por el de UN hito). Las capas están listas
/// solo con todos los hitos: hasta entonces el papel se ve en modo básico.
pub fn compute_track_layers(
    figure: Res<FinalFigureRes>,
    appearance: Res<RenderAppearance>,
    mut cache: ResMut<TrackCache>,
    mut job: ResMut<LayersJob>,
) {
    let Some(hash) = figure.current_hash else {
        drop_all(&mut job);
        return;
    };
    // La física sustituyó a la pista rápida: lo que se calculaba era para otra malla.
    if job.revision != figure.revision {
        job.revision = figure.revision;
        job.running = None;
        job.building = None;
    }
    // Una tarea o escalones de otro patrón se sueltan (soltar la tarea la cancela en el pool).
    if job.running.as_ref().is_some_and(|r| r.hash != hash) {
        job.running = None;
    }
    if job.building.as_ref().is_some_and(|b| b.hash != hash) {
        job.building = None;
    }
    // Recoger: primero, para que la pasada que lanza la tarea nunca entregue en el mismo fotograma.
    if job.running.is_some() {
        let Some(piece) = job.running.as_mut().and_then(|r| check_ready(&mut r.task)) else {
            return; // sigue calculando
        };
        job.running = None;
        match piece {
            Piece::Final(layers) => {
                if let (Some((track, _)), FigureState::Ready { mesh, .. }) =
                    (figure.layered_track(), &figure.state)
                {
                    let frames = step_frames(track);
                    job.building = Some(Building {
                        hash,
                        track: track.clone(),
                        thickness: mesh.thickness,
                        max_stack: mesh.stats.max_stack,
                        layers,
                        frames,
                        steps: Vec::new(),
                    });
                }
            }
            Piece::Step(counts) => {
                if let Some(b) = job.building.as_mut() {
                    let (_, u) = b.frames[b.steps.len()];
                    b.steps.push(counts.map(|counts| LayerStep { u, counts }));
                }
            }
        }
        return;
    }
    // Avanzar la secuencia: los hitos cuya cuenta ya se sabe se rellenan sin tarea; el primero que
    // hace falta calcular se lanza.
    if job.building.is_some() {
        advance(&mut job, &mut cache);
        return;
    }
    // Lanzar: solo si se piden, la caché es de este patrón y aún no las tiene, la barra ya pinta
    // (la pista gobierna) y hay una pista COMPLETA con su figura certificada.
    if !layers_wanted(appearance.mode, job.is_requested(hash))
        || !figure.drives
        || cache.hash != Some(hash)
        || cache.layers_done
    {
        return;
    }
    let (Some((track, pose)), FigureState::Ready { hash: ready, mesh }) =
        (figure.layered_track(), &figure.state)
    else {
        return;
    };
    if *ready != hash {
        return;
    }
    let (track, mesh, pose) = (track.clone(), mesh.clone(), *pose);
    let task = AsyncComputeTaskPool::get()
        .spawn(async move { Piece::Final(track_layers::track_layers(&track, &pose, &mesh)) });
    job.running = Some(Running { hash, task });
    job.spawned += 1;
}

/// Pone al día la secuencia de escalones: rellena los hitos que no necesitan cálculo (el papel
/// plano de una pista completa es 1 capa por definición; el último hito es la cuenta final), lanza
/// la tarea del siguiente que sí lo necesita y, con todos, entrega los escalones a la caché.
fn advance(job: &mut LayersJob, cache: &mut TrackCache) {
    loop {
        let Some(b) = job.building.as_mut() else { return };
        let i = b.steps.len();
        if i >= b.frames.len() {
            let b = job.building.take().expect("hay escalones en curso");
            if cache.hash == Some(b.hash) {
                let mut layers = b.layers;
                layers.steps = LayerSteps::from_optional(b.steps);
                cache.layers = layers;
                cache.layers_done = true;
            }
            return;
        }
        let u = b.frames[i].1;
        let known = if i + 1 == b.frames.len() {
            Some(b.layers.counts.clone())
        } else if i == 0 && b.track.status == TrackStatus::Complete {
            Some(vec![1; b.track.triangles.len()])
        } else {
            None
        };
        if let Some(counts) = known {
            b.steps.push(Some(LayerStep { u, counts }));
            continue;
        }
        let (track, frame) = (b.track.clone(), b.frames[i].0);
        let (thickness, max_stack, hash) = (b.thickness, b.max_stack, b.hash);
        let task = AsyncComputeTaskPool::get().spawn(async move {
            Piece::Step(flat_frame_counts(&track, frame, thickness, max_stack))
        });
        job.running = Some(Running { hash, task });
        job.spawned += 1;
        return;
    }
}

/// Suelta la tarea y los escalones en curso (si los hay) sin marcar el recurso cuando no había.
fn drop_all(job: &mut ResMut<LayersJob>) {
    if job.running.is_some() || job.building.is_some() {
        job.running = None;
        job.building = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::final_figure::TrackState;
    use crate::layer_steps::flat_frame_counts;
    use crate::track_view::TrackPose;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::tasks::TaskPool;
    use editor_core::generators;
    use engine::fold_track::TrackStatus;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// El mundo de un patrón real (Miura 4x4) con la pista al mando en la huella 7.
    fn world_with(mode: ViewMode) -> (World, usize, u32) {
        let (mesh, track) =
            track_layers::tests::real(generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap());
        world_of(mesh, track, mode)
    }

    /// La waterbomb 3 FORZADA a etapas (14 hitos): la secuencia de tareas tiene varias.
    fn staged_world(mode: ViewMode) -> (World, usize, u32) {
        use engine::fold_track::{FoldTrackParams, StageMode};
        use figure_protocol::{
            run_job_and_track, FigureRequest, FigureVerdict, TrackRequest, PROTOCOL,
        };
        let cp = generators::waterbomb(3, 1.0).unwrap().to_crease_pattern().unwrap();
        let req = TrackRequest {
            figure: FigureRequest {
                protocol: PROTOCOL,
                job: 1,
                cp,
                work_cap: None,
                thickness: None,
            },
            track: FoldTrackParams { staged: StageMode::Always, ..FoldTrackParams::default() },
        };
        let out = run_job_and_track(&req, |_| {}, |_| {}, || true).expect("sin cancelar");
        let FigureVerdict::Figure(mesh) = out.report.verdict else { panic!("figura") };
        world_of(*mesh, out.track.expect("pista"), mode)
    }

    fn world_of(
        mesh: figure_protocol::FigureMesh,
        track: engine::fold_track::FoldTrack,
        mode: ViewMode,
    ) -> (World, usize, u32) {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let pose = TrackPose::of(&track).unwrap();
        let (triangles, max_stack) = (track.triangles.len(), mesh.stats.max_stack);
        let mut figure = FinalFigureRes::default();
        figure.state = FigureState::Ready { hash: 7, mesh: Arc::new(mesh) };
        figure.track = if track.status == TrackStatus::Complete {
            TrackState::Complete { hash: 7, track: Arc::new(track), pose, approx: None }
        } else {
            TrackState::Partial {
                hash: 7,
                track: Arc::new(track),
                pose: TrackPose::identity(),
                why: crate::final_figure::Approximation { summary: "s".into(), items: vec![] },
            }
        };
        figure.current_hash = Some(7);
        figure.drives = true;
        let mut world = World::new();
        world.insert_resource(figure);
        world.insert_resource(RenderAppearance { mode, ..RenderAppearance::default() });
        world.insert_resource(TrackCache { hash: Some(7), ..Default::default() });
        world.init_resource::<LayersJob>();
        (world, triangles, max_stack)
    }

    /// Corre el sistema hasta que la tarea entrega (o se agota el plazo).
    fn settle(world: &mut World) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            world.run_system_once(compute_track_layers).unwrap();
            let done = world.resource::<TrackCache>().layers_done;
            if done || !world.resource::<LayersJob>().is_running() {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// GARANTIZA: quién pide las capas. Los modos que las usan, o la petición del usuario; el
    /// papel básico y los modos que no las usan, nunca por sí solos.
    #[test]
    fn only_the_layer_modes_or_an_explicit_request_want_the_layers() {
        assert!(layers_wanted(ViewMode::LayerColor, false));
        assert!(layers_wanted(ViewMode::LayerDensity, false));
        for mode in [
            ViewMode::Natural,
            ViewMode::FrontBack,
            ViewMode::FaceOrientation,
            ViewMode::LayerAlpha,
        ] {
            assert!(!layers_wanted(mode, false), "{mode:?} no las usa");
            assert!(layers_wanted(mode, true), "{mode:?} con «Calcular capas»");
        }
    }

    /// GARANTIZA: con el papel básico y sin petición NO se calcula nada (la barra no paga capas
    /// que nadie ve) y el sistema no toca los recursos.
    #[test]
    fn the_basic_paper_never_computes_layers() {
        let (mut world, ..) = world_with(ViewMode::Natural);
        world.clear_trackers();
        for _ in 0..3 {
            world.run_system_once(compute_track_layers).unwrap();
        }
        assert!(!world.resource::<LayersJob>().is_running());
        assert!(!world.resource::<TrackCache>().layers_done);
        assert!(!world.resource_ref::<TrackCache>().is_changed(), "no marca la caché");
        assert!(!world.resource_ref::<LayersJob>().is_changed(), "no marca la tarea");
    }

    /// GARANTIZA: un modo de capas las calcula FUERA del fotograma —la primera pasada solo lanza la
    /// tarea y no entrega nada— y luego las entrega una vez, completas y con el máximo real.
    #[test]
    fn a_layer_mode_computes_off_the_frame_and_delivers_once() {
        let (mut world, triangles, max_stack) = world_with(ViewMode::LayerDensity);
        world.run_system_once(compute_track_layers).unwrap();
        assert!(world.resource::<LayersJob>().is_running(), "tarea lanzada");
        assert!(!world.resource::<TrackCache>().layers_done, "el fotograma no espera el resultado");
        settle(&mut world);
        let cache = world.resource::<TrackCache>();
        assert!(cache.layers_done);
        assert_eq!(cache.layers.per_triangle.len(), triangles);
        assert_eq!(cache.layers.counts.len(), triangles);
        assert_eq!(cache.layers.max, max_stack);
        assert_eq!(cache.layers.steps.len(), 2, "pista de una etapa: papel y figura");
        assert!(!world.resource::<LayersJob>().is_running(), "entregado, el hueco queda libre");
        // Una sola vez por pista: ya hechas, no se relanza.
        world.run_system_once(compute_track_layers).unwrap();
        assert!(!world.resource::<LayersJob>().is_running());
    }

    /// GARANTIZA: «Calcular capas» las calcula aunque el papel esté en modo básico, y la petición
    /// es de ESE patrón (otro patrón no hereda la petición).
    #[test]
    fn the_calculate_button_computes_with_the_basic_paper_and_is_per_pattern() {
        let (mut world, triangles, _) = world_with(ViewMode::Natural);
        world.resource_mut::<LayersJob>().request(7);
        settle(&mut world);
        assert!(world.resource::<TrackCache>().layers_done);
        assert_eq!(world.resource::<TrackCache>().layers.per_triangle.len(), triangles);

        // Otro patrón: la caché es de la huella 8 y la petición era de la 7.
        world.insert_resource(TrackCache { hash: Some(8), ..Default::default() });
        world.resource_mut::<FinalFigureRes>().current_hash = Some(8);
        world.run_system_once(compute_track_layers).unwrap();
        assert!(!world.resource::<LayersJob>().is_running(), "la petición no vale para otro");
    }

    /// GARANTIZA: las capas esperan a que la pista gobierne el papel (la barra ya pinta) y a una
    /// pista COMPLETA con su figura; sin eso no se lanza nada aunque el modo las pida.
    #[test]
    fn nothing_starts_before_the_bar_paints_or_without_a_complete_fold() {
        let (mut world, ..) = world_with(ViewMode::LayerColor);
        world.resource_mut::<FinalFigureRes>().drives = false;
        world.run_system_once(compute_track_layers).unwrap();
        assert!(!world.resource::<LayersJob>().is_running(), "la barra aún no pinta");

        world.resource_mut::<FinalFigureRes>().drives = true;
        world.resource_mut::<FinalFigureRes>().state = FigureState::Idle;
        world.run_system_once(compute_track_layers).unwrap();
        assert!(!world.resource::<LayersJob>().is_running(), "sin figura certificada");
    }

    /// GARANTIZA: si el patrón cambia mientras se calcula, la tarea se descarta y su resultado no
    /// llega a la caché del patrón nuevo.
    #[test]
    fn a_result_for_another_pattern_is_dropped() {
        let (mut world, ..) = world_with(ViewMode::LayerDensity);
        world.run_system_once(compute_track_layers).unwrap();
        assert!(world.resource::<LayersJob>().is_running());
        world.insert_resource(TrackCache { hash: Some(8), ..Default::default() });
        world.resource_mut::<FinalFigureRes>().current_hash = Some(8);
        world.run_system_once(compute_track_layers).unwrap();
        assert!(!world.resource::<LayersJob>().is_running(), "tarea del patrón viejo, soltada");
        assert!(!world.resource::<TrackCache>().layers_done);
    }

    /// GARANTIZA: «Calcular capas» pide las capas de ESE patrón y, desde un modo que no es de
    /// capas, enciende el sombreado para que el resultado se vea; en un modo de capas no cambia
    /// el modo elegido.
    #[test]
    fn pressing_calculate_requests_and_shows_the_result_without_changing_a_layer_mode() {
        let mut job = LayersJob::default();
        let mut app = RenderAppearance::default();
        press_calculate(&mut app, &mut job, 7);
        assert!(job.is_requested(7) && !job.is_requested(8));
        assert!(app.layer_shading(), "desde el papel básico se enciende el sombreado");

        for mode in [ViewMode::LayerColor, ViewMode::LayerAlpha] {
            let mut app = RenderAppearance { mode, ..RenderAppearance::default() };
            let mut job = LayersJob::default();
            press_calculate(&mut app, &mut job, 7);
            assert_eq!(app.mode, mode, "ya está en un modo de capas");
            assert!(job.is_requested(7));
        }
        let mut other = RenderAppearance { mode: ViewMode::FrontBack, ..Default::default() };
        press_calculate(&mut other, &mut job, 7);
        assert!(other.layer_shading(), "otro modo cualquiera también");
    }

    /// GARANTIZA: lo que el panel enseña: sin pedir, calculando y listas.
    #[test]
    fn the_status_follows_the_job() {
        let (mut world, ..) = world_with(ViewMode::Natural);
        let status =
            |w: &World| w.resource::<LayersJob>().status(w.resource::<TrackCache>(), Some(7));
        assert_eq!(status(&world), LayerData::NotCalculated);
        world.resource_mut::<LayersJob>().request(7);
        world.run_system_once(compute_track_layers).unwrap();
        assert_eq!(status(&world), LayerData::Calculating);
        settle(&mut world);
        assert_eq!(status(&world), LayerData::Ready);
    }

    /// GARANTIZA: las capas solo están listas con TODOS los hitos; mientras se calculan, la caché
    /// no las tiene y el estado es «calculando». Al final hay un escalón por hito, el primero es
    /// 1 capa y el último la cuenta de la figura.
    #[test]
    fn las_capas_estan_listas_solo_con_todos_los_hitos() {
        let (mut world, triangles, _) = staged_world(ViewMode::LayerDensity);
        let hitos = {
            let figure = world.resource::<FinalFigureRes>();
            crate::layer_steps::step_frames(figure.complete_track().unwrap().0).len()
        };
        assert!(hitos > 3, "la pista forzada tiene varios hitos");
        let deadline = Instant::now() + Duration::from_secs(120);
        let mut a_medias = 0;
        while !world.resource::<TrackCache>().layers_done && Instant::now() < deadline {
            world.run_system_once(compute_track_layers).unwrap();
            let cache = world.resource::<TrackCache>();
            if !cache.layers_done {
                assert!(cache.layers.steps.is_empty(), "nada se entrega a medias");
                let job = world.resource::<LayersJob>();
                assert_eq!(job.status(cache, Some(7)), LayerData::Calculating);
                a_medias += 1;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let cache = world.resource::<TrackCache>();
        assert!(cache.layers_done);
        assert!(a_medias >= hitos, "se tardó varios pasos: {a_medias}");
        assert_eq!(cache.layers.steps.len(), hitos, "un escalón por hito");
        let blend = |bar| cache.layers.steps.blend(bar);
        let first = cache.layers.steps.pair(0, blend(0.0));
        assert_eq!(first.0, 1, "el papel plano es 1 capa");
        let last = cache.layers.steps.pair(0, blend(1.0));
        assert_eq!(last.1, cache.layers.counts[0], "el último es la cuenta de la figura");
        assert_eq!(cache.layers.counts.len(), triangles);
    }

    /// GARANTIZA: cada tarea calcula UN solo hito: se lanza la de la cuenta final y una por cada
    /// hito intermedio (el papel y la figura se saben sin calcular).
    #[test]
    fn cada_tarea_calcula_un_solo_hito() {
        let (mut world, ..) = staged_world(ViewMode::LayerDensity);
        let hitos = {
            let figure = world.resource::<FinalFigureRes>();
            crate::layer_steps::step_frames(figure.complete_track().unwrap().0).len()
        };
        settle(&mut world);
        assert!(world.resource::<TrackCache>().layers_done);
        assert_eq!(world.resource::<LayersJob>().spawned() as usize, 1 + (hitos - 2));
    }

    /// GARANTIZA: si el patrón cambia a medias, los escalones ya hechos se descartan y no llegan a
    /// la caché del patrón nuevo.
    #[test]
    fn una_tarea_de_otra_huella_no_guarda_escalones() {
        let (mut world, ..) = staged_world(ViewMode::LayerDensity);
        // Hasta que haya al menos un escalón acumulado.
        let deadline = Instant::now() + Duration::from_secs(120);
        while world.resource::<LayersJob>().spawned() < 3 && Instant::now() < deadline {
            world.run_system_once(compute_track_layers).unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(world.resource::<LayersJob>().is_running());
        world.insert_resource(TrackCache { hash: Some(8), ..Default::default() });
        world.resource_mut::<FinalFigureRes>().current_hash = Some(8);
        world.run_system_once(compute_track_layers).unwrap();
        assert!(!world.resource::<LayersJob>().is_running(), "todo lo del patrón viejo, soltado");
        let cache = world.resource::<TrackCache>();
        assert!(!cache.layers_done && cache.layers.steps.is_empty());
    }

    /// La pista por etapas de `staged_world` cortada en su hito `k`: una PARCIAL que empieza ahí
    /// (sus fotogramas desde el del hito, su barra renormalizada y sus hitos desde ese).
    fn partial_from(
        mesh: &figure_protocol::FigureMesh,
        full: &engine::fold_track::FoldTrack,
        k: usize,
        keep_milestones: bool,
    ) -> engine::fold_track::FoldTrack {
        let _ = mesh;
        let f0 = full.metrics.milestones[k].frame as usize;
        let n = 3 * full.node_count();
        let arc0 = full.arc[f0];
        let mut track = full.clone();
        track.status = TrackStatus::Partial {
            reason: engine::fold_track::TrackLimit::BudgetExhausted { t_reached: 0.5 },
        };
        track.frames = full.frames[f0 * n..].to_vec();
        track.fold_t = full.fold_t[f0..].to_vec();
        track.arc = full.arc[f0..].iter().map(|a| (a - arc0) / (1.0 - arc0)).collect();
        track.pen_offsets.clear();
        track.pen_tris.clear();
        track.metrics.milestones = if keep_milestones {
            full.metrics.milestones[k..]
                .iter()
                .map(|m| {
                    let mut m = m.clone();
                    m.frame -= f0 as u32;
                    m
                })
                .collect()
        } else {
            Vec::new()
        };
        track
    }

    fn staged_parts() -> (figure_protocol::FigureMesh, engine::fold_track::FoldTrack) {
        use engine::fold_track::{FoldTrackParams, StageMode};
        use figure_protocol::{
            run_job_and_track, FigureRequest, FigureVerdict, TrackRequest, PROTOCOL,
        };
        let cp = generators::waterbomb(3, 1.0).unwrap().to_crease_pattern().unwrap();
        let req = TrackRequest {
            figure: FigureRequest {
                protocol: PROTOCOL,
                job: 1,
                cp,
                work_cap: None,
                thickness: None,
            },
            track: FoldTrackParams { staged: StageMode::Always, ..FoldTrackParams::default() },
        };
        let out = run_job_and_track(&req, |_| {}, |_| {}, || true).expect("sin cancelar");
        let FigureVerdict::Figure(mesh) = out.report.verdict else { panic!("figura") };
        (*mesh, out.track.expect("pista"))
    }

    /// GARANTIZA: una pista parcial POR ETAPAS calcula sus escalones: el primero es la cuenta
    /// GEOMÉTRICA de su primer hito (no 1: no llega al papel plano) y el último, la figura.
    #[test]
    fn compute_track_layers_calcula_la_parcial_por_etapas() {
        let (mesh, full) = staged_parts();
        let partial = partial_from(&mesh, &full, 4, true);
        let first_hito = flat_frame_counts(
            &partial,
            partial.metrics.milestones[0].frame as usize,
            mesh.thickness,
            mesh.stats.max_stack,
        )
        .expect("el hito es plano");
        assert!(first_hito.iter().any(|&c| c > 1), "el hito 4 ya tiene capas apiladas");
        let (mut world, ..) = world_of(mesh, partial, ViewMode::LayerDensity);
        settle(&mut world);
        let cache = world.resource::<TrackCache>();
        assert!(cache.layers_done, "la parcial por etapas tiene capas");
        let steps = &cache.layers.steps;
        let first: Vec<u32> =
            (0..first_hito.len()).map(|t| steps.pair(t, steps.blend(0.0)).0).collect();
        assert_eq!(first, first_hito, "primer escalón = cuenta geométrica del primer hito");
        let last = steps.pair(0, steps.blend(1.0));
        assert_eq!(last.1, cache.layers.counts[0]);
    }

    /// GARANTIZA: una parcial sin hitos (una sola etapa) no tiene escalones: no se calcula nada.
    #[test]
    fn la_parcial_sin_hitos_sigue_sin_capas() {
        let (mesh, full) = staged_parts();
        let partial = partial_from(&mesh, &full, 4, false);
        let (mut world, ..) = world_of(mesh, partial, ViewMode::LayerDensity);
        for _ in 0..3 {
            world.run_system_once(compute_track_layers).unwrap();
        }
        assert!(!world.resource::<LayersJob>().is_running());
        assert!(!world.resource::<TrackCache>().layers_done);
    }
}
