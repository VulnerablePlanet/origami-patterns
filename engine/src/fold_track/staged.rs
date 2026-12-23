//! El modo POR ETAPAS de [`FoldTrackJob`]: la pista partida en tramos entre los hitos de
//! [`crate::flat_milestones`] (cambio `estado-plano-con-capas`, lote «motor por etapas»).
//!
//! # Cómo funciona (medido en el spike `plegado-por-etapas`)
//!
//! 1. Una sola etapa primero. Si se bloquea o cuesta demasiado y el job conoce las capas de la
//!    figura ([`FoldTrackJob::with_layers`]), se encadenan los hitos desde la figura hacia el
//!    papel.
//! 2. Un TRAMO por par de hitos consecutivos: el generador de `fold_track` con `θ*` interpolado
//!    entre los dos hitos (largos de reposo y bisagras de cara con `s⁴`), sobre la malla del hito
//!    más plegado (`stage`). En un pliegue simple, giro rígido absoluto del grupo como punto de
//!    partida y 8 iteraciones de Gauss-Newton por fotograma; sin guía ni atado, cada equilibrio
//!    arranca EXTRAPOLADO de los dos anteriores (la marcha converge linealmente: 1.413 → 215 pasos
//!    en el colapso de la base pájaro). Al final del tramo (`s = 0`) se AFINA
//!    con los ángulos leídos en la rama del hito (una vuelta de 2π heredada de la marcha
//!    arrastraría la solapa) y, si el afinado se queda en un mínimo local cerca del hito, un
//!    ACERCAMIENTO lo saca: un muelle hacia el hito (un estado conocido de energía 0), cada vez
//!    más rígido, que luego se suelta. Medido en la etapa del ala de la grulla con 6
//!    numeraciones: llegaban 3; con esto, todas.
//!
//!    En un pliegue SIMPLE, además, lo que no se mueve va ATADO a la interpolación de posiciones
//!    entre los dos hitos ([`super::stage::quiet_pin`]): suelto, el solver lo desviaba y sus capas
//!    se cruzaban. Atar no vale en todo tramo: si atado no llega o estira el papel, el tramo se
//!    repite sin atar (y, si tampoco llega con la guía, sin guía).
//! 3. Cada tramo se calcula en el MARCO PROPIO de su hito más plegado, sin depender de los demás:
//!    las etapas son trabajos INDEPENDIENTES ([`StageJob`]) que avanzan por rondas, en paralelo en
//!    nativo (un hilo por etapa en curso) y uno tras otro en wasm32; el resultado es el mismo bit a
//!    bit con cualquier número de hilos. Al armar la pista, cada tramo se coloca en la POSE en que
//!    acabó el anterior (el movimiento rígido que lleva el hito, en su marco propio, a donde
//!    terminó la marcha; las poses se componen desde la figura): los empalmes salen ≤ 0,05 %·D.
//! 4. Los fotogramas de todos los tramos se REMUESTREAN a la malla de la figura (la del primer
//!    tramo): cada cara del papel es plana, así que la interpolación dentro de una cara es
//!    exacta y `frames`, `triangles`, `locate(u)` y `penetrating(k)` no cambian de forma.
//!
//! El presupuesto es COMÚN (una cuenta de unidades para el intento de una etapa, los hitos y
//! todos los tramos) con el tope [`DEFAULT_STAGED_CAP`]. Si una etapa no sale, la pista es
//! `Partial` (de ese hito a la figura) y `metrics.failure` la localiza: si fallan varias, la MÁS
//! plegada (la primera de la figura hacia el papel), como cuando se calculaban en ese orden.

use super::approx;
use super::cut::{hinge_angle_error, AngleScope, Watch};
use super::math::{self, Skyline, V3};
use super::mesh::SimMesh;
use super::model::{Model, Params, Relax};
use super::stage::{
    build_stage_mesh, kinematic_simple, make_guide, quiet_pin, strain_motion_p99, Band, Guide,
    Kinematic, Resampler, BAND_ITERS, GUIDE_ITERS,
};
use super::{
    conclude_solve, measure, FoldTrack, FoldTrackJob, FoldTrackParams, Frame, Stage, StageFailKind,
    StageFailure, TrackLimit, TrackMetrics, TrackMilestone, TrackStatus, Unfold, UnfoldStats,
    CONTINUITY_MAX, DEFAULT_STAGED_CAP, FLAT_RMS_MAX, OPEN_ANGLE,
};
use crate::cp::CreasePattern;
use crate::flat_figure::FinalFigure;
use crate::flat_layers::job::LayerParams;
use crate::flat_milestones::{
    ChainEnd, Ctx, MilestoneChain, MilestoneJob, MilestoneParams, MilestoneStep, Operation,
    OperationKind,
};
use nalgebra::Matrix3;
use std::sync::Arc;

/// Unidades de trabajo por paso de Gauss-Newton: ver `UNIT_FLOPS` en el módulo padre.
const UNIT_FLOPS: u64 = 1_000_000;
/// Tope de pasos extra al afinar el último equilibrio de un tramo (medido en el spike).
const POLISH_STEPS: u32 = 400;
/// El acercamiento al hito empieza si el afinado termina a más de esta fracción de
/// [`FLAT_RMS_MAX`] del hito.
const APPROACH_FROM: f64 = 0.5;
/// Un acercamiento solo vale si el papel se mueve casi sin estirarse: percentil 99 del estirado
/// PROPIO del movimiento (`strain_motion_p99`) a lo sumo esto. Es para salir de un mínimo local
/// CERCA del hito, no para sustituir el movimiento. MEDIDO: en la grulla los acercamientos que
/// llegan (desde 1,2e-3–1,4e-2·D del hito) estiran 1,2e-3–1,9e-3; la invertida de la Miura forzada
/// a etapas, que se queda a 10,8e-2·D, estira más de 5e-3 y sigue sin llegar.
const APPROACH_STRAIN_MAX: f64 = 5e-3;
/// Escalones del muelle del acercamiento (ver [`approach_k`]) e iteraciones por escalón.
const APPROACH_LEVELS: usize = 21;
const APPROACH_ITERS: usize = 40;
/// RESCATE con caras rígidas (Mf, ver [`StageJob::start_rescue`]): rigidez de las bisagras de
/// CARA en el rescate, en veces la de la marcha normal (en ella `kf = kc`). MEDIDO (partes H e I de
/// `menos-etapas-aproximadas`): con `kf = kc` el rescate arruga las caras (curvado p90 de 8,5° a
/// 35,3° en los colapsos); con ×100, de 3,4° a 7,5° con las mismas unidades, y ×10/×1000 dan el
/// mismo traspaso. En la marcha normal NO: ahí estropea colapsos que hoy llegan (parte I).
const RESCUE_KF_SCALE: f64 = 100.0;
/// Mallas de al menos estos nodos recorren el muelle del rescate desde el escalón 6, de dos en
/// dos (si no, desde el 0, de uno en uno). MEDIDO: así se midió Mf (`d0s1` hasta 1.453 nodos,
/// `d6s2` en el dragón, 2.778); `d6s2` estira 2–3 veces más en los colapsos pequeños (parte E) y
/// cuesta ~2,6 veces menos. El umbral cae entre los dos tamaños medidos.
const RESCUE_COARSE_NODES: usize = 2_000;
/// Tope de unidades de UN rescate (desde que empieza): agotado, la etapa vuelve a la
/// interpolación. MEDIDO: un rescate cuesta de 2.000 (3x3_FC) a 158.000 (6x6) unidades y 303.000
/// en el dragón; el tope deja un 30 % sobre este. Sin él, un rescate patológico se comería el tope
/// de toda la pista ([`DEFAULT_STAGED_CAP`]), que el rescate también respeta.
const RESCUE_UNITS_CAP: u64 = 400_000;
/// Unidades que cada etapa en curso avanza por RONDA (la unidad de reparto entre hilos y de
/// cancelación: ~5 pasos de Gauss-Newton de la grulla, ~0,1 s).
pub(super) const ROUND_UNITS: u64 = 256;
/// Nodos más aristas por unidad de trabajo al GENERAR un fotograma de un pliegue simple (un giro
/// o una interpolación por nodo y el estirado por arista, ~40 operaciones cada uno: 25.000 ≈
/// [`UNIT_FLOPS`]).
const GEN_ITEMS_PER_UNIT: u64 = 25_000;

/// Rigidez del muelle del escalón `level` del acercamiento: de 1e-8 (por debajo de las bisagras,
/// `kc·le` ~ 1e-7) a 1e2 (por encima de las barras, `kb/L` ≤ 1e3), ×√10 por escalón.
fn approach_k(level: usize) -> f64 {
    1e-8 * 10f64.powf(level as f64 / 2.0)
}

/// Qué sale de un rescate que terminó.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RescueVerdict {
    /// Llegó al hito estirando como un movimiento físico: etapa CERTIFICADA, sin marca.
    Certified,
    /// Llegó estirando más: compite con la interpolación (gana el que menos estira) y sigue
    /// APROXIMADA. Sin tope propio: con uno de 0,1, un cuadrúpedo del diseño en rejilla cambiaba
    /// un rescate que estiraba 0,103 por una interpolación que estiraba 0,35 y además saltaba.
    Candidate,
    /// No llegó o saltó: la interpolación de siempre.
    Fallback,
}

/// El veredicto de un rescate con su estirado propio p99 (`strain`), la distancia del final al
/// hito (`end_rms`) y el mayor salto entre fotogramas (`disp_max`), fracciones de D.
fn rescue_verdict(strain: f64, end_rms: f64, disp_max: f64) -> RescueVerdict {
    let arrived = end_rms <= FLAT_RMS_MAX && disp_max <= CONTINUITY_MAX;
    if !arrived || strain.is_nan() {
        RescueVerdict::Fallback
    } else if strain <= APPROACH_STRAIN_MAX {
        RescueVerdict::Certified
    } else {
        RescueVerdict::Candidate
    }
}

/// Los `Params` del rescate: los de la marcha con las caras [`RESCUE_KF_SCALE`] veces más rígidas.
fn rescue_params(p: Params) -> Params {
    Params { kf: p.kf * RESCUE_KF_SCALE, ..p }
}

/// Escalón de arranque del muelle del rescate y escalones que avanza cada vez, para una malla de
/// `nodes` nodos (ver [`RESCUE_COARSE_NODES`]).
fn rescue_steps(nodes: usize) -> (usize, usize) {
    if nodes >= RESCUE_COARSE_NODES {
        (6, 2)
    } else {
        (0, 1)
    }
}

/// Interruptores de TEST del rescate.
#[derive(Debug, Clone, Default)]
pub(super) struct TestRescue {
    /// Etapas cuya marcha se anula (como `force_fail`) pero que SÍ intentan el rescate.
    pub stages: Vec<usize>,
    /// Sin rescate (la pista de la v0.2.0).
    pub off: bool,
    /// Etapas cuyo rescate NUNCA certifica: compite siempre con la interpolación.
    pub compete: Vec<usize>,
}

/// ¿El último equilibrio de una etapa estira el papel más de lo que admite un movimiento
/// ([`APPROACH_STRAIN_MAX`], percentil 99 del estirado propio)? MEDIDO en el ala de la grulla:
/// con lo quieto atado el ala llega, pero estirando 8,9e-3 (FOLD) y 2,8e-2 (documento).
fn overstretched(u: &Unfold) -> bool {
    strain_motion_p99(&u.mesh, &u.x, u.t, u.model.p.power, 1e-3) > APPROACH_STRAIN_MAX
}

/// Ángulo de cada bisagra en `x` en la rama más cercana a su objetivo en el hito (`s = 0`).
fn hinge_branches(model: &Model, x: &[V3]) -> Vec<f64> {
    model
        .mesh
        .hinges
        .iter()
        .map(|h| {
            let target = model.target(h, 0.0);
            match math::dihedral(&x[h.c], &x[h.d], &x[h.a], &x[h.b]) {
                Some((t, _)) => math::unwrap(t, target),
                None => target,
            }
        })
        .collect()
}

/// Hilos por defecto para las etapas: los núcleos de la máquina en nativo; uno en wasm32 (sin
/// hilos).
pub(super) fn default_threads() -> usize {
    #[cfg(target_arch = "wasm32")]
    {
        1
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::thread::available_parallelism().map_or(1, |n| n.get())
    }
}

/// Lo que todas las etapas leen (compartido, inmutable).
struct Env<'a> {
    ctx: &'a Ctx,
    chain: &'a MilestoneChain,
    common: &'a Arc<SimMesh>,
    /// La etapa más plegada que se calcula: su malla es la común.
    top: usize,
    /// Hilos para medir los fotogramas de una etapa al terminarla.
    threads: usize,
    /// Etapas cuyo resolvedor físico se anula (solo tests).
    force_fail: &'a [usize],
    /// Variante única del tramo aproximado (solo medidas).
    variant: Option<approx::Variant>,
    /// Interruptores de test del rescate.
    test_rescue: &'a TestRescue,
    /// La cancelación ([`FoldTrackJob::with_keep_going`]), que se mira dentro de la ronda.
    keep_going: Option<&'a (dyn Fn() -> bool + Send + Sync)>,
}

