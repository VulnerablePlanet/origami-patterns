//! Tablas locales por vértice: las tuplas permitidas sobre sus pliegues según el dominio.
//!
//! Para cada vértice (interior y de BORDE) con algún pliegue que participa, se enumeran las
//! tuplas del producto de los dominios locales (monte, valle, «sin plegar») y se guardan las
//! que pliegan plano por separado: en el interior con [`assignment_foldable`] sobre la
//! estrella REDUCIDA (los sectores a ambos lados de un pliegue sin plegar se funden), y en el
//! borde con el predicado 1D abierto [`border_assignment_foldable`]. Todo sin plegar es papel
//! liso: siempre permitido.
//!
//! Una sola tolerancia angular, [`LOCAL_ANGLE_TOLERANCE`], para todo lo local.

use std::collections::HashMap;

use crate::assignment::domain::{CreaseDomain, FoldDomain, MvDomain};
use crate::cp::{CreaseId, CreasePattern, VertexId};
use crate::flat_fold::{
    assignment_foldable, assignment_star, border_assignment_foldable, border_assignment_star,
    kawasaki_residual, FlatFoldViolationKind,
};

/// Tolerancia angular ÚNICA de las tablas locales (radianes): igualdad de sectores, Kawasaki,
/// BLB y crimps, en el interior y en el borde. Es LA MISMA constante de `diagnose_flat`
/// (se reexporta, no se copia): si divergieran, el SAT aceptaría vértices que el diagnóstico
/// rechaza. No la 0,1° del lote 0.
pub use crate::flat_diagnosis::LOCAL_ANGLE_TOLERANCE;

/// Tope del GRADO EFECTIVO de un vértice: sus pliegues con más de un valor local posible
/// (M/V libre o «sin plegar»). La enumeración cuesta hasta `3^grado` tuplas; por encima del
/// tope el vértice queda [`LocalVerdict::Unchecked`] (sin restricción local: decide el global,
/// y se informa). Los pliegues fijados (`MvReal`) no cuentan: no multiplican nada.
pub const MAX_TERNARY_DEGREE: usize = 10;

/// Dónde está el vértice: el teorema que decide cada tupla es distinto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VertexKind {
    /// Cono completo de 2π: Kawasaki + BLB + crimp.
    Interior,
    /// Abanico abierto entre los dos bordes del papel: crimps + dobleces de extremo (1D).
    Border,
}

/// Una tupla permitida. El bit `i` se refiere a la posición `i` de [`VertexTable::creases`]:
/// `folded` = pliega, `mountain` = es montaña (solo con `folded`; 0 en las demás posiciones).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LocalTuple {
    pub folded: u32,
    pub mountain: u32,
}

/// Por qué un vértice no admite ninguna tupla. Lo explica la GEOMETRÍA si ninguna elección de
/// qué se pliega lo arregla; si no, la M/V fijada.
#[derive(Debug, Clone, PartialEq)]
pub enum EmptyReason {
    /// Toda elección de pliegues deja grado impar (interior). `degree` = pliegues que pueden
    /// plegar.
    OddDegree { degree: usize },
    /// Toda elección de grado par incumple Kawasaki (interior). `residual` = el menor
    /// `|Σ(−1)^i α_i|` entre ellas, en radianes.
    Kawasaki { residual: f64 },
    /// La geometría admite alguna elección, pero las M/V fijadas (`MvReal`) no pliegan; en el
    /// borde es el único motivo posible (sin M/V fijada, un abanico abierto siempre pliega).
    Assignment,
}

/// Lo que se sabe localmente de un vértice.
#[derive(Debug, Clone, PartialEq)]
pub enum LocalVerdict {
    /// Las tuplas permitidas (al menos una), en orden de enumeración.
    Table(Vec<LocalTuple>),
    /// Grado efectivo por encima de [`MAX_TERNARY_DEGREE`]: no se enumera.
    Unchecked { degree: usize },
    /// Ninguna tupla del dominio pliega plano.
    Empty(EmptyReason),
    /// La estrella no se puede modelar (geometría degenerada, borde en un interior, pellizco).
    Unmodellable(FlatFoldViolationKind),
}

/// La tabla de un vértice.
#[derive(Debug, Clone, PartialEq)]
pub struct VertexTable {
    pub vertex: VertexId,
    pub kind: VertexKind,
    /// Los pliegues M/V de la estrella en orden polar (los `Flat` del patrón no cuentan).
    pub creases: Vec<CreaseId>,
    pub verdict: LocalVerdict,
}

/// Las tablas de todos los vértices con algún pliegue que participa, en orden de vértice.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalTables {
    pub vertices: Vec<VertexTable>,
}

