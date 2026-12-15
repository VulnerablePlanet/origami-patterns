//! Envoltorio del solver SAT (BatSat 0.6, MIT, Rust puro). UNICO archivo que toca la
//! dependencia: si BatSat dejara de servir, el plan B (backtracking propio) se
//! sustituye aqui sin tocar al resto del asignador.
//!
//! BatSat NO expone un setter publico del presupuesto de conflictos (el campo
//! `conflict_budget` es privado), pero si el gancho `Callbacks::stop`, que el bucle de
//! busqueda consulta tras CADA decision. El presupuesto se implementa con el: un
//! contador de clausulas aprendidas (una por conflicto con nivel de decision > 0)
//! compartido por `Arc<AtomicU64>`, de modo que el solver sigue siendo `Send`.

use batsat::{lbool, Callbacks, Lit as BLit, Solver, SolverInterface, SolverOpts};
use std::ops::Not;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Literal propio: oculta el tipo de BatSat al resto del motor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lit {
    var: usize,
    negado: bool,
}

impl Lit {
    pub fn pos(var: usize) -> Self {
        Lit { var, negado: false }
    }

    pub fn neg(var: usize) -> Self {
        Lit { var, negado: true }
    }

    /// Valor del literal en un modelo guardado con [`SatSolver::model`].
    pub fn eval(self, model: &[bool]) -> bool {
        model[self.var] != self.negado
    }
}

impl Not for Lit {
    type Output = Lit;
    fn not(self) -> Lit {
        Lit { var: self.var, negado: !self.negado }
    }
}

/// Resultado de una llamada. `Undef` = presupuesto agotado: NO es `Unsat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SatResult {
    Sat,
    Unsat,
    Undef,
}

/// Contadores compartidos entre el solver y su gancho de parada.
#[derive(Default)]
struct Presupuesto {
    /// Conflictos vistos (clausulas aprendidas) en total.
    vistos: AtomicU64,
    /// Valor de `vistos` a partir del cual se detiene; `u64::MAX` = sin tope.
    limite: AtomicU64,
}

struct Parada(Arc<Presupuesto>);