impl Env<'_> {
    /// ¿Sigue? (sin consulta de cancelación, siempre). Solo LEE: no cambia el resultado.
    fn go(&self) -> bool {
        self.keep_going.is_none_or(|f| f())
    }
}

/// La operación de un tramo FUSIONADO del hito `lo` al `hi` (no consecutivos): un colapso que
/// pliega de un tirón lo que los hitos intermedios plegaban uno a uno.
fn fused_op(chain: &MilestoneChain, lo: usize, hi: usize) -> Operation {
    let before = &chain.milestones[lo].assignment;
    let creases: Vec<usize> =
        chain.milestones[hi].folded().into_iter().filter(|&c| !before[c].is_fold()).collect();
    Operation {
        kind: OperationKind::Collapse,
        crease: creases.first().copied().unwrap_or(0),
        creases,
        faces: Vec::new(),
        flipped: Vec::new(),
        n: [0.0, 0.0],
        o: 0.0,
    }
}

/// La operación de la etapa `i` (que acaba en el hito `i + 1`) si empieza en el hito `lo`: la de la
/// cadena, o la del tramo fusionado.
fn stage_op(chain: &MilestoneChain, i: usize, lo: usize) -> Option<Operation> {
    if lo == i {
        chain.milestones[i].op.clone()
    } else {
        Some(fused_op(chain, lo, i + 1))
    }
}

/// El hito de arranque de la etapa `f` fusionada hasta `proposed`, ajustado para que la pista siga
/// CONTIGUA: una etapa de `spans` (`(i, lo)`) que queda dentro (`proposed ≤ i < f`) y ya estaba
/// fusionada más abajo (`lo < proposed`) arrastra la fusión hasta su `lo`.
fn fused_lo(proposed: usize, f: usize, spans: &[(usize, usize)]) -> usize {
    spans
        .iter()
        .filter(|&&(i, _)| i >= proposed && i < f)
        .map(|&(_, lo)| lo)
        .fold(proposed, usize::min)
}

/// Una etapa terminada: fotogramas de la figura hacia el papel, ya en la malla común y con el
/// `t` global, en el marco propio de su hito más plegado.
struct DoneStage {
    i: usize,
    /// El hito donde empieza (`i` salvo en una etapa fusionada).
    lo: usize,
    frames: Vec<Frame>,
    units: u64,
    /// Movimiento rígido que lleva el hito menos plegado (marco propio) a donde acabó la etapa:
    /// la pose de arranque de la etapa siguiente.
    pose: (Matrix3<f64>, V3),
    /// Percentil 99 del estirado propio del movimiento (el mayor de sus fotogramas).
    strain: f64,
    /// MEDIDOS al terminar la etapa, en su marco propio (son medidas rígidas): triángulos con
    /// traspaso MARCADO y percentil 99 del estirado de cada fotograma (en el orden de `frames`),
    /// y triángulos con traspaso estricto en el primero (el hito más plegado).
    pen: Vec<Vec<u32>>,
    strain_p99: Vec<f64>,
    first_raw: u32,
    /// `Some` si la etapa es un TRAMO APROXIMADO: por qué el camino físico no llegó y lo medido.
    approx: Option<ApproxDone>,
}

/// Lo que se sabe de un tramo aproximado al terminarlo.
struct ApproxDone {
    info: FailInfo,
    strain: f64,
    disp_max: f64,
    by_face: bool,
    physical_units: u64,
}

/// Por qué no salió una etapa.
#[derive(Clone)]
struct FailInfo {
    kind: StageFailKind,
    limit: TrackLimit,
    op: Option<OperationKind>,
    creases: Vec<u32>,
    faces: Vec<u32>,
}

/// Un pliegue SIMPLE GENERADO en curso ([`Kinematic`]): fotogramas de `s = 1` a `s = 0`.
struct Generated {
    mesh: Arc<SimMesh>,
    kin: Kinematic,
    /// La franja de la bisagra, relajada en local (`None` si no hay).
    band: Option<Band>,
    /// El último fotograma GENERADO (antes de relajar la franja).
    prev: Vec<V3>,
    frames: Vec<Frame>,
    s: f64,
    ds: f64,
    stats: UnfoldStats,
}

enum JobState {
    /// Malla (si aún no está) y arranque de un intento.
    Begin,
    Generate(Box<Generated>),
    Unfold(Box<Unfold>),
    /// La etapa llegó a su hito: se mide por lotes.
    Measure(Box<Measured>),
    Reached(Box<DoneStage>),
    Failed(Box<FailInfo>),
}

/// Una etapa como trabajo INDEPENDIENTE: su malla, su intento en curso y sus reintentos.
struct StageJob {
    i: usize,
    /// El hito donde empieza la etapa: `i`, o uno menos plegado si se FUSIONÓ con las siguientes
    /// (ver [`StageJob::rescue`]).
    lo: usize,
    /// Fusiones hechas: 0, 1 (con la siguiente) o 2 (hasta el papel).
    fused: u8,
    state: JobState,
    mesh: Option<Arc<SimMesh>>,
    resampler: Option<Resampler>,
    /// Reintento SIN la guía rígida (la guía falló) y SIN atar lo quieto (atada no llegó o
    /// estiró el papel).
    plain: bool,
    unpinned: bool,
    /// Vigilancia del intento en curso (corte temprano, ver [`Watch`]).
    watch: Watch,
    /// El intento en curso se cortó antes de llegar al final (ver [`StageJob::march`]).
    cut: bool,
    /// Por qué falló la etapa SOLA, antes de fusionarla: si ninguna fusión la rescata, es lo que
    /// se informa (la operación, los pliegues y las caras de la etapa, no los del colapso
    /// fusionado).
    first_fail: Option<FailInfo>,
    /// Qué pliegues miden el error angular del corte temprano en el tramo del intento (de `lo` a
    /// `i`): ver [`AngleScope`].
    scope: AngleScope,
    /// Reintento RESUELTO de un pliegue simple cuya generación no valió.
    solved: bool,
    /// El resolvedor físico de esta etapa está anulado (solo tests): no hay fusiones.
    forced: bool,
    /// La etapa se resuelve como TRAMO APROXIMADO (ver [`super::approx`]) y la causa por la que
    /// el camino físico no llegó.
    approx: Option<FailInfo>,
    /// El tramo aproximado salió por la variante de caras rígidas.
    by_face: bool,
    /// ¿El intento en curso va con la guía rígida? ¿Con lo quieto atado? ¿Generado?
    guided: bool,
    pinned: bool,
    generated: bool,
    /// Unidades gastadas por la etapa (todos sus intentos) y al empezar el intento en curso.
    units: u64,
    attempt_start: u64,
    stats: UnfoldStats,
    /// `s` local del intento en curso (1 → 0), para el avance.
    s: f64,
    /// RESCATE (ver [`StageJob::start_rescue`]): la causa del fallo físico que lo abrió (`Some`
    /// desde que empieza: no hay un segundo rescate), si el intento en curso es el rescate, las
    /// unidades de la etapa al empezarlo y lo que dio si llegó al hito como CANDIDATO.
    rescue_cause: Option<FailInfo>,
    sprung: bool,
    rescue_start: u64,
    rescued: Option<Box<Rescued>>,
    /// La marcha se anuló por el interruptor de test del rescate (el rescate sí se intenta).
    test_rescue: bool,
}

/// Lo que dio un rescate que llegó a su hito estirando de forma admisible (candidato).
struct Rescued {
    frames: Vec<Frame>,
    strain: f64,
}

impl StageJob {
    fn new(i: usize) -> StageJob {
        StageJob {
            i,
            lo: i,
            fused: 0,
            state: JobState::Begin,
            mesh: None,
            resampler: None,
            plain: false,
            unpinned: false,
            watch: Watch::default(),
            cut: false,
            first_fail: None,
            scope: AngleScope::Off,
            solved: false,
            forced: false,
            approx: None,
            by_face: false,
            guided: false,
            pinned: false,
            generated: false,
            units: 0,
            attempt_start: 0,
            stats: UnfoldStats::default(),
            s: 1.0,
            rescue_cause: None,
            sprung: false,
            rescue_start: 0,
            rescued: None,
            test_rescue: false,
        }
    }

    fn finished(&self) -> bool {
        matches!(self.state, JobState::Reached(_) | JobState::Failed(_))
    }

    fn failed(&self) -> bool {
        matches!(self.state, JobState::Failed(_))
    }

    /// RESCATE de una etapa que terminó sin llegar a su hito (bloqueada o con un salto): se
    /// FUSIONA con la siguiente menos plegada (las dos de un tirón, sin guía ni atado, como un
    /// colapso) y, si tampoco llega, con todas hasta el papel. Devuelve el nuevo hito de arranque
    /// (las etapas de `lo..i` quedan dentro de esta y sobran), o `None` si no hay rescate.
    ///
    /// MEDIDO con sondas en Miura 3x3/4x4 y waterbomb 3/5 forzados a etapas: de 9 etapas que no
    /// llegaban (7 invertidas), fusionadas con la siguiente llegan 5 y fusionadas hasta el papel
    /// las 9: el desplegado de una etapa entera, que ya era la pista de estos patrones.
    fn rescue(&mut self) -> Option<usize> {
        let JobState::Failed(info) = &self.state else { return None };
        if self.forced || self.approx.is_some() {
            return None;
        }
        if !matches!(info.kind, StageFailKind::Blocked | StageFailKind::Discontinuous) {
            return None;
        }
        let lo = match self.fused {
            0 if self.lo > 1 => {
                self.fused = 1;
                self.lo - 1
            }
            0 | 1 if self.lo > 0 => {
                self.fused = 2;
                0
            }
            _ => return None,
        };
        if self.first_fail.is_none() {
            self.first_fail = Some((**info).clone());
        }
        self.lo = lo;
        self.state = JobState::Begin;
        self.mesh = None;
        self.resampler = None;
        self.plain = false;
        self.unpinned = false;
        self.solved = false;
        self.s = 1.0;
        Some(lo)
    }

    /// Avance de la etapa (0 al empezar, 1 al acabar).
    fn progress(&self) -> f64 {
        if self.finished() {
            1.0
        } else {
            1.0 - self.s
        }
    }

    /// Una ronda: pasos atómicos hasta gastar `budget` unidades o terminar. Devuelve el gasto.
    fn round(&mut self, env: &Env, budget: u64) -> u64 {
        let mut spent = 0;
        // la cancelación se mira antes de CADA paso atómico, no solo al cerrar la ronda
        while !self.finished() && spent < budget && env.go() {
            let cost = self.step(env);
            self.units += cost;
            spent += cost;
        }
        spent
    }

    /// Un paso atómico. Devuelve su coste en unidades.
    fn step(&mut self, env: &Env) -> u64 {
        match std::mem::replace(&mut self.state, JobState::Begin) {
            JobState::Begin => self.begin(env),
            JobState::Generate(g) => self.generate(g, env),
            JobState::Measure(m) => self.measure(m, env),
            JobState::Unfold(u) if u.t <= 1e-12 => self.polish(u, env),
            JobState::Unfold(u) => self.march(u, env),
            done => {
                self.state = done;
                0
            }
        }
    }

    fn fail(&mut self, kind: StageFailKind, limit: TrackLimit, op: Option<OperationKind>) {
        self.fail_with(kind, limit, op, Vec::new(), Vec::new());
    }

    fn fail_with(
        &mut self,
        kind: StageFailKind,
        limit: TrackLimit,
        op: Option<OperationKind>,
        creases: Vec<u32>,
        faces: Vec<u32>,
    ) {
        self.state = JobState::Failed(Box::new(FailInfo { kind, limit, op, creases, faces }));
    }

    fn add_stats(&mut self, stats: &UnfoldStats) {
        self.stats.solves += stats.solves;
        self.stats.lm_steps += stats.lm_steps;
        self.stats.retries += stats.retries;
        self.stats.unconverged += stats.unconverged;
        self.stats.jumps += stats.jumps;
    }

