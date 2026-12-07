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
use crate::assignment::sat::{Lit, SatSolver};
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
        let fold = Lit::pos(solver.new_var(true));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assignment::domain::crease_domain;
    use crate::assignment::role::CreaseRole;
    use crate::assignment::sat::SatResult;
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
}