impl LocalTables {
    /// Vértices sin ninguna tupla, con su motivo: los `NotFlat` del informe.
    pub fn not_flat(&self) -> impl Iterator<Item = (VertexId, &EmptyReason)> + '_ {
        self.vertices.iter().filter_map(|t| match &t.verdict {
            LocalVerdict::Empty(reason) => Some((t.vertex, reason)),
            _ => None,
        })
    }

    /// Vértices sin comprobar (grado efectivo por encima del tope).
    pub fn unchecked(&self) -> usize {
        self.vertices.iter().filter(|t| matches!(t.verdict, LocalVerdict::Unchecked { .. })).count()
    }
}

/// Entrada mal formada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableError {
    /// `domains` no va en paralelo a `cp.creases`.
    LengthMismatch { creases: usize, domains: usize },
}

/// Valores locales posibles de una posición de la estrella (bits).
const U: u8 = 1;
const M: u8 = 2;
const V: u8 = 4;

/// Valores locales de un pliegue: `None` (no participa) = solo «sin plegar».
fn local_values(domain: Option<CreaseDomain>, drawn_mountain: bool) -> u8 {
    let Some(d) = domain else {
        return U;
    };
    let mv = match d.mv {
        MvDomain::Drawn if drawn_mountain => M,
        MvDomain::Drawn => V,
        MvDomain::Free | MvDomain::Parity(_) => M | V,
    };
    match d.fold {
        FoldDomain::Always => mv,
        FoldDomain::Optional => mv | U,
    }
}

/// Parámetros de la construcción.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableParams {
    /// Reutilizar la tabla de un vértice con la MISMA huella (ver [`Fingerprint`]). No cambia
    /// la salida: solo ahorra enumeraciones en patrones regulares.
    pub cache: bool,
}

impl Default for TableParams {
    fn default() -> Self {
        TableParams { cache: true }
    }
}

/// Cifras de la construcción (fuera de [`LocalTables`]: la salida no depende de la caché).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TableStats {
    /// Vértices cuya tabla salió de la caché.
    pub cache_hits: u64,
    /// Vértices enumerados (o descartados por el tope de grado).
    pub enumerated: u64,
}

/// Huella de un vértice: todo lo que decide su veredicto local. Los sectores van por sus BITS
/// (igualdad exacta, nunca aproximada: dos huellas iguales dan por fuerza la misma tabla) y en
/// el orden polar de la estrella; los valores locales ya llevan la M/V dibujada de los fijados.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Fingerprint {
    kind: VertexKind,
    sectors: Vec<u64>,
    values: Vec<u8>,
}

/// Todas las tablas de una vez, con la caché por huella.
pub fn build_tables(
    cp: &CreasePattern,
    domains: &[Option<CreaseDomain>],
) -> Result<LocalTables, TableError> {
    build_tables_with(cp, domains, TableParams::default()).map(|(t, _)| t)
}

/// Todas las tablas de una vez, con parámetros y cifras: [`TableJob`] con `step(u64::MAX)`.
pub fn build_tables_with(
    cp: &CreasePattern,
    domains: &[Option<CreaseDomain>],
    params: TableParams,
) -> Result<(LocalTables, TableStats), TableError> {
    let mut job = TableJob::new(cp, domains, params)?;
    while job.step(u64::MAX) != TableStatus::Done {}
    let stats = job.stats();
    Ok((job.into_tables().unwrap_or(LocalTables { vertices: Vec::new() }), stats))
}

/// Estado de [`TableJob::step`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableStatus {
    /// Quedan vértices: `done` de `total` (= vértices del patrón) ya procesados.
    Running { done: u64, total: u64 },
    /// Terminado: las tablas están en [`TableJob::into_tables`].
    Done,
}

/// La construcción de las tablas como máquina de estados reanudable: UN vértice por unidad
/// (también los que no tienen tabla). MEDIDO en el lote 0: construir las tablas del dragón de
/// golpe cuesta 25–30 ms en wasm, más de un fotograma; troceada, cada `step(1)` es un vértice.
/// El resultado no depende del troceo: los vértices se procesan siempre en orden y la caché
/// solo evita repetir enumeraciones.
pub struct TableJob {
    cp: CreasePattern,
    domains: Vec<Option<CreaseDomain>>,
    cache: Option<HashMap<Fingerprint, LocalVerdict>>,
    stats: TableStats,
    next: VertexId,
    vertices: Vec<VertexTable>,
}

impl TableJob {
    /// `domains` va en paralelo a `cp.creases` (`None` = el pliegue no participa).
    pub fn new(
        cp: &CreasePattern,
        domains: &[Option<CreaseDomain>],
        params: TableParams,
    ) -> Result<TableJob, TableError> {
        if domains.len() != cp.creases.len() {
            return Err(TableError::LengthMismatch {
                creases: cp.creases.len(),
                domains: domains.len(),
            });
        }
        Ok(TableJob {
            cp: cp.clone(),
            domains: domains.to_vec(),
            cache: params.cache.then(HashMap::new),
            stats: TableStats::default(),
            next: 0,
            vertices: Vec::new(),
        })
    }

