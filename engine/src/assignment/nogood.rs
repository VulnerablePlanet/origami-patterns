//! Nogoods del bucle global (D5): cuando las capas dicen `Unsatisfiable` con lo que eligió el
//! SAT local, qué parte de esa elección hay que cambiar para no repetir el MISMO conflicto.
//!
//! `E` = pliegues de la ENTRADA (índice < n: `convexify` añade sus diagonales al final) que
//! bordean una cara en conflicto o que cruza el camino dual más corto que une esas caras. La
//! cláusula pide que cambie el estado plegado/sin plegar de alguno de `E` o, si `E` toca un
//! contorno, la `P` global.
//!
//! Por qué es sólido: el conflicto es una cadena de restricciones entre las caras en conflicto,
//! y cada una depende solo de (a) la posición relativa de esas caras en el estado plano, que la
//! fijan los pliegues de UN camino que las une (el desarrollo cierra por Kawasaki, así que da
//! igual cuál), (b) qué aristas entre ellas son pliegue, y (c) las semillas M/V de los pliegues
//! fijados que las bordean (los `MvReal` no cambian; los contornos, con la `P`). La M/V de los
//! libres no entra: la decide el global. Si nada de eso cambia, el conflicto se repite. La
//! prueba de fuerza bruta de este módulo lo comprueba en tiras y rejillas 3×3.

// Hasta que el bucle de rondas (2.7) los use, solo los usa la prueba de fuerza bruta.
#![cfg_attr(not(test), allow(dead_code))]

use std::collections::{BTreeSet, HashMap, VecDeque};

use crate::assignment::domain::{CreaseDomain, FoldDomain, MvDomain};
use crate::assignment::job::CreaseValue;
use crate::cp::CreasePattern;
use crate::flat_layers::job::Unsatisfiability;

/// Un literal del nogood: el valor ACTUAL de algo que la cláusula exige cambiar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NogoodLit {
    /// El pliegue `crease` (de la entrada) estaba plegado (`folded`) o sin plegar.
    Fold { crease: usize, folded: bool },
    /// La `P` global de los contornos valía `value`.
    Parity { value: bool },
}

/// Las caras del conflicto: las de la restricción y las de su cadena, o las de la componente.
fn conflict_faces(conflict: &Unsatisfiability) -> BTreeSet<usize> {
    match conflict {
        Unsatisfiability::Constraint(c) => {
            c.faces.iter().chain(&c.conflict_faces).map(|&f| f as usize).collect()
        }
        Unsatisfiability::Component { faces, .. } => faces.iter().map(|&f| f as usize).collect(),
    }
}

