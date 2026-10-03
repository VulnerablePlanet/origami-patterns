//! Solver de Newton implícito (Euler implícito + Hessiano exacto) para el
//! recorrido de plegado. Sustituye a la relajación XPBD en los casos que no
//! tienen camino rígido. Ver el diseño `solver-newton-cuasiestatico`.

pub mod assembly;
pub mod barrier;
pub mod dihedral_hessian;
pub mod distance;
pub mod energy;
pub mod line_search;
pub mod targets;

use crate::ccd::{active_contacts, CcdParams, CollisionMesh};
use crate::physics::{dihedral_angle, dihedral_toward, Hinge, HingeKind, Material, PhysicsState};
use assembly::{AssemblyMap, HessianAssembler, PatternBuilder};
use barrier::{BarrierContext, BarrierSetup};
use energy::{wrap_pi, BarTerm, EnergyTerm, HingeTerm, InertiaTerm, TermCtx};
use faer::linalg::solvers::Solve;
use faer::sparse::linalg::solvers::{Llt, SymbolicLlt};
use faer::sparse::{SparseColMatRef, SymbolicSparseColMat};
use faer::{Mat, Side};
use line_search::{armijo_toi, LineSearchOutcome};
use nalgebra::{Point3, Vector3};
use targets::FoldTargets;

pub use barrier::BarrierParams;

/// Parámetros del solver (ver el diseño). Los valores por defecto son los
/// INICIALES de la calibración (`h = 8/60` = `RELAX_PER_ADVANCE·dt`, `γ = 0.2`),
/// no medidos todavía: la tarea 8.2 los barre.
#[derive(Debug, Clone, Copy)]
pub struct NewtonParams {
    /// Paso del Euler implícito.
    pub h: f64,
    /// `γ` de la predicción inercial `x̃ = xₙ + h·γ·vₙ`.
    pub inertia_carry: f64,
    /// Tope de iteraciones de Newton por muestra.
    pub max_iters: usize,
    /// Tolerancia del gradiente, RELATIVA: `‖∇Φ‖∞ ≤ grad_tol · k_stretch · L`.
    pub grad_tol: f64,
    /// Tolerancia del paso, relativa: `‖α d‖∞ ≤ step_tol · L`.
    pub step_tol: f64,
    pub armijo_c1: f64,
    pub max_backtracks: usize,
    /// `μ₀` de Levenberg–Marquardt (se multiplica por 10 en cada reintento).
    pub lm_mu0: f64,
    /// Reintentos máximos con LM por iteración.
    pub lm_max: usize,
    /// Barrera de contacto tipo IPC (EXPERIMENTAL, ver [`barrier`]). `None` =
    /// apagada: el solver es BIT A BIT el de siempre (la CCD sigue siendo la
    /// única garantía de no penetración, y solo frena).
    pub barrier: Option<BarrierParams>,
    /// Muestra de IMAGEN DE BANDA (la NEB): solo importan las posiciones. Se
    /// omiten el gradiente final del informe (con la barrera es otra evaluación
    /// completa de derivadas por par) y la anulación de velocidades por
    /// contacto, que la NEB descarta. Las posiciones son BIT A BIT las mismas;
    /// `SampleReport::grad_inf` queda en el último valor del bucle. Medido en el
    /// 3×3: ese final era el 12 % del tiempo de la relajación Newton.
    pub band_image: bool,
}

impl Default for NewtonParams {
    fn default() -> Self {
        Self {
            h: 8.0 / 60.0,
            inertia_carry: 0.2,
            max_iters: 20,
            grad_tol: 1e-8,
            step_tol: 1e-10,
            armijo_c1: 1e-4,
            max_backtracks: 8,
            lm_mu0: 1e-6,
            lm_max: 4,
            barrier: None,
            band_image: false,
        }
    }
}

/// Estado que sobrevive entre muestras de un MISMO recorrido: el patrón fijo
/// (símbolo, mapa de casillas) y el ángulo desenvuelto de cada bisagra.
#[derive(Clone, Default)]
pub struct NewtonWorkspace {
    pub symbolic: Option<SymbolicLlt<usize>>,
    /// Patrón CSC para construir las matrices de faer (desviación del diseño:
    /// se cachea aquí para no clonarlo en cada iteración).
    pub pattern: Option<SymbolicSparseColMat<usize>>,
    pub slots: AssemblyMap,
    pub theta_prev: Vec<f64>,
    /// Bloques de CONTACTO (`(max, min)`) que el patrón ha ido acumulando: la
    /// barrera acopla nodos que ningún elemento fijo acopla, así que el patrón
    /// CRECE. Solo crece (la unión se conserva entre muestras del recorrido).
    pub contact_blocks: std::collections::BTreeSet<(usize, usize)>,
    /// Cronómetros por bloque de [`solve_sample`]. `None` (lo normal) = NO se
    /// llama a ningún reloj y el solver es el de siempre; con `Some` se acumulan
    /// los tiempos (medida del cambio `modelo-energia-plegado`, ver
    /// [`NewtonTimers`]). Nunca altera un resultado.
    pub timers: Option<NewtonTimers>,
}

/// Tiempo acumulado por bloque dentro de [`solve_sample`] (solo se rellena si
/// `NewtonWorkspace::timers` es `Some`). No es un criterio: es el perfil que
/// dice DÓNDE se va el tiempo del Newton (ver `engine/tests/neb_perfil.rs`).
#[derive(Debug, Clone, Copy, Default)]
pub struct NewtonTimers {
    /// `solve_sample` entera.
    pub total: std::time::Duration,
    /// Construcción de los términos de energía.
    pub terminos: std::time::Duration,
    /// Patrón disperso + ANÁLISIS SIMBÓLICO (primera muestra y reconstrucciones).
    pub patron_simbolico: std::time::Duration,
    /// Gradiente de los términos.
    pub gradiente: std::time::Duration,
    /// Barrera: pares activos (fase amplia + filtro, `begin_sample` incluido).
    pub barrera_activos: std::time::Duration,
    /// Barrera: derivadas por par (Jet), su gradiente y su Hessiano.
    pub barrera_derivadas: std::time::Duration,
    /// Barrera: energía en la búsqueda lineal (recalcula los pares activos).
    pub barrera_energia: std::time::Duration,
    /// Clonado del símbolo de Cholesky y del patrón al empezar la muestra.
    pub clon_simbolico: std::time::Duration,
    /// ENSAMBLADO del Hessiano de los términos (sin la barrera).
    pub hessiano: std::time::Duration,
    /// Factorización de Cholesky numérica (incluye reintentos con LM).
    pub factorizacion: std::time::Duration,
    /// Resolución triangular `d = −H⁻¹g`.
    pub resolucion: std::time::Duration,
    /// Búsqueda lineal: evaluaciones de Φ (sin la barrera, que va en `barrera`).
    pub busqueda_phi: std::time::Duration,
    /// Búsqueda lineal: la CCD que acota el paso.
    pub busqueda_ccd: std::time::Duration,
    /// Cola de la muestra: gradiente final y contactos que anulan velocidades.
    pub cola: std::time::Duration,
    /// Iteraciones de Newton aceptadas (suma).
    pub iters: usize,
}

impl NewtonTimers {
    /// Suma de los bloques medidos (el resto de `total` es «sin atribuir»).
    pub fn atribuido(&self) -> std::time::Duration {
        self.terminos
            + self.patron_simbolico
            + self.gradiente
            + self.barrera_activos
            + self.barrera_derivadas
            + self.barrera_energia
            + self.clon_simbolico
            + self.hessiano
            + self.factorizacion
            + self.resolucion
            + self.busqueda_phi
            + self.busqueda_ccd
            + self.cola
    }
}

/// Arranca un cronómetro solo si hay perfil (sin perfil no hay llamada al reloj).
#[inline]
fn tic(on: bool) -> Option<std::time::Instant> {
    on.then(std::time::Instant::now)
}

/// Suma lo transcurrido desde `tic` a `acc` (no hace nada sin cronómetro).
#[inline]
fn toc(t: Option<std::time::Instant>, acc: &mut std::time::Duration) {
    if let Some(t) = t {
        *acc += t.elapsed();
    }
}