    /// Procesa hasta `max_units` vértices (mínimo 1).
    pub fn step(&mut self, max_units: u64) -> TableStatus {
        let total = self.cp.vertices.len();
        let mut budget = max_units.max(1);
        while budget > 0 && self.next < total {
            if let Some(t) =
                vertex_table(&self.cp, &self.domains, self.next, &mut self.cache, &mut self.stats)
            {
                self.vertices.push(t);
            }
            self.next += 1;
            budget -= 1;
        }
        if self.next < total {
            TableStatus::Running { done: self.next as u64, total: total as u64 }
        } else {
            TableStatus::Done
        }
    }

    /// Vértices ya procesados.
    pub fn done(&self) -> u64 {
        self.next as u64
    }

    /// Cifras hasta ahora.
    pub fn stats(&self) -> TableStats {
        self.stats
    }

    /// Las tablas, solo si terminó.
    pub fn into_tables(self) -> Option<LocalTables> {
        (self.next >= self.cp.vertices.len()).then_some(LocalTables { vertices: self.vertices })
    }
}

/// Tabla de un vértice; `None` si ninguno de sus pliegues participa.
fn vertex_table(
    cp: &CreasePattern,
    domains: &[Option<CreaseDomain>],
    vertex: VertexId,
    cache: &mut Option<HashMap<Fingerprint, LocalVerdict>>,
    stats: &mut TableStats,
) -> Option<VertexTable> {
    let kind =
        if cp.vertices[vertex].is_boundary { VertexKind::Border } else { VertexKind::Interior };
    let star = match kind {
        VertexKind::Interior => assignment_star(cp, vertex),
        VertexKind::Border => border_assignment_star(cp, vertex),
    };
    let (ids, mountain, sectors) = match star {
        Ok(s) => s,
        Err(e) => {
            let participa = cp
                .creases
                .iter()
                .enumerate()
                .any(|(i, c)| (c.v0 == vertex || c.v1 == vertex) && domains[i].is_some());
            return participa.then(|| VertexTable {
                vertex,
                kind,
                creases: Vec::new(),
                verdict: LocalVerdict::Unmodellable(e),
            });
        }
    };
    if ids.iter().all(|&c| domains[c].is_none()) {
        return None;
    }
    let values: Vec<u8> =
        ids.iter().zip(&mountain).map(|(&c, &m)| local_values(domains[c], m)).collect();
    let verdict = match cache {
        Some(cache) => {
            let key = Fingerprint {
                kind,
                sectors: sectors.iter().map(|s| s.to_bits()).collect(),
                values: values.clone(),
            };
            if let Some(v) = cache.get(&key) {
                stats.cache_hits += 1;
                v.clone()
            } else {
                stats.enumerated += 1;
                let v = enumerate(kind, &sectors, &values);
                cache.insert(key, v.clone());
                v
            }
        }
        None => {
            stats.enumerated += 1;
            enumerate(kind, &sectors, &values)
        }
    };
    Some(VertexTable { vertex, kind, creases: ids, verdict })
}

/// Enumera el producto de los valores locales y se queda con las tuplas que pliegan.
fn enumerate(kind: VertexKind, sectors: &[f64], values: &[u8]) -> LocalVerdict {
    let degree = values.iter().filter(|v| v.count_ones() > 1).count();
    if degree > MAX_TERNARY_DEGREE {
        return LocalVerdict::Unchecked { degree };
    }
    let opciones: Vec<Vec<u8>> =
        values.iter().map(|&v| [U, M, V].into_iter().filter(|b| v & b != 0).collect()).collect();
    let mut indice = vec![0usize; values.len()];
    let mut allowed = Vec::new();
    let mut motivo = Motivo::default();
    loop {
        let mut tuple = LocalTuple { folded: 0, mountain: 0 };
        for (p, (&i, o)) in indice.iter().zip(&opciones).enumerate() {
            match o[i] {
                M => {
                    tuple.folded |= 1 << p;
                    tuple.mountain |= 1 << p;
                }
                V => tuple.folded |= 1 << p,
                _ => {}
            }
        }
        if tuple_foldable(kind, sectors, tuple, &mut motivo) {
            allowed.push(tuple);
        }
        // Siguiente tupla (base mixta).
        let mut p = 0;
        loop {
            if p == indice.len() {
                return if allowed.is_empty() {
                    LocalVerdict::Empty(motivo.reason(kind))
                } else {
                    LocalVerdict::Table(allowed)
                };
            }
            indice[p] += 1;
            if indice[p] < opciones[p].len() {
                break;
            }
            indice[p] = 0;
            p += 1;
        }
    }
}

/// Lo que la enumeración ve de la geometría, para explicar una tabla vacía.
#[derive(Default)]
struct Motivo {
    /// Pliegues de la elección más grande vista.
    max_folded: usize,
    /// Alguna elección de grado par.
    even: bool,
    /// Alguna elección de grado par que cumple Kawasaki.
    kawasaki_ok: bool,
    /// El menor residuo de Kawasaki entre las de grado par.
    min_residual: f64,
}