/// `E`: pliegues de la entrada (índice < `n_input`) que bordean una cara del conflicto o que
/// cruza el camino dual más corto que las une. `convex` es el patrón convexificado sobre el que
/// trabajaron las capas (sus caras son las del conflicto). Ordenado y sin repetir.
pub(crate) fn nogood_creases(
    convex: &CreasePattern,
    n_input: usize,
    conflict: &Unsatisfiability,
) -> Vec<usize> {
    let caras = conflict_faces(conflict);
    // Arista (par de vértices) → pliegue, y pliegue → caras a sus lados.
    let mut por_arista: HashMap<(usize, usize), usize> = HashMap::new();
    for (i, c) in convex.creases.iter().enumerate() {
        por_arista.entry((c.v0.min(c.v1), c.v0.max(c.v1))).or_insert(i);
    }
    let mut lados: Vec<Vec<usize>> = vec![Vec::new(); convex.creases.len()];
    let mut bordes: Vec<Vec<usize>> = vec![Vec::new(); convex.faces.len()];
    for (f, face) in convex.faces.iter().enumerate() {
        let vs = &face.vertices;
        for k in 0..vs.len() {
            let (a, b) = (vs[k], vs[(k + 1) % vs.len()]);
            if let Some(&i) = por_arista.get(&(a.min(b), a.max(b))) {
                lados[i].push(f);
                bordes[f].push(i);
            }
        }
    }
    let mut e: BTreeSet<usize> = BTreeSet::new();
    // (1) Los pliegues que bordean una cara del conflicto.
    for &f in &caras {
        if let Some(bs) = bordes.get(f) {
            e.extend(bs.iter().copied());
        }
    }
    // (2) Los que cruza el camino dual más corto que une las caras: se crece un árbol desde la
    // primera y, mientras quede alguna sin unir, una BFS desde todo el árbol halla la más
    // cercana y su camino entra en el árbol (determinista: caras y pliegues en orden).
    let mut en_arbol = vec![false; convex.faces.len()];
    let mut pendientes: BTreeSet<usize> =
        caras.iter().copied().filter(|&f| f < convex.faces.len()).collect();
    if let Some(&primera) = pendientes.iter().next() {
        pendientes.remove(&primera);
        en_arbol[primera] = true;
    }
    while !pendientes.is_empty() {
        // `previo[f]` = (cara de la que se llegó, pliegue cruzado).
        let mut previo: Vec<Option<(usize, usize)>> = vec![None; convex.faces.len()];
        let mut visto = en_arbol.clone();
        let mut cola: VecDeque<usize> = (0..convex.faces.len()).filter(|&f| en_arbol[f]).collect();
        let mut hallada = None;
        while let Some(f) = cola.pop_front() {
            if pendientes.contains(&f) {
                hallada = Some(f);
                break;
            }
            for &i in &bordes[f] {
                for &g in &lados[i] {
                    if !visto[g] {
                        visto[g] = true;
                        previo[g] = Some((f, i));
                        cola.push_back(g);
                    }
                }
            }
        }
        // Una cara inalcanzable (papel en dos trozos) no se une: ya aportó sus bordes.
        let Some(mut f) = hallada else { break };
        pendientes.remove(&f);
        while !en_arbol[f] {
            en_arbol[f] = true;
            let (g, i) = previo[f].expect("se llegó por BFS");
            e.insert(i);
            f = g;
        }
    }
    e.into_iter().filter(|&i| i < n_input).collect()
}