    /// Malla de la etapa (la primera vez) y arranque de un intento, en el marco propio del hito
    /// más plegado.
    fn begin(&mut self, env: &Env) -> u64 {
        let i = self.i;
        let (hi, lo) = (&env.chain.milestones[i + 1], &env.chain.milestones[self.lo]);
        let mut cost = 1;
        if self.mesh.is_none() {
            if i == env.top && self.lo == i {
                self.mesh = Some(Arc::clone(env.common));
            } else {
                cost = 1 + hi.figure.triangles.len() as u64 / 200;
                match build_stage_mesh(env.ctx, hi, lo) {
                    Ok(m) => {
                        let m = Arc::new(m);
                        self.resampler = Some(Resampler::new(env.common, &m));
                        self.mesh = Some(m);
                    }
                    Err(p) => {
                        self.fail(StageFailKind::BadMesh, TrackLimit::BadMesh(p.into()), None);
                        return cost;
                    }
                }
            }
        }
        let mesh = Arc::clone(self.mesh.as_ref().expect("malla de etapa"));
        if self.approx.is_some() {
            return cost + self.approximate(mesh, env);
        }
        let test_rescue = env.test_rescue.stages.contains(&i);
        if !self.sprung
            && (test_rescue || env.force_fail.iter().any(|&f| f == i || f == usize::MAX))
        {
            // interruptor de test: el resolvedor físico no llega y no hay fusiones
            self.forced = true;
            self.test_rescue = test_rescue;
            let op = stage_op(env.chain, i, self.lo);
            let creases: Vec<u32> = op
                .as_ref()
                .map(|o| o.creases.iter().map(|&c| c as u32).collect())
                .unwrap_or_default();
            let faces: Vec<u32> = op
                .as_ref()
                .map(|o| o.faces.iter().map(|&f| f as u32).collect())
                .unwrap_or_default();
            let limit = TrackLimit::Blocked { rms_to_plane: 1.0, stuck_creases: creases.clone() };
            self.fail_with(StageFailKind::Blocked, limit, op.map(|o| o.kind), creases, faces);
            return cost;
        }
        self.watch = Watch::default();
        self.scope = AngleScope::of(env.chain, self.lo, i);
        let x: Vec<V3> = mesh.fig.clone();
        // una etapa fusionada va sin guía ni atado, como un colapso
        let op: Option<&Operation> = lo.op.as_ref().filter(|_| self.lo == i);
        // pliegue SIMPLE: primero GENERADO (giro rígido + interpolación + franja de la bisagra),
        // sin el resolvedor global; si no vale, se resuelve como antes
        self.generated = false;
        if !self.solved {
            let p = Params::staged();
            if let Some(kin) = op.and_then(|o| kinematic_simple(hi, lo, o, &mesh, p.power)) {
                // el paso inicial: el nodo de X más lejano del eje se desplaza ~0,8·dmax
                let ds = p.dt0.min(0.8 * p.dmax / (std::f64::consts::PI * kin.reach().max(1e-9)));
                let band = Band::new(&kin, &mesh, Params { iters: BAND_ITERS, ..Params::staged() });
                cost += band.as_ref().map_or(0, |b| b.nodes() as u64 / 200);
                self.generated = true;
                self.guided = false;
                self.pinned = false;
                self.attempt_start = self.units;
                self.s = 1.0;
                self.state = JobState::Generate(Box::new(Generated {
                    mesh,
                    kin,
                    band,
                    prev: x.clone(),
                    frames: vec![Frame { t: 1.0, x, snap: false }],
                    s: 1.0,
                    ds: ds.max(p.dtmin),
                    stats: UnfoldStats::default(),
                }));
                return cost;
            }
        }
        let guide: Option<Guide> = op
            .filter(|o| o.kind == OperationKind::Simple && !self.plain)
            .and_then(|o| make_guide(hi, o, &mesh));
        // pliegue SIMPLE: lo quieto, atado a su trayectoria entre los dos hitos
        let pin = op
            .filter(|o| o.kind == OperationKind::Simple && !self.unpinned)
            .and_then(|_| quiet_pin(env.ctx, hi, lo, &mesh));
        let mut params = Params::staged();
        if guide.is_some() {
            params.iters = GUIDE_ITERS;
        }
        if self.sprung {
            params = rescue_params(params);
        }
        let mut model = Model::new(Arc::clone(&mesh), params);
        self.pinned = pin.is_some();
        if !self.sprung && op.is_none_or(|o| o.kind == OperationKind::Collapse) {
            model.sched = super::model::trial_windows(&mesh);
        }
        model.pin = pin;
        let sky = Skyline::new(mesh.paper.len(), &model.adjacency());
        let step_cost = 1 + sky.flops() / UNIT_FLOPS;
        let cur: Vec<f64> = mesh
            .hinges
            .iter()
            .map(|h| match math::dihedral(&x[h.c], &x[h.d], &x[h.a], &x[h.b]) {
                Some((t, _)) => math::unwrap(t, h.theta_fig),
                None => h.theta_fig,
            })
            .collect();
        let dt = model.p.dt0;
        let frames = vec![Frame { t: 1.0, x: x.clone(), snap: false }];
        self.guided = guide.is_some();
        self.attempt_start = self.units;
        self.s = 1.0;
        // RESCATE: sin marcha. El papel arranca en el hito más plegado con los objetivos del menos
        // plegado (`t = 0`) y el muelle del acercamiento tira de él hacia ese hito desde el
        // principio, cada vez más rígido, y luego se suelta (ver [`StageJob::polish`])
        let (mut t, mut approach, mut approached, mut polish) = (1.0, None, None, None);
        if self.sprung {
            let lo_x = mesh.lo.as_ref().expect("hito del rescate");
            let Some((rot, tr)) = measure::kabsch(lo_x, &x) else {
                // sin pose del hito no hay muelle: la interpolación de siempre
                self.sprung = false;
                self.approx = self.rescue_cause.clone();
                return cost;
            };
            let (from, _) = rescue_steps(env.common.paper.len());
            let anchor: Vec<V3> = lo_x.iter().map(|p| rot * p + tr).collect();
            model.anchor = Some((anchor, approach_k(from)));
            model.p.iters = APPROACH_ITERS;
            let num = |n: &str, d: f64| std::env::var(n).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
            let k = num("T_K", 0.0);
            if k > 0.0 {
                let gap = num("T_GAP", 0.5) * env.ctx.thickness / env.ctx.d;
                eprintln!("  contacto k {k} gap {gap:.1e} nodos {} tris {}", mesh.paper.len(), mesh.tris.len());
                let mut c = super::model::Sides::new(&mesh, k, gap, num("T_PASO", 0.02));
                c.refresh(&mesh, &x);
                model.contact = Some(std::cell::RefCell::new(c));
                model.p.iters = num("T_ITERS", 40.0) as usize;
            }
            t = 0.0;
            approach = Some(from);
            approached = Some(measure::rms_aligned(&x, lo_x));
            polish = Some((Relax::start(&model, x.clone(), cur.clone(), 0.0), 0));
        }
        self.state = JobState::Unfold(Box::new(Unfold {
            mesh,
            model,
            sky,
            step_cost,
            start: x.clone(),
            x,
            cur,
            t,
            dt,
            frames,
            relax: None,
            stats: UnfoldStats::default(),
            units_at_start: 0,
            guide,
            polish,
            approach,
            approached,
            ending_path: Vec::new(),
            prev: None,
        }));
        cost
    }

    /// Un fotograma del pliegue simple GENERADO (de `s = 1` a `s = 0`), con el paso adaptado para
    /// que ningún nodo se desplace más de `dmax` entre fotogramas; al llegar a `s = 0`, la etapa
    /// termina como cualquier otra.
    fn generate(&mut self, mut g: Box<Generated>, env: &Env) -> u64 {
        let p = Params::staged();
        // generar el fotograma (un giro o una interpolación por nodo) y medir su estirado (una
        // pasada por las aristas)
        let cost = 1 + (g.mesh.paper.len() + g.mesh.edges.len()) as u64 / GEN_ITEMS_PER_UNIT;
        let sn = if g.s <= g.ds + 1e-12 { 0.0 } else { g.s - g.ds };
        let mut x = g.kin.at(sn);
        // el paso se mide en lo GENERADO (la franja relajada se mueve con ello)
        let disp = measure::max_displacement(&x, &g.prev);
        if disp > 0.9 * p.dmax && g.ds > p.dtmin * 1.0001 {
            g.ds *= 0.5;
            g.stats.retries += 1;
            self.state = JobState::Generate(g);
            return cost;
        }
        g.prev.clone_from(&x);
        let mut cost = cost;
        if let Some(band) = g.band.as_mut() {
            let steps = band.relax(&mut x, sn);
            g.stats.lm_steps += steps;
            cost += steps * (1 + band.step_flops / UNIT_FLOPS);
        }
        g.stats.solves += 1;
        // un fotograma que estira el papel más de lo que admite un movimiento: la etapa se
        // resuelve como antes, sin esperar al final (MEDIDO: el ala de la grulla pasa de 5e-3
        // hacia s = 0,9)
        if strain_motion_p99(&g.mesh, &x, sn, p.power, 1e-3) > APPROACH_STRAIN_MAX {
            self.add_stats(&g.stats);
            self.solved = true;
            self.state = JobState::Begin;
            return cost;
        }
        g.frames.push(Frame { t: sn, x, snap: false });
        g.s = sn;
        self.s = sn;
        if disp < 0.35 * p.dmax {
            g.ds = (g.ds * 2.0).min(p.dt0);
        }
        if sn > 0.0 {
            self.state = JobState::Generate(g);
            return cost;
        }
        let Generated { mesh, frames, stats, .. } = *g;
        cost + self.finish_frames(mesh, frames, stats, None, env)
    }

    /// Un paso de la marcha de `s = 1` a `s = 0`.
    fn march(&mut self, mut u: Box<Unfold>, env: &Env) -> u64 {
        let mut cost = u.step_cost;
        match u.relax.take() {
            None => {
                // próximo equilibrio: t baja `dt`
                let tn = if u.t <= u.dt + 1e-12 { 0.0 } else { u.t - u.dt };
                // con guía (pliegue simple), el punto de partida es el giro rígido ABSOLUTO del
                // grupo desde el estado inicial de la etapa
                let mut guess = match (&u.guide, &u.prev) {
                    (Some(g), _) => g.rotate(&u.start, g.sign * std::f64::consts::PI * (1.0 - tn)),
                    // sin guía, el punto de partida se EXTRAPOLA de los dos últimos equilibrios
                    (None, Some((xp, tp))) if u.model.pin.is_none() && *tp > u.t => {
                        let r = (u.t - tn) / (tp - u.t);
                        u.x.iter().zip(xp).map(|(x, p)| x + (x - p) * r).collect()
                    }
                    (None, _) => u.x.clone(),
                };
                // lo quieto atado (rígido) parte de su trayectoria
                if let Some(pin) = &u.model.pin {
                    let w = u.model.schedule(tn);
                    for (i, &k) in pin.k.iter().enumerate() {
                        if k >= super::stage::PIN_K {
                            guess[i] = pin.target(i, w);
                        }
                    }
                }
                let relax = Relax::start(&u.model, guess, u.cur.clone(), tn);
                u.relax = Some((relax, tn));
                cost = 1;
            }
            Some((mut relax, tn)) => {
                relax.step(&u.model, &mut u.sky);
                u.stats.lm_steps += 1;
                if relax.finished(&u.model) {
                    let (before, t_before, jumps) = (u.x.clone(), u.t, u.stats.jumps);
                    conclude_solve(&mut u, relax, tn);
                    if u.t != t_before {
                        // un equilibrio aceptado: el anterior sirve para extrapolar, salvo tras un
                        // salto (el camino no es suave)
                        u.prev = (u.stats.jumps == jumps).then_some((before, t_before));
                    }
                    // atar lo quieto no puede ESTIRAR el papel: en cuanto un fotograma lo
                    // estira, la etapa se repite sin atar (sin esperar al final del tramo)
                    if u.model.pin.is_some() && overstretched(&u) {
                        self.add_stats(&u.stats);
                        self.unpinned = true;
                        self.state = JobState::Begin;
                        return cost;
                    }
                    // CORTE TEMPRANO ([`super::cut`]): una marcha que ya no puede llegar acaba
                    // aquí, como fallida (el afinado y el acercamiento del final no se tocan)
                    if u.t != t_before && u.t > 1e-12 {
                        let lo = u.mesh.lo.as_ref().expect("malla de etapa");
                        let off = measure::rms_aligned(&u.x, lo);
                        let err = hinge_angle_error(&u.mesh, &u.model, &u.cur, u.t, &self.scope);
                        if self.watch.observe(off, err).is_some() && std::env::var_os("T_SINCORTE").is_none() {
                            let Unfold { mesh, frames, stats, .. } = *u;
                            self.cut = true;
                            return cost + self.finish_frames(mesh, frames, stats, None, env);
                        }
                    }
                } else {
                    u.relax = Some((relax, tn));
                }
            }
        }
        self.s = u.t;
        self.state = JobState::Unfold(u);
        cost
    }