impl std::fmt::Debug for NewtonWorkspace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewtonWorkspace")
            .field("symbolic", &self.symbolic.is_some())
            .field("n_dofs", &self.slots.n_dofs())
            .field("theta_prev", &self.theta_prev.len())
            .finish()
    }
}

/// Qué pasó en una muestra.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SampleReport {
    /// Iteraciones de Newton ACEPTADAS.
    pub iters: usize,
    /// `‖∇Φ‖∞` al terminar.
    pub grad_inf: f64,
    /// ¿Se amortiguó con LM alguna vez?
    pub lm_used: bool,
    /// ¿La CCD recortó algún paso?
    pub toi_limited: bool,
    /// Máximo, entre iteraciones, de pares de la barrera dentro de `d̂`.
    pub barrier_pairs: usize,
    /// Pares excluidos de la muestra por empezar a `d < 1e-3·d̂` (guarda de
    /// factibilidad; ver [`barrier`]).
    pub barrier_excluded: usize,
    /// Veces que hubo que reconstruir el patrón y el símbolo porque un par de
    /// contacto acopló nodos fuera del patrón.
    pub pattern_rebuilds: usize,
}

/// Acumulado de [`SampleReport`] a lo largo de UN recorrido: lo que la sesión
/// cuenta para poder auditar el solver (presupuesto de iteraciones, cuántas
/// muestras necesitaron LM o chocaron con la CCD) sin guardar cada informe.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NewtonStats {
    /// Muestras resueltas.
    pub samples: usize,
    /// Suma de iteraciones aceptadas.
    pub iters_sum: usize,
    /// Máximo de iteraciones en una sola muestra.
    pub iters_max: usize,
    /// Muestras en las que se usó LM.
    pub lm_samples: usize,
    /// Muestras en las que la CCD recortó algún paso.
    pub toi_samples: usize,
    /// Máximo, entre muestras, de pares de la barrera dentro de `d̂`.
    pub barrier_pairs_max: usize,
    /// Máximo, entre muestras, de pares excluidos por la guarda de factibilidad.
    pub barrier_excluded_max: usize,
    /// Reconstrucciones del patrón disperso (suma sobre las muestras).
    pub pattern_rebuilds: usize,
}

impl NewtonStats {
    /// Suma una muestra al acumulado.
    pub fn record(&mut self, r: &SampleReport) {
        self.samples += 1;
        self.iters_sum += r.iters;
        self.iters_max = self.iters_max.max(r.iters);
        self.lm_samples += usize::from(r.lm_used);
        self.toi_samples += usize::from(r.toi_limited);
        self.barrier_pairs_max = self.barrier_pairs_max.max(r.barrier_pairs);
        self.barrier_excluded_max = self.barrier_excluded_max.max(r.barrier_excluded);
        self.pattern_rebuilds += r.pattern_rebuilds;
    }
}

/// Mantiene `theta_prev` desenvuelto: `θᵤ = θ_prev + wrap_π(θ − θ_prev)`. Con
/// el vector vacío (o de otro tamaño) lo inicializa con el ángulo crudo. Es
/// idempotente: llamarlo dos veces con el mismo `x` no mueve nada.
pub(crate) fn unwrap_hinge_angles(x: &[Point3<f64>], hinges: &[Hinge], theta_prev: &mut Vec<f64>) {
    let raw = |h: &Hinge| dihedral_angle(x, h.i, h.j, h.flap_a, h.flap_b);
    if theta_prev.len() != hinges.len() {
        *theta_prev = hinges.iter().map(raw).collect();
        return;
    }
    for (prev, h) in theta_prev.iter_mut().zip(hinges) {
        *prev += wrap_pi(raw(h) - *prev);
    }
}

/// Fracción de plegado: media, sobre las bisagras `Fold` con `target_angle ≠ 0`,
/// de `clamp(θ·sgn(t)/|t|, 0, 1)`. 0 si no hay ninguna. Con θ a menos de
/// [`crate::physics::FOLD_CLOSED_EPS`] de ±π cuenta hacia el lado del objetivo.
pub fn fold_fraction(pos: &[Point3<f64>], hinges: &[Hinge]) -> f64 {
    let (mut suma, mut n) = (0.0, 0usize);
    for h in hinges {
        let t = h.target_angle;
        if h.kind != HingeKind::Fold || t == 0.0 || !t.is_finite() {
            continue;
        }
        // A ±π el signo de `atan2` es ruido: se orienta hacia el del objetivo
        // (`dihedral_toward`); un diedro a π−1e-3 del lado contrario NO se toca.
        let theta = dihedral_toward(dihedral_angle(pos, h.i, h.j, h.flap_a, h.flap_b), t);
        suma += (theta / t).clamp(0.0, 1.0);
        n += 1;
    }
    if n == 0 {
        0.0
    } else {
        suma / n as f64
    }
}

/// Factoriza `H + μ·diag(inertia)` probando `μ = 0` y después `μ₀·10ᵏ`. Devuelve
/// la factorización y el `μ` que funcionó, o `None` si se agotan los intentos.
///
/// `μ = 0` primero: LM «siempre» frenaría la convergencia cuadrática de Newton
/// (decisión del diseño). Solo se amortigua si el Cholesky falla.
///
/// Solo la usan los tests: `solve_sample` reintenta con la MISMA secuencia de `μ`
/// ([`mu_del_intento`]) pero intercalando Armijo en cada intento.
#[cfg(test)]
pub(crate) fn factor_damped(
    sym: &SymbolicLlt<usize>,
    pattern: &SymbolicSparseColMat<usize>,
    map: &AssemblyMap,
    base: &[f64],
    inertia: &[f64],
    mu0: f64,
    lm_max: usize,
) -> Option<(Llt<usize, f64>, f64)> {
    for k in 0..=lm_max {
        let mu = mu_del_intento(k, mu0);
        if let Some(llt) = factor_con_mu(sym, pattern, map, base, inertia, mu) {
            return Some((llt, mu));
        }
    }
    None
}

/// El `k`-ésimo `μ` de la secuencia `0, μ₀, 10μ₀, 100μ₀, …`.
fn mu_del_intento(k: usize, mu0: f64) -> f64 {
    if k == 0 {
        0.0
    } else {
        mu0 * 10f64.powi(k as i32 - 1)
    }
}

/// Un intento de Cholesky de `H + μ·diag(inertia)`.
fn factor_con_mu(
    sym: &SymbolicLlt<usize>,
    pattern: &SymbolicSparseColMat<usize>,
    map: &AssemblyMap,
    base: &[f64],
    inertia: &[f64],
    mu: f64,
) -> Option<Llt<usize, f64>> {
    let mut v = base.to_vec();
    if mu > 0.0 {
        let extra: Vec<f64> = inertia.iter().map(|m| m * mu).collect();
        map.add_diagonal(&mut v, &extra);
    }
    let mat = SparseColMatRef::new(pattern.as_ref(), &v);
    Llt::try_new_with_symbolic(sym.clone(), mat, Side::Lower).ok()
}

/// Término de la bisagra `idx`. Con `Uniform` es `HingeTerm::new` tal cual. Con
/// un calendario, las bisagras `Fold` toman su objetivo del calendario al mando
/// `progress` y su `k` sube ×[`targets::SCHEDULE_K_FOLD_SCALE`]; las `Bending`
/// no cambian. Un calendario de OTRO número de bisagras no se aplica (el
/// recorrido sigue con objetivo uniforme: nunca se indexa fuera).
pub(crate) fn hinge_term(
    idx: usize,
    h: &Hinge,
    mat: &Material,
    targets: &FoldTargets,
    progress: f64,
) -> HingeTerm {
    let mut t = HingeTerm::new(idx, h, mat);
    if let FoldTargets::Schedule(s) = targets {
        if h.kind == HingeKind::Fold && idx < s.n_hinges() {
            t.target = Some(s.at(idx, progress));
            t.k *= s.k_fold_scale();
        }
    }
    t
}

