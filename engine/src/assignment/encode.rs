//! Codificación SAT de las tablas locales (D4/D5 del diseño).
//!
//! - Por pliegue que participa: un literal de PLIEGUE `f` y uno de MONTE `m`. `Always` fija `f`
//!   por unidad; `Drawn` fija `m` a la M/V dibujada; `Free` deja `m` libre; `Parity(p)` NO crea
//!   variable: `m` es la `P` global (o su negada), de modo que TODOS los contornos comparten UNA
//!   sola `P` (`m = P xor parity`).
//! - Por vértice con tabla: un literal de ACTIVACIÓN `a` (se pasa como asunción) y un SELECTOR
//!   por tupla permitida. `a → (s_1 ∨ … ∨ s_n)` y cada `s_k` implica los valores de su tupla en
//!   `f` y (si pliega) en `m`. Una tupla prohibida no tiene selector, así que no puede
//!   satisfacer al vértice. Con `a` falso el vértice no restringe nada: el núcleo insatisfacible
//!   de una llamada con las activaciones como asunciones localiza los vértices responsables.
//! - Tabla vacía: `a` queda forzada a falso (asumirla es `Unsat` con ella sola en el núcleo).
//!   `Unchecked` y `Unmodellable` no llevan activación: sin restricción local.
//!
//! Polaridades iniciales (lo que el solver prueba primero): `P` verdadera (verde = monte), el
//! pliegue «plegado», y `m` libre = la M/V dibujada (el marcador del patrón).

use crate::assignment::domain::{CreaseDomain, FoldDomain, MvDomain};
use crate::assignment::sat::{Lit, SatResult, SatSolver};
use crate::assignment::table::{LocalTables, LocalVerdict};
use crate::cp::{CreaseAssignment, CreasePattern, VertexId};

/// Literales de un pliegue que participa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreaseLits {
    /// Verdadero = el pliegue se pliega (falso = «sin plegar»).
    pub fold: Lit,
    /// Verdadero = monte (solo significa algo si se pliega).
    pub mountain: Lit,
}

/// El literal de activación de un vértice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Activation {
    pub vertex: VertexId,
    pub lit: Lit,
}

/// El solver con las tablas codificadas y los literales para leerlo.
pub struct Encoding {
    pub solver: SatSolver,
    /// En paralelo a `cp.creases`: `None` si el pliegue no participa.
    pub creases: Vec<Option<CreaseLits>>,
    /// Un literal por vértice con tabla (o con tabla vacía), en orden de vértice.
    pub activations: Vec<Activation>,
    /// La `P` global de los contornos (verdadera = el contorno de paridad 0 es monte);
    /// `None` si no hay ningún contorno.
    pub parity: Option<Lit>,
}

impl Encoding {
    /// Literal de activación del vértice `vertex`, si lo tiene.
    pub fn activation(&self, vertex: VertexId) -> Option<Lit> {
        self.activations.iter().find(|a| a.vertex == vertex).map(|a| a.lit)
    }
}

/// Entrada mal formada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodeError {
    /// `domains` no va en paralelo a `cp.creases`.
    LengthMismatch { creases: usize, domains: usize },
}

/// Codifica las tablas. `domains` va en paralelo a `cp.creases`; `tables` salió de ellos.
pub fn encode(
    cp: &CreasePattern,
    domains: &[Option<CreaseDomain>],
    tables: &LocalTables,
) -> Result<Encoding, EncodeError> {
    encode_preferring(cp, domains, tables, &[])
}