    /// Afina el último equilibrio de la etapa (en `s = 0`) hasta converger del todo: el hito es
    /// el mínimo de energía 0.
    fn polish(&mut self, mut u: Box<Unfold>, env: &Env) -> u64 {
        let cost = u.step_cost;
        // el afinado lee los ángulos en la rama del hito: un pliegue plano a ±π no tiene vuelta
        // definida y una vuelta de 2π heredada de la marcha arrastraría la solapa alrededor
        let (mut r, mut extra) = u.polish.take().unwrap_or_else(|| {
            let cur = hinge_branches(&u.model, &u.x);
            (Relax::start(&u.model, u.x.clone(), cur, 0.0), 0)
        });
        // ACERCAMIENTO en curso: un muelle hacia el hito, cada vez más rígido
        if let Some(level) = u.approach {
            if !r.finished(&u.model) {
                r.step(&u.model, &mut u.sky);
                u.stats.lm_steps += 1;
                u.polish = Some((r, extra));
                self.state = JobState::Unfold(u);
                return cost;
            }
            u.ending_path.append(&mut r.path);
            let next = level + if self.sprung { rescue_steps(env.common.paper.len()).1 } else { 1 };
            if self.sprung {
                self.s = (1.0 - next as f64 / APPROACH_LEVELS as f64).max(0.0);
            }
            if next < APPROACH_LEVELS {
                if let Some((_, k)) = u.model.anchor.as_mut() {
                    *k = approach_k(next);
                }
                u.approach = Some(next);
                let r2 = Relax::start(&u.model, r.x.clone(), r.cur.clone(), 0.0);
                u.polish = Some((r2, extra));
            } else {
                // se suelta el muelle: los ángulos se leen en la rama del hito (un pliegue
                // plano a ±π no tiene vuelta definida) y se afina sin muelle
                u.model.anchor = None;
                u.model.contact = None;
                u.approach = None;
                let cur = hinge_branches(&u.model, &r.x);
                u.polish = Some((Relax::start(&u.model, r.x.clone(), cur, 0.0), 0));
            }
            self.state = JobState::Unfold(u);
            return cost;
        }
        let go = !r.finished(&u.model) || (r.gmax > u.model.p.gtol && extra < POLISH_STEPS);
        if go {
            if r.finished(&u.model) {
                u.ending_path.append(&mut r.path);
                r = Relax::start(&u.model, r.x.clone(), r.cur.clone(), 0.0);
            }
            r.step(&u.model, &mut u.sky);
            u.stats.lm_steps += 1;
            extra += 1;
        }
        if go && extra <= POLISH_STEPS {
            u.polish = Some((r, extra));
            self.state = JobState::Unfold(u);
            return cost;
        }
        u.ending_path.append(&mut r.path);
        // ¿se quedó en un mínimo local cerca del hito? Acercamiento: el hito es un estado
        // CONOCIDO de energía 0; un muelle hacia él (rígido de menos a más) saca el papel del
        // mínimo local por un camino continuo de equilibrios, y luego se suelta
        let lo = u.mesh.lo.as_ref().expect("malla de etapa");
        let off = measure::rms_aligned(&r.x, lo);
        if u.approached.is_none() && off > APPROACH_FROM * FLAT_RMS_MAX {
            if let Some((rot, tr)) = measure::kabsch(lo, &r.x) {
                u.approached = Some(off);
                let anchor: Vec<V3> = lo.iter().map(|p| rot * p + tr).collect();
                u.model.anchor = Some((anchor, approach_k(0)));
                u.model.p.iters = APPROACH_ITERS;
                u.approach = Some(0);
                let r2 = Relax::start(&u.model, r.x.clone(), r.cur.clone(), 0.0);
                u.polish = Some((r2, extra));
                self.state = JobState::Unfold(u);
                return cost;
            }
        }
        // terminado: los iterados salen como fotogramas si el equilibrio se movió
        let dmax = u.model.p.dmax;
        if measure::max_displacement(&r.x, &u.x) > 1e-9 {
            let mut last = u.x.clone();
            for p in &u.ending_path {
                if measure::max_displacement(p, &last) >= 0.5 * dmax {
                    u.frames.push(Frame { t: 0.0, x: p.clone(), snap: true });
                    last = p.clone();
                }
            }
            u.frames.push(Frame { t: 0.0, x: r.x.clone(), snap: false });
        }
        u.x = r.x;
        cost + self.finish(u, env)
    }

    /// La etapa llegó al final: ¿llegó a su hito? Si no, se reintenta (sin atar, sin guía) o
    /// queda fallida. Si llegó, mide sus fotogramas (traspaso y estirado) aquí, en el trabajo de
    /// la etapa (en su hilo), y devuelve el coste de esa medida.
    fn finish(&mut self, u: Box<Unfold>, env: &Env) -> u64 {
        let Unfold { mesh, frames, stats, approached, .. } = *u;
        self.finish_frames(mesh, frames, stats, approached, env)
    }

    /// [`StageJob::finish`] con los fotogramas de la etapa (resueltos o generados).
    fn finish_frames(
        &mut self,
        mesh: Arc<SimMesh>,
        frames: Vec<Frame>,
        stats: UnfoldStats,
        approached: Option<f64>,
        env: &Env,
    ) -> u64 {
        let i = self.i;
        let cut = std::mem::take(&mut self.cut);
        let op = stage_op(env.chain, i, self.lo);
        let lo = mesh.lo.as_ref().expect("malla de etapa");
        let end = &frames.last().expect("fotogramas").x;
        let rms = measure::rms_aligned(end, lo);
        let mut disp_max = 0.0f64;
        for k in 1..frames.len() {
            disp_max = disp_max.max(measure::max_displacement(&frames[k].x, &frames[k - 1].x));
        }
        self.add_stats(&stats);
        let faces: Vec<u32> =
            op.as_ref().map(|o| o.faces.iter().map(|&f| f as u32).collect()).unwrap_or_default();
        let op_creases: Vec<u32> =
            op.as_ref().map(|o| o.creases.iter().map(|&c| c as u32).collect()).unwrap_or_default();
        let kind = op.as_ref().map(|o| o.kind);
        let power = Params::staged().power;
        let strain = frames
            .iter()
            .enumerate()
            .filter(|(k, _)| *k > 0 && k + 1 < frames.len())
            .map(|(_, f)| strain_motion_p99(&mesh, &f.x, f.t, power, 1e-3))
            .fold(0.0f64, f64::max);
        // RESCATE terminado: certificado sigue como cualquier etapa física; si no, la etapa pasa a
        // aproximada con la causa ORIGINAL, y el candidato compite con la interpolación
        if std::mem::take(&mut self.sprung) {
            eprintln!("  rescate etapa {i} lo {} estirado {strain:.4} rms {rms:.1e} u {}", self.lo, self.units - self.rescue_start);
            let verdict = match rescue_verdict(strain, rms, disp_max) {
                RescueVerdict::Certified if env.test_rescue.compete.contains(&i) => {
                    RescueVerdict::Candidate
                }
                v => v,
            };
            match verdict {
                RescueVerdict::Certified => {}
                verdict => {
                    if verdict == RescueVerdict::Candidate {
                        self.rescued = Some(Box::new(Rescued { frames, strain }));
                    }
                    self.approx = self.rescue_cause.clone();
                    self.state = JobState::Begin;
                    return 0;
                }
            }
        }
        // un acercamiento que estira el papel no es un movimiento: la etapa no llegó, y queda a
        // la distancia del hito a la que empezó
        let rms = match approached {
            Some(off) if strain > APPROACH_STRAIN_MAX => off,
            _ => rms,
        };
        let failed = rms.is_nan() || rms > FLAT_RMS_MAX || disp_max > CONTINUITY_MAX;
        if !self.generated && self.approx.is_none() {
            eprintln!("  marcha etapa {i} lo {} t {:.3} rms {rms:.4} salto {disp_max:.4} estirado {strain:.4} corte {cut} u {}", self.lo, frames.last().unwrap().t, self.units - self.attempt_start);
        }
        if self.generated && (failed || strain > APPROACH_STRAIN_MAX) {
            // el pliegue simple GENERADO no vale (no llega o estira el papel): la MISMA etapa,
            // resuelta como antes. La generación no deja una etapa peor de lo que estaba
            self.solved = true;
            self.state = JobState::Begin;
            return 0;
        }
        if self.pinned && (failed || strain > APPROACH_STRAIN_MAX) {
            // atar lo quieto no vale en todo pliegue simple (spike: en otra cadena del
            // waterbomb 3 bloqueaba etapas que el solver libre resolvía; en el ala de la grulla
            // llega estirando el papel): la MISMA etapa, sin atar. Solo se repite si no vale: lo
            // normal no paga el doble
            self.unpinned = true;
            self.state = JobState::Begin;
            return 0;
        }
        if failed && self.guided {
            // la guía rígida no sirve en toda etapa simple: se reintenta la MISMA etapa sin ella
            self.plain = true;
            self.state = JobState::Begin;
            return 0;
        }
        if rms.is_nan() || rms > FLAT_RMS_MAX {
            let lo_asg = &env.chain.milestones[self.lo].assignment;
            let mut stuck: Vec<u32> = measure::crease_angles(&mesh, end)
                .into_iter()
                .filter(|&(c, th)| th >= OPEN_ANGLE && !lo_asg[c].is_fold())
                .map(|(c, _)| c as u32)
                .collect();
            // una marcha cortada a medias no ha llegado a «atascarse»: se informan los pliegues de
            // la operación entera
            if cut || stuck.is_empty() {
                stuck = op_creases;
            }
            let limit = TrackLimit::Blocked { rms_to_plane: rms, stuck_creases: stuck.clone() };
            self.fail_with(StageFailKind::Blocked, limit, kind, stuck, faces);
            return 0;
        }
        // un tramo APROXIMADO que salta no se tira: ya no queda otro camino que probar, y el salto lo
        // cubre un puente al armar la pista (ver [`super::bridge`]). Fallar aquí dejaba la barra sin
        // todo lo anterior (MEDIDO en un cuadrúpedo del diseño en rejilla: solo del 75 al 100 %)
        if disp_max > CONTINUITY_MAX && self.approx.is_none() {
            let limit = TrackLimit::Discontinuous { disp_max };
            self.fail_with(StageFailKind::Discontinuous, limit, kind, op_creases, faces);
            return 0;
        }
        let Some(pose) = measure::kabsch(lo, end) else {
            let limit = TrackLimit::BadMesh(super::MeshKind::Empty);
            self.fail_with(StageFailKind::BadMesh, limit, kind, op_creases, faces);
            return 0;
        };
        let n_stages = env.chain.milestones.len().saturating_sub(1).max(1) as f64;
        let resample = |x: &[V3]| match &self.resampler {
            Some(rs) => rs.apply(x),
            None => x.to_vec(),
        };
        // `t` global: la etapa cubre de su hito de arranque (`lo`) al `i + 1`
        let span = (i + 1 - self.lo) as f64;
        let frames_out: Vec<Frame> = frames
            .iter()
            .map(|f| Frame {
                t: (self.lo as f64 + f.t * span) / n_stages,
                x: resample(&f.x),
                snap: f.snap,
            })
            .collect();
        // los dos hitos del tramo, planos, en la malla común (para la marca del traspaso)
        let ends = Arc::new((resample(&mesh.fig), resample(lo)));
        // las unidades del intento que valió (sin el paso que lo cierra, como antes)
        let units = self.units.saturating_sub(self.attempt_start);
        // traspaso (marcado como en la pista: corte de más de `MARK_CUT` grosores entre capas que
        // no se tocan en ninguno de los dos hitos) y estirado de cada fotograma, aquí: así la
        // medida de una etapa se solapa con el cálculo de las demás. Por lotes
        // ([`StageJob::measure`]): un paso atómico no pasa del tope de trabajo por mucho
        let marks = Marks {
            tau: env.ctx.thickness / env.ctx.d,
            stage_of: vec![0; frames_out.len()],
            ends: vec![ends],
            touch: Default::default(),
        };
        let n = frames_out.len();
        self.state = JobState::Measure(Box::new(Measured {
            done: DoneStage {
                i,
                lo: self.lo,
                frames: frames_out,
                units,
                pose,
                strain,
                pen: Vec::with_capacity(n),
                strain_p99: Vec::with_capacity(n),
                first_raw: 0,
                approx: self.approx.as_ref().map(|info| ApproxDone {
                    info: info.clone(),
                    strain,
                    disp_max,
                    by_face: self.by_face,
                    physical_units: self.attempt_start,
                }),
            },
            marks,
            k: 0,
        }));
        0
    }

    /// El tramo se resuelve como APROXIMADO: un movimiento geométrico entre sus dos hitos
    /// ([`approx::generate`]), que acaba como cualquier otra etapa (se mide y se marca el
    /// traspaso). Devuelve el coste de generarlo.
    fn approximate(&mut self, mesh: Arc<SimMesh>, env: &Env) -> u64 {
        self.generated = false;
        self.guided = false;
        self.pinned = false;
        self.attempt_start = self.units;
        // el rescate CANDIDATO se queda si no estira más que la interpolación (no deja la etapa
        // peor de lo que estaba); si la muestra gruesa de esta ya estira más, no hace falta entera
        // (MEDIDO en un cuadrúpedo: 3.900 a 8.200 unidades por tramo, para descartarla)
        let mut cost = 0;
        if let Some(r) = self.rescued.take() {
            let (sample, units) = approx::sample_strain(&mesh, env.variant, &|| env.go());
            cost += units;
            if sample > r.strain && env.go() {
                self.s = 0.0;
                self.by_face = false;
                return cost
                    + self.finish_frames(mesh, r.frames, UnfoldStats::default(), None, env);
            }
            self.rescued = Some(r);
        }
        let Some(a) = approx::generate(&mesh, env.variant, &|| env.go()) else {
            if !env.go() {
                // cancelado a mitad del tramo: la etapa se queda como estaba (no hay resultado)
                return 1;
            }
            // sin el hito menos plegado en la malla no hay tramo que inventar: el fallo de siempre
            let info = self.approx.take().expect("causa del fallo físico");
            self.fail_with(info.kind, info.limit, info.op, info.creases, info.faces);
            return 1;
        };
        self.s = 0.0;
        cost += a.units;
        let frames = match self.rescued.take() {
            Some(r) if r.strain <= a.strain => {
                self.by_face = false;
                r.frames
            }
            _ => {
                self.by_face = a.variant == approx::Variant::FaceRigid;
                a.frames
            }
        };
        cost + self.finish_frames(mesh, frames, UnfoldStats::default(), None, env)
    }

