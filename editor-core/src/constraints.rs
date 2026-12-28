//! Restricciones paramétricas del documento (Fase 6.7).
//!
//! Un conjunto CERRADO de restricciones geométricas 2D sobre los extremos de
//! los elementos del documento, resueltas por mínimos cuadrados amortiguados
//! (Gauss-Newton con amortiguación de Levenberg-Marquardt) — el análogo 2D de
//! la reproyección física de `engine::projection`, pero sobre el BOCETO, no
//! sobre el plegado (por eso vive aquí y no contamina el engine).
//!
//! ## Modelo
//!
//! Las variables del sistema son las coordenadas de los extremos de los
//! elementos implicados (cuatro por elemento: `p1x, p1y, p2x, p2y`). Cada
//! restricción aporta una o dos ecuaciones de residuo que el solver lleva a
//! cero. Lista v1 (cerrada a propósito — el mayor riesgo del solver es el
//! scope creep):
//!
//! - [`Constraint::Coincident`] — dos extremos iguales (2 ecuaciones).
//! - [`Constraint::Parallel`] — dos elementos paralelos (producto cruz = 0).
//! - [`Constraint::Perpendicular`] — dos elementos perpendiculares (producto
//!   punto = 0).
//! - [`Constraint::Angle`] — ángulo fijo entre dos elementos.
//! - [`Constraint::Length`] — longitud fija de un elemento.
//! - [`Constraint::Symmetric`] — dos extremos simétricos respecto a un eje
//!   vertical/horizontal (2 ecuaciones) — LA simetría del origami.
//!
//! ## Arrastre = proyección al espacio factible
//!
//! [`solve`] admite extremos FIJADOS (`pinned`): las coordenadas que el
//! usuario arrastra se mantienen constantes y el solver ajusta el resto para
//! satisfacer las restricciones. Es exactamente el patrón de
//! `project_to_valid_configuration`: el gesto manda, la variedad de
//! restricciones se reproyecta alrededor.
//!
//! ## Estado por restricción
//!
//! Tras resolver, cada restricción se clasifica en [`ConstraintStatus`]:
//! `Satisfied` (residuo bajo, aporta rango), `Redundant` (satisfecha pero sus
//! ecuaciones son linealmente dependientes de las demás — no añade rango al
//! Jacobiano, medido por SVD) o `Violated` (residuo alto: el sistema es
//! incompatible o el arrastre lo impide). Nunca se «fuerza» un sistema
//! sobre-determinado: se resuelve por mínimos cuadrados y se informa.

use std::collections::HashMap;

use nalgebra::{DMatrix, DVector};

use crate::document::{EditorDocument, ElementId, EndpointRef, GuideAxis};

/// Referencia a un extremo concreto de un elemento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PointRef {
    pub element: ElementId,
    pub end: EndpointRef,
}

impl PointRef {
    pub fn new(element: ElementId, end: EndpointRef) -> Self {
        PointRef { element, end }
    }
}

/// Restricción paramétrica (lista CERRADA v1 — ver el módulo).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Constraint {
    /// Dos extremos ocupan el mismo punto.
    Coincident { a: PointRef, b: PointRef },
    /// Dos elementos son paralelos.
    Parallel { a: ElementId, b: ElementId },
    /// Dos elementos son perpendiculares.
    Perpendicular { a: ElementId, b: ElementId },
    /// Ángulo fijo (en grados) del elemento `a` al `b`.
    Angle { a: ElementId, b: ElementId, degrees: f64 },
    /// Longitud fija de un elemento.
    Length { element: ElementId, length: f64 },
    /// Dos extremos simétricos respecto a un eje (recta `axis = position`).
    Symmetric { a: PointRef, b: PointRef, axis: GuideAxis, position: f64 },
}

impl Constraint {
    /// Número de ecuaciones de residuo que aporta.
    fn rows(&self) -> usize {
        match self {
            Constraint::Coincident { .. } | Constraint::Symmetric { .. } => 2,
            _ => 1,
        }
    }

    /// Los elementos que referencia (para reunir las variables del sistema y
    /// para podar restricciones colgantes al borrar geometría).
    pub fn referenced_elements(&self) -> Vec<ElementId> {
        match *self {
            Constraint::Coincident { a, b } | Constraint::Symmetric { a, b, .. } => {
                vec![a.element, b.element]
            }
            Constraint::Parallel { a, b }
            | Constraint::Perpendicular { a, b }
            | Constraint::Angle { a, b, .. } => vec![a, b],
            Constraint::Length { element, .. } => vec![element],
        }
    }