impl Callbacks for Parada {
    fn on_new_clause(&mut self, _c: &[BLit], k: batsat::ClauseKind) {
        if matches!(k, batsat::ClauseKind::Learnt) {
            self.0.vistos.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn stop(&self) -> bool {
        self.0.vistos.load(Ordering::Relaxed) >= self.0.limite.load(Ordering::Relaxed)
    }
}

pub struct SatSolver {
    s: Solver<Parada>,
    presupuesto: Arc<Presupuesto>,
    vars: Vec<batsat::Var>,
    buf: Vec<BLit>,
    /// Asunciones de la ULTIMA llamada a `solve`, y si terminó en `Unsat`: base de
    /// [`SatSolver::unsat_core`].
    ultimas: Vec<Lit>,
    ultima_unsat: bool,
}

impl Default for SatSolver {
    fn default() -> Self {
        Self::new()
    }
}

fn a_batsat(l: Lit, vars: &[batsat::Var]) -> BLit {
    // En BatSat `Lit::new(v, true)` es el literal POSITIVO (codificacion invertida
    // respecto a MiniSat, verificada por los tests de valor y polaridad).
    BLit::new(vars[l.var], !l.negado)
}

impl SatSolver {
    pub fn new() -> Self {
        let presupuesto = Arc::new(Presupuesto::default());
        presupuesto.limite.store(u64::MAX, Ordering::Relaxed);
        SatSolver {
            s: Solver::new(SolverOpts::default(), Parada(presupuesto.clone())),
            presupuesto,
            vars: Vec::new(),
            buf: Vec::new(),
            ultimas: Vec::new(),
            ultima_unsat: false,
        }
    }

    /// Variable nueva; `polaridad_inicial` es el valor que el solver prueba primero.
    pub fn new_var(&mut self, polaridad_inicial: bool) -> usize {
        let v = self.s.new_var(lbool::new(polaridad_inicial), true);
        self.vars.push(v);
        self.vars.len() - 1
    }

    /// Anade una clausula. Devuelve `false` si el solver ya es insatisfacible.
    pub fn add_clause(&mut self, clausula: &[Lit]) -> bool {
        self.buf.clear();
        self.buf.extend(clausula.iter().map(|&l| a_batsat(l, &self.vars)));
        self.s.add_clause_reuse(&mut self.buf)
    }

    /// Resuelve bajo `asunciones`. `max_conflictos` cuenta DESDE ESTA LLAMADA; al
    /// agotarse devuelve `Undef` (nunca `Unsat`). Incremental: el solver conserva
    /// lo aprendido y sigue siendo usable tras `Unsat` bajo asunciones.
    pub fn solve(&mut self, asunciones: &[Lit], max_conflictos: Option<u64>) -> SatResult {
        let vistos = self.presupuesto.vistos.load(Ordering::Relaxed);
        let limite = max_conflictos.map_or(u64::MAX, |m| vistos.saturating_add(m));
        self.presupuesto.limite.store(limite, Ordering::Relaxed);
        let asu: Vec<BLit> = asunciones.iter().map(|&l| a_batsat(l, &self.vars)).collect();
        let r = self.s.solve_limited(&asu);
        self.presupuesto.limite.store(u64::MAX, Ordering::Relaxed);
        self.ultimas.clear();
        self.ultimas.extend_from_slice(asunciones);
        self.ultima_unsat = r == lbool::FALSE;
        if r == lbool::TRUE {
            SatResult::Sat
        } else if r == lbool::FALSE {
            SatResult::Unsat
        } else {
            SatResult::Undef
        }
    }

    /// Nucleo de la ultima llamada `Unsat`: las asunciones (tal cual se pasaron, en el orden
    /// en que se pasaron) responsables de la contradiccion. Vacio si la ultima llamada no fue
    /// `Unsat`, o si lo es ya sin asunciones (el solver es insatisfacible por si solo).
    pub fn unsat_core(&self) -> Vec<Lit> {
        if !self.ultima_unsat {
            return Vec::new();
        }
        self.ultimas
            .iter()
            .copied()
            .filter(|l| self.s.unsat_core_contains_var(self.vars[l.var]))
            .collect()
    }

    /// Valor del literal en el ultimo modelo (tras `Sat`).
    pub fn value(&self, l: Lit) -> bool {
        self.s.value_lit(a_batsat(l, &self.vars)) == lbool::TRUE
    }

    /// El ultimo modelo entero (tras `Sat`): el valor de cada variable, por indice. Sirve para
    /// guardarlo antes de otra llamada (que lo pisa).
    pub fn model(&self) -> Vec<bool> {
        (0..self.vars.len()).map(|v| self.value(Lit::pos(v))).collect()
    }

    /// Conflictos totales del solver (contador propio de BatSat).
    pub fn conflicts(&self) -> u64 {
        self.s.num_conflicts()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Palomar PHP(n, n-1): insatisfacible y DURO para CDCL (exige muchos
    /// conflictos), ideal para probar el presupuesto.
    pub(crate) fn palomar(s: &mut SatSolver, palomas: usize) {
        let huecos = palomas - 1;
        let v: Vec<Vec<Lit>> = (0..palomas)
            .map(|_| (0..huecos).map(|_| Lit::pos(s.new_var(false))).collect())
            .collect();
        for p in &v {
            s.add_clause(p);
        }
        for (a, fila_a) in v.iter().enumerate() {
            for fila_b in &v[a + 1..] {
                for (&x, &y) in fila_a.iter().zip(fila_b) {
                    s.add_clause(&[!x, !y]);
                }
            }
        }
    }

    #[test]
    fn sat_asunciones_presupuesto_y_polaridad() {
        // Asunciones: (a v b) y (!a v b) fuerzan b; asumir !b es Unsat SIN envenenar
        // al solver (despues sigue siendo Sat sin asunciones).
        let mut s = SatSolver::new();
        let a = Lit::pos(s.new_var(false));
        let b = Lit::pos(s.new_var(false));
        s.add_clause(&[a, b]);
        s.add_clause(&[!a, b]);
        assert_eq!(s.solve(&[!b], None), SatResult::Unsat);
        assert_eq!(s.solve(&[], None), SatResult::Sat);
        assert!(s.value(b));
        assert_eq!(s.solve(&[b], None), SatResult::Sat);

        // Presupuesto: con 5 conflictos el palomar no se decide (Undef, NO Unsat);
        // sin tope se prueba Unsat. Mismo solver, incremental.
        let mut p = SatSolver::new();
        palomar(&mut p, 8);
        assert_eq!(p.solve(&[], Some(5)), SatResult::Undef);
        assert!(p.conflicts() <= 5 + 2, "se paso del tope: {}", p.conflicts());
        assert_eq!(p.solve(&[], None), SatResult::Unsat);

        // Polaridad inicial: variables libres toman el valor pedido.
        let mut q = SatSolver::new();
        let vs: Vec<(usize, bool)> = (0..6).map(|i| (q.new_var(i % 2 == 0), i % 2 == 0)).collect();
        assert_eq!(q.solve(&[], None), SatResult::Sat);
        for (v, esperado) in vs {
            assert_eq!(q.value(Lit::pos(v)), esperado);
        }
    }

    #[test]
    fn sat_unsat_core_localiza_asunciones() {
        // (!a v !b) y (!c v d): asumir a, b, c y e es Unsat y SOLO a y b son responsables.
        let mut s = SatSolver::new();
        let a = Lit::pos(s.new_var(false));
        let b = Lit::pos(s.new_var(false));
        let c = Lit::pos(s.new_var(false));
        let d = Lit::pos(s.new_var(false));
        let e = Lit::pos(s.new_var(false));
        s.add_clause(&[!a, !b]);
        s.add_clause(&[!c, d]);
        assert_eq!(s.solve(&[c, e, a, b], None), SatResult::Unsat);
        let mut nucleo = s.unsat_core();
        nucleo.sort_by_key(|l| (l.var, l.negado));
        assert_eq!(nucleo, vec![a, b]);

        // Una asuncion NEGADA tambien se devuelve tal cual se paso: (!a v b), asumir a y !b.
        let mut t = SatSolver::new();
        let x = Lit::pos(t.new_var(false));
        let y = Lit::pos(t.new_var(false));
        let z = Lit::pos(t.new_var(false));
        t.add_clause(&[!x, y]);
        assert_eq!(t.solve(&[z, x, !y], None), SatResult::Unsat);
        let mut nucleo = t.unsat_core();
        nucleo.sort_by_key(|l| (l.var, l.negado));
        assert_eq!(nucleo, vec![x, !y]);

        // Una cadena: el nucleo incluye a TODAS las asunciones que la cierran.
        let mut u = SatSolver::new();
        let v: Vec<Lit> = (0..4).map(|_| Lit::pos(u.new_var(false))).collect();
        for w in v.windows(2) {
            u.add_clause(&[!w[0], w[1]]);
        }
        assert_eq!(u.solve(&[v[0], !v[3]], None), SatResult::Unsat);
        assert_eq!(u.unsat_core().len(), 2);

        // Tras un resultado que NO es Unsat no hay nucleo.
        assert_eq!(u.solve(&[v[0]], None), SatResult::Sat);
        assert!(u.unsat_core().is_empty());
    }
}