    /// El tope de trabajo se agotó con la etapa a medias: se abandona el intento y la etapa se
    /// hace APROXIMADA (si ya está medida, se deja).
    fn abandon(&mut self, info: FailInfo) {
        self.sprung = false;
        self.rescued = None;
        self.approx = Some(info);
        self.solved = false;
        self.cut = false;
        self.state = JobState::Begin;
    }

    /// RESCATE con caras rígidas (Mf): antes de hacer APROXIMADA una etapa que el camino físico no
    /// consigue (por `cause`), se intenta UNA vez un camino físico distinto: desde el hito más
    /// plegado, un muelle de posición hacia el menos plegado cada vez más rígido, con las caras
    /// [`RESCUE_KF_SCALE`] veces más rígidas que los pliegues (ver `design.md` de
    /// `menos-etapas-aproximadas`). `false` si no procede (ya rescatada o aproximada, sin malla o
    /// sin el hito, malla rota, o anulada por un test que no es el del rescate).
    fn start_rescue(&mut self, cause: FailInfo) -> bool {
        let has_lo = self.mesh.as_ref().is_some_and(|m| m.lo.is_some());
        if self.rescue_cause.is_some()
            || self.approx.is_some()
            || !has_lo
            || (self.forced && !self.test_rescue)
            || matches!(cause.kind, StageFailKind::BadMesh)
        {
            return false;
        }
        self.rescue_cause = Some(cause);
        self.sprung = true;
        self.plain = true;
        self.unpinned = true;
        self.solved = true;
        self.cut = false;
        self.rescue_start = self.units;
        self.s = 1.0;
        self.state = JobState::Begin;
        true
    }

    /// [`StageJob::start_rescue`] de una etapa FALLIDA, con la causa de su fallo (la de la etapa
    /// sola, si la hubo antes de fusionar).
    fn rescue_failed(&mut self) -> bool {
        let JobState::Failed(info) = &self.state else { return false };
        let cause = self.first_fail.clone().unwrap_or_else(|| (**info).clone());
        if !self.start_rescue(cause) {
            return false;
        }
        self.first_fail = None;
        true
    }

    /// El camino físico no llegó y no se intentan (más) fusiones: la etapa se hace APROXIMADA, con
    /// la causa de su fallo (la de la etapa sola, si la hubo antes de fusionar).
    fn make_approx(&mut self) -> bool {
        let JobState::Failed(info) = std::mem::replace(&mut self.state, JobState::Begin) else {
            return false;
        };
        let info = self.first_fail.take().unwrap_or(*info);
        if self.mesh.is_none() || matches!(info.kind, StageFailKind::BadMesh) {
            self.state = JobState::Failed(Box::new(info));
            return false;
        }
        self.approx = Some(info);
        self.solved = false;
        true
    }

    /// Un lote de la medida de una etapa que llegó: traspaso marcado y estirado de cada fotograma.
    /// Al acabar, la etapa queda hecha. MEDIDO en la grulla con un tope de 12.000 unidades: medir
    /// una etapa de un paso costaba ~2.600 unidades (101 fotogramas) y el tope se pasaba de largo
    /// en cuanto las etapas simples, generadas, acababan antes que él.
    fn measure(&mut self, mut m: Box<Measured>, env: &Env) -> u64 {
        let Measured { done, marks, k } = &mut *m;
        let tris = &env.common.tris;
        // un lote cuesta a lo sumo un cuarto de ronda (o un fotograma)
        let per_frame = 1 + tris.len() as u64 / 200;
        let batch = ((ROUND_UNITS / 4 / per_frame) as usize).clamp(1, super::MEASURE_BATCH);
        let k0 = *k;
        let k1 = (k0 + batch).min(done.frames.len());
        let measured = super::measure_frames(env.common, &done.frames[k0..k1], env.threads);
        for (j, (pairs, s)) in measured.into_iter().enumerate() {
            let kk = k0 + j;
            if kk == 0 {
                done.first_raw = measure::triangles_of(&pairs).len() as u32;
            }
            done.pen.push(marks.marked(kk, tris, &done.frames[kk].x, &pairs));
            done.strain_p99.push(s);
        }
        *k = k1;
        let cost = per_frame * (k1 - k0) as u64;
        self.state = if k1 < m.done.frames.len() {
            JobState::Measure(m)
        } else {
            JobState::Reached(Box::new(m.done))
        };
        cost
    }
}

/// La medida en curso de una etapa que llegó: la etapa hecha (con `pen` y `strain_p99` a medio
/// llenar), su marca de traspaso y el próximo fotograma.
struct Measured {
    done: DoneStage,
    marks: Marks,
    k: usize,
}

/// Una ronda de todas las etapas en curso, cada una con `budget` unidades; en paralelo si hay
/// más de un hilo. Cada etapa solo lee `env` y escribe su propio estado: el resultado no depende
/// del reparto.
fn run_round(jobs: &mut [StageJob], env: &Env, threads: usize, budget: u64, hold: usize) -> u64 {
    let live: Vec<&mut StageJob> =
        jobs.iter_mut().filter(|j| !j.finished() && j.i >= hold).collect();
    #[cfg(not(target_arch = "wasm32"))]
    if threads > 1 && live.len() > 1 {
        let per = live.len().div_ceil(threads);
        let mut groups: Vec<Vec<&mut StageJob>> = Vec::new();
        for j in live {
            match groups.last_mut() {
                Some(g) if g.len() < per => g.push(j),
                _ => groups.push(vec![j]),
            }
        }
        return std::thread::scope(|s| {
            let handles: Vec<_> = groups
                .into_iter()
                .map(|g| s.spawn(move || g.into_iter().map(|j| j.round(env, budget)).sum::<u64>()))
                .collect();
            handles.into_iter().map(|h| h.join().expect("hilo de una etapa")).sum()
        });
    }
    let _ = threads;
    live.into_iter().map(|j| j.round(env, budget)).sum()
}

/// Tope de unidades del camino FÍSICO de una etapa (todos sus intentos): pasado esto, la etapa se
/// hace aproximada. MEDIDO: la etapa física más cara del corpus que llega es una invertida de la
/// grulla (107.800 unidades); en Bookman, dos etapas pasan de 475.000 sin llegar y las demás
/// fallan a 78.000–126.000. Una unidad son ~0,13 ms de reloj de pared en este motor.
///
/// La unidad no cuesta lo mismo de reloj en toda malla (el paso de Gauss-Newton crece más que el
/// número de nodos, y las etapas corren en paralelo): MEDIDO, 0,13 ms/unidad con la malla de la
/// grulla (872 nodos) y 0,38 ms con la de Bookman (1.453, seis etapas a la vez): un factor 2,9,
/// que es la razón de nodos elevada a 2,1. El tope es el de la grulla (con ~10 % de margen sobre su
/// etapa más cara) ESCALADO con la razón elevada a [`CAP_EXP`] (algo más que lo medido, para que
/// una malla grande no pase del reloj de la grulla): ~el mismo reloj para cualquier malla.
const STAGE_UNITS_CAP: u64 = 120_000;
/// Nodos de la malla de referencia del tope por etapa (la grulla).
const CAP_REF_NODES: f64 = 872.0;
/// Exponente de la razón de nodos del tope por etapa.
const CAP_EXP: f64 = 3.0;

/// El tope de unidades del camino físico de una etapa en una malla de `nodes` nodos.
fn stage_units_cap(nodes: usize) -> u64 {
    let scale = (CAP_REF_NODES / nodes.max(1) as f64).powf(CAP_EXP).min(1.0);
    (STAGE_UNITS_CAP as f64 * scale) as u64
}

/// El fallo por tope de la etapa `i` (que empieza en el hito `lo`) con la operación de su tramo.
fn budget_fail(chain: &MilestoneChain, i: usize, lo: usize, t_reached: f32) -> FailInfo {
    let op = stage_op(chain, i, lo);
    FailInfo {
        kind: StageFailKind::Budget,
        limit: TrackLimit::BudgetExhausted { t_reached },
        op: op.as_ref().map(|o| o.kind),
        creases: op
            .as_ref()
            .map(|o| o.creases.iter().map(|&c| c as u32).collect())
            .unwrap_or_default(),
        faces: op.as_ref().map(|o| o.faces.iter().map(|&f| f as u32).collect()).unwrap_or_default(),
    }
}

/// Una etapa que ya gastó más de esto (unidades) intentándolo SOLA no se funde con las menos
/// plegadas: la fusión cuesta al menos lo mismo otra vez y, si falla, sigue el tramo aproximado.
///
/// MEDIDO (corpus del arnés, `Auto` y `Always`): las fusiones que HOY rescatan una etapa (Miura
/// 3x3/4x4, waterbomb 3 y 5 forzados a etapas) vienen de intentos a solas que cuestan menos de
/// ~10.000 unidades; la invertida de Bookman, que ninguna fusión rescata, gasta 78.000 a solas y
/// 130.000 + 136.000 más en su escalera de fusiones. El tope deja las primeras y ahorra la segunda.
const FUSION_OWN_CAP: u64 = 25_000;

/// Solo se funde con las menos plegadas si la malla de la pista es pequeña (nodos). MEDIDO: las
/// fusiones que rescatan una etapa del corpus son de mallas de 28 a 161 nodos (Miura, waterbomb);
/// con 1.313 (GenericMan16) y 1.453 (Bookman) nodos ninguna ha rescatado nada, y cada intento
/// cuesta 130.000 unidades o más. La grulla (872) no necesita fusionar.
const FUSION_MAX_NODES: usize = 400;

/// Corte mínimo (en grosores) de un par que se atraviesa para MARCARLO en la pista por etapas.
pub(super) const MARK_CUT: f64 = 5.0;

/// Qué traspaso se MARCA en la pista por etapas. MEDIDO en el spike `traspaso-por-etapas`: el
/// largo del corte no separa por sí solo el artefacto de lo real (las medianas por clase de par
/// van de 3 a 118 grosores, y los pares de capas que se TOCAN en un hito, pellizcos que el
/// grosor cero cruza, son la mayoría). Se marca un par si su corte supera [`MARK_CUT`] grosores
/// Y no se toca (hueco < un grosor) en NINGUNO de los dos hitos de su tramo.
pub(super) struct Marks {
    /// Grosor (fracción de D).
    pub tau: f64,
    /// Tramo de cada fotograma (índice en `ends`).
    pub stage_of: Vec<usize>,
    pub ends: Vec<Arc<(Vec<V3>, Vec<V3>)>>,
    /// ¿Se toca el par en algún hito de su tramo? (tramo, a, b) → sí/no.
    pub touch: std::collections::HashMap<(usize, usize, usize), bool>,
}