impl Motivo {
    fn reason(&self, kind: VertexKind) -> EmptyReason {
        match kind {
            VertexKind::Border => EmptyReason::Assignment,
            VertexKind::Interior if !self.even => {
                EmptyReason::OddDegree { degree: self.max_folded }
            }
            VertexKind::Interior if !self.kawasaki_ok => {
                EmptyReason::Kawasaki { residual: self.min_residual }
            }
            VertexKind::Interior => EmptyReason::Assignment,
        }
    }
}

/// ¿Pliega la estrella reducida a los pliegues de `tuple`? Anota en `motivo` lo que la
/// geometría dice de esa elección de pliegues.
fn tuple_foldable(
    kind: VertexKind,
    sectors: &[f64],
    tuple: LocalTuple,
    motivo: &mut Motivo,
) -> bool {
    if tuple.folded == 0 {
        return true;
    }
    let (reduced, mask) = reduce(kind, sectors, tuple);
    match kind {
        VertexKind::Interior => {
            motivo.max_folded = motivo.max_folded.max(reduced.len());
            if reduced.len().is_multiple_of(2) {
                let residual = kawasaki_residual(&reduced);
                motivo.min_residual =
                    if motivo.even { motivo.min_residual.min(residual) } else { residual };
                motivo.even = true;
                motivo.kawasaki_ok |= residual <= LOCAL_ANGLE_TOLERANCE;
            }
            assignment_foldable(&reduced, mask, LOCAL_ANGLE_TOLERANCE)
        }
        VertexKind::Border => border_assignment_foldable(&reduced, mask, LOCAL_ANGLE_TOLERANCE),
    }
}