    /// Etiqueta corta para el panel.
    pub fn label(&self) -> &'static str {
        match self {
            Constraint::Coincident { .. } => "Coincidencia",
            Constraint::Parallel { .. } => "Paralela",
            Constraint::Perpendicular { .. } => "Perpendicular",
            Constraint::Angle { .. } => "Ángulo",
            Constraint::Length { .. } => "Longitud",
            Constraint::Symmetric { .. } => "Simetría",
        }
    }
}

/// Estado de una restricción tras resolver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstraintStatus {
    /// Residuo bajo y aporta rango al sistema.
    Satisfied,
    /// Satisfecha pero linealmente dependiente de las demás (no añade rango).
    Redundant,
    /// Residuo alto: incompatible o impedida por el arrastre.
    Violated,
}

/// Parámetros del solver.
#[derive(Debug, Clone, Copy)]
pub struct SolverConfig {
    /// Norma de residuo por debajo de la cual una ecuación se da por cumplida.
    pub tolerance: f64,
    /// Iteraciones máximas de Gauss-Newton.
    pub max_iters: usize,
    /// Amortiguación inicial de Levenberg-Marquardt.
    pub damping: f64,
}

impl Default for SolverConfig {
    fn default() -> Self {
        SolverConfig { tolerance: 1e-9, max_iters: 60, damping: 1e-3 }
    }
}

/// Resultado de resolver: estado por restricción (mismo orden que la entrada)
/// más diagnóstico del solver.
#[derive(Debug, Clone)]
pub struct SolveOutcome {
    pub statuses: Vec<ConstraintStatus>,
    pub iterations: usize,
    pub converged: bool,
    pub residual_norm: f64,
}

/// Mapa de variables: base de cada elemento en el vector de estado (cuatro
/// coordenadas por elemento: `p1x, p1y, p2x, p2y`).
struct VarMap {
    base: HashMap<ElementId, usize>,
    order: Vec<ElementId>,
}

impl VarMap {
    fn build(constraints: &[Constraint]) -> Self {
        let mut base = HashMap::new();
        let mut order = Vec::new();
        for c in constraints {
            for id in c.referenced_elements() {
                // `entry` en vez de `contains_key` + `insert`: una sola
                // busqueda, y el orden de `order` sigue siendo el de primera
                // aparicion, que es lo que fija el indice de cada variable.
                if let std::collections::hash_map::Entry::Vacant(hueco) = base.entry(id) {
                    hueco.insert(order.len() * 4);
                    order.push(id);
                }
            }
        }
        VarMap { base, order }
    }

    fn n_vars(&self) -> usize {
        self.order.len() * 4
    }

    /// Índices `(xi, yi)` del extremo pedido.
    fn point(&self, element: ElementId, end: EndpointRef) -> Option<(usize, usize)> {
        let b = *self.base.get(&element)?;
        let off = match end {
            EndpointRef::P1 => 0,
            EndpointRef::P2 => 2,
        };
        Some((b + off, b + off + 1))
    }
}

fn pt(x: &[f64], map: &VarMap, element: ElementId, end: EndpointRef) -> (f64, f64) {
    match map.point(element, end) {
        Some((xi, yi)) => (x[xi], x[yi]),
        None => (0.0, 0.0),
    }
}

/// Dirección `p2 - p1` de un elemento.
fn dir(x: &[f64], map: &VarMap, element: ElementId) -> (f64, f64) {
    let (p1, p2) = (pt(x, map, element, EndpointRef::P1), pt(x, map, element, EndpointRef::P2));
    (p2.0 - p1.0, p2.1 - p1.1)
}