/// La cláusula del nogood para el modelo actual: un literal por pliegue de `E` que PUEDE
/// cambiar de estado (dominio `Optional`) y la `P` si `E` toca un contorno. Vacía = ninguna
/// otra elección local evita este conflicto.
pub(crate) fn nogood_clause(
    e: &[usize],
    domains: &[Option<CreaseDomain>],
    model: &[CreaseValue],
    parity: Option<bool>,
) -> Vec<NogoodLit> {
    let mut clause = Vec::new();
    let mut contorno = false;
    for &i in e {
        let Some(d) = domains.get(i).copied().flatten() else { continue };
        if d.fold == FoldDomain::Optional {
            let folded = matches!(model[i], CreaseValue::Folded { .. });
            clause.push(NogoodLit::Fold { crease: i, folded });
        }
        contorno |= matches!(d.mv, MvDomain::Parity(_));
    }
    if let (true, Some(value)) = (contorno, parity) {
        clause.push(NogoodLit::Parity { value });
    }
    clause
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assignment::domain::crease_domain;
    use crate::assignment::job::global_input;
    use crate::assignment::role::CreaseRole;
    use crate::cp::{Crease, CreaseAssignment, Face, Vertex};
    use crate::mv_assign::{AssignOutcome, AssignParams, AssignStatus};
    use crate::planar::{planarize, Segment};
    use nalgebra::Point2;
    use CreaseAssignment::{Border, Mountain, Valley};

    /// Una instancia: patrón y rol por pliegue.
    struct Instancia {
        nombre: String,
        cp: CreasePattern,
        roles: Vec<CreaseRole>,
    }

    /// Lo que dicen las capas para una elección local.
    enum Global {
        Resuelto,
        /// El nogood que saldría de este conflicto, y si vino de una componente (búsqueda) en
        /// vez de una restricción (propagación).
        Conflicto(Vec<NogoodLit>, bool),
        /// Otro veredicto (no plano, tope...): no produce nogood ni cuenta como resuelto.
        Otro,
    }

    /// Una elección local: estado de cada pliegue opcional (en orden) y la `P`.
    #[derive(Clone)]
    struct Eleccion {
        plegado: Vec<bool>,
        p: Option<bool>,
    }

    /// ¿La elección `x` cumple la cláusula (cambia algo de lo que pide cambiar)?
    fn cumple(clause: &[NogoodLit], opcionales: &[usize], x: &Eleccion) -> bool {
        clause.iter().any(|l| match *l {
            NogoodLit::Fold { crease, folded } => {
                let k = opcionales.iter().position(|&c| c == crease).expect("opcional");
                x.plegado[k] != folded
            }
            NogoodLit::Parity { value } => x.p.expect("hay contornos") != value,
        })
    }

    fn modelo(
        cp: &CreasePattern,
        domains: &[Option<CreaseDomain>],
        opcionales: &[usize],
        x: &Eleccion,
    ) -> Vec<CreaseValue> {
        (0..cp.creases.len())
            .map(|i| match domains[i] {
                None => CreaseValue::NotVariable,
                Some(d) => {
                    let plegado = match d.fold {
                        FoldDomain::Always => true,
                        FoldDomain::Optional => {
                            x.plegado[opcionales.iter().position(|&c| c == i).expect("opcional")]
                        }
                    };
                    if !plegado {
                        return CreaseValue::Unfolded;
                    }
                    let mountain = match d.mv {
                        MvDomain::Drawn => cp.creases[i].assignment == Mountain,
                        MvDomain::Free => false,
                        MvDomain::Parity(p) => x.p.expect("hay contornos") ^ (p & 1 == 1),
                    };
                    CreaseValue::Folded { mountain }
                }
            })
            .collect()
    }

    /// El oráculo: las capas globales sobre CP' (lo mismo que hace `InterpretJob`).
    fn oraculo(
        cp: &CreasePattern,
        domains: &[Option<CreaseDomain>],
        model: &[CreaseValue],
        p: Option<bool>,
    ) -> Global {
        let input = global_input(cp, domains, model);
        let mut job = input.job(AssignParams::default());
        while job.step(u64::MAX) != AssignStatus::Done {}
        let convex = job.convex_input().cloned();
        match job.into_outcome() {
            Some(AssignOutcome::Assigned(_)) => Global::Resuelto,
            Some(AssignOutcome::Unsatisfiable(conflict)) => {
                let convex = convex.expect("hubo capas: hay convexificado");
                let e = nogood_creases(&convex, cp.creases.len(), &conflict);
                let componente = matches!(conflict, Unsatisfiability::Component { .. });
                Global::Conflicto(nogood_clause(&e, domains, model, p), componente)
            }
            _ => Global::Otro,
        }
    }

    /// Cifras de una pasada de fuerza bruta.
    #[derive(Debug, Default)]
    struct Cuenta {
        instancias: usize,
        elecciones: usize,
        resueltas: usize,
        conflictos: usize,
        /// Pares (nogood, elección resuelta) comprobados.
        pares: usize,
        /// Conflictos de una componente (los demás son de una restricción).
        de_componente: usize,
        /// Nogoods que excluyen alguna elección además de la que los produjo.
        utiles: usize,
        /// Nogoods más cortos que «cambia cualquier cosa» (todos los opcionales y la `P`).
        estrictos: usize,
    }

    impl Cuenta {
        fn sumar(&mut self, o: &Cuenta) {
            self.instancias += o.instancias;
            self.elecciones += o.elecciones;
            self.resueltas += o.resueltas;
            self.conflictos += o.conflictos;
            self.pares += o.pares;
            self.de_componente += o.de_componente;
            self.utiles += o.utiles;
            self.estrictos += o.estrictos;
        }
    }

    /// Enumera TODAS las elecciones locales de `inst` y comprueba que ningún nogood excluye una
    /// elección que el global resuelve. Devuelve el primer contraejemplo, si lo hay.
    fn comprobar(inst: &Instancia, cuenta: &mut Cuenta) -> Result<(), String> {
        let domains: Vec<Option<CreaseDomain>> = inst
            .roles
            .iter()
            .zip(&inst.cp.creases)
            .map(|(&r, c)| c.assignment.is_fold().then(|| crease_domain(r, false)).flatten())
            .collect();
        let opcionales: Vec<usize> = (0..domains.len())
            .filter(|&i| domains[i].is_some_and(|d| d.fold == FoldDomain::Optional))
            .collect();
        let hay_contornos = domains.iter().flatten().any(|d| matches!(d.mv, MvDomain::Parity(_)));
        let ps: Vec<Option<bool>> =
            if hay_contornos { vec![Some(true), Some(false)] } else { vec![None] };
        let mut elecciones = Vec::new();
        for bits in 0u32..(1 << opcionales.len()) {
            for &p in &ps {
                let plegado = (0..opcionales.len()).map(|k| bits >> k & 1 == 1).collect();
                elecciones.push(Eleccion { plegado, p });
            }
        }
        let veredictos: Vec<Global> = elecciones
            .iter()
            .map(|x| {
                let m = modelo(&inst.cp, &domains, &opcionales, x);
                oraculo(&inst.cp, &domains, &m, x.p)
            })
            .collect();
        cuenta.instancias += 1;
        cuenta.elecciones += elecciones.len();
        let resueltas: Vec<&Eleccion> = elecciones
            .iter()
            .zip(&veredictos)
            .filter(|(_, v)| matches!(v, Global::Resuelto))
            .map(|(x, _)| x)
            .collect();
        cuenta.resueltas += resueltas.len();
        for (x, v) in elecciones.iter().zip(&veredictos) {
            let Global::Conflicto(clause, componente) = v else { continue };
            cuenta.conflictos += 1;
            cuenta.de_componente += usize::from(*componente);
            if clause.len() < opcionales.len() + usize::from(hay_contornos) {
                cuenta.estrictos += 1;
            }
            assert!(
                !cumple(clause, &opcionales, x),
                "{}: el nogood excluye su origen",
                inst.nombre
            );
            if elecciones.iter().filter(|y| !cumple(clause, &opcionales, y)).count() > 1 {
                cuenta.utiles += 1;
            }
            for y in &resueltas {
                cuenta.pares += 1;
                if !cumple(clause, &opcionales, y) {
                    return Err(format!(
                        "{}: el nogood {clause:?} del conflicto en (plegado {:?}, P {:?}) \
                         excluye (plegado {:?}, P {:?}), que el global RESUELVE",
                        inst.nombre, x.plegado, x.p, y.plegado, y.p
                    ));
                }
            }
        }
        Ok(())
    }

    fn crease(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
        Crease { v0, v1, assignment, target_fold_angle: 0.0 }
    }

    /// Tira [0, Σpaneles]×[0,1] con un pliegue vertical entre cada par de paneles, con la
    /// asignación `mv[k]`. Sus vértices son de borde: sin tablas, el único juez son las capas.
    fn tira(paneles: &[f64], mv: &[CreaseAssignment]) -> CreasePattern {
        let n = paneles.len() - 1;
        assert_eq!(mv.len(), n);
        let mut xs = vec![0.0];
        for p in paneles {
            xs.push(xs.last().expect("hay") + p);
        }
        let v = |x: f64, y: f64| Vertex { position: Point2::new(x, y), is_boundary: true };
        let mut vertices: Vec<Vertex> = xs.iter().map(|&x| v(x, 0.0)).collect();
        vertices.extend(xs.iter().map(|&x| v(x, 1.0)));
        let (b, t) = (|i: usize| i, |i: usize| n + 2 + i);
        let mut creases = Vec::new();
        for i in 0..=n {
            creases.push(crease(b(i), b(i + 1), Border));
            creases.push(crease(t(i), t(i + 1), Border));
        }
        creases.push(crease(b(0), t(0), Border));
        creases.push(crease(b(n + 1), t(n + 1), Border));
        for (i, &a) in mv.iter().enumerate() {
            creases.push(crease(b(i + 1), t(i + 1), a));
        }
        let faces =
            (0..=n).map(|i| Face { vertices: vec![b(i), b(i + 1), t(i + 1), t(i)] }).collect();
        CreasePattern { vertices, creases, faces }
    }

    /// Tiras: cada pliegue con un papel de {valle real, monte real, bisagra, contorno 0,
    /// contorno 1}, en todas las combinaciones, sobre varias disposiciones de paneles.
    fn tiras() -> Vec<Instancia> {
        // Papel de cada pliegue: (rol, M/V dibujada).
        let papeles = [
            (CreaseRole::MvReal, Valley),
            (CreaseRole::MvReal, Mountain),
            (CreaseRole::Hinge, Valley),
            (CreaseRole::Contour { parity: 0 }, Valley),
            (CreaseRole::Contour { parity: 1 }, Valley),
        ];
        let disposiciones: [&[f64]; 4] = [
            &[2.0, 1.0, 2.0, 1.0],
            &[2.0, 1.0, 1.0, 2.0],
            &[1.0, 2.0, 1.0, 3.0],
            &[3.0, 1.0, 1.0, 1.0, 2.0],
        ];
        let mut out = Vec::new();
        for paneles in disposiciones {
            let n = paneles.len() - 1;
            for codigo in 0..papeles.len().pow(n as u32) {
                let elegidos: Vec<_> = (0..n)
                    .map(|k| papeles[codigo / papeles.len().pow(k as u32) % papeles.len()])
                    .collect();
                let cp = tira(paneles, &elegidos.iter().map(|e| e.1).collect::<Vec<_>>());
                let roles = (0..cp.creases.len())
                    .map(|i| {
                        let k = i.checked_sub(cp.creases.len() - n);
                        k.map_or(CreaseRole::Border, |k| elegidos[k].0)
                    })
                    .collect();
                out.push(Instancia { nombre: format!("tira {paneles:?} #{codigo}"), cp, roles });
            }
        }
        out
    }

    /// Rejilla 3×3 en papel `lado`×`lado` con rectas verticales en `xs` y horizontales en `ys`,
    /// de borde a borde: 12 pliegues interiores, 4 vértices de grado 4. Devuelve el patrón y,
    /// por pliegue, su recta (0..4: `xs[0]`, `xs[1]`, `ys[0]`, `ys[1]`) o `None` (borde).
    fn rejilla3(lado: f64, xs: [f64; 2], ys: [f64; 2]) -> (CreasePattern, Vec<Option<usize>>) {
        let segs = [
            Segment::valley((xs[0], 0.0), (xs[0], lado)),
            Segment::valley((xs[1], 0.0), (xs[1], lado)),
            Segment::valley((0.0, ys[0]), (lado, ys[0])),
            Segment::valley((0.0, ys[1]), (lado, ys[1])),
        ];
        let cp = planarize(lado, &segs).expect("planariza");
        let cerca = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let recta = cp
            .creases
            .iter()
            .map(|c| {
                if !c.assignment.is_fold() {
                    return None;
                }
                let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
                Some(match (cerca(a.x, b.x), cerca(a.x, xs[0]), cerca(a.y, ys[0])) {
                    (true, true, _) => 0,
                    (true, false, _) => 1,
                    (false, _, true) => 2,
                    (false, _, false) => 3,
                })
            })
            .collect();
        (cp, recta)
    }

    /// Rejillas 3×3 con bisagras: las bisagras son las rectas de `bisagras` (sus 3 tramos); el
    /// resto, con TODAS las M/V posibles, `MvReal` o, en la primera recta que no es bisagra y
    /// si `con_contornos`, contornos (paridad = la M/V, así `P` verdadera la reproduce).
    fn rejillas(
        papel: (f64, [f64; 2], [f64; 2]),
        bisagras: &[usize],
        con_contornos: bool,
    ) -> Vec<Instancia> {
        let (base, recta) = rejilla3(papel.0, papel.1, papel.2);
        let fijos: Vec<usize> = (0..base.creases.len())
            .filter(|&i| recta[i].is_some_and(|r| !bisagras.contains(&r)))
            .collect();
        let contorno = (0..4).find(|r| !bisagras.contains(r)).filter(|_| con_contornos);
        let mut out = Vec::new();
        for mv in 0u32..(1 << fijos.len()) {
            let mut cp = base.clone();
            let mut roles: Vec<CreaseRole> = recta
                .iter()
                .map(|r| if r.is_some() { CreaseRole::Hinge } else { CreaseRole::Border })
                .collect();
            for (k, &i) in fijos.iter().enumerate() {
                let monte = mv >> k & 1 == 1;
                cp.creases[i].assignment = if monte { Mountain } else { Valley };
                roles[i] = if Some(recta[i].expect("fijo")) == contorno {
                    CreaseRole::Contour { parity: u8::from(!monte) }
                } else {
                    CreaseRole::MvReal
                };
            }
            out.push(Instancia {
                nombre: format!(
                    "rejilla 3x3 {papel:?} bisagras {bisagras:?} contornos {con_contornos} #{mv}"
                ),
                cp,
                roles,
            });
        }
        out
    }

    /// Tiras de SEIS paneles de largo 1 o 2 con una o dos bisagras y el resto valle o monte
    /// real, en TODAS las combinaciones: la familia más pequeña que contiene el contraejemplo
    /// mínimo de la traza incompleta (la enumeración de 3 a 5 paneles no da ninguno).
    fn tiras_de_seis() -> Vec<Instancia> {
        let mut out = Vec::new();
        for largos in 0u32..(1 << 6) {
            let paneles: Vec<f64> =
                (0..6).map(|k| if largos >> k & 1 == 1 { 2.0 } else { 1.0 }).collect();
            // Cada pliegue: 0 = valle real, 1 = monte real, 2 = bisagra.
            for codigo in 0..3usize.pow(5) {
                let papel: Vec<usize> = (0..5).map(|k| codigo / 3usize.pow(k) % 3).collect();
                let bisagras = papel.iter().filter(|&&x| x == 2).count();
                if !(1..=2).contains(&bisagras) {
                    continue;
                }
                let mv: Vec<CreaseAssignment> =
                    papel.iter().map(|&x| if x == 1 { Mountain } else { Valley }).collect();
                let cp = tira(&paneles, &mv);
                let base = cp.creases.len() - 5;
                let roles = (0..cp.creases.len())
                    .map(|i| match i.checked_sub(base).map(|k| papel[k]) {
                        None => CreaseRole::Border,
                        Some(2) => CreaseRole::Hinge,
                        Some(_) => CreaseRole::MvReal,
                    })
                    .collect();
                out.push(Instancia { nombre: format!("tira {paneles:?} {papel:?}"), cp, roles });
            }
        }
        out
    }

    /// Corre la fuerza bruta sobre `instancias`; un contraejemplo es un pánico con el mínimo
    /// que hace falta para reproducirlo.
    fn pasada(nombre: &str, instancias: Vec<Instancia>, total: &mut Cuenta) -> Cuenta {
        let mut c = Cuenta::default();
        let t = std::time::Instant::now();
        for inst in &instancias {
            if let Err(e) = comprobar(inst, &mut c) {
                panic!(
                    "NOGOOD NO SÓLIDO: {e}
{c:?}"
                );
            }
        }
        eprintln!("{nombre}: {c:?} en {:?}", t.elapsed());
        total.sumar(&c);
        c
    }

    #[test]
    fn nogood_es_solido_fuerza_bruta() {
        // Soldez por fuerza bruta (D5): en cada instancia se enumeran TODAS las elecciones
        // locales (plegado/sin plegar de cada bisagra y, con contornos, la `P`), el oráculo
        // global (las capas sobre CP', lo mismo que `InterpretJob`) juzga cada una, y ningún
        // nogood sacado de un conflicto puede excluir una elección que el global resuelve.
        let mut total = Cuenta::default();
        let tiras = pasada("tiras", tiras(), &mut total);
        assert!(tiras.conflictos > 0 && tiras.pares > 0, "{tiras:?}");
        // Seis paneles: aquí está el contraejemplo mínimo de la traza incompleta de las capas
        // (desviación nº 9); sin el arreglo, esta pasada falla.
        let seis = pasada("tiras de seis", tiras_de_seis(), &mut total);
        assert!(seis.conflictos > 0 && seis.pares > 0, "{seis:?}");
        // Rejillas 3×3: paneles iguales (no chocan nunca: control) y paneles 2-1-2 (el crimp de
        // la tira, en dos direcciones).
        let papeles = [
            (3.0, [1.0, 2.0], [1.0, 2.0]),
            (5.0, [2.0, 3.0], [2.0, 3.0]),
            (5.0, [2.0, 3.0], [1.0, 3.0]),
        ];
        let bisagras: [(&[usize], bool); 4] =
            [(&[0], false), (&[2], true), (&[0, 2], false), (&[0, 1], true)];
        let mut rejillas_desiguales = Cuenta::default();
        for (k, papel) in papeles.into_iter().enumerate() {
            for (b, contornos) in bisagras {
                let nombre = format!("rejilla {papel:?} bisagras {b:?} contornos {contornos}");
                let c = pasada(&nombre, rejillas(papel, b, contornos), &mut total);
                if k > 0 {
                    rejillas_desiguales.sumar(&c);
                }
            }
        }
        // La prueba no es vacía: hay conflictos con alternativas resueltas que comprobar, y
        // nogoods que de verdad podan (excluyen más que su origen y no piden «cualquier cambio»).
        let r = &rejillas_desiguales;
        assert!(r.conflictos > 0 && r.pares > 0 && r.utiles > 0 && r.estrictos > 0, "{r:?}");
        eprintln!("TOTAL: {total:?}");
    }

    #[test]
    fn nogood_contraejemplo_minimo_traza_incompleta() {
        // El contraejemplo mínimo que paró la 2.6 (enumeración exhaustiva de tiras de 3 a 6
        // paneles de largo 1-3 con 1-3 bisagras). Paneles 1,1,1,1,1,2; bisagra en x=1 y valle
        // real en los otros cuatro. Sin plegar la bisagra (paneles 2,1,1,1,2 con V,V,V,V) no
        // pliega; plegada, sí (cinco pliegues de borde seguidos). Las capas explicaban el
        // conflicto de la primera SIN la cara 1 (no seguían las variables aún PENDIENTES del
        // nivel), `E` no contenía la bisagra y el nogood salía VACÍO: el bucle habría dicho
        // `Unsatisfiable` falso. Con la desviación nº 9 la cara 1 entra y la bisagra con ella.
        let cp = tira(&[1.0, 1.0, 1.0, 1.0, 1.0, 2.0], &[Valley; 5]);
        let n = 5;
        let roles = (0..cp.creases.len())
            .map(|i| match i.checked_sub(cp.creases.len() - n) {
                None => CreaseRole::Border,
                Some(0) => CreaseRole::Hinge,
                Some(_) => CreaseRole::MvReal,
            })
            .collect();
        let inst = Instancia { nombre: "tira 1,1,1,1,1,2 H V V V V".into(), cp, roles };
        let mut c = Cuenta::default();
        comprobar(&inst, &mut c).unwrap_or_else(|e| {
            panic!(
                "NOGOOD NO SÓLIDO: {e}
{c:?}"
            )
        });
        assert_eq!((c.conflictos, c.resueltas), (1, 1), "{c:?}");
    }
}
