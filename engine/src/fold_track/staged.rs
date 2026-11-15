//! El modo POR ETAPAS de [`FoldTrackJob`]: la pista partida en tramos entre los hitos de
//! [`crate::flat_milestones`] (cambio `estado-plano-con-capas`, lote «motor por etapas»).
//!
//! # Cómo funciona (medido en el spike `plegado-por-etapas`)
//!
//! 1. Una sola etapa primero. Si se bloquea o cuesta demasiado y el job conoce las capas de la
//!    figura ([`FoldTrackJob::with_layers`]), se encadenan los hitos desde la figura hacia el
//!    papel.
//! 2. Un TRAMO por par de hitos consecutivos, de la figura hacia el papel: el generador de
//!    `fold_track` con `θ*` interpolado entre los dos hitos (largos de reposo y bisagras de cara
//!    con `s⁴`), sobre la malla del hito más plegado (`stage`). En un pliegue simple, giro rígido
//!    absoluto del grupo como punto de partida y 8 iteraciones de Gauss-Newton por fotograma.
//!    Al final del tramo (`s = 0`) se AFINA con los ángulos leídos en la rama del hito (una vuelta
//!    de 2π heredada de la marcha arrastraría la solapa) y, si el afinado se queda en un mínimo
//!    local cerca del hito, un ACERCAMIENTO lo saca: un muelle hacia el hito (un estado conocido
//!    de energía 0), cada vez más rígido, que luego se suelta. Medido en la etapa del ala de la
//!    grulla con 6 numeraciones: llegaban 3; con esto, todas.
//!
//!    En un pliegue SIMPLE, además, lo que no se mueve va ATADO a la interpolación de posiciones
//!    entre los dos hitos ([`super::stage::quiet_pin`]): suelto, el solver lo desviaba y sus capas
//!    se cruzaban. Atar no vale en todo tramo: si atado no llega o estira el papel, el tramo se
//!    repite sin atar (y, si tampoco llega con la guía, sin guía).
//! 3. Cada tramo arranca en la POSE en que acabó el anterior (el movimiento rígido que lleva el
//!    hito, en su marco propio, a donde terminó la marcha): los empalmes salen ≤ 0,026 %·D.
//! 4. Los fotogramas de todos los tramos se REMUESTREAN a la malla de la figura (la del primer
//!    tramo): cada cara del papel es plana, así que la interpolación dentro de una cara es
//!    exacta y `frames`, `triangles`, `locate(u)` y `penetrating(k)` no cambian de forma.
//!
//! El presupuesto es COMÚN (una cuenta de unidades para el intento de una etapa, los hitos y
//! todos los tramos) con el tope [`DEFAULT_STAGED_CAP`]. Si una etapa no sale, la pista es
//! `Partial` (de ese hito a la figura) y `metrics.failure` la localiza.