/// Residuo de una restricción (uno o dos escalares).
fn residual(x: &[f64], map: &VarMap, c: &Constraint) -> Vec<f64> {
    match *c {
        Constraint::Coincident { a, b } => {
            let (pa, pb) = (pt(x, map, a.element, a.end), pt(x, map, b.element, b.end));
            vec![pa.0 - pb.0, pa.1 - pb.1]
        }
        Constraint::Parallel { a, b } => {
            let (da, db) = (dir(x, map, a), dir(x, map, b));
            vec![da.0 * db.1 - da.1 * db.0] // producto cruz
        }
        Constraint::Perpendicular { a, b } => {
            let (da, db) = (dir(x, map, a), dir(x, map, b));
            vec![da.0 * db.0 + da.1 * db.1] // producto punto
        }
        Constraint::Angle { a, b, degrees } => {
            let (da, db) = (dir(x, map, a), dir(x, map, b));
            let theta = degrees.to_radians();
            let cross = da.0 * db.1 - da.1 * db.0;
            let dot = da.0 * db.0 + da.1 * db.1;
            // sin(φ − θ) = 0 (con la escala |da||db|): φ es el ángulo de a a b.
            vec![cross * theta.cos() - dot * theta.sin()]
        }
        Constraint::Length { element, length } => {
            let d = dir(x, map, element);
            vec![(d.0 * d.0 + d.1 * d.1).sqrt() - length]
        }
        Constraint::Symmetric { a, b, axis, position } => {
            let (pa, pb) = (pt(x, map, a.element, a.end), pt(x, map, b.element, b.end));
            match axis {
                GuideAxis::Vertical => vec![pa.0 + pb.0 - 2.0 * position, pa.1 - pb.1],
                GuideAxis::Horizontal => vec![pa.0 - pb.0, pa.1 + pb.1 - 2.0 * position],
            }
        }
    }
}

/// Vector de residuos de todas las restricciones, en orden.
fn residuals(x: &[f64], map: &VarMap, constraints: &[Constraint]) -> DVector<f64> {
    let mut out = Vec::new();
    for c in constraints {
        out.extend(residual(x, map, c));
    }
    DVector::from_vec(out)
}

/// Jacobiano numérico (diferencias centrales) de `m` ecuaciones × `n` variables.
fn jacobian(x: &[f64], map: &VarMap, constraints: &[Constraint], m: usize) -> DMatrix<f64> {
    const H: f64 = 1e-6;
    let n = x.len();
    let mut j = DMatrix::zeros(m, n);
    let mut xp = x.to_vec();
    for col in 0..n {
        let orig = xp[col];
        xp[col] = orig + H;
        let rp = residuals(&xp, map, constraints);
        xp[col] = orig - H;
        let rm = residuals(&xp, map, constraints);
        xp[col] = orig;
        for row in 0..m {
            j[(row, col)] = (rp[row] - rm[row]) / (2.0 * H);
        }
    }
    j
}

/// Rango numérico de una matriz vía SVD (valores singulares por encima de una
/// tolerancia relativa al mayor).
fn rank(j: &DMatrix<f64>, tol: f64) -> usize {
    if j.nrows() == 0 || j.ncols() == 0 {
        return 0;
    }
    let sv = j.clone().svd(false, false).singular_values;
    let smax = sv.iter().cloned().fold(0.0f64, f64::max);
    if smax <= tol {
        return 0;
    }
    sv.iter().filter(|&&s| s > tol * smax.max(1.0)).count()
}