/// Términos de Φ para una muestra: barras, bisagras e inercia (con `x̃ = xₙ +
/// h·γ·vₙ`; los nodos fijos se predicen quietos).
pub(crate) fn build_terms(
    state: &PhysicsState,
    hinges: &[Hinge],
    mat: &Material,
    p: &NewtonParams,
    pinned: &[bool],
    targets: &FoldTargets,
    progress: f64,
) -> Vec<Box<dyn EnergyTerm>> {
    // Un calendario de otro número de bisagras no es de esta malla: se ignora
    // entero (y no solo en las bisagras que «caben»).
    let targets = match targets {
        FoldTargets::Schedule(s) if s.n_hinges() != hinges.len() => &FoldTargets::Uniform,
        t => t,
    };
    let mut terms: Vec<Box<dyn EnergyTerm>> = Vec::new();
    for b in &state.bars {
        terms.push(Box::new(BarTerm {
            i: b.i,
            j: b.j,
            rest_length: b.rest_length,
            k: mat.k_stretch,
        }));
    }
    for (idx, h) in hinges.iter().enumerate() {
        terms.push(Box::new(hinge_term(idx, h, mat, targets, progress)));
    }
    for (n, pos) in state.positions.iter().enumerate() {
        let fijo = pinned.get(n).copied().unwrap_or(false);
        let x_tilde = if fijo { *pos } else { pos + state.velocities[n] * (p.h * p.inertia_carry) };
        terms.push(Box::new(InertiaTerm { node: n, mass: state.masses[n], h: p.h, x_tilde }));
    }
    terms
}

/// `Φ(x)` con los términos y el contexto dados.
pub(crate) fn potential(terms: &[Box<dyn EnergyTerm>], x: &[Point3<f64>], ctx: &TermCtx) -> f64 {
    terms.iter().map(|t| t.energy(x, ctx)).sum()
}

fn gradient(terms: &[Box<dyn EnergyTerm>], x: &[Point3<f64>], ctx: &TermCtx) -> Vec<Vector3<f64>> {
    let mut g = vec![Vector3::zeros(); x.len()];
    for t in terms {
        t.add_gradient(x, ctx, &mut g);
    }
    g
}

fn norma_inf(v: &[Vector3<f64>]) -> f64 {
    v.iter().flat_map(|g| g.iter()).fold(0.0, |m, c| m.max(c.abs()))
}

/// Construye el patrón (símbolo incluido) del workspace: los bloques de los
/// términos MÁS la unión acumulada de bloques de contacto. Con `contact_blocks`
/// vacío es exactamente el patrón de siempre.
fn construir_patron(terms: &[Box<dyn EnergyTerm>], n: usize, ws: &mut NewtonWorkspace) {
    let mut pb = PatternBuilder::new();
    for t in terms {
        t.pattern(&mut pb);
    }
    for &(a, b) in &ws.contact_blocks {
        pb.add_block(a, b);
    }
    ws.slots = pb.build(n);
    let pat = ws.slots.symbolic();
    ws.symbolic = Some(
        SymbolicLlt::try_new(pat.as_ref(), Side::Lower).expect("análisis simbólico del patrón"),
    );
    ws.pattern = Some(pat);
}