/// Como [`encode`], pero los pliegues `i` con `unfolded_first[i]` prueban PRIMERO «sin plegar»
/// (polaridad inicial; no cambia qué es satisfacible). Lo usan las propuestas: un pliegue con
/// coste arranca sin usarse, y el primer modelo da un UB pequeño. Índices fuera de la lista:
/// «plegado» primero, como en [`encode`].
pub fn encode_preferring(
    cp: &CreasePattern,
    domains: &[Option<CreaseDomain>],
    tables: &LocalTables,
    unfolded_first: &[bool],
) -> Result<Encoding, EncodeError> {
    if domains.len() != cp.creases.len() {
        return Err(EncodeError::LengthMismatch {
            creases: cp.creases.len(),
            domains: domains.len(),
        });
    }
    let mut solver = SatSolver::new();
    let hay_contornos = domains.iter().flatten().any(|d| matches!(d.mv, MvDomain::Parity(_)));
    let parity = hay_contornos.then(|| Lit::pos(solver.new_var(true)));
    let mut creases = Vec::with_capacity(domains.len());
    for (i, domain) in domains.iter().enumerate() {
        let Some(d) = domain else {
            creases.push(None);
            continue;
        };
        let dibujada_monte = cp.creases[i].assignment == CreaseAssignment::Mountain;
        let fold = Lit::pos(solver.new_var(!unfolded_first.get(i).copied().unwrap_or(false)));
        if d.fold == FoldDomain::Always {
            solver.add_clause(&[fold]);
        }
        let mountain = match d.mv {
            MvDomain::Drawn => {
                let m = Lit::pos(solver.new_var(dibujada_monte));
                solver.add_clause(&[if dibujada_monte { m } else { !m }]);
                m
            }
            MvDomain::Free => Lit::pos(solver.new_var(dibujada_monte)),
            MvDomain::Parity(p) => {
                let global = parity.expect("hay contornos: hay P");
                if p & 1 == 0 {
                    global
                } else {
                    !global
                }
            }
        };
        creases.push(Some(CreaseLits { fold, mountain }));
    }
    let mut activations = Vec::new();
    for t in &tables.vertices {
        match &t.verdict {
            LocalVerdict::Table(tuplas) => {
                let act = Lit::pos(solver.new_var(false));
                let mut selectores = vec![!act];
                for tupla in tuplas {
                    let sel = Lit::pos(solver.new_var(false));
                    selectores.push(sel);
                    for (p, &c) in t.creases.iter().enumerate() {
                        let Some(lits) = creases[c] else {
                            continue;
                        };
                        let pliega = tupla.folded & (1 << p) != 0;
                        solver.add_clause(&[!sel, if pliega { lits.fold } else { !lits.fold }]);
                        if pliega {
                            let monte = tupla.mountain & (1 << p) != 0;
                            solver.add_clause(&[
                                !sel,
                                if monte { lits.mountain } else { !lits.mountain },
                            ]);
                        }
                    }
                }
                solver.add_clause(&selectores);
                activations.push(Activation { vertex: t.vertex, lit: act });
            }
            LocalVerdict::Empty(_) => {
                let act = Lit::pos(solver.new_var(false));
                solver.add_clause(&[!act]);
                activations.push(Activation { vertex: t.vertex, lit: act });
            }
            LocalVerdict::Unchecked { .. } | LocalVerdict::Unmodellable(_) => {}
        }
    }
    Ok(Encoding { solver, creases, activations, parity })
}

/// Totalizador «al menos» RECORTADO (Bailleux-Boufkhad 2003; recorte de Büttner-Rintanen 2005):
/// salidas `out[j]` con `Σ lits ≥ j+1 ⇒ out[j]`, solo hasta `min(n, ub+1)` salidas. Basta la
/// dirección «al menos» para acotar por ARRIBA: asumir `¬out[k]` (k ≤ ub) es «a lo sumo k».
///
/// BatSat no trae cardinalidad: este es propio. Árbol binario; en cada nodo, `a_i ∧ b_j ⇒
/// r_{i+j}` para `1 ≤ i+j ≤ ub+1` (con `a_0 = b_0 = cierto`), y ningún nodo guarda más de
/// `ub+1` salidas: el tamaño es O(n·ub) en vez de O(n²).
pub fn totalizer(solver: &mut SatSolver, lits: &[Lit], ub: usize) -> Vec<Lit> {
    let tope = ub + 1;
    match lits.len() {
        0 => Vec::new(),
        1 => vec![lits[0]],
        n => {
            let a = totalizer(solver, &lits[..n / 2], ub);
            let b = totalizer(solver, &lits[n / 2..], ub);
            let r: Vec<Lit> = (0..(a.len() + b.len()).min(tope))
                .map(|_| Lit::pos(solver.new_var(false)))
                .collect();
            for i in 0..=a.len() {
                for j in 0..=b.len() {
                    let suma = i + j;
                    if suma == 0 || suma > r.len() {
                        continue;
                    }
                    let mut clausula = Vec::with_capacity(3);
                    if i > 0 {
                        clausula.push(!a[i - 1]);
                    }
                    if j > 0 {
                        clausula.push(!b[j - 1]);
                    }
                    clausula.push(r[suma - 1]);
                    solver.add_clause(&clausula);
                }
            }
            r
        }
    }
}