impl Marks {
    /// Los triángulos MARCADOS del fotograma `k` (posiciones `x`) entre los pares que se
    /// atraviesan, ordenados.
    pub fn marked(
        &mut self,
        k: usize,
        tris: &[[usize; 3]],
        x: &[V3],
        pairs: &[(usize, usize)],
    ) -> Vec<u32> {
        let s = self.stage_of[k];
        let tau = self.tau;
        let mut out: Vec<u32> = Vec::new();
        for &(a, b) in pairs {
            if measure::cut_length(tris[a], tris[b], x) <= MARK_CUT * tau {
                continue;
            }
            let ends = &self.ends[s];
            let touch = *self.touch.entry((s, a, b)).or_insert_with(|| {
                let t = |y: &[V3]| {
                    measure::pair_gap(tris[a], tris[b], y).is_some_and(|g| g.0 < tau && g.1 > -tau)
                };
                t(&ends.0) || t(&ends.1)
            });
            if !touch {
                out.extend([a as u32, b as u32]);
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// El estado del modo por etapas dentro de [`FoldTrackJob`].
pub(super) struct Run {
    ctx: Ctx,
    chain: Option<MilestoneChain>,
    common: Option<Arc<SimMesh>>,
    /// Las etapas que se calculan (en orden de índice); vacío hasta tener la malla común.
    jobs: Vec<StageJob>,
    /// Hilos para las rondas de las etapas (1 = una tras otra).
    threads: usize,
    stats: UnfoldStats,
    strain_motion: f64,
    seam_max: f64,
    milestones: Vec<TrackMilestone>,
    stage_units: Vec<u64>,
    failure: Option<StageFailure>,
    /// Sonda: calcular SOLO esta etapa (diagnóstico, [`FoldTrackJob::probe_stage`]).
    only: Option<usize>,
    /// Etapas FUSIONADAS: etapa `i` → hito donde empieza (ver [`StageJob::rescue`]).
    lo_of: std::collections::BTreeMap<usize, usize>,
    /// Etapas de la pista armada (menos que las de la cadena si hubo fusiones).
    eff_stages: Option<u32>,
    /// Etapas cuyo resolvedor físico se anula (solo tests).
    force_fail: Vec<usize>,
    /// Etapa cuyos fotogramas se desplazan al armar la pista, y cuánto (solo tests).
    test_seam: Option<(usize, f64)>,
    /// Los tramos aproximados de la pista armada.
    approximate: Vec<super::ApproxSegment>,
    /// El tope de trabajo ya se pasó: lo que queda se resuelve como tramo aproximado.
    pub(super) over_cap: bool,
    /// Variante única del tramo aproximado (solo medidas).
    variant: Option<approx::Variant>,
    /// Interruptores de test del rescate.
    test_rescue: TestRescue,
}

/// El hito `i + 1` de la pista, al que llega la etapa `i` que empieza en el hito `lo`, en el
/// fotograma `frame`.
fn track_milestone(chain: &MilestoneChain, i: usize, lo: usize, frame: u32) -> TrackMilestone {
    let op = stage_op(chain, i, lo);
    TrackMilestone {
        index: i as u32 + 1,
        frame,
        u: 0.0,
        t: 0.0,
        folded: chain.milestones[i + 1].folded().len() as u32,
        op: op.as_ref().map(|o| o.kind),
        creases: op
            .as_ref()
            .map(|o| o.creases.iter().map(|&c| c as u32).collect())
            .unwrap_or_default(),
        faces: op.as_ref().map(|o| o.faces.iter().map(|&f| f as u32).collect()).unwrap_or_default(),
    }
}

impl Run {
    /// El hito donde empieza la etapa `i` (`i` salvo si se fusionó).
    fn lo_of(&self, i: usize) -> usize {
        self.lo_of.get(&i).copied().unwrap_or(i)
    }

    fn new(ctx: Ctx, threads: usize) -> Run {
        Run {
            force_fail: Vec::new(),
            test_seam: None,
            approximate: Vec::new(),
            over_cap: false,
            variant: None,
            test_rescue: TestRescue::default(),
            lo_of: Default::default(),
            eff_stages: None,
            only: None,
            ctx,
            chain: None,
            common: None,
            jobs: Vec::new(),
            threads,
            stats: UnfoldStats::default(),
            strain_motion: 0.0,
            seam_max: 0.0,
            milestones: Vec::new(),
            stage_units: Vec::new(),
            failure: None,
        }
    }

    fn stages(&self) -> u32 {
        self.chain.as_ref().map_or(0, |c| c.milestones.len().saturating_sub(1) as u32)
    }

    /// La etapa más plegada que se calcula (la de la malla común).
    fn top(&self) -> Option<usize> {
        let n = self.stages() as usize;
        self.only.or((n > 0).then(|| n - 1))
    }

    /// Etapas terminadas + 1 (la «etapa en curso» en el orden de cálculo) y total.
    pub(super) fn progress(&self) -> Option<(u32, u32)> {
        let n = self.stages();
        if n == 0 || (self.jobs.is_empty() && self.common.is_none() && self.chain.is_none()) {
            return None;
        }
        let total = if self.only.is_some() { 1 } else { n };
        let done = self.jobs.iter().filter(|j| j.finished()).count() as u32;
        Some(((done + 1).min(total), total))
    }

    /// Lo que la pista por etapas añade a las métricas.
    pub(super) fn extra(&self) -> TrackMetrics {
        TrackMetrics {
            stages: self.eff_stages.unwrap_or_else(|| self.stages()),
            milestones: self.milestones.clone(),
            stage_units: self.stage_units.clone(),
            strain_motion_p99_max: self.strain_motion,
            seam_max: self.seam_max,
            failure: self.failure.clone(),
            approximate: self.approximate.clone(),
            ..TrackMetrics::default()
        }
    }

    /// Las etapas que llegaron, con índice mayor que `above` (todas con `None`), en orden de
    /// índice, COLOCADAS: cada una en la pose en que acabó la siguiente más plegada (las poses se
    /// componen desde la más plegada, que queda en su marco propio). Se las lleva de `jobs`.
    fn take_placed(&mut self, above: Option<usize>) -> Vec<DoneStage> {
        let mut done: Vec<DoneStage> = Vec::new();
        for j in std::mem::take(&mut self.jobs) {
            if above.is_some_and(|a| j.i <= a) {
                continue;
            }
            if let JobState::Reached(d) = j.state {
                done.push(*d);
            }
        }
        done.sort_by_key(|d| d.i);
        let mut pose: Option<(Matrix3<f64>, V3)> = None;
        for d in done.iter_mut().rev() {
            if let Some((r, t)) = &pose {
                for f in d.frames.iter_mut() {
                    for p in f.x.iter_mut() {
                        *p = r * *p + t;
                    }
                }
            }
            let (kr, kt) = d.pose;
            pose = Some(match pose {
                None => (kr, kt),
                Some((r, t)) => (r * kr, r * kt + t),
            });
        }
        done
    }
}

impl FoldTrackJob {
    /// Pasa al modo por etapas si el resultado de una sola etapa (`single`) es de los que se
    /// arreglan con etapas. `false` si no (el job termina con `single`).
    pub(super) fn try_begin_staged(&mut self, single: &FoldTrack) -> bool {
        if self.staged.is_some() {
            return false;
        }
        let reason = match &single.status {
            TrackStatus::Unavailable { reason } | TrackStatus::Partial { reason } => reason,
            TrackStatus::Complete => return false,
        };
        if !matches!(
            reason,
            TrackLimit::BudgetExhausted { .. }
                | TrackLimit::TooExpensive { .. }
                | TrackLimit::Blocked { .. }
                | TrackLimit::Discontinuous { .. }
        ) {
            return false;
        }
        self.begin_staged()
    }

    /// Arranca el modo por etapas (si el job conoce las capas de la figura).
    pub(super) fn begin_staged(&mut self) -> bool {
        let Some(layers) = self.layers.take() else { return false };
        let (cp, fig) = &*layers;
        let cap = self.params.staged_cap.unwrap_or(DEFAULT_STAGED_CAP);
        // los hitos tienen su propio tope: el que queda del presupuesto común
        let left = cap.saturating_sub(self.units).max(1);
        let Ok(mj) = MilestoneJob::new(
            cp,
            fig,
            MilestoneParams { work_cap: left, ..MilestoneParams::default() },
        ) else {
            self.layers = Some(layers);
            return false;
        };
        let ctx = Ctx::new(cp, fig.figure.thickness, LayerParams::default().rel_tolerance);
        self.cap = cap;
        let mut run = Run::new(ctx, self.threads);
        run.force_fail.clone_from(&self.force_fail);
        run.test_seam = self.test_seam;
        run.variant = self.test_variant;
        run.test_rescue.clone_from(&self.test_rescue);
        self.staged = Some(Box::new(run));
        self.stage = Stage::Milestones(Box::new(mj));
        self.fold_t = 1.0;
        true
    }

    /// Hilos para calcular las etapas (por defecto, los núcleos de la máquina; en wasm32 uno).
    /// El resultado es el mismo bit a bit con cualquier número.
    #[doc(hidden)]
    pub fn with_threads(mut self, threads: usize) -> FoldTrackJob {
        self.threads = threads.max(1);
        if let Some(run) = self.staged.as_mut() {
            run.threads = self.threads;
        }
        self
    }

    /// Interruptor de TEST: el resolvedor físico de la etapa `stage` (0 = la más cercana al papel,
    /// el índice de la cadena) se anula, como si no llegara a su hito y ninguna fusión la
    /// rescatara. Con la pista por etapas, ese tramo sale APROXIMADO.
    #[doc(hidden)]
    pub fn with_test_fail_stage(mut self, stage: usize) -> FoldTrackJob {
        self.force_fail.push(stage);
        if let Some(run) = self.staged.as_mut() {
            run.force_fail.push(stage);
        }
        self
    }

    /// Interruptor de TEST: al armar la pista, los fotogramas de la etapa `stage` (índice de la
    /// cadena) se desplazan `offset` (fracción de D) en x, como si su pose no casara con la de sus
    /// vecinas: dos COSTURAS de ese tamaño, a la entrada y a la salida de la etapa.
    #[doc(hidden)]
    pub fn with_test_seam(mut self, stage: usize, offset: f64) -> FoldTrackJob {
        self.test_seam = Some((stage, offset));
        if let Some(run) = self.staged.as_mut() {
            run.test_seam = self.test_seam;
        }
        self
    }

    /// SOLO medidas: el tramo aproximado sale siempre por una variante (`true` = caras rígidas,
    /// `false` = interpolación lineal de nodos), en vez de la mejor de las dos.
    #[doc(hidden)]
    pub fn with_test_approx_variant(mut self, by_face: bool) -> FoldTrackJob {
        let v = if by_face { approx::Variant::FaceRigid } else { approx::Variant::Linear };
        self.test_variant = Some(v);
        if let Some(run) = self.staged.as_mut() {
            run.variant = Some(v);
        }
        self
    }

    /// Interruptor de TEST: la marcha de la etapa `stage` se anula (como
    /// [`FoldTrackJob::with_test_fail_stage`]) pero la etapa SÍ intenta el rescate con caras
    /// rígidas antes de hacerse aproximada.
    #[doc(hidden)]
    pub fn with_test_rescue_stage(mut self, stage: usize) -> FoldTrackJob {
        self.test_rescue.stages.push(stage);
        if let Some(run) = self.staged.as_mut() {
            run.test_rescue.stages.push(stage);
        }
        self
    }

    /// Interruptor de TEST: como [`FoldTrackJob::with_test_rescue_stage`], pero el rescate de la
    /// etapa no certifica nunca: compite siempre con la interpolación.
    #[doc(hidden)]
    pub fn with_test_rescue_compete(self, stage: usize) -> FoldTrackJob {
        let mut job = self.with_test_rescue_stage(stage);
        job.test_rescue.compete.push(stage);
        if let Some(run) = job.staged.as_mut() {
            run.test_rescue.compete.push(stage);
        }
        job
    }

    /// Interruptor de TEST: sin el rescate con caras rígidas (la pista de la v0.2.0).
    #[doc(hidden)]
    pub fn with_test_without_rescue(mut self) -> FoldTrackJob {
        self.test_rescue.off = true;
        if let Some(run) = self.staged.as_mut() {
            run.test_rescue.off = true;
        }
        self
    }

    /// Como [`FoldTrackJob::with_test_fail_stage`] con TODAS las etapas (mide el tramo aproximado
    /// de cada una).
    #[doc(hidden)]
    pub fn with_test_fail_all_stages(self) -> FoldTrackJob {
        self.with_test_fail_stage(usize::MAX)
    }

    /// SONDA de una sola etapa (diagnóstico y tests rápidos): calcula solo la etapa `i` de
    /// `chain` (de su hito `i + 1` al `i`), en el marco propio del hito, con la misma política
    /// que la pista (guía rígida y reintento sin ella). El resultado es `Complete` con los
    /// fotogramas de esa etapa (del hito menos plegado al más plegado) si llega a su hito; si no,
    /// `Unavailable` con la causa y `metrics.failure`.
    #[doc(hidden)]
    pub fn probe_stage(
        cp: &CreasePattern,
        fig: &FinalFigure,
        chain: MilestoneChain,
        i: usize,
    ) -> FoldTrackJob {
        let mut job = FoldTrackJob::new(cp, &fig.figure, FoldTrackParams::default());
        let ctx = Ctx::new(cp, fig.figure.thickness, LayerParams::default().rel_tolerance);
        let mut run = Run::new(ctx, 1);
        run.only = Some(i);
        run.chain = Some(chain);
        job.cap = u64::MAX;
        job.staged = Some(Box::new(run));
        job.stage = Stage::Stages;
        job
    }

    /// El avance de la barra: `1 − fold_t` es el avance medio de las etapas.
    fn stages_fold_t(&mut self) {
        if let Some(run) = &self.staged {
            let n = run.jobs.len().max(1) as f64;
            let p: f64 = run.jobs.iter().map(StageJob::progress).sum();
            self.fold_t = (1.0 - p / n).clamp(0.0, 1.0);
        }
    }

    pub(super) fn advance_milestones(&mut self, mut mj: Box<MilestoneJob>) -> u64 {
        let before = mj.units_done();
        match mj.step(1) {
            MilestoneStep::Running { .. } => {
                let cost = (mj.units_done() - before).max(1);
                self.stage = Stage::Milestones(mj);
                cost
            }
            MilestoneStep::Done => {
                let cost = (mj.units_done() - before).max(1);
                match mj.into_outcome() {
                    Some(chain) => self.milestones_done(chain),
                    None => self.fail_stage(0, StageFailKind::NoMilestones, None, Vec::new()),
                }
                cost
            }
        }
    }

    fn milestones_done(&mut self, chain: MilestoneChain) {
        if let ChainEnd::Stopped { folded, .. } = &chain.end {
            let creases: Vec<u32> = folded.iter().map(|&c| c as u32).collect();
            let run = self.staged.as_mut().expect("modo por etapas");
            run.chain = Some(chain);
            self.fail_stage(0, StageFailKind::NoMilestones, None, creases);
            return;
        }
        let run = self.staged.as_mut().expect("modo por etapas");
        run.chain = Some(chain);
        self.stage = Stage::Stages;
    }

    /// Las etapas: la primera vez, la malla común (la de la etapa más plegada) y los trabajos;
    /// después, una RONDA de todas las etapas en curso.
    pub(super) fn advance_stages(&mut self) -> u64 {
        let cap = self.cap;
        let units = self.units;
        let keep_going = self.keep_going.clone();
        let run = self.staged.as_mut().expect("modo por etapas");
        let top = run.top().expect("hay etapas");
        if run.common.is_none() {
            let chain = run.chain.as_ref().expect("cadena");
            let (hi, lo) = (&chain.milestones[top + 1], &chain.milestones[top]);
            let cost = 1 + hi.figure.triangles.len() as u64 / 200;
            match build_stage_mesh(&run.ctx, hi, lo) {
                Ok(m) => {
                    run.common = Some(Arc::new(m));
                    run.jobs = match run.only {
                        Some(i) => vec![StageJob::new(i)],
                        None if std::env::var_os("T_DIRECTO").is_some() => {
                            let mut j = StageJob::new(top);
                            j.lo = 0;
                            run.lo_of.insert(top, 0);
                            run.test_rescue.stages.push(top);
                            vec![j]
                        }
                        None => (0..=top).map(StageJob::new).collect(),
                    };
                    self.stage = Stage::Stages;
                    self.stages_fold_t();
                }
                Err(p) => {
                    self.fail_stage_with(
                        top,
                        StageFailKind::BadMesh,
                        TrackLimit::BadMesh(p.into()),
                        None,
                    );
                }
            }
            return cost;
        }
        let Run {
            ctx,
            chain,
            common,
            jobs,
            threads,
            only,
            lo_of,
            force_fail,
            over_cap,
            variant,
            test_rescue,
            ..
        } = &mut **run;
        let over_cap = *over_cap;
        // el rescate gasta del tope de la pista: agotado este, lo que queda va a la interpolación
        let rescue_on = !over_cap && !test_rescue.off;
        let env = Env {
            ctx,
            chain: chain.as_ref().expect("cadena"),
            common: common.as_ref().expect("malla común"),
            top,
            threads: *threads,
            force_fail,
            variant: *variant,
            test_rescue,
            keep_going: keep_going.as_deref(),
        };
        // cada etapa en curso avanza una ronda; cerca del tope, la ronda se reparte lo que queda
        // Si una etapa ya falló una vez y está en sus fusiones, las MENOS plegadas esperan: si la
        // fusión tampoco la rescata, la pista no se completa y todo lo que hubieran avanzado sobra
        // (se descartan al fallar la etapa); si la rescata, siguen donde estaban (cada etapa es
        // independiente, el resultado no depende de cuándo avance)
        let hold = jobs.iter().filter(|j| j.fused > 0 && !j.finished()).map(|j| j.i).max();
        let hold = if over_cap { 0 } else { hold.unwrap_or(0) };
        let live = jobs.iter().filter(|j| !j.finished() && j.i >= hold).count().max(1) as u64;
        let left = cap.saturating_sub(units);
        let budget = if over_cap { ROUND_UNITS } else { (left / live).clamp(1, ROUND_UNITS) };
        let cost = run_round(jobs, &env, *threads, budget, hold).max(1);
        if !env.go() {
            // cancelado a mitad de la ronda: lo de después (topes, rescates, el cierre) sobra
            return cost;
        }
        // TOPE POR ETAPA: una etapa cuyo camino físico ya gastó `STAGE_UNITS_CAP` unidades sin
        // llegar se hace aproximada (no se espera a que acabe, ni al tope de toda la pista)
        if only.is_none() {
            let stage_cap = stage_units_cap(env.common.paper.len());
            for j in jobs.iter_mut() {
                let running = !j.finished()
                    && !matches!(j.state, JobState::Measure(_))
                    && j.approx.is_none()
                    && !j.forced;
                if running && j.rescue_cause.is_none() && j.units > stage_cap {
                    let lo = lo_of.get(&j.i).copied().unwrap_or(j.i);
                    let info = budget_fail(env.chain, j.i, lo, j.progress() as f32);
                    if !(rescue_on && j.start_rescue(info.clone())) {
                        j.abandon(info);
                    }
                }
                // TOPE DEL RESCATE: agotado, la interpolación de siempre con la causa original
                let rescuing = j.sprung
                    && !j.finished()
                    && !matches!(j.state, JobState::Measure(_))
                    && j.approx.is_none();
                if rescuing && j.units - j.rescue_start > RESCUE_UNITS_CAP {
                    let info = j.rescue_cause.clone().expect("causa del rescate");
                    j.abandon(info);
                }
            }
        }
        // RESCATE (no en la sonda): la etapa que no llega se fusiona con las menos plegadas, de la
        // más plegada a la menos; las etapas que quedan dentro de la fusionada sobran
        if only.is_none() {
            let mut failed: Vec<usize> = jobs.iter().filter(|j| j.failed()).map(|j| j.i).collect();
            failed.sort_unstable_by(|a, b| b.cmp(a));
            for f in failed {
                let Some(k) = jobs.iter().position(|j| j.i == f && j.failed()) else { continue };
                // una fusión cuesta al menos lo que la etapa ya gastó (hace su trabajo y el de las
                // demás): si no cabe en lo que queda del tope, no se intenta; y solo vale la pena
                // si la etapa sola no ha gastado ya más de `FUSION_OWN_CAP`
                let fits = jobs[k].units <= left.saturating_sub(cost);
                let small = env.common.paper.len() <= FUSION_MAX_NODES;
                if fits && small && jobs[k].units <= FUSION_OWN_CAP && std::env::var_os("T_SINFUSION").is_none() {
                    if let Some(lo) = jobs[k].rescue() {
                        let spans: Vec<(usize, usize)> = jobs.iter().map(|j| (j.i, j.lo)).collect();
                        let lo = fused_lo(lo, f, &spans);
                        jobs[k].lo = lo;
                        lo_of.retain(|&i, _| i > f || i < lo);
                        lo_of.insert(f, lo);
                        jobs.retain(|j| j.i >= f || j.i < lo);
                        continue;
                    }
                }
                // sin fusión: el rescate con caras rígidas y, si no procede, el tramo sale
                // APROXIMADO entre sus hitos
                if jobs[k].approx.is_none() && !(rescue_on && jobs[k].rescue_failed()) {
                    jobs[k].make_approx();
                }
            }
        }
        // si falla una etapa, las MENOS plegadas ya no forman pista con la figura: se dejan
        if let Some(f) = jobs.iter().filter(|j| j.failed()).map(|j| j.i).max() {
            jobs.retain(|j| j.i >= f);
        }
        if jobs.iter().all(StageJob::finished) {
            self.conclude_stages(cost);
        } else {
            self.stage = Stage::Stages;
            self.stages_fold_t();
        }
        cost
    }

    /// Todas las etapas en curso terminaron: la pista entera, la parcial de la etapa que falló
    /// (la más plegada de las que fallaron) o, en la sonda, la etapa sola. `cost` es el de la
    /// ronda en curso.
    fn conclude_stages(&mut self, cost: u64) {
        let run = self.staged.as_mut().expect("modo por etapas");
        for j in &run.jobs {
            run.stats.solves += j.stats.solves;
            run.stats.lm_steps += j.stats.lm_steps;
            run.stats.retries += j.stats.retries;
            run.stats.unconverged += j.stats.unconverged;
            run.stats.jumps += j.stats.jumps;
        }
        let failed = run.jobs.iter().rev().find(|j| j.failed()).map(|j| j.i);
        if let Some(f) = failed {
            let idx = run.jobs.iter().position(|j| j.i == f).expect("etapa");
            let info = match std::mem::replace(&mut run.jobs[idx].state, JobState::Begin) {
                JobState::Failed(info) => *info,
                _ => unreachable!("etapa fallida"),
            };
            // fusionada y sin rescate: el fallo es el de la etapa SOLA, no el del colapso fusionado
            let info = run.jobs[idx].first_fail.take().unwrap_or(info);
            self.fail_stage_with_faces(f, info.kind, info.limit, info.op, info.creases, info.faces);
            return;
        }
        if run.only.is_some() {
            // sonda: la etapa sola, en su propia malla, del hito menos plegado al más plegado,
            // con el traspaso medido y marcado como en la pista
            let mut done = run.take_placed(None);
            let d = done.pop().expect("la etapa de la sonda");
            run.strain_motion = d.strain;
            run.stage_units = vec![d.units];
            let (mut fs, mut pen, mut strain) = (d.frames, d.pen, d.strain_p99);
            fs.reverse();
            pen.reverse();
            strain.reverse();
            let stats = run.stats.clone();
            let mesh = Arc::clone(run.common.as_ref().expect("malla común"));
            self.finish_measured(&mesh, fs, &stats, pen, &strain, d.first_raw, cost);
            return;
        }
        self.assemble_stages(cost);
    }

    /// Todas las etapas llegaron (medidas): arma los fotogramas de la barra (del papel a la
    /// figura), los hitos y comprueba la continuidad. `cost` es el de la ronda en curso.
    fn assemble_stages(&mut self, cost: u64) {
        let run = self.staged.as_mut().expect("modo por etapas");
        let done = run.take_placed(None);
        run.eff_stages = Some(done.len() as u32);
        let chain = run.chain.as_ref().expect("cadena");
        let common = Arc::clone(run.common.as_ref().expect("malla común"));
        let mut frames: Vec<Frame> = Vec::new();
        let mut seam_max = 0.0f64;
        let mut stage_units = Vec::new();
        let mut pen: Vec<Vec<u32>> = Vec::new();
        let mut strain_p99: Vec<f64> = Vec::new();
        let mut end_raw = 0;
        let mut strain = 0.0f64;
        // hitos: el papel (fotograma 0) y el hito al que llega cada etapa (su último fotograma);
        // una etapa fusionada se salta los hitos intermedios
        let mut ms = vec![TrackMilestone {
            index: 0,
            frame: 0,
            u: 0.0,
            t: 0.0,
            folded: chain.milestones[0].folded().len() as u32,
            op: None,
            creases: Vec::new(),
            faces: Vec::new(),
        }];
        let mut segments: Vec<super::ApproxSegment> = Vec::new();
        for d in done {
            let n0 = frames.len();
            let approx = d.approx;
            let mut fs: Vec<Frame> = d.frames.into_iter().rev().collect();
            if let Some((_, off)) = run.test_seam.filter(|&(s, _)| s == d.i) {
                fs.iter_mut().flat_map(|f| f.x.iter_mut()).for_each(|p| p.x += off);
            }
            if n0 > 0 {
                seam_max = seam_max.max(measure::max_displacement(&fs[0].x, &frames[n0 - 1].x));
            }
            frames.append(&mut fs);
            pen.extend(d.pen.into_iter().rev());
            strain_p99.extend(d.strain_p99.into_iter().rev());
            // el último fotograma de la barra es el primero de la etapa más plegada: la figura
            end_raw = d.first_raw;
            let last = (frames.len() - 1) as u32;
            let hito = track_milestone(chain, d.i, d.lo, last);
            match approx {
                // el estirado de un tramo aproximado va aparte: no es el del movimiento físico
                Some(a) => segments.push(super::ApproxSegment {
                    stage: hito.index,
                    stages: chain.milestones.len().saturating_sub(1) as u32,
                    // el primer fotograma del tramo es el hito donde acaba la etapa anterior
                    frame_first: n0.saturating_sub(1) as u32,
                    frame_last: last,
                    op: hito.op,
                    creases: hito.creases.clone(),
                    faces: hito.faces.clone(),
                    kind: a.info.kind,
                    limit: a.info.limit,
                    strain_p99: a.strain,
                    disp_max: a.disp_max,
                    by_face: a.by_face,
                    physical_units: a.physical_units,
                }),
                None => strain = strain.max(d.strain),
            }
            ms.push(hito);
            stage_units.push(d.units);
        }
        // un salto (costura o dentro de una etapa) no tumba la pista: se cubre con un PUENTE
        // aproximado cuyo traspaso se marca como el de cualquier tramo (ver [`super::bridge`])
        let (tau, threads) = (run.ctx.thickness / run.ctx.d, run.threads);
        let stages = chain.milestones.len().saturating_sub(1) as u32;
        let measure_bridge = |a: &Frame, b: &Frame, made: &[Frame]| {
            let mut marks = Marks {
                tau,
                stage_of: vec![0; made.len()],
                ends: vec![Arc::new((a.x.clone(), b.x.clone()))],
                touch: Default::default(),
            };
            let measured = super::measure_frames(&common, made, threads).into_iter();
            measured
                .enumerate()
                .map(|(k, (pairs, s))| (marks.marked(k, &common.tris, &made[k].x, &pairs), s))
                .collect()
        };
        super::bridge::bridge_jumps(
            &mut frames,
            &mut pen,
            &mut strain_p99,
            &mut ms,
            &mut segments,
            stages,
            measure_bridge,
        );
        run.approximate = segments;
        run.stage_units = stage_units;
        run.strain_motion = strain;
        run.seam_max = seam_max;
        run.milestones = ms;
        let flat: Vec<V3> = common.paper.iter().map(|p| V3::new(p.x, p.y, 0.0)).collect();
        let rms = measure::rms_aligned(&frames[0].x, &flat);
        let mut disp_max = 0.0f64;
        for k in 1..frames.len() {
            disp_max = disp_max.max(measure::max_displacement(&frames[k].x, &frames[k - 1].x));
        }
        let stats = run.stats.clone();
        if rms.is_nan() || rms > FLAT_RMS_MAX {
            // el primer hito no es el papel plano (la cadena no llegó): no es una pista completa
            let stuck: Vec<u32> = chain.milestones[0].folded().iter().map(|&c| c as u32).collect();
            let limit = TrackLimit::Blocked { rms_to_plane: rms, stuck_creases: stuck.clone() };
            self.fail_stage_with_faces(0, StageFailKind::Blocked, limit, None, stuck, Vec::new());
            return;
        }
        if disp_max > CONTINUITY_MAX {
            let limit = TrackLimit::Discontinuous { disp_max };
            self.fail_stage_with_faces(
                0,
                StageFailKind::Discontinuous,
                limit,
                None,
                Vec::new(),
                Vec::new(),
            );
            return;
        }
        self.finish_measured(&common, frames, &stats, pen, &strain_p99, end_raw, cost);
    }

    /// Se acabó el presupuesto durante el modo por etapas. Devuelve `true` si el job terminó; si
    /// no (hay cadena de hitos), las etapas que faltan pasan a TRAMO APROXIMADO (baratas, sin
    /// tope) y el job sigue.
    pub(super) fn give_up_staged(&mut self) -> bool {
        let t_reached = self.fold_t as f32;
        // sin cadena terminada: son los hitos los que no llegaron al papel
        if let Stage::Milestones(mj) = &self.stage {
            let creases: Vec<u32> = mj.reached_folded().iter().map(|&c| c as u32).collect();
            self.stage = Stage::Finished;
            self.fail_stage(0, StageFailKind::NoMilestones, None, creases);
            return true;
        }
        let run = self.staged.as_mut().expect("modo por etapas");
        if run.only.is_none() && !run.jobs.is_empty() && matches!(self.stage, Stage::Stages) {
            run.over_cap = true;
            let Run { chain, jobs, lo_of, .. } = &mut **run;
            let chain = chain.as_ref().expect("cadena");
            for j in jobs.iter_mut() {
                if j.finished() && !j.failed() || matches!(j.state, JobState::Measure(_)) {
                    continue;
                }
                if j.failed() {
                    j.make_approx();
                    continue;
                }
                let lo = lo_of.get(&j.i).copied().unwrap_or(j.i);
                j.abandon(budget_fail(chain, j.i, lo, t_reached));
            }
            return false;
        }
        let run = self.staged.as_ref().expect("modo por etapas");
        // la etapa que no salió: la más plegada de las que siguen en curso
        let i =
            run.jobs.iter().filter(|j| !j.finished()).map(|j| j.i).max().or(run.top()).unwrap_or(0);
        let chain_op = run
            .chain
            .as_ref()
            .filter(|c| i + 1 < c.milestones.len())
            .and_then(|c| stage_op(c, i, run.lo_of(i)));
        let (kind, creases, faces) = match chain_op {
            Some(o) => (
                Some(o.kind),
                o.creases.iter().map(|&c| c as u32).collect(),
                o.faces.iter().map(|&f| f as u32).collect(),
            ),
            None => (None, Vec::new(), Vec::new()),
        };
        self.stage = Stage::Finished;
        let limit = TrackLimit::BudgetExhausted { t_reached };
        self.fail_stage_with_faces(i, StageFailKind::Budget, limit, kind, creases, faces);
        true
    }

    fn fail_stage(
        &mut self,
        i: usize,
        kind: StageFailKind,
        op: Option<OperationKind>,
        creases: Vec<u32>,
    ) {
        let limit = match kind {
            StageFailKind::NoMilestones => {
                TrackLimit::Blocked { rms_to_plane: 0.0, stuck_creases: creases.clone() }
            }
            _ => TrackLimit::BudgetExhausted { t_reached: 1.0 },
        };
        self.fail_stage_with_faces(i, kind, limit, op, creases, Vec::new());
    }

    fn fail_stage_with(
        &mut self,
        i: usize,
        kind: StageFailKind,
        limit: TrackLimit,
        op: Option<OperationKind>,
    ) {
        self.fail_stage_with_faces(i, kind, limit, op, Vec::new(), Vec::new());
    }

    /// La etapa `i` (0 = la primera de la barra) no salió: pista parcial de su hito más plegado a
    /// la figura, si hay etapas hechas; si no, sin pista.
    fn fail_stage_with_faces(
        &mut self,
        i: usize,
        kind: StageFailKind,
        limit: TrackLimit,
        op: Option<OperationKind>,
        creases: Vec<u32>,
        faces: Vec<u32>,
    ) {
        let stages = self.staged.as_ref().map_or(0, |r| r.stages());
        let run = self.staged.as_mut().expect("modo por etapas");
        run.failure = Some(StageFailure { stage: i as u32 + 1, stages, kind, op, creases, faces });
        // solo las etapas MÁS plegadas que la que falló forman una pista contigua con la figura
        let done = run.take_placed(Some(i));
        run.strain_motion = done.iter().map(|d| d.strain).fold(run.strain_motion, f64::max);
        run.stage_units = done.iter().map(|d| d.units).collect();
        let mut metrics = self.metrics_base();
        let run = self.staged.as_mut().expect("modo por etapas");
        let stats = run.stats.clone();
        let common = run.common.clone();
        let track = match common {
            Some(common) if !done.is_empty() => {
                let mut frames: Vec<Frame> = Vec::new();
                // los hitos que la pista parcial recorre: el primero (el de la etapa que no
                // salió) es su primer fotograma; luego, el hito al que llega cada etapa
                let mut ms: Vec<TrackMilestone> = Vec::new();
                if let Some(chain) = run.chain.as_ref() {
                    ms.push(track_milestone(chain, i, run.lo_of(i), 0));
                }
                for d in done {
                    frames.extend(d.frames.into_iter().rev());
                    if let Some(chain) = run.chain.as_ref() {
                        ms.push(track_milestone(chain, d.i, d.lo, (frames.len() - 1) as u32));
                    }
                }
                metrics.t_reached = frames[0].t as f32;
                metrics.milestones = ms;
                // el `t_reached` de un tope agotado es donde EMPIEZA la pista parcial
                let limit = match limit {
                    TrackLimit::BudgetExhausted { .. } => {
                        TrackLimit::BudgetExhausted { t_reached: metrics.t_reached }
                    }
                    other => other,
                };
                super::fill_stats(&mut metrics, &common, &stats);
                super::assemble(&common, frames, None, metrics, |_| TrackStatus::Partial {
                    reason: limit,
                })
            }
            _ => {
                let d = common.as_ref().map_or(0.0, |m| m.d);
                super::empty_track(TrackStatus::Unavailable { reason: limit }, metrics, d)
            }
        };
        self.finish_staged_result(track);
    }

    /// Termina con el resultado del modo por etapas; un fallo SIN pista deja paso al resultado
    /// parcial de una sola etapa, si lo había.
    pub(super) fn finish_staged_result(&mut self, track: FoldTrack) {
        match (&track.status, self.fallback.take()) {
            (TrackStatus::Unavailable { .. }, Some(fb))
                if matches!(fb.status, TrackStatus::Partial { .. }) =>
            {
                self.finish(fb);
            }
            _ => self.finish(track),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        fused_lo, rescue_params, rescue_steps, rescue_verdict, Params, RescueVerdict,
        APPROACH_STRAIN_MAX, CONTINUITY_MAX, FLAT_RMS_MAX, RESCUE_COARSE_NODES, RESCUE_KF_SCALE,
    };

    /// GARANTIZA: el veredicto del rescate. Certificada solo con el estirado de un movimiento
    /// físico (el del acercamiento); la que estira más compite (sigue aproximada); lo que no
    /// llega al hito o salta, al respaldo (la interpolación de hoy).
    #[test]
    fn el_veredicto_del_rescate_certifica_compite_o_vuelve_a_la_interpolacion() {
        let ok = |strain| rescue_verdict(strain, 0.0, 0.0);
        assert_eq!(ok(0.0), RescueVerdict::Certified);
        assert_eq!(ok(APPROACH_STRAIN_MAX), RescueVerdict::Certified);
        assert_eq!(ok(APPROACH_STRAIN_MAX * 1.01), RescueVerdict::Candidate);
        assert_eq!(ok(0.5), RescueVerdict::Candidate);
        assert_eq!(ok(f64::NAN), RescueVerdict::Fallback);
        // no llega al hito o salta: respaldo, estire lo que estire
        assert_eq!(rescue_verdict(0.0, FLAT_RMS_MAX * 1.01, 0.0), RescueVerdict::Fallback);
        assert_eq!(rescue_verdict(0.0, f64::NAN, 0.0), RescueVerdict::Fallback);
        assert_eq!(rescue_verdict(0.0, FLAT_RMS_MAX, CONTINUITY_MAX), RescueVerdict::Certified);
        assert_eq!(rescue_verdict(0.0, 0.0, CONTINUITY_MAX * 1.01), RescueVerdict::Fallback);
        assert_eq!(rescue_verdict(0.05, 0.0, CONTINUITY_MAX * 1.01), RescueVerdict::Fallback);
    }

    /// GARANTIZA: las caras rígidas son SOLO del rescate. `rescue_params` multiplica `kf` y no toca
    /// nada más; los `Params` de la marcha normal siguen con `kf = kc` (parte I: `kf` en la
    /// marcha estropea colapsos que hoy llegan).
    #[test]
    fn las_caras_rigidas_son_solo_del_rescate() {
        let base = Params::staged();
        let r = rescue_params(base.clone());
        assert_eq!(r.kf, base.kf * RESCUE_KF_SCALE);
        assert_eq!(RESCUE_KF_SCALE, 100.0);
        assert_eq!(
            (r.kc, r.kb, r.ka, r.iters, r.gtol),
            (base.kc, base.kb, base.ka, base.iters, base.gtol)
        );
        assert_eq!((r.power, r.dmax, r.lfloor), (base.power, base.dmax, base.lfloor));
        assert_eq!(base.kf, base.kc, "la marcha normal no cambia");
        assert_eq!(base.kf, Params::default().kf);
    }

    /// GARANTIZA: las cotas del muelle del rescate son las MEDIDAS: desde el escalón 0 de uno en
    /// uno en las mallas de hasta 1.453 nodos (H4) y desde el 6 de dos en dos en el dragón
    /// (2.778 nodos, I5).
    #[test]
    fn las_cotas_del_muelle_del_rescate_dependen_del_tamano_de_la_malla() {
        assert_eq!(rescue_steps(219), (0, 1));
        assert_eq!(rescue_steps(1453), (0, 1));
        assert_eq!(rescue_steps(RESCUE_COARSE_NODES - 1), (0, 1));
        assert_eq!(rescue_steps(RESCUE_COARSE_NODES), (6, 2));
        assert_eq!(rescue_steps(2778), (6, 2));
    }

    /// MEDIDO en el waterbomb 5 forzado a etapas: la etapa 29 se fusionó hasta el hito 27; luego la
    /// 30 se fusionó «con la siguiente» (hasta el 28) y dejó sin cubrir el tramo 27 → 28: salto de
    /// 0,2·D en la pista. La fusión debe arrastrar hasta el arranque de la etapa que engulle.
    #[test]
    fn la_fusion_arrastra_el_arranque_de_la_etapa_que_engulle() {
        // etapas (i, lo): 26 normal, 28 ya fusionada hasta 27, 29 la que se rescata
        let spans = [(26, 26), (28, 27), (29, 29)];
        assert_eq!(fused_lo(28, 29, &spans), 27);
        // sin etapas fusionadas dentro, la propuesta vale
        assert_eq!(fused_lo(28, 29, &[(27, 27), (28, 28), (29, 29)]), 28);
        assert_eq!(fused_lo(0, 29, &spans), 0);
    }
}