/// Una muestra del recorrido: minimiza `Φ` desde `state.positions` con Newton y
/// actualiza posiciones y velocidades de `state`.
///
/// Cada iteración: gradiente y Hessiano (PSD por elemento) → Cholesky disperso
/// con el símbolo cacheado → dirección `d = −H⁻¹g` → Armijo acotado por la CCD.
/// LM entra SOLO si el Cholesky falla o Armijo agota los retrocesos. Si la CCD
/// bloquea el paso (`Indeterminate` o contacto inmediato) la muestra se cierra
/// con el estado alcanzado: nunca se mueve a un estado dudoso.
#[allow(clippy::too_many_arguments)]
pub fn solve_sample(
    state: &mut PhysicsState,
    hinges: &[Hinge],
    mat: &Material,
    mesh: &CollisionMesh,
    ccd: &CcdParams,
    safety: f64,
    pinned: &[bool],
    progress: f64,
    p: &NewtonParams,
    targets: &FoldTargets,
    ws: &mut NewtonWorkspace,
) -> SampleReport {
    let n = state.positions.len();
    // `pinned` de la sesión puede venir vacío («ninguno fijo»).
    let pinned_full: Vec<bool> = (0..n).map(|i| pinned.get(i).copied().unwrap_or(false)).collect();
    let pinned = &pinned_full[..];
    let mut report = SampleReport::default();
    // Cronómetros por bloque: `None` = sin reloj (el camino de siempre).
    let mut tm = ws.timers.take();
    let on = tm.is_some();
    let mut t = NewtonTimers::default();
    let t_total = tic(on);

    let c = tic(on);
    let terms = build_terms(state, hinges, mat, p, pinned, targets, progress);
    toc(c, &mut t.terminos);
    // Patrón y símbolo: UNA vez por recorrido (la malla no cambia); solo CRECE si
    // un par de la barrera acopla nodos que ningún elemento acopla.
    if ws.symbolic.is_none() || ws.slots.n_dofs() != 3 * n {
        let c = tic(on);
        construir_patron(&terms, n, ws);
        toc(c, &mut t.patron_simbolico);
    }
    let c = tic(on);
    let (mut sym, mut pat) = (
        ws.symbolic.clone().expect("símbolo recién construido"),
        ws.pattern.clone().expect("patrón recién construido"),
    );
    toc(c, &mut t.clon_simbolico);

    // Barrera (None = nada de lo que sigue se ejecuta: el solver es el de siempre).
    let mut barrera = p.barrier.map(|bp| {
        BarrierContext::new(
            mesh,
            BarrierSetup::new(&bp, ccd.contact_gap, mat.k_stretch),
            &state.bars,
        )
    });
    if let Some(b) = barrera.as_mut() {
        let c = tic(on);
        report.barrier_excluded = b.begin_sample(&state.positions);
        toc(c, &mut t.barrera_activos);
    }

    // Longitud característica (barra media) y tolerancias absolutas.
    let largo = if state.bars.is_empty() {
        1.0
    } else {
        state.bars.iter().map(|b| b.rest_length).sum::<f64>() / state.bars.len() as f64
    };
    let grad_tol = p.grad_tol * mat.k_stretch * largo;
    let step_tol = p.step_tol * largo;
    // Inercia por grado de libertad (amortiguación LM); 0 en los fijos para que
    // su identidad de Dirichlet no se toque.
    let inercia: Vec<f64> = (0..3 * n)
        .map(|d| if pinned[d / 3] { 0.0 } else { state.masses[d / 3] / (p.h * p.h) })
        .collect();

    // Continuidad: el ángulo desenvuelto parte del de la muestra anterior.
    unwrap_hinge_angles(&state.positions, hinges, &mut ws.theta_prev);
    let x0 = state.positions.clone();
    let mut x = x0.clone();
    let mut values = vec![0.0; ws.slots.nnz()];

    for _ in 0..p.max_iters {
        // Copia local: `ctx` no puede tomar prestado `ws` mientras el patrón crece.
        let theta_iter = ws.theta_prev.clone();
        let ctx = TermCtx { progress, theta_prev: &theta_iter };
        let c = tic(on);
        let mut g = gradient(&terms, &x, &ctx);
        toc(c, &mut t.gradiente);
        // Barrera: pares dentro de d̂ EN ESTE x (se recalculan cada iteración).
        let (evals, pares) = match &barrera {
            Some(b) => {
                let c = tic(on);
                let pares = b.active(&x);
                toc(c, &mut t.barrera_activos);
                report.barrier_pairs = report.barrier_pairs.max(pares.len());
                let c = tic(on);
                let evals = b.derivatives(&pares, &x);
                BarrierContext::add_gradient(&evals, &mut g);
                toc(c, &mut t.barrera_derivadas);
                (evals, pares)
            }
            None => (Vec::new(), Vec::new()),
        };
        // Patrón CRECIENTE: si algún par acopla nodos fuera del patrón se amplía con
        // la unión acumulada y se rehace el símbolo (re-análisis simbólico). Solo
        // ocurre cuando un par NUEVO aparece; el resto del recorrido lo reutiliza.
        let falta = BarrierContext::missing_blocks(&evals, &ws.slots);
        if !falta.is_empty() {
            ws.contact_blocks.extend(falta);
            let c = tic(on);
            construir_patron(&terms, n, ws);
            toc(c, &mut t.patron_simbolico);
            sym = ws.symbolic.clone().expect("símbolo recién construido");
            pat = ws.pattern.clone().expect("patrón recién construido");
            values = vec![0.0; ws.slots.nnz()];
            report.pattern_rebuilds += 1;
        }
        values.fill(0.0);
        {
            let c = tic(on);
            let mut h = HessianAssembler::sparse(&ws.slots, &mut values);
            for term in &terms {
                term.add_hessian(&x, &ctx, &mut h);
            }
            toc(c, &mut t.hessiano);
            let c = tic(on);
            BarrierContext::add_hessian(&evals, &mut h);
            toc(c, &mut t.barrera_derivadas);
        }
        ws.slots.apply_dirichlet(&mut values, &mut g, pinned);
        report.grad_inf = norma_inf(&g);
        if report.grad_inf <= grad_tol {
            break;
        }

        let rhs = Mat::from_fn(3 * n, 1, |r, _| -g[r / 3][r % 3]);
        // Φ de cada prueba de Armijo INCLUYE la barrera, con sus pares recalculados
        // en el punto de prueba (con `None` es `potential` a secas).
        let phi_t = std::cell::Cell::new(std::time::Duration::ZERO);
        let phi_b = std::cell::Cell::new(std::time::Duration::ZERO);
        let phi = |y: &[Point3<f64>]| {
            let c = tic(on);
            let e = potential(&terms, y, &ctx);
            if let Some(c) = c {
                phi_t.set(phi_t.get() + c.elapsed());
            }
            match &barrera {
                Some(b) => {
                    let c = tic(on);
                    let v = e + b.energy(y);
                    if let Some(c) = c {
                        phi_b.set(phi_b.get() + c.elapsed());
                    }
                    v
                }
                None => e,
            }
        };
        // Φ(x): los pares de `x` ya están calculados, no se repite la fase amplia.
        let phi0 = {
            let c = tic(on);
            let e = potential(&terms, &x, &ctx);
            toc(c, &mut t.busqueda_phi);
            match &barrera {
                Some(b) => {
                    let c = tic(on);
                    let v = e + b.energy_of(&pares, &x);
                    toc(c, &mut t.barrera_energia);
                    v
                }
                None => e,
            }
        };

        // Newton puro primero; LM (μ ×10) solo si el Cholesky o Armijo fallan.
        let mut aceptado: Option<(Vec<Vector3<f64>>, f64)> = None;
        let mut bloqueado = false;
        for intento in 0..=p.lm_max {
            let mu = mu_del_intento(intento, p.lm_mu0);
            report.lm_used |= mu > 0.0;
            let c = tic(on);
            let llt = factor_con_mu(&sym, &pat, &ws.slots, &values, &inercia, mu);
            toc(c, &mut t.factorizacion);
            let Some(llt) = llt else {
                continue;
            };
            let c = tic(on);
            let sol = llt.solve(&rhs);
            toc(c, &mut t.resolucion);
            let d: Vec<Vector3<f64>> = (0..n)
                .map(|i| Vector3::new(sol[(3 * i, 0)], sol[(3 * i + 1, 0)], sol[(3 * i + 2, 0)]))
                .collect();
            let slope: f64 = g.iter().zip(&d).map(|(a, b)| a.dot(b)).sum();
            let c = tic(on);
            let ls = armijo_toi(
                &x,
                &d,
                phi0,
                slope,
                &phi,
                mesh,
                ccd,
                safety,
                p.armijo_c1,
                p.max_backtracks,
            );
            if let Some(c) = c {
                // La búsqueda entera menos las evaluaciones de Φ = la CCD.
                let total = c.elapsed();
                let evaluaciones = phi_t.get() + phi_b.get();
                t.busqueda_ccd += total.saturating_sub(evaluaciones);
            }
            t.busqueda_phi += phi_t.take();
            t.barrera_energia += phi_b.take();
            report.toi_limited |= ls.toi_limited;
            match ls.outcome {
                LineSearchOutcome::Step { alpha } => {
                    aceptado = Some((d, alpha));
                    break;
                }
                LineSearchOutcome::Blocked => {
                    bloqueado = true;
                    break;
                }
                LineSearchOutcome::Exhausted => report.lm_used = true,
            }
        }
        let Some((d, alpha)) = aceptado else {
            let _ = bloqueado; // bloqueo por CCD o amortiguación agotada: se cierra aquí
            break;
        };
        for (xi, di) in x.iter_mut().zip(&d) {
            *xi += di * alpha;
        }
        // Se actualiza al ACEPTAR cada iteración (continuidad en ±π).
        unwrap_hinge_angles(&x, hinges, &mut ws.theta_prev);
        report.iters += 1;
        t.iters += 1;
        if alpha * norma_inf(&d) <= step_tol {
            break;
        }
    }

    // Gradiente final (el del bucle es el de la iteración anterior).
    let c_cola = tic(on);
    if p.band_image {
        state.positions = x;
    } else {
        let ctx = TermCtx { progress, theta_prev: &ws.theta_prev };
        let mut g = gradient(&terms, &x, &ctx);
        if let Some(b) = &barrera {
            let evals = b.derivatives(&b.active(&x), &x);
            BarrierContext::add_gradient(&evals, &mut g);
        }
        for (gi, fijo) in g.iter_mut().zip(pinned) {
            if *fijo {
                *gi = Vector3::zeros();
            }
        }
        report.grad_inf = norma_inf(&g);

        // Velocidades por diferencias: `v = (x₁ − x₀)/h`; nulas en los fijos y en
        // los nodos de contacto (parada inelástica LOCAL, como `advance_with_ccd`).
        for i in 0..n {
            state.velocities[i] = if pinned[i] { Vector3::zeros() } else { (x[i] - x0[i]) / p.h };
        }
        state.positions = x;
        for c in active_contacts(mesh, &state.positions, ccd.contact_gap) {
            for v in c.nodes {
                state.velocities[v] = Vector3::zeros();
            }
        }
    }
    toc(c_cola, &mut t.cola);
    if let Some(acc) = tm.as_mut() {
        toc(t_total, &mut t.total);
        acc.total += t.total;
        acc.terminos += t.terminos;
        acc.patron_simbolico += t.patron_simbolico;
        acc.gradiente += t.gradiente;
        acc.barrera_activos += t.barrera_activos;
        acc.barrera_derivadas += t.barrera_derivadas;
        acc.barrera_energia += t.barrera_energia;
        acc.clon_simbolico += t.clon_simbolico;
        acc.hessiano += t.hessiano;
        acc.factorizacion += t.factorizacion;
        acc.resolucion += t.resolucion;
        acc.busqueda_phi += t.busqueda_phi;
        acc.busqueda_ccd += t.busqueda_ccd;
        acc.cola += t.cola;
        acc.iters += t.iters;
    }
    ws.timers = tm;
    report
}

#[cfg(test)]
mod tests {
    use faer::sparse::linalg::solvers::{Llt, SymbolicLlt};
    use faer::sparse::{SparseColMat, Triplet};
    use faer::Side;

    /// Cholesky DISPERSO de faer (`sparse-linalg`) sobre una SPD 3x3, con el
    /// análisis simbólico separado del numérico: así lo usará el solver (el
    /// patrón es fijo por recorrido, el símbolo se calcula UNA vez).
    #[test]
    fn cholesky_disperso_resuelve_un_sistema_3x3() {
        // A = [[4,1,0],[1,3,1],[0,1,2]] (triángulo inferior).
        let t = |r, c, v| Triplet::new(r, c, v);
        let a = SparseColMat::<usize, f64>::try_new_from_triplets(
            3,
            3,
            &[t(0, 0, 4.0), t(1, 0, 1.0), t(1, 1, 3.0), t(2, 1, 1.0), t(2, 2, 2.0)],
        )
        .expect("matriz CSC");
        let sym = SymbolicLlt::try_new(a.symbolic(), Side::Lower).expect("simbólico");
        let llt = Llt::try_new_with_symbolic(sym, a.as_ref(), Side::Lower).expect("llt");
        let b = faer::Mat::from_fn(3, 1, |r, _| [1.0, 2.0, 3.0][r]);
        use faer::linalg::solvers::Solve;
        let x = llt.solve(&b);
        // Comprobación A·x = b con la matriz densa, sin fiarse del solver.
        let dens = [[4.0, 1.0, 0.0], [1.0, 3.0, 1.0], [0.0, 1.0, 2.0]];
        for r in 0..3 {
            let ax: f64 = (0..3).map(|c| dens[r][c] * x[(c, 0)]).sum();
            assert!((ax - b[(r, 0)]).abs() < 1e-12, "fila {r}: {ax}");
        }
    }