/// Estado del descenso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DescentStatus {
    /// Sigue (una llamada al solver por paso).
    Running,
    /// El mínimo de literales de coste ciertos, PROBADO (la cota siguiente es `Unsat`). El
    /// modelo se lee con [`CountDescent::best_value`].
    Optimal { count: usize },
    /// Sin modelo ni siquiera sin cota.
    Infeasible,
    /// Tope de conflictos agotado antes de probar el mínimo (NUNCA `Infeasible`).
    TooExpensive { explored: u64 },
}

/// Mínimo número de literales de coste ciertos por DESCENSO con asunciones (búsqueda lineal
/// SAT-UNSAT): cada modelo con `c` ciertos añade la asunción «a lo sumo `c−1`» (`¬out[c−1]`
/// del [`totalizer`]) hasta que el solver dice `Unsat`. El totalizador se construye UNA vez,
/// con el UB del primer modelo (recorte a UB+1); los modelos siguientes solo bajan la cota.
///
/// Un paso = UNA llamada al solver con presupuesto `slice` conflictos: el troceo del llamador no
/// cambia la secuencia de llamadas ni el resultado.
pub struct CountDescent {
    solver: SatSolver,
    assumptions: Vec<Lit>,
    costs: Vec<Lit>,
    outputs: Vec<Lit>,
    /// Cota en vigor (`¬out[k]`), si la hay.
    bound: Option<Lit>,
    best: Option<(usize, Vec<bool>)>,
    first: Option<usize>,
    slice: u64,
    cap: u64,
    base: u64,
    done: Option<DescentStatus>,
}

impl CountDescent {
    /// `assumptions`: las que valen siempre (p. ej. las activaciones de los vértices).
    pub fn new(
        solver: SatSolver,
        assumptions: Vec<Lit>,
        costs: Vec<Lit>,
        slice: u64,
        cap: u64,
    ) -> Self {
        let base = solver.conflicts();
        CountDescent {
            solver,
            assumptions,
            costs,
            outputs: Vec::new(),
            bound: None,
            best: None,
            first: None,
            slice: slice.max(1),
            cap,
            base,
            done: None,
        }
    }

    /// Conflictos gastados desde que empezó.
    pub fn explored(&self) -> u64 {
        self.solver.conflicts() - self.base
    }

    /// Salidas del totalizador construidas (0 si aún no hizo falta).
    pub fn outputs(&self) -> usize {
        self.outputs.len()
    }

    /// Literales de coste ciertos en el PRIMER modelo (el UB del recorte).
    pub fn first_count(&self) -> Option<usize> {
        self.first
    }

    /// Valor de `lit` en el mejor modelo hallado (falso si no hay ninguno).
    pub fn best_value(&self, lit: Lit) -> bool {
        self.best.as_ref().is_some_and(|(_, m)| lit.eval(m))
    }