/// Resuelve las restricciones mutando los extremos de los elementos del
/// documento. Los extremos en `pinned` se mantienen FIJOS (el arrastre). No
/// modifica elementos ausentes; una restricción que referencia geometría
/// inexistente quedará `Violated`.
pub fn solve(
    doc: &mut EditorDocument,
    constraints: &[Constraint],
    pinned: &[PointRef],
    config: &SolverConfig,
) -> SolveOutcome {
    let map = VarMap::build(constraints);
    let n = map.n_vars();
    let m: usize = constraints.iter().map(Constraint::rows).sum();

    // Estado inicial desde el documento.
    let mut x = vec![0.0f64; n];
    for &id in &map.order {
        if let Some(e) = doc.element(id) {
            let (p1, p2) = e.kind.endpoints();
            let b = map.base[&id];
            x[b] = p1.0;
            x[b + 1] = p1.1;
            x[b + 2] = p2.0;
            x[b + 3] = p2.1;
        }
    }

    // Variables libres = todas menos las fijadas por el arrastre.
    let mut is_free = vec![true; n];
    for p in pinned {
        if let Some((xi, yi)) = map.point(p.element, p.end) {
            is_free[xi] = false;
            is_free[yi] = false;
        }
    }
    let free: Vec<usize> = (0..n).filter(|&i| is_free[i]).collect();

    let mut lambda = config.damping;
    let mut iterations = 0;
    let mut converged = false;
    if m > 0 && !free.is_empty() {
        let mut r = residuals(&x, &map, constraints);
        for _ in 0..config.max_iters {
            iterations += 1;
            if r.norm() < config.tolerance {
                converged = true;
                break;
            }
            let j = jacobian(&x, &map, constraints, m);
            // Columnas libres.
            let jf = DMatrix::from_fn(m, free.len(), |row, k| j[(row, free[k])]);
            let jtj = jf.transpose() * &jf;
            let g = jf.transpose() * &r;

            // Paso LM con reintentos: aumenta amortiguación si no mejora.
            let mut accepted = false;
            for _ in 0..12 {
                let a = &jtj + DMatrix::identity(free.len(), free.len()) * lambda;
                let Some(delta) = a.clone().lu().solve(&(-&g)) else {
                    lambda *= 4.0;
                    continue;
                };
                let mut x_new = x.clone();
                for (k, &i) in free.iter().enumerate() {
                    x_new[i] += delta[k];
                }
                let r_new = residuals(&x_new, &map, constraints);
                if r_new.norm() < r.norm() {
                    x = x_new;
                    r = r_new;
                    lambda = (lambda * 0.5).max(1e-12);
                    accepted = true;
                    break;
                }
                lambda *= 4.0;
            }
            if !accepted {
                break; // estancado: mínimo local de mínimos cuadrados
            }
        }
        if r.norm() < config.tolerance {
            converged = true;
        }
    }

    // Escritura de vuelta al documento (respeta sanitize/clamp; un elemento que
    // quedara degenerado se deja como estaba — el solver no rompe geometría).
    for &id in &map.order {
        let b = map.base[&id];
        let p1 = (x[b], x[b + 1]);
        let p2 = (x[b + 2], x[b + 3]);
        let _ = doc.set_element_endpoints(id, p1, p2);
    }

    let statuses = classify(&x, &map, constraints, m, config.tolerance);
    let residual_norm = residuals(&x, &map, constraints).norm();
    SolveOutcome { statuses, iterations, converged, residual_norm }
}

/// ¿Se cumple `c` en el documento, tal como está? Sin resolver nada y con tolerancia RELATIVA: al
/// papel las distancias y a la longitud de las líneas los ángulos.
pub fn holds(doc: &EditorDocument, c: &Constraint) -> bool {
    const NEAR: f64 = 1e-7;
    let map = VarMap::build(std::slice::from_ref(c));
    let mut x = Vec::with_capacity(map.n_vars());
    for &id in &map.order {
        let Some(e) = doc.element(id) else { return false };
        let (p1, p2) = e.kind.endpoints();
        x.extend([p1.0, p1.1, p2.0, p2.1]);
    }
    let length = |id| {
        let (dx, dy) = dir(&x, &map, id);
        dx.hypot(dy)
    };
    let scale = match *c {
        Constraint::Parallel { a, b }
        | Constraint::Perpendicular { a, b }
        | Constraint::Angle { a, b, .. } => length(a) * length(b),
        _ => doc.paper_size(),
    };
    residual(&x, &map, c).iter().all(|r| r.abs() <= NEAR * scale)
}