    // ---- Lote C: desenvolvimiento, fracción, LM y solve_sample ----

    use super::*;
    use crate::cp::{CreasePattern, Face, Vertex};
    use crate::physics::{max_bar_strain, PhysicsParams};
    use nalgebra::Point2;
    use std::f64::consts::PI;

    /// Flap `l` plegado `phi` alrededor del eje `0–1` (el montaje de los tests de
    /// energía).
    fn dos_triangulos_en(phi: f64) -> Vec<Point3<f64>> {
        let (c, s) = (phi.cos(), phi.sin());
        vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1.2, 0.0, 0.0),
            Point3::new(0.7, 0.9, 0.0),
            Point3::new(0.6, -0.9 * c, 0.9 * s),
        ]
    }

    fn bisagra(kind: HingeKind, target: f64) -> Hinge {
        Hinge { i: 0, j: 1, flap_a: 2, flap_b: 3, rest_angle: target, target_angle: target, kind }
    }

    /// N4: con `theta_prev` actualizado en cada paso, el ángulo desenvuelto es
    /// CONTINUO al cruzar ±π (sin desenvolver, `atan2` salta 2π).
    #[test]
    fn el_angulo_desenvuelto_es_continuo_al_cruzar_pi() {
        let h = [bisagra(HingeKind::Fold, 1.0)];
        let mut prev: Vec<f64> = vec![];
        let mut last: Option<f64> = None;
        for k in 0..=80 {
            let x = dos_triangulos_en(2.4 + 0.02 * k as f64);
            unwrap_hinge_angles(&x, &h, &mut prev);
            if let Some(l) = last {
                assert!((prev[0] - l).abs() < 0.1, "salto {} -> {} en k={k}", l, prev[0]);
            }
            last = Some(prev[0]);
        }
        assert!(prev[0].abs() > PI + 0.3, "debe rebasar ±π: {}", prev[0]);
    }

    /// Ángulo crudo `θ` del montaje a `phi`.
    fn theta_en(phi: f64) -> f64 {
        dihedral_angle(&dos_triangulos_en(phi), 0, 1, 2, 3)
    }

    #[test]
    fn fold_fraction_es_la_media_acotada_de_los_pliegues_fold() {
        let x = dos_triangulos_en(1.0);
        let th = theta_en(1.0);
        // Objetivo = 2θ → mitad del camino; mismo signo que θ.
        let mitad = [bisagra(HingeKind::Fold, 2.0 * th)];
        assert!((fold_fraction(&x, &mitad) - 0.5).abs() < 1e-12);
        // Objetivo = θ → completo; más allá se recorta a 1.
        assert!((fold_fraction(&x, &[bisagra(HingeKind::Fold, th)]) - 1.0).abs() < 1e-12);
        assert!((fold_fraction(&x, &[bisagra(HingeKind::Fold, 0.2 * th)]) - 1.0).abs() < 1e-12);
        // Sentido contrario: 0, nunca negativo.
        assert_eq!(fold_fraction(&x, &[bisagra(HingeKind::Fold, -th)]), 0.0);
        // Media de dos (mitad y completo) = 0.75; `Bending` y target 0 no cuentan.
        let mezcla = [
            bisagra(HingeKind::Fold, 2.0 * th),
            bisagra(HingeKind::Fold, th),
            bisagra(HingeKind::Bending, 5.0),
            bisagra(HingeKind::Fold, 0.0),
        ];
        assert!((fold_fraction(&x, &mezcla) - 0.75).abs() < 1e-12);
        assert_eq!(fold_fraction(&x, &[]), 0.0);
    }

    /// F0-2: a ±π el signo de `atan2` es ruido y la fracción debe ser 1.0 con
    /// el objetivo de CUALQUIER signo (las 4 combinaciones objetivo/diedro).
    /// Y el epsilon queda fijado por AMBOS lados: a π−1e-3 con signo contrario
    /// es un cierre físico al revés y NO se enmascara.
    #[test]
    fn fold_fraction_en_pi_no_depende_del_signo_de_atan2() {
        let objetivo = 0.99 * PI;
        for phi in [PI, -PI] {
            let x = dos_triangulos_en(phi);
            for t in [objetivo, -objetivo] {
                let f = fold_fraction(&x, &[bisagra(HingeKind::Fold, t)]);
                assert!((f - 1.0).abs() < 1e-12, "phi={phi} t={t}: {f}");
            }
        }
        // Ruido de 1e-12 respecto de π: sigue siendo «cerrado» hacia el objetivo.
        let x = dos_triangulos_en(PI - 1e-12);
        assert!((fold_fraction(&x, &[bisagra(HingeKind::Fold, -objetivo)]) - 1.0).abs() < 1e-12);
        // Cierre físico al revés a ~1e-3 de π: sin atajo.
        let x = dos_triangulos_en(PI - 1e-3);
        let th = theta_en(PI - 1e-3);
        assert!(th.abs() > 3.1, "el montaje debe dar un theta cercano a ±pi: {th}");
        let contrario = -th.signum() * objetivo;
        assert_eq!(fold_fraction(&x, &[bisagra(HingeKind::Fold, contrario)]), 0.0);
    }

    /// Mapa de 2 nodos (6 dof) con solo los bloques diagonales, de valor `diag`.
    fn dos_nodos_factorizable(diag: f64) -> (AssemblyMap, Vec<f64>) {
        let mut pb = PatternBuilder::new();
        pb.add_block(0, 0);
        pb.add_block(1, 1);
        let map = pb.build(2);
        let mut v = vec![0.0; map.nnz()];
        map.add_diagonal(&mut v, &[diag; 6]);
        (map, v)
    }

    fn simbolico(map: &AssemblyMap) -> (SymbolicLlt<usize>, SymbolicSparseColMat<usize>) {
        let pat = map.symbolic();
        (SymbolicLlt::try_new(pat.as_ref(), faer::Side::Lower).expect("simbólico"), pat)
    }

    /// LM solo cuando hace falta: una SPD se factoriza con `μ = 0`.
    #[test]
    fn factor_damped_no_amortigua_una_matriz_spd() {
        let (map, v) = dos_nodos_factorizable(2.0);
        let (sym, pat) = simbolico(&map);
        let (_, mu) = factor_damped(&sym, &pat, &map, &v, &[1e4; 6], 1e-6, 4).expect("SPD");
        assert_eq!(mu, 0.0);
    }

    /// Una matriz NO definida (diagonal −0.5) falla con `μ = 0`; LM sube `μ`
    /// (×10) hasta que `μ·inercia` la vuelve definida. Con inercia ínfima agota
    /// los reintentos y devuelve `None` (sin NaN ni bucle abierto).
    #[test]
    fn factor_damped_sube_mu_hasta_que_la_matriz_es_definida() {
        let (map, v) = dos_nodos_factorizable(-0.5);
        let (sym, pat) = simbolico(&map);
        let (_, mu) = factor_damped(&sym, &pat, &map, &v, &[1e4; 6], 1e-6, 4).expect("LM");
        // μ·1e4 > 0.5 ⇒ μ > 5e-5: la primera potencia de 10 que sirve es 1e-4.
        assert!((mu - 1e-4).abs() < 1e-12, "mu = {mu}");
        assert!(factor_damped(&sym, &pat, &map, &v, &[1e-3; 6], 1e-6, 4).is_none());
    }

    /// Papel de dos triángulos que comparten el eje `0–1`, flap `3` plegado
    /// `phi` (la geometría de `dos_triangulos_en`), con una bisagra `Fold`.
    struct Montaje {
        state: PhysicsState,
        hinges: Vec<Hinge>,
        mesh: CollisionMesh,
        ccd: CcdParams,
        mat: Material,
    }

    fn montaje(phi: f64, signo: f64) -> Montaje {
        let pts = dos_triangulos_en(0.0);
        let cp = CreasePattern {
            vertices: pts
                .iter()
                .map(|p| Vertex { position: Point2::new(p.x, p.y), is_boundary: true })
                .collect(),
            creases: vec![],
            faces: vec![Face { vertices: vec![0, 1, 2] }, Face { vertices: vec![1, 0, 3] }],
        };
        let mut state = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
        state.positions = dos_triangulos_en(phi);
        Montaje {
            state,
            hinges: vec![bisagra(HingeKind::Fold, signo * PI)],
            mesh: crate::ccd::collision_mesh(&cp),
            ccd: CcdParams::default(),
            mat: Material::default(),
        }
    }

    fn resolver(
        m: &mut Montaje,
        progress: f64,
        p: &NewtonParams,
        ws: &mut NewtonWorkspace,
        pinned: &[bool],
    ) -> SampleReport {
        solve_sample(
            &mut m.state,
            &m.hinges,
            &m.mat,
            &m.mesh,
            &m.ccd,
            0.9,
            pinned,
            progress,
            p,
            &FoldTargets::Uniform,
            ws,
        )
    }

    /// N3 descenso: con el diedro más allá de π/2 (Hessiano exacto indefinido) la
    /// muestra BAJA Φ, sin NaN, converge dentro del presupuesto y no amortigua.
    #[test]
    fn solve_sample_baja_phi_con_el_diedro_pasado_de_pi_medios() {
        let th = theta_en(2.2);
        assert!(th.abs() > PI / 2.0);
        let mut m = montaje(2.2, th.signum());
        let (p, pinned) = (NewtonParams::default(), vec![false; 4]);
        let mut ws = NewtonWorkspace::default();
        let terms =
            build_terms(&m.state, &m.hinges, &m.mat, &p, &pinned, &FoldTargets::Uniform, 0.5);
        let prev = vec![th];
        let ctx = TermCtx { progress: 0.5, theta_prev: &prev };
        let antes = potential(&terms, &m.state.positions, &ctx);
        let r = resolver(&mut m, 0.5, &p, &mut ws, &pinned);
        let despues = potential(&terms, &m.state.positions, &ctx);
        assert!(m.state.positions.iter().all(|q| q.coords.iter().all(|c| c.is_finite())));
        assert!(despues < antes, "Φ {antes} -> {despues}");
        assert!(r.iters >= 1 && r.iters <= p.max_iters, "{r:?}");
        assert!(!r.lm_used, "con la PSD proyectada LM no hace falta: {r:?}");
        assert!(r.grad_inf.is_finite());
    }

    /// Los cronómetros por bloque NO cambian el resultado (bit a bit) y
    /// acumulan: `total > 0`, las iteraciones coinciden con el informe y la suma
    /// de los bloques no excede el total.
    #[test]
    fn los_cronometros_no_cambian_el_resultado_y_acumulan() {
        let th = theta_en(2.2);
        let (p, pinned) = (NewtonParams::default(), vec![false; 4]);
        let mut a = montaje(2.2, th.signum());
        let mut ws_a = NewtonWorkspace::default();
        let ra = resolver(&mut a, 0.5, &p, &mut ws_a, &pinned);
        assert!(ws_a.timers.is_none(), "sin perfil no se crea nada");

        let mut b = montaje(2.2, th.signum());
        let mut ws_b =
            NewtonWorkspace { timers: Some(NewtonTimers::default()), ..Default::default() };
        let rb = resolver(&mut b, 0.5, &p, &mut ws_b, &pinned);
        assert_eq!(ra, rb);
        for (u, v) in a.state.positions.iter().zip(&b.state.positions) {
            for k in 0..3 {
                assert_eq!(u[k].to_bits(), v[k].to_bits());
            }
        }
        let t = ws_b.timers.expect("el perfil se conserva");
        assert!(t.total > std::time::Duration::ZERO);
        assert_eq!(t.iters, rb.iters);
        assert!(t.atribuido() <= t.total, "{:?} > {:?}", t.atribuido(), t.total);
        assert!(t.factorizacion > std::time::Duration::ZERO);
    }

    /// Los nodos fijos no se mueven ni cogen velocidad.
    #[test]
    fn solve_sample_respeta_los_nodos_fijos() {
        let th = theta_en(2.0);
        let mut m = montaje(2.0, th.signum());
        let pinned = vec![true, true, false, false];
        let antes = m.state.positions.clone();
        let mut ws = NewtonWorkspace::default();
        resolver(&mut m, 0.5, &NewtonParams::default(), &mut ws, &pinned);
        for (n, a) in antes.iter().enumerate().take(2) {
            assert_eq!(m.state.positions[n], *a);
            assert_eq!(m.state.velocities[n], Vector3::zeros());
        }
        assert_ne!(m.state.positions[3], antes[3], "los libres sí se mueven");
    }

    /// N5 continuación: cada muestra parte de la anterior. 40 muestras con el
    /// mando de 0 a 1 pliegan el papel (fracción creciente), sin estirarlo,
    /// dentro de 20 iteraciones por muestra y con el símbolo reutilizado.
    #[test]
    fn el_recorrido_continuo_pliega_sin_estirar() {
        let mut m = montaje(0.0, 1.0);
        let (p, pinned) = (NewtonParams::default(), vec![false; 4]);
        let mut ws = NewtonWorkspace::default();
        let mut last = 0.0;
        let n = 40;
        for k in 1..=n {
            let r = resolver(&mut m, k as f64 / n as f64, &p, &mut ws, &pinned);
            assert!(r.iters <= p.max_iters, "muestra {k}: {r:?}");
            let f = fold_fraction(&m.state.positions, &m.hinges);
            assert!(f >= last - 1e-3, "retrocede en {k}: {last} -> {f}");
            last = f;
        }
        assert!(ws.symbolic.is_some(), "el símbolo se calcula una vez y se guarda");
        assert!(last >= 0.8, "fracción final {last}");
        assert!(max_bar_strain(&m.state.positions, &m.state.bars) < 0.03);
        assert!(m.state.velocities.iter().all(|v| v.iter().all(|c| c.is_finite())));
    }

    /// En reposo (mando 0, papel plano) no hay nada que resolver: 0 iteraciones y
    /// el papel queda exactamente donde estaba.
    #[test]
    fn el_papel_plano_a_mando_cero_no_se_mueve() {
        let mut m = montaje(0.0, 1.0);
        let antes = m.state.positions.clone();
        let mut ws = NewtonWorkspace::default();
        let r = resolver(&mut m, 0.0, &NewtonParams::default(), &mut ws, &[false; 4]);
        assert_eq!(r.iters, 0);
        assert_eq!(m.state.positions, antes);
    }

    /// MEDIDA (no aserción): coste por iteración de Newton en el Miura 3×3, con el
    /// `HashMap` por bloque de `add_block`. `cargo test -p engine --profile ci
    /// --lib coste_por_iteracion -- --ignored --nocapture`.
    #[test]
    #[ignore = "medida de coste, no un criterio"]
    fn coste_por_iteracion_en_el_miura_3x3() {
        let cp = CreasePattern::from_json_str(include_str!("../../tests/fixtures/miura_3x3.json"))
            .unwrap();
        let mut state = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
        let mut hinges = crate::physics::hinges_from_pattern(&cp).unwrap();
        for h in hinges.iter_mut() {
            if h.kind == HingeKind::Fold {
                h.rest_angle = h.target_angle;
            }
        }
        let mesh = crate::ccd::collision_mesh(&cp);
        let (p, mat, ccd) = (NewtonParams::default(), Material::default(), CcdParams::default());
        let mut ws = NewtonWorkspace::default();
        let n = 40;
        let (mut iters, mut lm) = (0, 0);
        let t0 = std::time::Instant::now();
        for k in 1..=n {
            let r = solve_sample(
                &mut state,
                &hinges,
                &mat,
                &mesh,
                &ccd,
                0.9,
                &[],
                k as f64 / n as f64,
                &p,
                &FoldTargets::Uniform,
                &mut ws,
            );
            iters += r.iters;
            lm += r.lm_used as usize;
        }
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        println!(
            "miura3x3: {} nodos, {n} muestras, {iters} iters, {lm} con LM, {ms:.1} ms total,              {:.3} ms/iter, fracción {:.3}",
            state.positions.len(),
            ms / iters.max(1) as f64,
            fold_fraction(&state.positions, &hinges)
        );
    }

    // ---- Calendario de objetivos: de dónde sale cada término de bisagra ----

    fn calendario_de_una_bisagra(s: f64) -> targets::TargetSchedule {
        let frames = vec![dos_triangulos_en(0.0), dos_triangulos_en(0.5), dos_triangulos_en(1.0)];
        targets::TargetSchedule::from_frames(&frames, &[bisagra(HingeKind::Fold, s * 0.99 * PI)])
            .unwrap()
    }

    #[test]
    fn hinge_term_uniforme_es_el_de_siempre() {
        let mat = Material::default();
        let h = bisagra(HingeKind::Fold, PI);
        let viejo = HingeTerm::new(2, &h, &mat);
        let t = hinge_term(2, &h, &mat, &FoldTargets::Uniform, 0.4);
        assert_eq!(t, viejo, "con Uniform el término es idéntico (k incluido)");
        assert_eq!(t.target, None);
    }

    #[test]
    fn hinge_term_con_calendario_fija_objetivo_y_sube_k_solo_en_fold() {
        let mat = Material::default();
        let s = theta_en(0.5).signum();
        let sch = calendario_de_una_bisagra(s);
        let esperado = sch.at(0, 0.5);
        let ft = FoldTargets::Schedule(sch);
        let fold = bisagra(HingeKind::Fold, s * 0.99 * PI);
        let t = hinge_term(0, &fold, &mat, &ft, 0.5);
        assert_eq!(t.target, Some(esperado));
        assert_eq!(t.k, HingeTerm::new(0, &fold, &mat).k * targets::SCHEDULE_K_FOLD_SCALE);
        // Bending: sin cambio.
        let bend = bisagra(HingeKind::Bending, 0.3);
        assert_eq!(hinge_term(0, &bend, &mat, &ft, 0.5), HingeTerm::new(0, &bend, &mat));
        // Un calendario de otro tamaño NO se aplica (degrada a Uniform, sin pánico).
        let ajena = bisagra(HingeKind::Fold, s * 0.99 * PI);
        assert_eq!(hinge_term(3, &ajena, &mat, &ft, 0.5), HingeTerm::new(3, &ajena, &mat));
    }

    #[test]
    fn build_terms_ignora_un_calendario_de_otro_numero_de_bisagras() {
        let s = theta_en(1.0).signum();
        let mut m = montaje(1.0, s);
        // Dos bisagras en la sesión; el calendario es de UNA.
        m.hinges.push(bisagra(HingeKind::Fold, s * PI));
        let ft = FoldTargets::Schedule(calendario_de_una_bisagra(s));
        let (p, pinned) = (NewtonParams::default(), vec![false; 4]);
        let uni = build_terms(&m.state, &m.hinges, &m.mat, &p, &pinned, &FoldTargets::Uniform, 0.5);
        let ajeno = build_terms(&m.state, &m.hinges, &m.mat, &p, &pinned, &ft, 0.5);
        let prev = vec![theta_en(1.0); 2];
        let ctx = TermCtx { progress: 0.5, theta_prev: &prev };
        assert_eq!(
            potential(&uni, &m.state.positions, &ctx),
            potential(&ajeno, &m.state.positions, &ctx)
        );
    }

    #[test]
    fn build_terms_con_calendario_cambia_el_objetivo_pero_no_la_cuenta_de_terminos() {
        let s = theta_en(1.0).signum();
        let m = montaje(1.0, s);
        let (p, pinned) = (NewtonParams::default(), vec![false; 4]);
        let uni = build_terms(&m.state, &m.hinges, &m.mat, &p, &pinned, &FoldTargets::Uniform, 0.5);
        let ft = FoldTargets::Schedule(calendario_de_una_bisagra(s));
        let sch = build_terms(&m.state, &m.hinges, &m.mat, &p, &pinned, &ft, 0.5);
        assert_eq!(uni.len(), sch.len());
        let prev = vec![theta_en(1.0)];
        let ctx = TermCtx { progress: 0.5, theta_prev: &prev };
        let (e_uni, e_sch) =
            (potential(&uni, &m.state.positions, &ctx), potential(&sch, &m.state.positions, &ctx));
        assert!((e_uni - e_sch).abs() > 1e-9, "los objetivos deben diferir: {e_uni} vs {e_sch}");
    }

    // ---- Barrera de contacto (F2): integración en solve_sample ----

    use crate::ccd::ContactKind;
    use barrier::{pair_gap, BarrierContext, BarrierSetup};

    /// Montaje casi plegado del todo: bisagra `Bending` en reposo EN el diedro
    /// actual (a `π − δ`), así que sin barrera el estado ya es un mínimo. Las
    /// aristas `0–2` y `1–3` quedan a ≈ `0.83 δ` una de otra.
    fn casi_cerrado(delta: f64) -> Montaje {
        let phi = PI - delta;
        let mut m = montaje(phi, 1.0);
        m.hinges = vec![bisagra(HingeKind::Bending, theta_en(phi))];
        m.ccd = CcdParams { contact_gap: 0.025, ..CcdParams::default() };
        m
    }

    fn con_barrera(dhat_over_gap: f64) -> NewtonParams {
        NewtonParams {
            barrier: Some(BarrierParams { dhat_over_gap, kappa_over_kstretch: 1.0 }),
            ..NewtonParams::default()
        }
    }

    /// Distancia entre las aristas `0–2` y `1–3` (el par que cierra el montaje).
    fn d_aristas(x: &[Point3<f64>]) -> f64 {
        pair_gap(ContactKind::EdgeEdge, &[x[0], x[2], x[1], x[3]])
    }

    /// Patrón con los bloques de contacto entre los cuatro nodos ya declarados
    /// (la 2.6 hace que esto no haga falta: el patrón crece solo).
    fn ws_con_contactos() -> NewtonWorkspace {
        let mut ws = NewtonWorkspace::default();
        for a in 0..4 {
            for b in 0..=a {
                ws.contact_blocks.insert((a, b));
            }
        }
        ws
    }

    /// `barrier: None` es el solver de siempre; y `Some` SIN ningún par dentro de
    /// `d̂` (papel casi plano, `d̂ = 1e-3`) da exactamente lo mismo, bit a bit.
    #[test]
    fn sin_pares_dentro_de_dhat_la_barrera_no_cambia_ni_un_bit() {
        let th = theta_en(1.0);
        let (mut a, mut b) = (montaje(1.0, th.signum()), montaje(1.0, th.signum()));
        let (pa, pb) = (NewtonParams::default(), con_barrera(1.0));
        assert!(pa.barrier.is_none());
        let pinned = vec![false; 4];
        let (mut wa, mut wb) = (NewtonWorkspace::default(), NewtonWorkspace::default());
        let (ra, rb) = (
            resolver(&mut a, 0.5, &pa, &mut wa, &pinned),
            resolver(&mut b, 0.5, &pb, &mut wb, &pinned),
        );
        assert_eq!(a.state.positions, b.state.positions);
        assert_eq!(a.state.velocities, b.state.velocities);
        assert_eq!((ra.iters, ra.grad_inf), (rb.iters, rb.grad_inf));
        assert_eq!((rb.barrier_pairs, rb.barrier_excluded, rb.pattern_rebuilds), (0, 0, 0));
    }

    /// `energy_of(active(x))` es BIT A BIT `energy(x)`: el solver puede reutilizar
    /// los pares de la iteración para `Φ(x)` sin cambiar un solo bit.
    #[test]
    fn energy_of_los_pares_activos_es_la_energia_a_secas() {
        let m = casi_cerrado(0.06);
        let p = con_barrera(4.0);
        let setup = BarrierSetup::new(&p.barrier.unwrap(), m.ccd.contact_gap, m.mat.k_stretch);
        let mut b = BarrierContext::new(&m.mesh, setup, &m.state.bars);
        b.begin_sample(&m.state.positions);
        let x = &m.state.positions;
        let pares = b.active(x);
        assert!(!pares.is_empty(), "el montaje debe tener un par dentro de d̂");
        assert_eq!(b.energy_of(&pares, x).to_bits(), b.energy(x).to_bits());
        // Y contra una suma INDEPENDIENTE (no pasa por `energy_of`).
        let aparte: f64 = pares
            .iter()
            .map(|q| {
                let pts: [Point3<f64>; 4] = std::array::from_fn(|k| x[q.nodes[k]]);
                barrier::pair_energy(q.kind, &pts, q.rest, &setup)
            })
            .sum();
        assert_eq!(b.energy_of(&pares, x).to_bits(), aparte.to_bits());
    }

    /// El modo `band_image` solo omite el informe final y las velocidades: las
    /// POSICIONES y las iteraciones son bit a bit las de siempre, con barrera.
    #[test]
    fn band_image_conserva_las_posiciones_bit_a_bit() {
        let pinned = vec![false; 4];
        let normal = con_barrera(4.0);
        let banda = NewtonParams { band_image: true, ..normal };
        let (mut a, mut b) = (casi_cerrado(0.06), casi_cerrado(0.06));
        let ra = resolver(&mut a, 0.5, &normal, &mut ws_con_contactos(), &pinned);
        let rb = resolver(&mut b, 0.5, &banda, &mut ws_con_contactos(), &pinned);
        for (u, v) in a.state.positions.iter().zip(&b.state.positions) {
            for k in 0..3 {
                assert_eq!(u[k].to_bits(), v[k].to_bits());
            }
        }
        assert_eq!((ra.iters, ra.barrier_pairs), (rb.iters, rb.barrier_pairs));
        assert!(ra.iters >= 1);
    }

    /// Con un par a `d < d̂` la barrera lo REPELE: la distancia sube, la energía
    /// total (Φ + barrera) baja y la muestra lo informa. Sin barrera el estado
    /// (ya un mínimo de Φ) no se mueve: el efecto es de la barrera.
    #[test]
    fn un_par_dentro_de_dhat_reduce_la_energia_y_se_aleja_del_contacto() {
        let pinned = vec![false; 4];
        let mut sin = casi_cerrado(0.06);
        let d0 = d_aristas(&sin.state.positions);
        assert!(d0 < 0.1, "el par debe estar dentro de d̂ = 0.1: {d0}");
        resolver(&mut sin, 0.5, &NewtonParams::default(), &mut ws_con_contactos(), &pinned);
        assert!((d_aristas(&sin.state.positions) - d0).abs() < 1e-9, "sin barrera no se mueve");

        let mut con = casi_cerrado(0.06);
        let p = con_barrera(4.0);
        let setup = BarrierSetup::new(&p.barrier.unwrap(), con.ccd.contact_gap, con.mat.k_stretch);
        let total = |m: &Montaje, prev: &[f64]| {
            let terms =
                build_terms(&m.state, &m.hinges, &m.mat, &p, &pinned, &FoldTargets::Uniform, 0.5);
            let ctx = TermCtx { progress: 0.5, theta_prev: prev };
            let mut barrera = BarrierContext::new(&m.mesh, setup, &m.state.bars);
            barrera.begin_sample(&m.state.positions);
            potential(&terms, &m.state.positions, &ctx) + barrera.energy(&m.state.positions)
        };
        let prev = vec![theta_en(PI - 0.06)];
        let antes = total(&con, &prev);
        let r = resolver(&mut con, 0.5, &p, &mut ws_con_contactos(), &pinned);
        let despues = total(&con, &prev);
        assert!(r.barrier_pairs >= 1, "{r:?}");
        assert!(r.iters >= 1, "{r:?}");
        assert!(
            d_aristas(&con.state.positions) > d0 * 1.05,
            "no se aleja: {d0} -> {}",
            d_aristas(&con.state.positions)
        );
        assert!(despues < antes, "energía total {antes} -> {despues}");
        assert!(con.state.positions.iter().all(|q| q.coords.iter().all(|c| c.is_finite())));
    }

    /// Guarda de factibilidad: un par que EMPIEZA a `d < 1e-3·d̂` se excluye de la
    /// muestra y se cuenta; la muestra no produce inf ni NaN.
    #[test]
    fn un_par_que_empieza_por_debajo_del_suelo_se_excluye_y_se_cuenta() {
        // δ = 1e-5 ⇒ d ≈ 8e-6 < suelo = 1e-3·0.1 = 1e-4.
        let mut m = casi_cerrado(1e-5);
        assert!(d_aristas(&m.state.positions) < 1e-4);
        let r = resolver(&mut m, 0.5, &con_barrera(4.0), &mut ws_con_contactos(), &[false; 4]);
        assert!(r.barrier_excluded >= 1, "{r:?}");
        assert!(r.grad_inf.is_finite());
        assert!(m.state.positions.iter().all(|q| q.coords.iter().all(|c| c.is_finite())));
        assert!(m.state.velocities.iter().all(|v| v.iter().all(|c| c.is_finite())));
    }

    /// Dos papeles INDEPENDIENTES (sin ningún elemento que acople sus nodos), el
    /// de arriba a altura `h` sobre el de abajo, que queda fijo.
    fn dos_papeles_apilados(h: f64) -> (Montaje, Vec<bool>) {
        let v = |x: f64, y: f64| Vertex { position: Point2::new(x, y), is_boundary: true };
        let cp = CreasePattern {
            vertices: vec![
                v(0.0, 0.0),
                v(2.0, 0.0),
                v(0.0, 2.0),
                v(0.2, 0.2),
                v(1.2, 0.2),
                v(0.2, 1.2),
            ],
            creases: vec![],
            faces: vec![Face { vertices: vec![0, 1, 2] }, Face { vertices: vec![3, 4, 5] }],
        };
        let mut state = PhysicsState::rest_from_pattern(&cp, &PhysicsParams::default()).unwrap();
        for p in state.positions.iter_mut().skip(3) {
            p.z = h;
        }
        let m = Montaje {
            state,
            hinges: vec![],
            mesh: crate::ccd::collision_mesh(&cp),
            ccd: CcdParams { contact_gap: 0.025, ..CcdParams::default() },
            mat: Material::default(),
        };
        (m, vec![true, true, true, false, false, false])
    }

    /// El patrón CRECE con los contactos: un par entre nodos que ningún elemento
    /// acopla (los dos papeles) no hace pánico, la muestra converge, el papel de
    /// arriba se separa y las reconstrucciones están acotadas. En la muestra
    /// siguiente, con el patrón ya ampliado, no hace falta ninguna.
    #[test]
    fn el_patron_crece_con_los_contactos_sin_panico() {
        let (mut m, pinned) = dos_papeles_apilados(0.05);
        let p = con_barrera(4.0);
        let mut ws = NewtonWorkspace::default();
        let z0 = m.state.positions[3].z;
        let r = resolver(&mut m, 0.0, &p, &mut ws, &pinned);
        assert!(r.barrier_pairs >= 1, "{r:?}");
        assert!(r.pattern_rebuilds >= 1 && r.pattern_rebuilds <= 3, "{r:?}");
        assert!(r.iters >= 1 && r.grad_inf.is_finite(), "{r:?}");
        assert!(m.state.positions[3].z > z0, "el papel de arriba debe separarse");
        assert!(ws.contact_blocks.iter().any(|&(a, b)| a >= 3 && b < 3), "bloques entre papeles");
        // La unión solo crece y se conserva: la siguiente muestra no reconstruye.
        let bloques = ws.contact_blocks.len();
        let r2 = resolver(&mut m, 0.0, &p, &mut ws, &pinned);
        assert_eq!(r2.pattern_rebuilds, 0, "{r2:?}");
        assert!(ws.contact_blocks.len() >= bloques);
        // Los papeles siguen sin atravesarse.
        assert!(!crate::ccd::self_intersects(&m.mesh, &m.state.positions));
    }

    /// Sin barrera el patrón NO se toca (ni se reconstruye) aunque haya contactos.
    #[test]
    fn sin_barrera_el_patron_no_crece() {
        let (mut m, pinned) = dos_papeles_apilados(0.05);
        let mut ws = NewtonWorkspace::default();
        let r = resolver(&mut m, 0.0, &NewtonParams::default(), &mut ws, &pinned);
        assert_eq!((r.barrier_pairs, r.barrier_excluded, r.pattern_rebuilds), (0, 0, 0));
        assert!(ws.contact_blocks.is_empty());
    }
}