    /// Una llamada al solver.
    pub fn step(&mut self) -> DescentStatus {
        if let Some(d) = &self.done {
            return d.clone();
        }
        let mut asu = self.assumptions.clone();
        asu.extend(self.bound);
        let status = match self.solver.solve(&asu, Some(self.slice)) {
            SatResult::Undef if self.explored() >= self.cap => {
                Some(DescentStatus::TooExpensive { explored: self.explored() })
            }
            SatResult::Undef => None,
            // Con cota: no hay nada mejor que el mejor modelo. Sin cota: no hay modelo.
            SatResult::Unsat => Some(match &self.best {
                Some((count, _)) => DescentStatus::Optimal { count: *count },
                None => DescentStatus::Infeasible,
            }),
            SatResult::Sat => {
                let model = self.solver.model();
                let count = self.costs.iter().filter(|l| l.eval(&model)).count();
                self.first.get_or_insert(count);
                self.best = Some((count, model));
                if count == 0 {
                    Some(DescentStatus::Optimal { count: 0 })
                } else {
                    if self.outputs.is_empty() {
                        self.outputs = totalizer(&mut self.solver, &self.costs, count - 1);
                    }
                    self.bound = Some(!self.outputs[count - 1]);
                    None
                }
            }
        };
        match status {
            Some(s) => {
                self.done = Some(s.clone());
                s
            }
            None => DescentStatus::Running,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assignment::domain::crease_domain;
    use crate::assignment::role::CreaseRole;

    use crate::assignment::table::tests::{del_vertice, dominios, permitida, vertice_interior};
    use crate::assignment::table::{build_tables, LocalVerdict};
    use crate::cp::CreasePattern;
    use std::f64::consts::PI;

    /// Asuncion `lit` (si `valor`) o su negado.
    fn fijar(lit: Lit, valor: bool) -> Lit {
        if valor {
            lit
        } else {
            !lit
        }
    }

    #[test]
    fn encode_selector_por_tupla_y_paridad_unica() {
        // (1) Una tupla PROHIBIDA no satisface el vertice y una permitida si: para cada una de
        // las 16 asignaciones de M/V de un vertice de grado 4, `Sat` <=> la tabla la permite.
        let beta = 62.0_f64.to_radians();
        let cp = vertice_interior(&[beta, beta, PI - beta, PI - beta]);
        let tablas = build_tables(&cp, &dominios(&cp, CreaseRole::Ridge)).expect("tablas");
        let vt = del_vertice(&tablas, 0);
        let mut enc = encode(&cp, &dominios(&cp, CreaseRole::Ridge), &tablas).expect("codifica");
        let act = enc.activation(0).expect("literal de activacion del vertice 0");
        let (mut permitidas, mut prohibidas) = (0, 0);
        for m in 0u32..16 {
            let mut asu = vec![act];
            for (p, &c) in vt.creases.iter().enumerate() {
                asu.push(fijar(enc.creases[c].expect("variable").mountain, m & (1 << p) != 0));
            }
            let esperado = permitida(vt, 0b1111, m);
            let r = enc.solver.solve(&asu, None);
            assert_eq!(r == SatResult::Sat, esperado, "mascara {m:04b}: {r:?}");
            if esperado {
                permitidas += 1;
            } else {
                prohibidas += 1;
                // El nucleo localiza el vertice: la activacion esta entre las responsables.
                assert!(enc.solver.unsat_core().contains(&act), "mascara {m:04b}");
            }
        }
        assert!(permitidas > 0 && prohibidas > 0, "el test no es vacio");
        // Sin la activacion el vertice no restringe nada: cualquier M/V es Sat.
        let todo_m: Vec<Lit> =
            vt.creases.iter().map(|&c| enc.creases[c].unwrap().mountain).collect();
        assert!(!permitida(vt, 0b1111, 0b1111));
        assert_eq!(enc.solver.solve(&todo_m, None), SatResult::Sat);
        assert_eq!(enc.solver.solve(&[!act, todo_m[0]], None), SatResult::Sat);

        // (2) Tabla VACIA: asumir la activacion es Unsat y el nucleo es esa activacion.
        let roto = vertice_interior(&[1.0, 1.0, 1.0, 2.0 * PI - 3.0]);
        let tablas = build_tables(&roto, &dominios(&roto, CreaseRole::Ridge)).expect("tablas");
        assert!(matches!(del_vertice(&tablas, 0).verdict, LocalVerdict::Empty(_)));
        let mut enc =
            encode(&roto, &dominios(&roto, CreaseRole::Ridge), &tablas).expect("codifica");
        let act = enc.activation(0).expect("activacion");
        assert_eq!(enc.solver.solve(&[act], None), SatResult::Unsat);
        assert_eq!(enc.solver.unsat_core(), vec![act]);
        assert_eq!(enc.solver.solve(&[!act], None), SatResult::Sat);

        // (3) UNA sola `P` para todos los contornos: parity 0 => m = P, parity 1 => m = !P.
        let con_paridad = |par: [u8; 4]| -> (
            CreasePattern,
            Vec<Option<crate::assignment::domain::CreaseDomain>>,
        ) {
            let cp = vertice_interior(&[beta, beta, PI - beta, PI - beta]);
            let mut doms = dominios(&cp, CreaseRole::Ridge);
            for (c, &p) in par.iter().enumerate() {
                doms[c] = crease_domain(CreaseRole::Contour { parity: p }, false);
            }
            (cp, doms)
        };
        let (cp, doms) = con_paridad([0, 1, 0, 0]);
        let tablas = build_tables(&cp, &doms).expect("tablas");
        let vt = del_vertice(&tablas, 0);
        let mut enc = encode(&cp, &doms, &tablas).expect("codifica");
        let p = enc.parity.expect("hay contornos: hay P");
        let m = |enc: &Encoding, c: usize| enc.creases[c].unwrap().mountain;
        assert_eq!(m(&enc, 0), p);
        assert_eq!(m(&enc, 1), !p);
        assert_eq!(m(&enc, 2), p);
        assert_eq!(m(&enc, 3), p);
        // El vertice solo admite lo que la tabla permite para m = (P, !P, P, P).
        let act = enc.activation(0).expect("activacion");
        let mut sat_alguna = false;
        for valor in [true, false] {
            let mascara: u32 = (0..4)
                .filter(|&k| (k == 1) != valor)
                .map(|k| 1u32 << vt.creases.iter().position(|&c| c == k).unwrap())
                .sum();
            let r = enc.solver.solve(&[act, fijar(p, valor)], None);
            assert_eq!(r == SatResult::Sat, permitida(vt, 0b1111, mascara), "P = {valor}");
            sat_alguna |= r == SatResult::Sat;
        }
        assert!(sat_alguna, "el test no es vacio");
        // Polaridad inicial: sin mas restricciones el solver prueba P verdadera (verde = monte).
        assert_eq!(enc.solver.solve(&[act], None), SatResult::Sat);
        assert!(enc.solver.value(p), "P arranca verdadera");
        // Todos los contornos de la MISMA paridad: m iguales => Maekawa roto => Unsat con
        // cualquier P (la P es unica, no una por contorno).
        let (cp, doms) = con_paridad([0, 0, 0, 0]);
        let tablas = build_tables(&cp, &doms).expect("tablas");
        let mut enc = encode(&cp, &doms, &tablas).expect("codifica");
        let act = enc.activation(0).expect("activacion");
        assert_eq!(enc.solver.solve(&[act], None), SatResult::Unsat);
        // Sin contornos no hay P.
        let doms = dominios(&cp, CreaseRole::Ridge);
        let tablas = build_tables(&cp, &doms).expect("tablas");
        assert!(encode(&cp, &doms, &tablas).expect("codifica").parity.is_none());
    }

    /// Generador congruencial determinista (sin dependencias): instancias reproducibles.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            self.0 >> 33
        }
    }

