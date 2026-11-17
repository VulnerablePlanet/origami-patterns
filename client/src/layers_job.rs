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

use bevy::prelude::*;
use bevy::tasks::{futures::check_ready, AsyncComputeTaskPool, Task};

use crate::appearance::{RenderAppearance, ViewMode};
use crate::final_figure::{FigureState, FinalFigureRes};
use crate::track_layers::{self, TrackLayers};
use crate::track_systems::TrackCache;

/// Una tarea de capas en vuelo y la huella del patrón al que pertenece.
struct Running {
    hash: u64,
    task: Task<TrackLayers>,
}

/// Qué piden las capas y qué se está calculando (recurso de la APP, no de la sesión: todo lo que
/// guarda lleva la huella del patrón, así que otro patrón lo ignora).
#[derive(Resource, Default)]
pub struct LayersJob {
    /// El patrón para el que el usuario pulsó «Calcular capas».
    requested: Option<u64>,
    running: Option<Running>,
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

    /// ¿Hay una tarea en vuelo?
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// ¿Pidió el usuario las capas del patrón `hash`?
    pub fn is_requested(&self, hash: u64) -> bool {
        self.requested == Some(hash)
    }

    /// El estado de los datos de la pista `hash` (`cache` es la de ahora).
    pub fn status(&self, cache: &TrackCache, hash: Option<u64>) -> LayerData {
        if hash.is_some() && cache.hash == hash && cache.layers_done {
            LayerData::Ready
        } else if self.running.as_ref().is_some_and(|r| Some(r.hash) == hash) {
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
pub fn compute_track_layers(
    figure: Res<FinalFigureRes>,
    appearance: Res<RenderAppearance>,
    mut cache: ResMut<TrackCache>,
    mut job: ResMut<LayersJob>,
) {
    let Some(hash) = figure.current_hash else {
        drop_running(&mut job);
        return;
    };
    // Recoger: primero, para que la pasada que lanza la tarea nunca entregue en el mismo
    // fotograma. Una tarea de otro patrón se suelta (soltarla la cancela en el pool).
    if job.running.is_some() {
        let stale = job.running.as_ref().is_some_and(|r| r.hash != hash);
        if stale {
            job.running = None;
        } else if let Some(layers) = job.running.as_mut().and_then(|r| check_ready(&mut r.task)) {
            job.running = None;
            if cache.hash == Some(hash) {
                cache.layers = layers;
                cache.layers_done = true;
            }
            return;
        } else {
            return; // sigue calculando
        }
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
        (figure.complete_track(), &figure.state)
    else {
        return;
    };
    if *ready != hash {
        return;
    }
    let (track, mesh, pose) = (track.clone(), mesh.clone(), *pose);
    let task = AsyncComputeTaskPool::get()
        .spawn(async move { track_layers::track_layers(&track, &pose, &mesh) });
    job.running = Some(Running { hash, task });
}

/// Suelta la tarea en vuelo (si la hay) sin marcar el recurso cuando no había ninguna.
fn drop_running(job: &mut ResMut<LayersJob>) {
    if job.running.is_some() {
        job.running = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::final_figure::TrackState;
    use crate::track_view::TrackPose;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::tasks::TaskPool;
    use editor_core::generators;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// El mundo de un patrón real (Miura 4x4) con la pista al mando en la huella 7.
    fn world_with(mode: ViewMode) -> (World, usize, u32) {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let (mesh, track) =
            track_layers::tests::real(generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap());
        let pose = TrackPose::of(&track).unwrap();
        let (triangles, max_stack) = (track.triangles.len(), mesh.stats.max_stack);
        let mut figure = FinalFigureRes::default();
        figure.state = FigureState::Ready { hash: 7, mesh: Arc::new(mesh) };
        figure.track =
            TrackState::Complete { hash: 7, track: Arc::new(track), pose, approx: None };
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
}