use super::math::{self, Skyline, V3};
use super::mesh::SimMesh;
use super::model::{Model, Params, Relax};
use super::stage::{
    build_stage_mesh, make_guide, quiet_pin, strain_motion_p99, Guide, Resampler, GUIDE_ITERS,
};
use super::{
    measure, FoldTrack, FoldTrackJob, FoldTrackParams, Frame, Measuring, Stage, StageFailKind,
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

/// Rigidez del muelle del escalón `level` del acercamiento: de 1e-8 (por debajo de las bisagras,
/// `kc·le` ~ 1e-7) a 1e2 (por encima de las barras, `kb/L` ≤ 1e3), ×√10 por escalón.
fn approach_k(level: usize) -> f64 {
    1e-8 * 10f64.powf(level as f64 / 2.0)
}

/// ¿El último equilibrio de una etapa estira el papel más de lo que admite un movimiento
/// ([`APPROACH_STRAIN_MAX`], percentil 99 del estirado propio)? MEDIDO en el ala de la grulla:
/// con lo quieto atado el ala llega, pero estirando 8,9e-3 (FOLD) y 2,8e-2 (documento).
pub(super) fn overstretched(u: &Unfold) -> bool {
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

/// La etapa que se está calculando.
struct CurStage {
    i: usize,
    resampler: Option<Resampler>,
    units_at_start: u64,
    /// ¿Con la guía rígida del pliegue simple?
    guided: bool,
    /// ¿Con lo quieto atado a su trayectoria ([`super::stage::quiet_pin`])?
    pinned: bool,
}

/// Una etapa terminada: fotogramas de la figura hacia el papel, ya en la malla común y con el
/// `t` global.
struct DoneStage {
    i: usize,
    frames: Vec<Frame>,
    units: u64,
    /// Sus dos hitos (el más plegado y el menos), planos y en la malla común: para decidir qué
    /// traspaso se MARCA (ver [`Marks`]).
    ends: Option<Arc<(Vec<V3>, Vec<V3>)>>,
}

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
    /// Próxima etapa por calcular (de `n − 2` a 0).
    next: Option<usize>,
    pose: Option<(Matrix3<f64>, V3)>,
    cur: Option<CurStage>,
    /// Reintento de la etapa `next` SIN la guía rígida (la guía falló).
    plain: bool,
    /// Reintento de la etapa `next` SIN atar lo quieto (atada no llegó o estiró el papel).
    unpinned: bool,
    done: Vec<DoneStage>,
    stats: UnfoldStats,
    strain_motion: f64,
    seam_max: f64,
    milestones: Vec<TrackMilestone>,
    failure: Option<StageFailure>,
    /// Sonda: calcular SOLO esta etapa (diagnóstico, [`FoldTrackJob::probe_stage`]).
    only: Option<usize>,
}

impl Run {
    fn new(ctx: Ctx) -> Run {
        Run {
            only: None,
            ctx,
            chain: None,
            common: None,
            next: None,
            pose: None,
            cur: None,
            plain: false,
            unpinned: false,
            done: Vec::new(),
            stats: UnfoldStats::default(),
            strain_motion: 0.0,
            seam_max: 0.0,
            milestones: Vec::new(),
            failure: None,
        }
    }

    fn stages(&self) -> u32 {
        self.chain.as_ref().map_or(0, |c| c.milestones.len().saturating_sub(1) as u32)
    }

    /// Etapa en curso en el orden de CÁLCULO (1 = la primera que se calcula, la de la figura) y
    /// total.
    pub(super) fn progress(&self) -> Option<(u32, u32)> {
        let n = self.stages();
        let i = self.cur.as_ref().map(|c| c.i).or(self.next)?;
        (n > 0).then(|| (n - i as u32, n))
    }

    /// Lo que la pista por etapas añade a las métricas.
    pub(super) fn extra(&self) -> TrackMetrics {
        let mut done: Vec<&DoneStage> = self.done.iter().collect();
        done.sort_by_key(|d| d.i);
        TrackMetrics {
            stages: self.stages(),
            milestones: self.milestones.clone(),
            stage_units: done.iter().map(|d| d.units).collect(),
            strain_motion_p99_max: self.strain_motion,
            seam_max: self.seam_max,
            failure: self.failure.clone(),
            ..TrackMetrics::default()
        }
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
        self.staged = Some(Box::new(Run::new(ctx)));
        self.stage = Stage::Milestones(Box::new(mj));
        self.fold_t = 1.0;
        true
    }

    /// SONDA de una sola etapa (diagnóstico y tests rápidos): calcula solo la etapa `i` de
    /// `chain` (de su hito `i + 1` al `i`), arrancando en el marco propio del hito, con la misma
    /// política que la pista (guía rígida y reintento sin ella). El resultado es `Complete` con
    /// los fotogramas de esa etapa (del hito menos plegado al más plegado) si llega a su hito; si
    /// no, `Unavailable` con la causa y `metrics.failure`.
    #[doc(hidden)]
    pub fn probe_stage(
        cp: &CreasePattern,
        fig: &FinalFigure,
        chain: MilestoneChain,
        i: usize,
    ) -> FoldTrackJob {
        let mut job = FoldTrackJob::new(cp, &fig.figure, FoldTrackParams::default());
        let ctx = Ctx::new(cp, fig.figure.thickness, LayerParams::default().rel_tolerance);
        let mut run = Run::new(ctx);
        run.only = Some(i);
        run.chain = Some(chain);
        run.next = Some(i);
        job.cap = u64::MAX;
        job.staged = Some(Box::new(run));
        job.stage = Stage::Next;
        job
    }

    /// El avance de la barra (`1 - fold_t`) en la etapa `i` con `s` local (1 → 0).
    pub(super) fn stage_fold_t(&mut self, s: f64) {
        if let Some(run) = &self.staged {
            if let (Some(c), n) = (&run.cur, run.stages()) {
                self.fold_t = (c.i as f64 + s) / f64::from(n.max(1));
            }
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
        let n = chain.milestones.len();
        let run = self.staged.as_mut().expect("modo por etapas");
        run.chain = Some(chain);
        run.next = Some(n - 2);
        self.stage = Stage::Next;
    }

    /// Malla de la próxima etapa y arranque de su desplegado.
    pub(super) fn advance_stage_mesh(&mut self) -> u64 {
        let run = self.staged.as_mut().expect("modo por etapas");
        let i = run.next.expect("hay etapa");
        let chain = run.chain.as_ref().expect("cadena");
        let (hi, lo) = (&chain.milestones[i + 1], &chain.milestones[i]);
        let cost = 1 + hi.figure.triangles.len() as u64 / 200;
        let mesh = match build_stage_mesh(&run.ctx, hi, lo) {
            Ok(m) => Arc::new(m),
            Err(p) => {
                self.fail_stage_with(
                    i,
                    StageFailKind::BadMesh,
                    TrackLimit::BadMesh(p.into()),
                    None,
                );
                return cost;
            }
        };
        let resampler = match &run.common {
            None => {
                run.common = Some(Arc::clone(&mesh));
                None
            }
            Some(common) => Some(Resampler::new(common, &mesh)),
        };
        // pose inicial: el hito en su marco propio, llevado a donde acabó la etapa anterior
        let pose = run.pose;
        let place = |p: &V3| match &pose {
            Some((r, t)) => r * p + t,
            None => *p,
        };
        let x: Vec<V3> = mesh.fig.iter().map(place).collect();
        let op: Option<&Operation> = lo.op.as_ref();
        let guide: Option<Guide> = op
            .filter(|o| o.kind == OperationKind::Simple && !run.plain)
            .and_then(|o| make_guide(hi, o, &mesh))
            .map(|g| match &pose {
                Some((r, t)) => g.moved(r, t),
                None => g,
            });
        // pliegue SIMPLE: lo quieto, atado a su trayectoria entre los dos hitos
        let pin = op
            .filter(|o| o.kind == OperationKind::Simple && !run.unpinned)
            .and_then(|_| quiet_pin(&run.ctx, hi, lo, &mesh))
            .map(|p| match &pose {
                Some((r, t)) => p.moved(r, t),
                None => p,
            });
        let mut params = Params::staged();
        if guide.is_some() {
            params.iters = GUIDE_ITERS;
        }
        let mut model = Model::new(Arc::clone(&mesh), params);
        let pinned = pin.is_some();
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
        run.cur = Some(CurStage {
            i,
            resampler,
            units_at_start: self.units,
            guided: guide.is_some(),
            pinned,
        });
        self.stage_fold_t(1.0);
        self.stage = Stage::Unfold(Box::new(Unfold {
            mesh,
            model,
            sky,
            step_cost,
            start: x.clone(),
            x,
            cur,
            t: 1.0,
            dt,
            frames,
            relax: None,
            stats: UnfoldStats::default(),
            units_at_start: self.units,
            guide,
            staged: true,
            polish: None,
            approach: None,
            approached: None,
            ending_path: Vec::new(),
        }));
        cost
    }

    /// Afina el último equilibrio de la etapa (en `s = 0`) hasta converger del todo: el hito es
    /// el mínimo de energía 0.
    pub(super) fn polish_step(&mut self, mut u: Box<Unfold>) -> u64 {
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
                self.stage = Stage::Unfold(u);
                return cost;
            }
            u.ending_path.append(&mut r.path);
            let next = level + 1;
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
                u.approach = None;
                let cur = hinge_branches(&u.model, &r.x);
                u.polish = Some((Relax::start(&u.model, r.x.clone(), cur, 0.0), 0));
            }
            self.stage = Stage::Unfold(u);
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
            self.stage = Stage::Unfold(u);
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
                self.stage = Stage::Unfold(u);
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
        self.finish_stage(u);
        cost
    }

    /// Una etapa llegó al final: ¿llegó a su hito? Si sí, la guarda y pasa a la siguiente (o
    /// arma la pista); si no, la pista es parcial.
    fn finish_stage(&mut self, u: Box<Unfold>) {
        let Unfold { mesh, frames, stats, approached, .. } = *u;
        let units_now = self.units;
        let run = self.staged.as_mut().expect("modo por etapas");
        let cur = run.cur.take().expect("etapa en curso");
        let i = cur.i;
        let chain = run.chain.as_ref().expect("cadena");
        let op = chain.milestones[i].op.clone();
        let lo = mesh.lo.as_ref().expect("malla de etapa");
        let end = &frames.last().expect("fotogramas").x;
        let rms = measure::rms_aligned(end, lo);
        let mut disp_max = 0.0f64;
        for k in 1..frames.len() {
            disp_max = disp_max.max(measure::max_displacement(&frames[k].x, &frames[k - 1].x));
        }
        run.stats.solves += stats.solves;
        run.stats.lm_steps += stats.lm_steps;
        run.stats.retries += stats.retries;
        run.stats.unconverged += stats.unconverged;
        run.stats.jumps += stats.jumps;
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
        // un acercamiento que estira el papel no es un movimiento: la etapa no llegó, y queda a
        // la distancia del hito a la que empezó
        let rms = match approached {
            Some(off) if strain > APPROACH_STRAIN_MAX => off,
            _ => rms,
        };
        let failed = rms.is_nan() || rms > FLAT_RMS_MAX || disp_max > CONTINUITY_MAX;
        if cur.pinned && (failed || strain > APPROACH_STRAIN_MAX) {
            // atar lo quieto no vale en todo pliegue simple (spike: en otra cadena del
            // waterbomb 3 bloqueaba etapas que el solver libre resolvía; en el ala de la grulla
            // llega estirando el papel): la MISMA etapa, sin atar. Solo se repite si no vale: lo
            // normal no paga el doble
            run.unpinned = true;
            run.next = Some(i);
            self.stage = Stage::Next;
            return;
        }
        if failed && cur.guided {
            // la guía rígida no sirve en toda etapa simple: se reintenta la MISMA etapa sin ella
            run.plain = true;
            run.next = Some(i);
            self.stage = Stage::Next;
            return;
        }
        if rms.is_nan() || rms > FLAT_RMS_MAX {
            let lo_asg = &chain.milestones[i].assignment;
            let mut stuck: Vec<u32> = measure::crease_angles(&mesh, end)
                .into_iter()
                .filter(|&(c, th)| th >= OPEN_ANGLE && !lo_asg[c].is_fold())
                .map(|(c, _)| c as u32)
                .collect();
            if stuck.is_empty() {
                stuck = op_creases;
            }
            let limit = TrackLimit::Blocked { rms_to_plane: rms, stuck_creases: stuck.clone() };
            self.fail_stage_with_faces(i, StageFailKind::Blocked, limit, kind, stuck, faces);
            return;
        }
        if disp_max > CONTINUITY_MAX {
            let limit = TrackLimit::Discontinuous { disp_max };
            self.fail_stage_with_faces(
                i,
                StageFailKind::Discontinuous,
                limit,
                kind,
                op_creases,
                faces,
            );
            return;
        }
        let Some((r, t)) = measure::kabsch(lo, end) else {
            let limit = TrackLimit::BadMesh(super::MeshKind::Empty);
            self.fail_stage_with_faces(i, StageFailKind::BadMesh, limit, kind, op_creases, faces);
            return;
        };
        let n_stages = f64::from(self.staged.as_ref().expect("modo por etapas").stages().max(1));
        let frames_out: Vec<Frame> = frames
            .into_iter()
            .map(|f| Frame {
                t: (i as f64 + f.t) / n_stages,
                x: match &cur.resampler {
                    Some(rs) => rs.apply(&f.x),
                    None => f.x,
                },
                snap: f.snap,
            })
            .collect();
        // los dos hitos del tramo, planos, en la malla común (para la marca del traspaso)
        let resample = |x: &[V3]| match &cur.resampler {
            Some(rs) => rs.apply(x),
            None => x.to_vec(),
        };
        let ends = Arc::new((resample(&mesh.fig), resample(lo)));
        let run = self.staged.as_mut().expect("modo por etapas");
        run.plain = false;
        run.unpinned = false;
        run.strain_motion = run.strain_motion.max(strain);
        if run.only == Some(i) {
            // sonda: la etapa sola, en su propia malla, del hito menos plegado al más plegado,
            // con el traspaso medido y marcado como en la pista
            let mut fs = frames_out;
            fs.reverse();
            let marks = Marks {
                tau: run.ctx.thickness / run.ctx.d,
                stage_of: vec![0; fs.len()],
                ends: vec![ends],
                touch: Default::default(),
            };
            let stats = run.stats.clone();
            self.stage = Stage::Measure(Box::new(Measuring {
                mesh,
                frames: fs,
                stats,
                k: 0,
                pen: Vec::new(),
                strain: Vec::new(),
                marks: Some(marks),
                end_raw: 0,
            }));
            return;
        }
        run.done.push(DoneStage {
            i,
            frames: frames_out,
            units: units_now.saturating_sub(cur.units_at_start),
            ends: Some(ends),
        });
        if i == 0 {
            self.begin_measure();
        } else {
            run.next = Some(i - 1);
            run.pose = Some((r, t));
            self.stage = Stage::Next;
        }
    }

    /// La etapa en curso, atada, estira el papel: se abandona y se repite sin atar.
    pub(super) fn retry_unpinned(&mut self, stats: &UnfoldStats) {
        let run = self.staged.as_mut().expect("modo por etapas");
        let cur = run.cur.take().expect("etapa en curso");
        run.stats.solves += stats.solves;
        run.stats.lm_steps += stats.lm_steps;
        run.stats.retries += stats.retries;
        run.stats.unconverged += stats.unconverged;
        run.stats.jumps += stats.jumps;
        run.unpinned = true;
        run.next = Some(cur.i);
        self.stage = Stage::Next;
    }

    /// Todas las etapas llegaron: arma los fotogramas de la barra (del papel a la figura), los
    /// hitos y comprueba la continuidad.
    fn begin_measure(&mut self) {
        let run = self.staged.as_mut().expect("modo por etapas");
        let mut done = std::mem::take(&mut run.done);
        done.sort_by_key(|d| d.i);
        let chain = run.chain.as_ref().expect("cadena");
        let common = Arc::clone(run.common.as_ref().expect("malla común"));
        let mut frames: Vec<Frame> = Vec::new();
        let mut last_of: Vec<usize> = Vec::new();
        let mut seam_max = 0.0f64;
        let mut stage_units = Vec::new();
        let mut kept: Vec<DoneStage> = Vec::new();
        let mut stage_of: Vec<usize> = Vec::new();
        let mut ends: Vec<Arc<(Vec<V3>, Vec<V3>)>> = Vec::new();
        for d in done {
            let n0 = frames.len();
            let mut fs: Vec<Frame> = d.frames.iter().rev().map(clone_frame).collect();
            if n0 > 0 {
                seam_max = seam_max.max(measure::max_displacement(&fs[0].x, &frames[n0 - 1].x));
            }
            stage_of.extend(std::iter::repeat_n(ends.len(), fs.len()));
            frames.append(&mut fs);
            last_of.push(frames.len() - 1);
            stage_units.push(d.units);
            if let Some(e) = &d.ends {
                ends.push(Arc::clone(e));
            }
            kept.push(DoneStage { i: d.i, frames: Vec::new(), units: d.units, ends: None });
        }
        let marks = (ends.len() == kept.len()).then(|| Marks {
            tau: run.ctx.thickness / run.ctx.d,
            stage_of,
            ends,
            touch: Default::default(),
        });
        run.done = kept;
        run.seam_max = seam_max;
        // hitos: el 0 es el papel (fotograma 0); el k, el último fotograma de la etapa k − 1
        let n = chain.milestones.len();
        let mut ms = Vec::with_capacity(n);
        for k in 0..n {
            let m = &chain.milestones[k];
            let (op, creases, faces) = if k == 0 {
                (None, Vec::new(), Vec::new())
            } else {
                match &chain.milestones[k - 1].op {
                    Some(o) => (
                        Some(o.kind),
                        o.creases.iter().map(|&c| c as u32).collect(),
                        o.faces.iter().map(|&f| f as u32).collect(),
                    ),
                    None => (None, Vec::new(), Vec::new()),
                }
            };
            ms.push(TrackMilestone {
                index: k as u32,
                frame: if k == 0 { 0 } else { last_of[k - 1] as u32 },
                u: 0.0,
                t: 0.0,
                folded: m.folded().len() as u32,
                op,
                creases,
                faces,
            });
        }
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
        self.stage = Stage::Measure(Box::new(Measuring {
            mesh: common,
            frames,
            stats,
            k: 0,
            pen: Vec::new(),
            strain: Vec::new(),
            marks,
            end_raw: 0,
        }));
    }

    /// Se acabó el presupuesto durante el modo por etapas.
    pub(super) fn give_up_staged(&mut self) {
        let t_reached = self.fold_t as f32;
        // sin cadena terminada: son los hitos los que no llegaron al papel
        if let Stage::Milestones(mj) = &self.stage {
            let creases: Vec<u32> = mj.reached_folded().iter().map(|&c| c as u32).collect();
            self.stage = Stage::Finished;
            self.fail_stage(0, StageFailKind::NoMilestones, None, creases);
            return;
        }
        let run = self.staged.as_ref().expect("modo por etapas");
        let i = run.cur.as_ref().map(|c| c.i).or(run.next).unwrap_or(0);
        let chain_op =
            run.chain.as_ref().and_then(|c| c.milestones.get(i)).and_then(|m| m.op.clone());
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
        if let Some(run) = self.staged.as_mut() {
            run.failure =
                Some(StageFailure { stage: i as u32 + 1, stages, kind, op, creases, faces });
        }
        let mut metrics = self.metrics_base();
        let run = self.staged.as_mut().expect("modo por etapas");
        let mut done = std::mem::take(&mut run.done);
        done.sort_by_key(|d| d.i);
        // solo las etapas MÁS plegadas que la que falló forman una pista contigua con la figura
        done.retain(|d| d.i > i);
        let stats = run.stats.clone();
        let common = run.common.clone();
        let track = match common {
            Some(common) if !done.is_empty() => {
                let mut frames: Vec<Frame> = Vec::new();
                let mut last_of: Vec<usize> = Vec::new();
                for d in &done {
                    frames.extend(d.frames.iter().rev().map(clone_frame));
                    last_of.push(frames.len() - 1);
                }
                metrics.t_reached = frames[0].t as f32;
                metrics.stage_units = done.iter().map(|d| d.units).collect();
                // los hitos que la pista parcial recorre: el primero es su primer fotograma
                if let Some(chain) = run.chain.as_ref() {
                    metrics.milestones = (i + 1..chain.milestones.len())
                        .map(|k| {
                            let op = chain.milestones[k - 1].op.as_ref();
                            TrackMilestone {
                                index: k as u32,
                                frame: if k == i + 1 { 0 } else { last_of[k - i - 2] as u32 },
                                u: 0.0,
                                t: 0.0,
                                folded: chain.milestones[k].folded().len() as u32,
                                op: op.map(|o| o.kind),
                                creases: op
                                    .map(|o| o.creases.iter().map(|&c| c as u32).collect())
                                    .unwrap_or_default(),
                                faces: op
                                    .map(|o| o.faces.iter().map(|&f| f as u32).collect())
                                    .unwrap_or_default(),
                            }
                        })
                        .collect();
                }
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

fn clone_frame(f: &Frame) -> Frame {
    Frame { t: f.t, x: f.x.clone(), snap: f.snap }
}