    /// Corre el descenso hasta el final (con tope de pasos para que el test termine).
    fn descender(d: &mut CountDescent) -> DescentStatus {
        for _ in 0..10_000 {
            match d.step() {
                DescentStatus::Running => {}
                fin => return fin,
            }
        }
        panic!("el descenso no termina");
    }

    #[test]
    fn totalizer_recorta_a_ub_mas_1() {
        // (1) Salidas: `min(n, ub+1)`, y asumir `¬out[k]` es EXACTAMENTE «a lo sumo k ciertos»
        // para todo k que cubren (comparado con la enumeración de las 2^n asignaciones).
        for n in 1..=6usize {
            for ub in 0..n + 1 {
                let mut s = SatSolver::new();
                let lits: Vec<Lit> = (0..n).map(|_| Lit::pos(s.new_var(false))).collect();
                let out = totalizer(&mut s, &lits, ub);
                assert_eq!(out.len(), n.min(ub + 1), "n {n}, ub {ub}: recorte a UB+1");
                for (k, &o) in out.iter().enumerate() {
                    for x in 0u32..1 << n {
                        let mut asu: Vec<Lit> =
                            (0..n).map(|i| fijar(lits[i], x & (1 << i) != 0)).collect();
                        asu.push(!o);
                        let r = s.solve(&asu, None);
                        let cabe = x.count_ones() as usize <= k;
                        assert_eq!(r == SatResult::Sat, cabe, "n {n}, ub {ub}, k {k}, x {x:b}");
                    }
                }
            }
        }

        // (2) Descenso por asunciones = mínimo de la fuerza bruta, en instancias al azar
        // pequeñas (cláusulas de 2-3 literales sobre n variables de coste y 2 auxiliares). Y el totalizador del
        // descenso se construye con el UB del PRIMER modelo: nunca más de UB+1 salidas.
        let mut rng = Lcg(0x5eed);
        let (mut factibles, mut infactibles, mut con_descenso) = (0, 0, 0);
        for caso in 0..400 {
            let n = 2 + (caso % 7);
            let total = n + 2;
            let m = 1 + (rng.next() as usize % (4 * total));
            let clausulas: Vec<Vec<(usize, bool)>> = (0..m)
                .map(|_| {
                    let ancho = 2 + (rng.next() as usize % 2);
                    (0..ancho)
                        .map(|_| (rng.next() as usize % total, rng.next().is_multiple_of(2)))
                        .collect()
                })
                .collect();
            let cumple = |x: u32| {
                clausulas.iter().all(|c| c.iter().any(|&(v, pos)| (x & (1 << v) != 0) == pos))
            };
            let minimo = (0u32..1 << total)
                .filter(|&x| cumple(x))
                .map(|x| (x & ((1 << n) - 1)).count_ones() as usize)
                .min();
            let mut s = SatSolver::new();
            // Polaridad «cierto» en el coste: el primer modelo NO es el mínimo, hay descenso.
            let vars: Vec<Lit> = (0..total).map(|_| Lit::pos(s.new_var(true))).collect();
            for c in &clausulas {
                let lits: Vec<Lit> = c.iter().map(|&(v, pos)| fijar(vars[v], pos)).collect();
                s.add_clause(&lits);
            }
            let costes = vars[..n].to_vec();
            let mut d = CountDescent::new(s, Vec::new(), costes, 1_000, u64::MAX);
            match (descender(&mut d), minimo) {
                (DescentStatus::Optimal { count }, Some(min)) => {
                    assert_eq!(count, min, "caso {caso}: mínimo de la fuerza bruta");
                    let modelo: u32 =
                        (0..total).filter(|&v| d.best_value(vars[v])).map(|v| 1 << v).sum();
                    assert!(cumple(modelo), "caso {caso}: el modelo cumple las cláusulas");
                    assert_eq!((modelo & ((1 << n) - 1)).count_ones() as usize, min);
                    let primero = d.first_count().expect("hubo un primer modelo");
                    assert!(d.outputs() <= primero, "caso {caso}: recorte a UB+1");
                    factibles += 1;
                    con_descenso += usize::from(primero > min);
                }
                (DescentStatus::Infeasible, None) => infactibles += 1,
                (otro, min) => panic!("caso {caso}: {otro:?} frente a la fuerza bruta {min:?}"),
            }
        }
        assert!(
            factibles > 50 && infactibles > 5 && con_descenso > 20,
            "el test no es vacío: {factibles} factibles, {infactibles} infactibles, \
             {con_descenso} con descenso"
        );

        // (3) Las asunciones base cuentan, y el tope da `TooExpensive`, nunca `Infeasible`.
        let mut s = SatSolver::new();
        let a = Lit::pos(s.new_var(true));
        let b = Lit::pos(s.new_var(true));
        s.add_clause(&[a, b]);
        let mut d = CountDescent::new(s, vec![!a], vec![a, b], 1_000, u64::MAX);
        assert_eq!(descender(&mut d), DescentStatus::Optimal { count: 1 });
        assert!(d.best_value(b) && !d.best_value(a));
        let mut p = SatSolver::new();
        crate::assignment::sat::tests::palomar(&mut p, 10);
        let mut d = CountDescent::new(p, Vec::new(), Vec::new(), 10, 100);
        match descender(&mut d) {
            DescentStatus::TooExpensive { explored } => assert!(explored >= 100),
            otro => panic!("se esperaba TooExpensive: {otro:?}"),
        }
    }
}