/// Estrella reducida: los sectores contiguos separados por pliegues sin plegar se suman, y la
/// máscara de montañas se reindexa sobre los pliegues que quedan. Interior: `sectors[i]` va del
/// pliegue `i` al `i+1` (cíclico). Borde: `sectors.len() == d + 1` y el pliegue `i` separa
/// `sectors[i]` de `sectors[i+1]`.
fn reduce(kind: VertexKind, sectors: &[f64], tuple: LocalTuple) -> (Vec<f64>, u32) {
    let d = match kind {
        VertexKind::Interior => sectors.len(),
        VertexKind::Border => sectors.len() - 1,
    };
    let plegados: Vec<usize> = (0..d).filter(|&p| tuple.folded & (1 << p) != 0).collect();
    let mask = plegados
        .iter()
        .enumerate()
        .filter(|(_, &p)| tuple.mountain & (1 << p) != 0)
        .map(|(j, _)| 1u32 << j)
        .sum();
    let reduced = match kind {
        VertexKind::Interior => {
            let n = plegados.len();
            (0..n)
                .map(|j| {
                    let (a, b) = (plegados[j], plegados[(j + 1) % n]);
                    let mut s = 0.0;
                    let mut k = a;
                    loop {
                        s += sectors[k];
                        k = (k + 1) % d;
                        if k == b {
                            break s;
                        }
                    }
                })
                .collect()
        }
        VertexKind::Border => {
            let mut cortes = vec![0];
            cortes.extend(plegados.iter().map(|&p| p + 1));
            cortes.push(d + 1);
            cortes.windows(2).map(|w| sectors[w[0]..w[1]].iter().sum()).collect()
        }
    };
    (reduced, mask)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::assignment::domain::{crease_domain, CreaseDomain};
    use crate::assignment::role::CreaseRole;
    use crate::cp::{Crease, CreaseAssignment, CreasePattern, Vertex};
    use crate::flat_fold::{
        assignment_foldable, assignment_star, border_assignment_foldable, border_assignment_star,
    };
    use nalgebra::Point2;
    use std::f64::consts::PI;

    fn arista(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
        Crease { v0, v1, assignment, target_fold_angle: 0.0 }
    }

    /// Vértice interior 0 en el origen con un pliegue (valle dibujado) por cada sector: el
    /// pliegue `k` sale con el ángulo acumulado de `sectores[..k]`. El anillo exterior es borde.
    pub(crate) fn vertice_interior(sectores: &[f64]) -> CreasePattern {
        let mut vertices = vec![Vertex { position: Point2::new(0.0, 0.0), is_boundary: false }];
        let mut creases = Vec::new();
        let mut a: f64 = 0.0;
        for (k, s) in sectores.iter().enumerate() {
            vertices.push(Vertex { position: Point2::new(a.cos(), a.sin()), is_boundary: true });
            creases.push(arista(0, k + 1, CreaseAssignment::Valley));
            a += s;
        }
        let n = sectores.len();
        for k in 0..n {
            creases.push(arista(k + 1, (k + 1) % n + 1, CreaseAssignment::Border));
        }
        CreasePattern { vertices, creases, faces: Vec::new() }
    }

    /// Dominios con el mismo rol para todos los pliegues; los bordes, fuera.
    pub(crate) fn dominios(cp: &CreasePattern, rol: CreaseRole) -> Vec<Option<CreaseDomain>> {
        cp.creases
            .iter()
            .map(|c| if c.assignment.is_fold() { crease_domain(rol, false) } else { None })
            .collect()
    }

    pub(crate) fn del_vertice(t: &LocalTables, v: usize) -> &VertexTable {
        t.vertices.iter().find(|x| x.vertex == v).expect("vertice con tabla")
    }

    pub(crate) fn permitida(vt: &VertexTable, folded: u32, mountain: u32) -> bool {
        match &vt.verdict {
            LocalVerdict::Table(t) => t.contains(&LocalTuple { folded, mountain }),
            LocalVerdict::Empty(_) => false,
            otro => panic!("sin tabla: {otro:?}"),
        }
    }

    fn casos() -> Vec<(&'static str, Vec<f64>)> {
        let beta = 62.0_f64.to_radians();
        vec![
            ("miura", vec![beta, beta, PI - beta, PI - beta]),
            ("generico4", vec![0.8, 1.2, PI - 0.8, PI - 1.2]),
            ("waterbomb", vec![PI / 4.0; 8]),
            ("kawasaki_roto", vec![1.0, 1.0, 1.0, 2.0 * PI - 3.0]),
            ("generico6", vec![0.5, 0.7, 1.1, 0.9, 1.3, 2.0 * PI - 0.5 - 0.7 - 1.1 - 0.9 - 1.3]),
        ]
    }

    #[test]
    fn tabla_interior_igual_assignment_foldable() {
        // Binario (crestas): cada máscara está en la tabla si y solo si el oráculo la acepta.
        for (nombre, sectores) in casos() {
            let cp = vertice_interior(&sectores);
            let t = build_tables(&cp, &dominios(&cp, CreaseRole::Ridge)).expect("tablas");
            let vt = del_vertice(&t, 0);
            assert_eq!(vt.kind, VertexKind::Interior);
            let (ids, _, star) = assignment_star(&cp, 0).expect("estrella");
            assert_eq!(vt.creases, ids, "{nombre}");
            let d = ids.len();
            let todos = (1u32 << d) - 1;
            for m in 0..(1u32 << d) {
                assert_eq!(
                    permitida(vt, todos, m),
                    assignment_foldable(&star, m, LOCAL_ANGLE_TOLERANCE),
                    "{nombre} mascara {m:b}"
                );
            }
        }
        // Ternario (bisagras): una tupla con pliegues sin plegar es la del patrón con esos
        // pliegues `Flat`, leída por el camino del validador (`assignment_star`).
        for (nombre, sectores) in casos() {
            let cp = vertice_interior(&sectores);
            let t = build_tables(&cp, &dominios(&cp, CreaseRole::Hinge)).expect("tablas");
            let vt = del_vertice(&t, 0);
            let d = sectores.len();
            let mut permitidas = 0;
            for folded in 0..(1u32 << d) {
                for m in 0..(1u32 << d) {
                    if m & !folded != 0 {
                        continue;
                    }
                    // Los bits van por posición de la estrella (orden polar), no por índice.
                    let mut cp2 = cp.clone();
                    for (k, &c) in vt.creases.iter().enumerate() {
                        cp2.creases[c].assignment = if folded & (1 << k) == 0 {
                            CreaseAssignment::Flat
                        } else if m & (1 << k) != 0 {
                            CreaseAssignment::Mountain
                        } else {
                            CreaseAssignment::Valley
                        };
                    }
                    let (_, montes, star) = assignment_star(&cp2, 0).expect("estrella");
                    let mascara =
                        montes.iter().enumerate().filter(|(_, &b)| b).map(|(i, _)| 1 << i).sum();
                    let esperada =
                        folded == 0 || assignment_foldable(&star, mascara, LOCAL_ANGLE_TOLERANCE);
                    assert_eq!(permitida(vt, folded, m), esperada, "{nombre} {folded:b} {m:b}");
                    permitidas += usize::from(esperada);
                }
            }
            assert!(permitidas >= 1, "{nombre}: al menos todo sin plegar");
        }
    }

    #[test]
    fn tolerancia_unica_local() {
        assert_eq!(LOCAL_ANGLE_TOLERANCE, 1e-6);
        // Interior: residuo de Kawasaki por debajo y por encima de la tolerancia.
        let grado4 = |r: f64| vec![0.8, 1.2, PI - 0.8 + r / 2.0, PI - 1.2 - r / 2.0];
        let dentro = vertice_interior(&grado4(5e-7));
        let t = build_tables(&dentro, &dominios(&dentro, CreaseRole::Ridge)).expect("tablas");
        assert!(matches!(del_vertice(&t, 0).verdict, LocalVerdict::Table(_)), "5e-7 pasa");
        let fuera = vertice_interior(&grado4(5e-6));
        let t = build_tables(&fuera, &dominios(&fuera, CreaseRole::Ridge)).expect("tablas");
        assert!(matches!(del_vertice(&t, 0).verdict, LocalVerdict::Empty(_)), "5e-6 no pasa");
        // Borde: la MISMA tolerancia decide si un extremo «no es mayor» que su vecino. Dos valles
        // con sectores [1+e, 1, 1+e]: solo pliega doblando un extremo, y eso exige 1+e <= 1+tol.
        for (e, pliega) in [(5e-7, true), (5e-6, false)] {
            let cp = abanico_de_borde(&[1.0 + e, 1.0, 1.0 + e]);
            let t = build_tables(&cp, &dominios(&cp, CreaseRole::Ridge)).expect("tablas");
            let vt = del_vertice(&t, 0);
            assert_eq!(vt.kind, VertexKind::Border);
            assert_eq!(permitida(vt, 0b11, 0b00), pliega, "e = {e}");
        }
    }

    /// Vértice de BORDE 0 en el origen: bordes a lo largo del eje x positivo y del rayo con el
    /// ángulo total, y un pliegue (valle dibujado) entre cada par de sectores consecutivos.
    fn abanico_de_borde(sectores: &[f64]) -> CreasePattern {
        let mut vertices = vec![Vertex { position: Point2::new(0.0, 0.0), is_boundary: true }];
        let mut creases = Vec::new();
        let mut a: f64 = 0.0;
        let n = sectores.len();
        for k in 0..=n {
            vertices.push(Vertex { position: Point2::new(a.cos(), a.sin()), is_boundary: true });
            let tipo =
                if k == 0 || k == n { CreaseAssignment::Border } else { CreaseAssignment::Valley };
            creases.push(arista(0, k + 1, tipo));
            a += sectores.get(k).copied().unwrap_or(0.0);
        }
        for k in 1..=n {
            creases.push(arista(k, k + 1, CreaseAssignment::Border));
        }
        CreasePattern { vertices, creases, faces: Vec::new() }
    }

    #[test]
    fn tabla_de_borde_igual_predicado() {
        // Bisagras en un abanico de borde: cada tupla es la del patrón con los pliegues sin
        // plegar `Flat`, leída por `border_assignment_star`. (Con sectores iguales todo pliega.)
        let mut prohibidas = 0;
        for sectores in
            [vec![0.4, 0.9, 0.3, 0.3, 1.2], vec![0.5, 0.5, 0.5, 0.5], vec![1.0, 0.2, 0.7]]
        {
            let cp = abanico_de_borde(&sectores);
            let t = build_tables(&cp, &dominios(&cp, CreaseRole::Hinge)).expect("tablas");
            let vt = del_vertice(&t, 0);
            assert_eq!(vt.kind, VertexKind::Border);
            let d = vt.creases.len();
            assert_eq!(d, sectores.len() - 1);
            for folded in 0..(1u32 << d) {
                for m in (0..(1u32 << d)).filter(|m| m & !folded == 0) {
                    let mut cp2 = cp.clone();
                    for (k, &c) in vt.creases.iter().enumerate() {
                        cp2.creases[c].assignment = if folded & (1 << k) == 0 {
                            CreaseAssignment::Flat
                        } else if m & (1 << k) != 0 {
                            CreaseAssignment::Mountain
                        } else {
                            CreaseAssignment::Valley
                        };
                    }
                    let (_, montes, star) = border_assignment_star(&cp2, 0).expect("estrella");
                    let mascara =
                        montes.iter().enumerate().filter(|(_, &b)| b).map(|(i, _)| 1 << i).sum();
                    let esperada = folded == 0
                        || border_assignment_foldable(&star, mascara, LOCAL_ANGLE_TOLERANCE);
                    assert_eq!(permitida(vt, folded, m), esperada, "{sectores:?} {folded:b} {m:b}");
                    prohibidas += usize::from(!esperada);
                }
            }
        }
        assert!(prohibidas > 0, "el test no es vacio");
    }

    /// `n` sectores distintos que suman 2π (Kawasaki da igual aquí).
    fn sectores_genericos(n: usize) -> Vec<f64> {
        let pesos: Vec<f64> = (0..n).map(|i| 1.0 + 0.1 * i as f64).collect();
        let total: f64 = pesos.iter().sum();
        pesos.iter().map(|p| p / total * 2.0 * PI).collect()
    }

    #[test]
    fn grado_ternario_sobre_10_es_unchecked() {
        assert_eq!(MAX_TERNARY_DEGREE, 10);
        // 12 crestas: grado efectivo 12 > 10 -> sin restricción local, contado.
        let cp = vertice_interior(&[PI / 6.0; 12]);
        let t = build_tables(&cp, &dominios(&cp, CreaseRole::Ridge)).expect("tablas");
        assert_eq!(del_vertice(&t, 0).verdict, LocalVerdict::Unchecked { degree: 12 });
        assert_eq!(t.unchecked(), 1);
        // 11 bisagras (ternario): también.
        let cp = vertice_interior(&sectores_genericos(11));
        let t = build_tables(&cp, &dominios(&cp, CreaseRole::Hinge)).expect("tablas");
        assert_eq!(del_vertice(&t, 0).verdict, LocalVerdict::Unchecked { degree: 11 });
        assert_eq!(t.unchecked(), 1);
        // 12 M/V reales: fijados, grado efectivo 0 -> se comprueba (una sola tupla posible).
        let cp = vertice_interior(&[PI / 6.0; 12]);
        let t = build_tables(&cp, &dominios(&cp, CreaseRole::MvReal)).expect("tablas");
        assert!(matches!(del_vertice(&t, 0).verdict, LocalVerdict::Empty(_)), "12 valles no");
        assert_eq!(t.unchecked(), 0);
        // 10 crestas: justo en el tope -> tabla.
        let cp = vertice_interior(&[PI / 5.0; 10]);
        let t = build_tables(&cp, &dominios(&cp, CreaseRole::Ridge)).expect("tablas");
        assert!(matches!(del_vertice(&t, 0).verdict, LocalVerdict::Table(_)));
        assert_eq!(t.unchecked(), 0);
    }

    #[test]
    fn tabla_vacia_reporta_impar_y_kawasaki() {
        // Grado impar: ninguna elección pliega.
        let impar = vertice_interior(&sectores_genericos(5));
        let t = build_tables(&impar, &dominios(&impar, CreaseRole::Ridge)).expect("tablas");
        assert_eq!(
            del_vertice(&t, 0).verdict,
            LocalVerdict::Empty(EmptyReason::OddDegree { degree: 5 })
        );
        // Kawasaki roto: el motivo lleva el residuo |Σ(-1)^i α_i| = |4 - 2π|.
        let roto = vertice_interior(&[1.0, 1.0, 1.0, 2.0 * PI - 3.0]);
        let t = build_tables(&roto, &dominios(&roto, CreaseRole::Ridge)).expect("tablas");
        match &del_vertice(&t, 0).verdict {
            LocalVerdict::Empty(EmptyReason::Kawasaki { residual }) => {
                assert!((residual - (2.0 * PI - 4.0)).abs() < 1e-12, "{residual}")
            }
            otro => panic!("debia ser Kawasaki: {otro:?}"),
        }
        let motivos: Vec<_> = t.not_flat().collect();
        assert_eq!(motivos.len(), 1);
        assert_eq!(motivos[0].0, 0);
        // Geometría buena pero M/V real fijada que no pliega (Miura todo valles).
        let beta = 62.0_f64.to_radians();
        let miura = vertice_interior(&[beta, beta, PI - beta, PI - beta]);
        let t = build_tables(&miura, &dominios(&miura, CreaseRole::MvReal)).expect("tablas");
        assert_eq!(del_vertice(&t, 0).verdict, LocalVerdict::Empty(EmptyReason::Assignment));
        // Borde con M/V real que no pliega: dos valles con el segmento corto en medio.
        let borde = abanico_de_borde(&[1.0, 0.2, 0.7]);
        let t = build_tables(&borde, &dominios(&borde, CreaseRole::MvReal)).expect("tablas");
        assert_eq!(del_vertice(&t, 0).verdict, LocalVerdict::Empty(EmptyReason::Assignment));
        // Una bisagra que, sin plegar, deja un grado 4 con Kawasaki: NO está vacía.
        let mut sectores = vec![0.8, 1.2, PI - 0.8];
        sectores.extend([(PI - 1.2) / 2.0; 2]);
        let cp = vertice_interior(&sectores);
        let mut doms = dominios(&cp, CreaseRole::Ridge);
        doms[4] = crease_domain(CreaseRole::Hinge, false);
        let t = build_tables(&cp, &doms).expect("tablas");
        let vt = del_vertice(&t, 0);
        let pos = vt.creases.iter().position(|&c| c == 4).expect("la bisagra");
        match &vt.verdict {
            LocalVerdict::Table(tuplas) => {
                assert!(tuplas.iter().all(|x| x.folded & (1 << pos) == 0), "la bisagra sin plegar")
            }
            otro => panic!("debia tener tabla: {otro:?}"),
        }
        assert_eq!(t.not_flat().count(), 0);
    }

    const MIURA_3X3: &str = include_str!("../../tests/fixtures/miura_3x3.json");

    /// Rejilla n×n del cuadrado [0,n]², pliegues valle interiores y borde alrededor.
    fn rejilla(n: usize) -> CreasePattern {
        let id = |i: usize, j: usize| j * (n + 1) + i;
        let mut vertices = Vec::new();
        for j in 0..=n {
            for i in 0..=n {
                let borde = i == 0 || j == 0 || i == n || j == n;
                vertices
                    .push(Vertex { position: Point2::new(i as f64, j as f64), is_boundary: borde });
            }
        }
        let mut creases = Vec::new();
        for j in 0..=n {
            for i in 0..n {
                let tipo = if j == 0 || j == n {
                    CreaseAssignment::Border
                } else {
                    CreaseAssignment::Valley
                };
                creases.push(arista(id(i, j), id(i + 1, j), tipo));
                let tipo = if j == 0 || j == n {
                    CreaseAssignment::Border
                } else {
                    CreaseAssignment::Valley
                };
                creases.push(arista(id(j, i), id(j, i + 1), tipo));
            }
        }
        CreasePattern { vertices, creases, faces: Vec::new() }
    }

    /// Dos patrones lado a lado en uno (el segundo desplazado 10 en x).
    fn juntar(a: &CreasePattern, b: &CreasePattern) -> CreasePattern {
        let mut out = a.clone();
        let n = a.vertices.len();
        out.vertices.extend(b.vertices.iter().map(|v| Vertex {
            position: Point2::new(v.position.x + 10.0, v.position.y),
            is_boundary: v.is_boundary,
        }));
        out.creases.extend(b.creases.iter().map(|c| arista(c.v0 + n, c.v1 + n, c.assignment)));
        out
    }

    #[test]
    fn cache_por_huella_misma_salida() {
        let miura = CreasePattern::from_json_str(MIURA_3X3).expect("fixture");
        // Mismos dominios, sectores distintos: la huella tiene que separarlos.
        let dos = juntar(
            &vertice_interior(&[1.0, 1.0, 1.0, 2.0 * PI - 3.0]),
            &vertice_interior(&[0.8, 1.2, PI - 0.8, PI - 1.2]),
        );
        for (nombre, cp) in [("miura", miura), ("rejilla", rejilla(4)), ("dos", dos)] {
            for rol in [CreaseRole::Ridge, CreaseRole::Hinge, CreaseRole::MvReal] {
                for mezcla in [false, true] {
                    let mut doms = dominios(&cp, rol);
                    // Un pliegue de cada tres, bisagra: la huella incluye el dominio.
                    for (i, d) in doms.iter_mut().enumerate() {
                        if mezcla && d.is_some() && i % 3 == 0 {
                            *d = crease_domain(CreaseRole::Hinge, false);
                        }
                    }
                    let (con, stats_con) =
                        build_tables_with(&cp, &doms, TableParams { cache: true }).expect("tablas");
                    let (sin, stats_sin) =
                        build_tables_with(&cp, &doms, TableParams { cache: false })
                            .expect("tablas");
                    assert_eq!(con, sin, "{nombre} {rol:?} {mezcla}");
                    assert_eq!(stats_sin.cache_hits, 0);
                    assert_eq!(
                        stats_con.cache_hits + stats_con.enumerated,
                        stats_sin.enumerated,
                        "{nombre}"
                    );
                    assert_eq!(build_tables(&cp, &doms).expect("tablas"), con);
                    if nombre == "rejilla" && !mezcla {
                        // 9 interiores iguales y 12 de borde en dos huellas (fila / columna).
                        assert!(stats_con.cache_hits >= 8 + 10, "{rol:?}: {stats_con:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn tablas_troceadas_mismo_resultado() {
        let miura = CreasePattern::from_json_str(MIURA_3X3).expect("fixture");
        let dos = juntar(
            &vertice_interior(&[1.0, 1.0, 1.0, 2.0 * PI - 3.0]),
            &vertice_interior(&[0.8, 1.2, PI - 0.8, PI - 1.2]),
        );
        for cp in [miura, rejilla(4), dos] {
            for rol in [CreaseRole::Ridge, CreaseRole::Hinge] {
                let doms = dominios(&cp, rol);
                let entero = build_tables(&cp, &doms).expect("tablas");
                // Un vértice por unidad: tantas llamadas como vértices, progreso de uno en uno.
                let mut job = TableJob::new(&cp, &doms, TableParams::default()).expect("job");
                let total = cp.vertices.len() as u64;
                let mut llamadas = 0u64;
                loop {
                    llamadas += 1;
                    match job.step(1) {
                        TableStatus::Running { done, total: t } => {
                            assert_eq!((done, t), (llamadas, total));
                        }
                        TableStatus::Done => break,
                    }
                }
                assert_eq!(llamadas, total);
                assert_eq!(job.step(1), TableStatus::Done, "terminado se queda terminado");
                assert_eq!(job.into_tables().expect("terminado"), entero);
                // De golpe, igual.
                let mut job = TableJob::new(&cp, &doms, TableParams::default()).expect("job");
                assert_eq!(job.step(u64::MAX), TableStatus::Done);
                assert_eq!(job.into_tables().expect("terminado"), entero);
                // A medias no hay tablas.
                let mut job = TableJob::new(&cp, &doms, TableParams::default()).expect("job");
                job.step(1);
                assert!(job.into_tables().is_none());
            }
        }
    }
}