/// Clasifica cada restricción en satisfecha / redundante / violada a partir de
/// la configuración resuelta.
fn classify(
    x: &[f64],
    map: &VarMap,
    constraints: &[Constraint],
    m: usize,
    tol: f64,
) -> Vec<ConstraintStatus> {
    let mut statuses = Vec::with_capacity(constraints.len());
    if m == 0 {
        return statuses;
    }
    const RANK_TOL: f64 = 1e-9;
    let jfull = jacobian(x, map, constraints, m);
    let rank_full = rank(&jfull, RANK_TOL);

    let mut row = 0usize;
    for c in constraints {
        let rows = c.rows();
        let res_norm = residual(x, map, c).iter().map(|v| v * v).sum::<f64>().sqrt();
        let satisfied = res_norm < tol.sqrt().max(1e-6);

        let status = if !satisfied {
            ConstraintStatus::Violated
        } else {
            // ¿Redundante? Rango del Jacobiano SIN las filas de esta
            // restricción: si no cae, sus ecuaciones son dependientes.
            let kept: Vec<usize> = (0..m).filter(|&r| r < row || r >= row + rows).collect();
            let jwithout =
                DMatrix::from_fn(kept.len(), jfull.ncols(), |i, col| jfull[(kept[i], col)]);
            let rank_without = rank(&jwithout, RANK_TOL);
            if rank_without == rank_full {
                ConstraintStatus::Redundant
            } else {
                ConstraintStatus::Satisfied
            }
        };
        statuses.push(status);
        row += rows;
    }
    statuses
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::planar::SegmentAssignment;

    /// Un segmento del test por sus dos extremos.
    type Seg = ((f64, f64), (f64, f64));

    fn doc_with(segs: &[Seg]) -> (EditorDocument, Vec<ElementId>) {
        let mut d = EditorDocument::new(4.0, 8).unwrap();
        let ids = segs
            .iter()
            .map(|(p1, p2)| d.add_crease(*p1, *p2, SegmentAssignment::Mountain).unwrap().unwrap())
            .collect();
        (d, ids)
    }

    fn seg(d: &EditorDocument, id: ElementId) -> ((f64, f64), (f64, f64)) {
        d.element(id).unwrap().kind.endpoints()
    }

    #[test]
    fn length_constraint_reaches_target() {
        let (mut d, ids) = doc_with(&[((1.0, 1.0), (2.0, 1.0))]); // longitud 1
        let cs = [Constraint::Length { element: ids[0], length: 2.0 }];
        // Fija P1: el solver estira P2 hasta longitud 2.
        let out =
            solve(&mut d, &cs, &[PointRef::new(ids[0], EndpointRef::P1)], &SolverConfig::default());
        assert!(out.converged, "debe converger: {out:?}");
        let (p1, p2) = seg(&d, ids[0]);
        assert!((p1.0 - 1.0).abs() < 1e-6 && (p1.1 - 1.0).abs() < 1e-6, "P1 fijo");
        let len = ((p2.0 - p1.0).powi(2) + (p2.1 - p1.1).powi(2)).sqrt();
        assert!((len - 2.0).abs() < 1e-6, "longitud {len}");
        assert_eq!(out.statuses[0], ConstraintStatus::Satisfied);
    }

    #[test]
    fn perpendicular_constraint() {
        // a horizontal fijo; b casi vertical → se endereza a perpendicular.
        let (mut d, ids) = doc_with(&[((0.0, 0.0), (2.0, 0.0)), ((1.0, 0.0), (1.2, 2.0))]);
        let cs = [Constraint::Perpendicular { a: ids[0], b: ids[1] }];
        let pinned = [
            PointRef::new(ids[0], EndpointRef::P1),
            PointRef::new(ids[0], EndpointRef::P2),
            PointRef::new(ids[1], EndpointRef::P1),
        ];
        let out = solve(&mut d, &cs, &pinned, &SolverConfig::default());
        assert!(out.converged, "{out:?}");
        let (a1, a2) = seg(&d, ids[0]);
        let (b1, b2) = seg(&d, ids[1]);
        let da = (a2.0 - a1.0, a2.1 - a1.1);
        let db = (b2.0 - b1.0, b2.1 - b1.1);
        assert!((da.0 * db.0 + da.1 * db.1).abs() < 1e-6, "producto punto no nulo");
    }

    #[test]
    fn parallel_constraint() {
        let (mut d, ids) = doc_with(&[((0.0, 0.0), (2.0, 0.0)), ((0.0, 1.0), (2.0, 1.3))]);
        let cs = [Constraint::Parallel { a: ids[0], b: ids[1] }];
        let pinned = [
            PointRef::new(ids[0], EndpointRef::P1),
            PointRef::new(ids[0], EndpointRef::P2),
            PointRef::new(ids[1], EndpointRef::P1),
        ];
        let out = solve(&mut d, &cs, &pinned, &SolverConfig::default());
        assert!(out.converged, "{out:?}");
        let (a1, a2) = seg(&d, ids[0]);
        let (b1, b2) = seg(&d, ids[1]);
        let cross = (a2.0 - a1.0) * (b2.1 - b1.1) - (a2.1 - a1.1) * (b2.0 - b1.0);
        assert!(cross.abs() < 1e-6, "cruz no nula {cross}");
    }

    #[test]
    fn coincident_constraint_merges_endpoints() {
        let (mut d, ids) = doc_with(&[((0.0, 0.0), (1.0, 1.0)), ((1.2, 0.9), (3.0, 3.0))]);
        let a = PointRef::new(ids[0], EndpointRef::P2);
        let b = PointRef::new(ids[1], EndpointRef::P1);
        let cs = [Constraint::Coincident { a, b }];
        // Fija el extremo de a: b se mueve a él.
        let out = solve(&mut d, &cs, &[a], &SolverConfig::default());
        assert!(out.converged, "{out:?}");
        let (_, a2) = seg(&d, ids[0]);
        let (b1, _) = seg(&d, ids[1]);
        assert!((a2.0 - b1.0).abs() < 1e-6 && (a2.1 - b1.1).abs() < 1e-6, "no coinciden");
        assert!((a2.0 - 1.0).abs() < 1e-6, "a fijo en (1,1)");
    }

    #[test]
    fn symmetric_across_vertical_axis() {
        let (mut d, ids) = doc_with(&[((1.0, 1.0), (1.0, 2.0)), ((3.2, 0.9), (3.0, 2.0))]);
        let a = PointRef::new(ids[0], EndpointRef::P1); // (1,1)
        let b = PointRef::new(ids[1], EndpointRef::P1);
        // Simétricos respecto a x = 2: b debe ir a (3,1).
        let cs = [Constraint::Symmetric { a, b, axis: GuideAxis::Vertical, position: 2.0 }];
        let out = solve(&mut d, &cs, &[a], &SolverConfig::default());
        assert!(out.converged, "{out:?}");
        let (b1, _) = seg(&d, ids[1]);
        assert!((b1.0 - 3.0).abs() < 1e-6 && (b1.1 - 1.0).abs() < 1e-6, "b={b1:?}");
    }

    #[test]
    fn angle_constraint_reaches_target() {
        // a horizontal fijo; b se lleva a 45° respecto de a.
        let (mut d, ids) = doc_with(&[((0.0, 0.0), (2.0, 0.0)), ((1.0, 1.0), (2.0, 1.2))]);
        let cs = [Constraint::Angle { a: ids[0], b: ids[1], degrees: 45.0 }];
        let pinned = [
            PointRef::new(ids[0], EndpointRef::P1),
            PointRef::new(ids[0], EndpointRef::P2),
            PointRef::new(ids[1], EndpointRef::P1),
        ];
        let out = solve(&mut d, &cs, &pinned, &SolverConfig::default());
        assert!(out.converged, "{out:?}");
        let (a1, a2) = seg(&d, ids[0]);
        let (b1, b2) = seg(&d, ids[1]);
        let da = (a2.0 - a1.0, a2.1 - a1.1);
        let db = (b2.0 - b1.0, b2.1 - b1.1);
        let phi = (da.0 * db.1 - da.1 * db.0).atan2(da.0 * db.0 + da.1 * db.1).to_degrees();
        assert!((phi - 45.0).abs() < 1e-4, "ángulo resultante {phi}");
    }

    #[test]
    fn redundant_constraint_is_flagged() {
        // Dos restricciones de paralelismo IDÉNTICAS: la segunda es redundante.
        let (mut d, ids) = doc_with(&[((0.0, 0.0), (2.0, 0.0)), ((0.0, 1.0), (2.0, 1.0))]);
        let cs = [
            Constraint::Parallel { a: ids[0], b: ids[1] },
            Constraint::Parallel { a: ids[0], b: ids[1] },
        ];
        let out = solve(&mut d, &cs, &[], &SolverConfig::default());
        // Ya son paralelas: ambas satisfechas, y al ser idénticas son
        // mutuamente redundantes (ninguna añade rango sobre la otra).
        assert_eq!(out.statuses[0], ConstraintStatus::Redundant);
        assert_eq!(out.statuses[1], ConstraintStatus::Redundant);
    }

    #[test]
    fn violated_when_pinning_prevents_solution() {
        // Longitud 5 pero AMBOS extremos fijos a longitud 1 → imposible.
        let (mut d, ids) = doc_with(&[((1.0, 1.0), (2.0, 1.0))]);
        let cs = [Constraint::Length { element: ids[0], length: 5.0 }];
        let pinned =
            [PointRef::new(ids[0], EndpointRef::P1), PointRef::new(ids[0], EndpointRef::P2)];
        let out = solve(&mut d, &cs, &pinned, &SolverConfig::default());
        assert!(!out.converged);
        assert_eq!(out.statuses[0], ConstraintStatus::Violated);
    }
}
