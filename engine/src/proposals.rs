//! Propuestas (D7 del diseño): lo que el motor SUGIERE cuando lo dibujado no tiene solución.
//!
//! Regla de oro: el motor PROPONE, nunca aplica. Nada de este módulo mueve, funde, rompe ni
//! borra geometría del autor: trabaja sobre copias y devuelve propuestas (coordenadas e índices
//! de la entrada) que `editor-core` acepta una a una, cada una con su Ctrl+Z.
//!
//! La REJILLA entra como parámetro ([`Lattice`]): la infiere `editor-core` (con ruido,
//! `infer_noisy_lattice`), y el motor no depende de `editor-core`.

use crate::assignment::domain::{crease_domain, CreaseDomain, FoldDomain, MvDomain};
use crate::assignment::encode::{
    encode, encode_preferring, Activation, CountDescent, DescentStatus, Encoding,
};
use crate::assignment::job::{SatRun, SAT_CONFLICT_CAP, SAT_SLICE};
use crate::assignment::role::CreaseRole;
use crate::assignment::sat::{Lit, SatResult};
use crate::assignment::table::{
    LocalTables, TableJob, TableParams, TableStatus, LOCAL_ANGLE_TOLERANCE,
};
use crate::cp::{CreaseAssignment, CreaseId, CreasePattern, VertexId};
use crate::flat_fold::kawasaki_residual;
use crate::planar::{planarize_with_border, PlanarError, Segment, SegmentAssignment};
use std::collections::HashMap;

type P = (f64, f64);

/// Movimiento máximo del ajuste a rejilla, en CELDAS (la menor de las dos), medido sobre los
/// EXTREMOS de los trazos y las esquinas del papel. Punto ÚNICO de calibración del ajuste (D7),
/// fijado en la PARADA C (11.1, `calibrar_ajuste_a_rejilla`): 0,15 cubre el ruido de los extremos
/// del dragón y sigue siendo «≪ celda»; el corpus limpio no recibe ninguna oferta con él.
pub const SNAP_MAX_MOVE_CELLS: f64 = 0.15;

/// Rejilla detectada: los puntos `origin + (i·cell.0, j·cell.1)` y las direcciones de sus rectas
/// (horizontal, vertical y, con `diagonals`, las dos diagonales de la celda).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lattice {
    pub origin: (f64, f64),
    pub cell: (f64, f64),
    pub diagonals: bool,
}

impl Lattice {
    /// El punto de la rejilla más cercano a `p`.
    fn nearest(&self, p: P) -> P {
        let (ox, oy) = self.origin;
        let (cx, cy) = self.cell;
        (ox + ((p.0 - ox) / cx).round() * cx, oy + ((p.1 - oy) / cy).round() * cy)
    }

    /// Las direcciones (unitarias, en los dos sentidos) de las rectas de la rejilla.
    fn directions(&self) -> Vec<P> {
        let mut d = vec![(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)];
        if self.diagonals {
            let (cx, cy) = self.cell;
            let n = cx.hypot(cy);
            let (ux, uy) = (cx / n, cy / n);
            d.extend([(ux, uy), (-ux, -uy), (ux, -uy), (-ux, uy)]);
        }
        d
    }
}

/// Un tramo candidato a completación: de lo dibujado a lo dibujado por una dirección de la
/// rejilla. `a < b` en orden lexicográfico (orientación canónica). `level` 1 = sale de un vértice
/// defectuoso; 2 = sale del extremo interior de uno de nivel 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate {
    pub a: (f64, f64),
    pub b: (f64, f64),
    pub level: u8,
}

/// Tolerancia de longitud: relativa a la extensión del patrón (como `planar`, pero holgada: la
/// geometría viene ya planarizada y aquí solo se decide «toca o no toca»).
fn length_tolerance(cp: &CreasePattern) -> f64 {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for v in &cp.vertices {
        x0 = x0.min(v.position.x);
        y0 = y0.min(v.position.y);
        x1 = x1.max(v.position.x);
        y1 = y1.max(v.position.y);
    }
    ((x1 - x0).max(y1 - y0)).max(f64::MIN_POSITIVE) * 1e-9
}

fn pos(cp: &CreasePattern, v: VertexId) -> P {
    let p = cp.vertices[v].position;
    (p.x, p.y)
}

fn cross(a: P, b: P) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn sub(a: P, b: P) -> P {
    (a.0 - b.0, a.1 - b.1)
}

/// Lo que toca un rayo.
#[derive(Debug, Clone, Copy)]
struct Hit {
    point: P,
    /// El vértice existente tocado (el rayo acaba en él).
    vertex: Option<VertexId>,
    /// El pliegue tocado por su interior (punto en T), si no es un vértice.
    crease: Option<CreaseId>,
    /// Lo tocado es borde del papel.
    border: bool,
}

/// Lo PRIMERO que toca el rayo `from + t·dir` (t > 0) entre los pliegues de `cp` (de cualquier
/// tipo, borde incluido), sin contar el vértice `skip_vertex` ni el pliegue `skip_crease` de los
/// que sale. `None` si no toca nada (el rayo sale del papel).
fn cast(
    cp: &CreasePattern,
    from: P,
    dir: P,
    skip_vertex: Option<VertexId>,
    skip_crease: Option<CreaseId>,
    tol: f64,
) -> Option<Hit> {
    let mut mejor: Option<(f64, CreaseId)> = None;
    for (i, c) in cp.creases.iter().enumerate() {
        if Some(i) == skip_crease || skip_vertex.is_some_and(|s| c.v0 == s || c.v1 == s) {
            continue;
        }
        let (a, b) = (pos(cp, c.v0), pos(cp, c.v1));
        let e = sub(b, a);
        let largo = e.0.hypot(e.1);
        let w = sub(a, from);
        let denom = cross(dir, e);
        let t = if denom.abs() > 1e-12 * largo {
            let t = cross(w, e) / denom;
            let s = cross(w, dir) / denom;
            let margen = tol / largo;
            (s >= -margen && s <= 1.0 + margen).then_some(t)
        } else if cross(w, dir).abs() <= tol {
            // Colineal: lo primero es el extremo más cercano por delante.
            let ta = w.0 * dir.0 + w.1 * dir.1;
            let wb = sub(b, from);
            let tb = wb.0 * dir.0 + wb.1 * dir.1;
            [ta, tb].into_iter().filter(|&t| t > tol).min_by(f64::total_cmp)
        } else {
            None
        };
        if let Some(t) = t.filter(|&t| t > tol) {
            if mejor.is_none_or(|(m, _)| t < m) {
                mejor = Some((t, i));
            }
        }
    }
    let (t, crease) = mejor?;
    let point = (from.0 + t * dir.0, from.1 + t * dir.1);
    let c = &cp.creases[crease];
    let vertex = [c.v0, c.v1].into_iter().find(|&v| {
        let q = pos(cp, v);
        (q.0 - point.0).hypot(q.1 - point.1) <= 10.0 * tol
    });
    let border = c.assignment == CreaseAssignment::Border
        || vertex.is_some_and(|v| cp.vertices[v].is_boundary);
    Some(match vertex {
        Some(v) => Hit { point: pos(cp, v), vertex: Some(v), crease: None, border },
        None => Hit { point, vertex: None, crease: Some(crease), border },
    })
}

/// Lo que ocupa ya un pliegue que sale de `v` (de cualquier tipo): el vector hasta su otro
/// extremo.
fn occupied_at_vertex(cp: &CreasePattern, v: VertexId) -> Vec<P> {
    cp.creases
        .iter()
        .filter_map(|c| {
            let otro = if c.v0 == v {
                c.v1
            } else if c.v1 == v {
                c.v0
            } else {
                return None;
            };
            Some(sub(pos(cp, otro), pos(cp, v)))
        })
        .collect()
}

/// La dirección unitaria `d` de la rejilla ya la sigue el tramo `o` (vector desde el mismo punto):
/// va hacia delante y su extremo se separa de la recta de `d` como mucho `noise` (el RUIDO de la
/// rejilla). Un pliegue dibujado con ruido (inclinado unas milésimas) ocupa su dirección de la
/// rejilla: una candidata por ahí correría pegada a él (11.3a).
fn same_direction(o: P, d: P, noise: f64) -> bool {
    o.0 * d.0 + o.1 * d.1 > 0.0 && cross(d, o).abs() <= noise
}

/// Clave canónica de un tramo para no repetirlo (extremos redondeados a la tolerancia).
fn segment_key(a: P, b: P, tol: f64) -> ((i64, i64), (i64, i64)) {
    let k = |p: P| ((p.0 / tol).round() as i64, (p.1 / tol).round() as i64);
    let (ka, kb) = (k(a), k(b));
    if ka <= kb {
        (ka, kb)
    } else {
        (kb, ka)
    }
}

/// Candidatas a completación (D7): rayos desde cada vértice `defective` por las direcciones de la
/// rejilla que no ocupa ya un pliegue suyo, cada uno hasta lo PRIMERO que toca (un vértice, el
/// interior de un pliegue o el borde); y un SEGUNDO nivel desde los extremos de esos rayos que no
/// están en el borde (un extremo interior cambia de grado: puede necesitar seguir), sin volver por
/// donde vino. Nunca hay tercer nivel. Los rayos se miden contra lo DIBUJADO, no contra otras
/// candidatas: dos candidatas pueden cruzarse (el planarizado las parte después).
pub fn candidate_rays(
    cp: &CreasePattern,
    defective: &[VertexId],
    lattice: &Lattice,
) -> Vec<Candidate> {
    let tol = length_tolerance(cp);
    // El ruido que se tolera para decir que un pliegue SIGUE una dirección de la rejilla: el
    // mismo que el ajuste a la rejilla (y nunca menos que la tolerancia de longitud).
    let noise = (SNAP_MAX_MOVE_CELLS * lattice.cell.0.min(lattice.cell.1)).max(tol);
    let dirs = lattice.directions();
    let mut out: Vec<Candidate> = Vec::new();
    let mut vistos = std::collections::HashSet::new();
    let mut anadir = |a: P, b: P, level: u8, out: &mut Vec<Candidate>| {
        // Repetida (p. ej. el mismo tramo desde sus dos extremos): se queda la de nivel menor.
        if !vistos.insert(segment_key(a, b, tol)) {
            return;
        }
        let (a, b) = if (a.0, a.1) <= (b.0, b.1) { (a, b) } else { (b, a) };
        out.push(Candidate { a, b, level });
    };
    let mut siguientes: Vec<(Hit, P)> = Vec::new();
    for &v in defective {
        let ocupadas = occupied_at_vertex(cp, v);
        let desde = pos(cp, v);
        for &d in &dirs {
            if ocupadas.iter().any(|&o| same_direction(o, d, noise)) {
                continue;
            }
            if let Some(hit) = cast(cp, desde, d, Some(v), None, tol) {
                anadir(desde, hit.point, 1, &mut out);
                if !hit.border {
                    siguientes.push((hit, d));
                }
            }
        }
    }
    for (hit, llegada) in siguientes {
        let mut ocupadas = match (hit.vertex, hit.crease) {
            (Some(v), _) => occupied_at_vertex(cp, v),
            (None, Some(c)) => {
                let c = &cp.creases[c];
                vec![sub(pos(cp, c.v0), hit.point), sub(pos(cp, c.v1), hit.point)]
            }
            (None, None) => Vec::new(),
        };
        // Sin volver por donde vino (daría el mismo tramo de nivel 1: ahorra un rayo).
        ocupadas.push((-llegada.0, -llegada.1));
        for &d in &dirs {
            if ocupadas.iter().any(|&o| same_direction(o, d, noise)) {
                continue;
            }
            if let Some(h) = cast(cp, hit.point, d, hit.vertex, hit.crease, tol) {
                anadir(hit.point, h.point, 2, &mut out);
            }
        }
    }
    out
}

/// Un vértice que el ajuste movería (índice de la entrada).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VertexMove {
    pub vertex: VertexId,
    pub from: (f64, f64),
    pub to: (f64, f64),
}

/// Una propuesta. Ninguna se aplica aquí.
#[derive(Debug, Clone, PartialEq)]
pub enum Proposal {
    /// (a) Ajuste de los EXTREMOS de los trazos (y las esquinas del papel) a la rejilla, todo o
    /// nada: UNA propuesta con TODOS los vértices de la entrada que se mueven (extremos, esquinas
    /// y los cruces que `planar` recalcula). Solo si cada extremo queda a ≤
    /// `snap_max_move_cells` celdas, ningún defecto sube (Kawasaki, Maekawa con M/V fijada,
    /// impares) y el total BAJA. Admite que un muñón colapse o que dos vértices se fundan en un
    /// punto de rejilla; no que un trazo caiga sobre otro ni que aparezcan vértices o pliegues.
    /// Con celda casi cuadrada (|cx − cy| es ruido) ajusta a la cuadrada. Cuentas de Kawasaki
    /// antes y después.
    Snap { moves: Vec<VertexMove>, kawasaki_before: usize, kawasaki_after: usize },
    /// (c) Pasar a pliegue estas `Reference` (índices de pliegue de la entrada). El cálculo de
    /// asignación NO las ve hasta que el usuario acepta (`InterpretParams::promote_references`).
    PromoteReference { creases: Vec<CreaseId>, requires_snap: bool },
    /// (b) Completación: tramos nuevos por direcciones de la rejilla (extremos ordenados, tramos
    /// en orden). Con `requires_snap` se calcularon sobre la geometría AJUSTADA (virtual): solo
    /// valen si se acepta el ajuste.
    Completion { segments: Vec<((f64, f64), (f64, f64))>, requires_snap: bool },
}

/// Qué pasó con las completaciones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionStatus {
    /// Las tablas locales (sobre la geometría de trabajo) ya se satisfacen a la vez: ni completar
    /// ni promover arregla nada LOCAL. Si el global falla, lo dice `InterpretJob`.
    NotNeeded,
    /// El conjunto MÍNIMO en número de tramos, PROBADO (la cota siguiente es `Unsat`).
    Minimal { tramos: usize },
    /// Ni con todas las candidatas se cierran estos vértices (índices de la entrada): no hay
    /// completación por la rejilla.
    NotFound { vertices: Vec<VertexId> },
    /// Tope de conflictos agotado antes de decidir: ni «mínimo» ni «no hay».
    TooExpensive { explored: u64 },
    /// El patrón no se pudo rehacer con las candidatas (borde no reconocible, planarizado).
    Unavailable(String),
}

/// Resultado del job: las propuestas y qué pasó con las completaciones.
#[derive(Debug, Clone, PartialEq)]
pub struct ProposalOutcome {
    pub proposals: Vec<Proposal>,
    pub completion: CompletionStatus,
}

/// Parámetros del job.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProposalParams {
    /// Conflictos del SAT por unidad. Constante del job: el troceo de `step` no la cambia.
    pub sat_slice: u64,
    /// Conflictos de cada SAT (el local y el del mínimo); al agotarse, `TooExpensive`.
    pub sat_conflict_cap: u64,
    /// Caché de las tablas por huella.
    pub tables: TableParams,
    /// Movimiento máximo del ajuste, en celdas.
    pub snap_max_move_cells: f64,
}

impl Default for ProposalParams {
    fn default() -> Self {
        ProposalParams {
            sat_slice: SAT_SLICE,
            sat_conflict_cap: SAT_CONFLICT_CAP,
            tables: TableParams::default(),
            snap_max_move_cells: SNAP_MAX_MOVE_CELLS,
        }
    }
}

/// Entrada mal formada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProposalError {
    /// `roles` no va en paralelo a `cp.creases`.
    LengthMismatch { creases: usize, roles: usize },
}

/// Fase en curso (para el progreso).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProposalPhase {
    /// Ajuste a la rejilla (una unidad).
    Snap,
    /// Tablas locales de lo dibujado.
    Tables,
    /// SAT local de lo dibujado, si ninguna tabla está vacía (su núcleo da los defectuosos).
    LocalSat,
    /// Rayos candidatos y patrón aumentado.
    Candidates,
    /// Tablas del patrón aumentado.
    CandidateTables,
    /// Descenso al mínimo.
    Minimize,
}

/// Estado de [`ProposalJob::step`].
#[derive(Debug, Clone, PartialEq)]
pub enum ProposalStatus {
    Running { phase: ProposalPhase, done: u64, total: u64 },
    Done(ProposalOutcome),
}

/// De dónde sale un pliegue del patrón aumentado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    Border,
    /// Un tramo (o el pliegue entero) del pliegue `i` de la entrada.
    Original(CreaseId),
    /// Un tramo de la candidata `k`.
    Candidate(usize),
}

/// El patrón de trabajo con las candidatas, planarizado, y el dominio de cada pliegue.
struct Augmented {
    cp: CreasePattern,
    origin: Vec<Origin>,
    domains: Vec<Option<CreaseDomain>>,
    /// Pliegues con coste (un tramo cada uno), en orden de índice.
    costs: Vec<CreaseId>,
}

enum State {
    Snap,
    Tables(TableJob),
    LocalSat(Box<SatRun>, Vec<Activation>),
    Candidates(Vec<VertexId>),
    CandidateTables(TableJob, Box<Augmented>, Vec<VertexId>),
    Minimize(Box<CountDescent>, Box<Augmented>, Vec<Lit>, Vec<VertexId>),
    Done(ProposalOutcome),
}

/// El borde del papel como polígono (esquinas, sin puntos alineados), recorriendo los pliegues
/// `Border`. `None` si no forman UN solo ciclo simple.
fn border_polygon(cp: &CreasePattern) -> Option<Vec<P>> {
    let mut vecinos: HashMap<VertexId, Vec<VertexId>> = HashMap::new();
    for c in cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Border) {
        vecinos.entry(c.v0).or_default().push(c.v1);
        vecinos.entry(c.v1).or_default().push(c.v0);
    }
    if vecinos.len() < 3 || vecinos.values().any(|v| v.len() != 2) {
        return None;
    }
    let inicio = *vecinos.keys().min()?;
    let mut ciclo = vec![inicio];
    let (mut previo, mut actual) = (inicio, vecinos[&inicio][0]);
    while actual != inicio {
        if ciclo.len() >= vecinos.len() {
            return None;
        }
        ciclo.push(actual);
        let n = &vecinos[&actual];
        let siguiente = if n[0] == previo { n[1] } else { n[0] };
        previo = actual;
        actual = siguiente;
    }
    if ciclo.len() != vecinos.len() {
        return None;
    }
    let tol = length_tolerance(cp);
    let m = ciclo.len();
    let esquinas: Vec<P> = (0..m)
        .filter(|&k| {
            let (a, b, c) =
                (pos(cp, ciclo[(k + m - 1) % m]), pos(cp, ciclo[k]), pos(cp, ciclo[(k + 1) % m]));
            let (u, w) = (sub(b, a), sub(c, b));
            cross(u, w).abs() > tol * u.0.hypot(u.1).max(w.0.hypot(w.1))
        })
        .map(|k| pos(cp, ciclo[k]))
        .collect();
    (esquinas.len() >= 3).then_some(esquinas)
}

/// Los pliegues de `cp` (menos el borde) como trazos de `planar`, con su índice de origen.
/// `as_fold(i)`: un `Flat` que entra como pliegue (valle de marcador: la estrella de las tablas
/// solo ve pliegues M/V).
fn crease_segments(
    cp: &CreasePattern,
    as_fold: &dyn Fn(CreaseId) -> bool,
) -> Vec<(Segment, CreaseId)> {
    cp.creases
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let assignment = match c.assignment {
                CreaseAssignment::Border => return None,
                CreaseAssignment::Mountain => SegmentAssignment::Mountain,
                CreaseAssignment::Valley => SegmentAssignment::Valley,
                CreaseAssignment::Flat if as_fold(i) => SegmentAssignment::Valley,
                CreaseAssignment::Flat => SegmentAssignment::Unfolded,
                CreaseAssignment::Cut => SegmentAssignment::Cut,
            };
            Some((Segment { p1: pos(cp, c.v0), p2: pos(cp, c.v1), assignment }, i))
        })
        .collect()
}

/// Vértices interiores con un número IMPAR de pliegues M/V.
fn odd_vertices(cp: &CreasePattern) -> usize {
    let mut grado = vec![0usize; cp.vertices.len()];
    for c in cp.creases.iter().filter(|c| c.assignment.is_fold()) {
        grado[c.v0] += 1;
        grado[c.v1] += 1;
    }
    cp.interior_vertices().filter(|&v| grado[v] % 2 == 1).count()
}

/// Vértices interiores de grado PAR (con los pliegues que participan) que incumplen Kawasaki por
/// encima de la tolerancia local ÚNICA ([`LOCAL_ANGLE_TOLERANCE`], la de las tablas). Los impares
/// no cuentan: son otro defecto, y el ajuste no puede crearlos ni quitarlos.
fn kawasaki_count(cp: &CreasePattern, domains: &[Option<CreaseDomain>]) -> usize {
    cp.interior_vertices()
        .filter(|&v| {
            let mut angulos: Vec<f64> = cp
                .creases
                .iter()
                .enumerate()
                .filter(|(i, c)| (c.v0 == v || c.v1 == v) && domains[*i].is_some())
                .map(|(_, c)| {
                    let d = sub(pos(cp, if c.v0 == v { c.v1 } else { c.v0 }), pos(cp, v));
                    d.1.atan2(d.0)
                })
                .collect();
            if angulos.len() < 2 || angulos.len() % 2 == 1 {
                return false;
            }
            angulos.sort_by(f64::total_cmp);
            let n = angulos.len();
            let sectores: Vec<f64> = (0..n)
                .map(|k| {
                    let s = angulos[(k + 1) % n] - angulos[k];
                    if k + 1 == n {
                        s + std::f64::consts::TAU
                    } else {
                        s
                    }
                })
                .collect();
            kawasaki_residual(&sectores) > LOCAL_ANGLE_TOLERANCE
        })
        .count()
}

/// Vértices interiores de grado par cuyos pliegues tienen TODOS la M/V fijada (`MvReal`) y no
/// cumplen Maekawa (|M − V| ≠ 2). Con M/V libre o por paridad, Maekawa no es un defecto de la
/// geometría: lo decide el cálculo.
fn maekawa_fixed_count(cp: &CreasePattern, domains: &[Option<CreaseDomain>]) -> usize {
    cp.interior_vertices()
        .filter(|&v| {
            let incidentes: Vec<usize> = (0..cp.creases.len())
                .filter(|&i| {
                    let c = &cp.creases[i];
                    (c.v0 == v || c.v1 == v) && domains[i].is_some()
                })
                .collect();
            if incidentes.is_empty() || incidentes.len() % 2 == 1 {
                return false;
            }
            let fijos = incidentes.iter().all(|&i| {
                domains[i].is_some_and(|d| d.mv == MvDomain::Drawn && d.fold == FoldDomain::Always)
            });
            let montes = incidentes
                .iter()
                .filter(|&&i| cp.creases[i].assignment == CreaseAssignment::Mountain)
                .count() as i64;
            fijos && (2 * montes - incidentes.len() as i64).abs() != 2
        })
        .count()
}

/// Los defectos que el ajuste puede arreglar o crear: (Kawasaki, Maekawa con M/V fijada,
/// impares).
fn defects(cp: &CreasePattern, domains: &[Option<CreaseDomain>]) -> [usize; 3] {
    [kawasaki_count(cp, domains), maekawa_fixed_count(cp, domains), odd_vertices(cp)]
}

/// Dominios de lo dibujado (las `Reference` sin promover, fuera: como en `InterpretJob`).
fn domains_of(cp: &CreasePattern, roles: &[CreaseRole]) -> Vec<Option<CreaseDomain>> {
    roles
        .iter()
        .zip(&cp.creases)
        .map(|(&r, c)| c.assignment.is_fold().then(|| crease_domain(r, false)).flatten())
        .collect()
}

/// Un TRAZO: una recta máxima del dibujo, los pliegues colineales encadenados por vértices con
/// la misma asignación y el mismo rol. Sus extremos son los del autor; sus vértices interiores,
/// cruces (o uniones rectas) que `planar` recalcula.
struct Stroke {
    /// Los vértices en orden a lo largo del trazo (extremos incluidos).
    vertices: Vec<VertexId>,
    /// Sus pliegues, en el mismo orden.
    creases: Vec<CreaseId>,
}

/// Tolerancia ANGULAR de «colineal» al encadenar trazos: los tramos de un trazo planarizado son
/// colineales salvo el redondeo de los cruces; un vértice con ruido (un codo) no lo es.
const STROKE_ANGLE_TOLERANCE: f64 = 1e-9;

/// Los trazos de `cp` (sin el borde).
fn strokes(cp: &CreasePattern, roles: &[CreaseRole]) -> Vec<Stroke> {
    let dir = |c: CreaseId, desde: VertexId| {
        let k = &cp.creases[c];
        let d = sub(pos(cp, if k.v0 == desde { k.v1 } else { k.v0 }), pos(cp, desde));
        let n = d.0.hypot(d.1);
        (d.0 / n, d.1 / n)
    };
    let es_trazo = |c: CreaseId| cp.creases[c].assignment != CreaseAssignment::Border;
    // La continuación de `c` al otro lado de `v`: el ÚNICO pliegue opuesto y colineal con la misma
    // asignación y el mismo rol.
    let sigue = |c: CreaseId, v: VertexId| -> Option<CreaseId> {
        let u = dir(c, v);
        let mut opuestos = cp.vertex_star(v).into_iter().filter(|&d| {
            d != c
                && es_trazo(d)
                && cp.creases[d].assignment == cp.creases[c].assignment
                && roles[d] == roles[c]
                && {
                    let w = dir(d, v);
                    cross(u, w).abs() <= STROKE_ANGLE_TOLERANCE && u.0 * w.0 + u.1 * w.1 < 0.0
                }
        });
        let primero = opuestos.next();
        primero.filter(|_| opuestos.next().is_none())
    };
    let otro = |c: CreaseId, v: VertexId| {
        let k = &cp.creases[c];
        if k.v0 == v {
            k.v1
        } else {
            k.v0
        }
    };
    let mut visto = vec![false; cp.creases.len()];
    let mut out = Vec::new();
    for c0 in (0..cp.creases.len()).filter(|&c| es_trazo(c)) {
        if visto[c0] {
            continue;
        }
        visto[c0] = true;
        // Hacia atrás desde v0 y hacia delante desde v1.
        let (mut atras_v, mut atras_c) = (vec![cp.creases[c0].v0], Vec::new());
        let (mut c, mut v) = (c0, cp.creases[c0].v0);
        while let Some(d) = sigue(c, v).filter(|&d| !visto[d]) {
            visto[d] = true;
            v = otro(d, v);
            atras_c.push(d);
            atras_v.push(v);
            c = d;
        }
        let (mut vertices, mut creases): (Vec<_>, Vec<_>) =
            (atras_v.into_iter().rev().collect(), atras_c.into_iter().rev().collect());
        creases.push(c0);
        vertices.push(cp.creases[c0].v1);
        let (mut c, mut v) = (c0, cp.creases[c0].v1);
        while let Some(d) = sigue(c, v).filter(|&d| !visto[d]) {
            visto[d] = true;
            v = otro(d, v);
            creases.push(d);
            vertices.push(v);
            c = d;
        }
        out.push(Stroke { vertices, creases });
    }
    out
}

/// Fracción del movimiento permitido por debajo de la cual la diferencia entre los lados de la
/// celda es RUIDO: si la celda cuadrada (la media) no aleja ningún punto de la rejilla dentro
/// del papel más que esto por el movimiento permitido, se ajusta a la cuadrada (11.1, PARADA C:
/// la caja del dragón es 373,351 × 373,346 y con la celda de la caja quedan 66 residuos de
/// Kawasaki; con la cuadrada, ninguno).
const SQUARE_CELL_NOISE: f64 = 0.1;

/// La rejilla del ajuste: la cuadrada si |cx − cy| es ruido sobre el papel, si no la de entrada.
fn snap_lattice(cp: &CreasePattern, lattice: &Lattice, limite: f64) -> Lattice {
    let (cx, cy) = lattice.cell;
    let c = (cx + cy) / 2.0;
    let (mut nx, mut ny) = (0.0f64, 0.0f64);
    for v in &cp.vertices {
        nx = nx.max(((v.position.x - lattice.origin.0) / cx).abs());
        ny = ny.max(((v.position.y - lattice.origin.1) / cy).abs());
    }
    let desvio = ((cx - c).abs() * nx).max((cy - c).abs() * ny);
    if desvio <= SQUARE_CELL_NOISE * limite {
        Lattice { cell: (c, c), ..*lattice }
    } else {
        *lattice
    }
}

/// El ajuste aceptable y la geometría ajustada (VIRTUAL), re-planarizada, con lo que hace falta
/// para hablar después en índices de la ENTRADA.
struct Snapped {
    proposal: Proposal,
    cp: CreasePattern,
    /// Rol de cada pliegue del ajustado.
    roles: Vec<CreaseRole>,
    /// Pliegue de la entrada del que sale cada pliegue del ajustado (`None`: el borde).
    crease_origin: Vec<Option<CreaseId>>,
    /// Vértice de la entrada más cercano (tras el ajuste) a cada vértice del ajustado.
    vertex_origin: Vec<VertexId>,
    /// La rejilla del ajuste (la cuadrada si tocó).
    lattice: Lattice,
}

/// (a) El ajuste a la rejilla (11.1, PARADA C), si cumple TODO lo de [`Proposal::Snap`]. Se
/// mueven los EXTREMOS de los trazos y las esquinas del papel al punto de rejilla más cercano
/// (todo o nada: si uno queda a más del umbral, no se propone), los cruces se RECALCULAN
/// re-planarizando, y se admite que un muñón colapse o que dos vértices se fundan al caer en el
/// mismo punto; NO que un trazo caiga encima de otro ni que aparezcan vértices o pliegues nuevos.
/// Ningún defecto (Kawasaki, Maekawa con M/V fijada, impares) puede subir y el total tiene que
/// BAJAR. La entrada no se toca.
fn snap_proposal(
    cp: &CreasePattern,
    roles: &[CreaseRole],
    domains: &[Option<CreaseDomain>],
    lattice: &Lattice,
    max_cells: f64,
) -> Option<Snapped> {
    let limite = max_cells * lattice.cell.0.min(lattice.cell.1);
    let l = snap_lattice(cp, lattice, limite);
    let tol = length_tolerance(cp);
    let trazos = strokes(cp, roles);
    let n = cp.vertices.len();
    let mut nuevo: Vec<Option<P>> = vec![None; n];
    let mut fijar = |v: VertexId| -> Option<()> {
        let p = pos(cp, v);
        let q = l.nearest(p);
        ((q.0 - p.0).hypot(q.1 - p.1) <= limite).then(|| nuevo[v] = Some(q))
    };
    for t in &trazos {
        fijar(t.vertices[0])?;
        fijar(*t.vertices.last().expect("un trazo tiene extremos"))?;
    }
    let esquinas = border_polygon(cp)?;
    let mut borde = Vec::with_capacity(esquinas.len());
    for &e in &esquinas {
        let q = l.nearest(e);
        if (q.0 - e.0).hypot(q.1 - e.1) > limite {
            return None;
        }
        if let Some(v) = (0..n).find(|&v| {
            let p = pos(cp, v);
            (p.0 - e.0).hypot(p.1 - e.1) <= tol
        }) {
            nuevo[v] = Some(q);
        }
        borde.push(q);
    }
    // Los vértices interiores de los trazos: el cruce de dos trazos ajustados, o el mismo punto
    // relativo sobre el único trazo que pasa.
    let extremos = |t: &Stroke, nuevo: &[Option<P>]| {
        let (a, b) = (t.vertices[0], *t.vertices.last().expect("extremos"));
        ((pos(cp, a), pos(cp, b)), (nuevo[a].expect("fijado"), nuevo[b].expect("fijado")))
    };
    let mut pasan: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (k, t) in trazos.iter().enumerate() {
        for &v in &t.vertices[1..t.vertices.len() - 1] {
            pasan[v].push(k);
        }
    }
    for v in 0..n {
        if nuevo[v].is_some() || pasan[v].is_empty() {
            continue;
        }
        let (_, (a1, b1)) = extremos(&trazos[pasan[v][0]], &nuevo);
        let cruce = pasan[v].get(1).and_then(|&k| {
            let (_, (a2, b2)) = extremos(&trazos[k], &nuevo);
            let (d1, d2) = (sub(b1, a1), sub(b2, a2));
            let den = cross(d1, d2);
            (den.abs() > tol * d1.0.hypot(d1.1).max(d2.0.hypot(d2.1))).then(|| {
                let s = cross(sub(a2, a1), d2) / den;
                (a1.0 + s * d1.0, a1.1 + s * d1.1)
            })
        });
        nuevo[v] = Some(cruce.unwrap_or_else(|| {
            let ((a, b), _) = extremos(&trazos[pasan[v][0]], &nuevo);
            let e = sub(b, a);
            let w = sub(pos(cp, v), a);
            let s = (w.0 * e.0 + w.1 * e.1) / (e.0 * e.0 + e.1 * e.1);
            (a1.0 + s * (b1.0 - a1.0), a1.1 + s * (b1.1 - a1.1))
        }));
    }
    let a_donde = |v: VertexId| nuevo[v].unwrap_or_else(|| pos(cp, v));
    let en_rejilla = |p: P| {
        let q = l.nearest(p);
        q == p
    };
    // Los trazos ajustados (los que colapsan a un punto, fuera) y que ninguno caiga sobre otro.
    // Cada trazo se parte en sus vértices interiores que ya son puntos de rejilla (los extremos
    // ajustados de OTROS trazos): si una recta pasa por el extremo de otras, el punto común no
    // se deja a la aritmética de `planar`, que con tres rectas concurrentes ve solapes de 1e-10
    // entre las piezas (medido en el dragón: `ConflictingOverlap` en (28, 32)).
    let mut segs: Vec<(P, P, CreaseAssignment)> = Vec::new();
    for t in &trazos {
        let (_, (a, b)) = extremos(t, &nuevo);
        if (b.0 - a.0).hypot(b.1 - a.1) <= tol {
            continue;
        }
        let asignacion = cp.creases[t.creases[0]].assignment;
        let mut desde = a;
        for &v in &t.vertices[1..t.vertices.len() - 1] {
            let p = a_donde(v);
            if en_rejilla(p) && (p.0 - desde.0).hypot(p.1 - desde.1) > tol {
                segs.push((desde, p, asignacion));
                desde = p;
            }
        }
        if (b.0 - desde.0).hypot(b.1 - desde.1) > tol {
            segs.push((desde, b, asignacion));
        }
    }
    for i in 0..segs.len() {
        for j in i + 1..segs.len() {
            let ((a, b, _), (c, d, _)) = (segs[i], segs[j]);
            let e = sub(b, a);
            let largo = e.0.hypot(e.1);
            let fuera = |p: P| cross(e, sub(p, a)).abs() / largo > tol;
            if fuera(c) || fuera(d) {
                continue;
            }
            let t = |p: P| (sub(p, a).0 * e.0 + sub(p, a).1 * e.1) / largo;
            let (t0, t1) = (t(c).min(t(d)), t(c).max(t(d)));
            if t1.min(largo) - t0.max(0.0) > tol {
                return None;
            }
        }
    }
    let planos: Vec<Segment> = segs
        .iter()
        .map(|&(p1, p2, a)| Segment {
            p1,
            p2,
            assignment: match a {
                CreaseAssignment::Mountain => SegmentAssignment::Mountain,
                CreaseAssignment::Valley => SegmentAssignment::Valley,
                CreaseAssignment::Cut => SegmentAssignment::Cut,
                CreaseAssignment::Flat | CreaseAssignment::Border => SegmentAssignment::Unfolded,
            },
        })
        .collect();
    let ajustado = planarize_with_border(&borde, &planos).ok()?;
    if ajustado.vertices.len() > n || ajustado.creases.len() > cp.creases.len() {
        return None;
    }
    // Cada pliegue del ajustado sale de un pliegue de la entrada (el que lo contiene tras moverse).
    let crease_origin: Vec<Option<CreaseId>> = ajustado
        .creases
        .iter()
        .map(|k| {
            if k.assignment == CreaseAssignment::Border {
                return None;
            }
            let (p, q) = (pos(&ajustado, k.v0), pos(&ajustado, k.v1));
            let m = ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
            let holgura = 1e3 * tol;
            trazos.iter().flat_map(|t| t.creases.iter().copied()).find(|&c| {
                let (a, b) = (a_donde(cp.creases[c].v0), a_donde(cp.creases[c].v1));
                (b.0 - a.0).hypot(b.1 - a.1) > tol && on_segment(a, b, m, holgura)
            })
        })
        .collect();
    if ajustado
        .creases
        .iter()
        .zip(&crease_origin)
        .any(|(k, o)| k.assignment != CreaseAssignment::Border && o.is_none())
    {
        return None;
    }
    let roles_aj: Vec<CreaseRole> =
        crease_origin.iter().map(|o| o.map_or(CreaseRole::Border, |c| roles[c])).collect();
    let domains_aj = domains_of(&ajustado, &roles_aj);
    let (antes, despues) = (defects(cp, domains), defects(&ajustado, &domains_aj));
    let suma = |d: [usize; 3]| d.iter().sum::<usize>();
    if despues.iter().zip(&antes).any(|(d, a)| d > a) || suma(despues) >= suma(antes) {
        return None;
    }
    let vertex_origin: Vec<VertexId> = ajustado
        .vertices
        .iter()
        .map(|w| {
            let p = (w.position.x, w.position.y);
            (0..n)
                .min_by(|&x, &y| {
                    let (a, b) = (a_donde(x), a_donde(y));
                    (a.0 - p.0).hypot(a.1 - p.1).total_cmp(&(b.0 - p.0).hypot(b.1 - p.1))
                })
                .expect("la entrada tiene vértices")
        })
        .collect();
    let moves: Vec<VertexMove> = (0..n)
        .filter_map(|v| {
            let (p, q) = (pos(cp, v), a_donde(v));
            ((q.0 - p.0).hypot(q.1 - p.1) > tol).then_some(VertexMove { vertex: v, from: p, to: q })
        })
        .collect();
    Some(Snapped {
        proposal: Proposal::Snap { moves, kawasaki_before: antes[0], kawasaki_after: despues[0] },
        cp: ajustado,
        roles: roles_aj,
        crease_origin,
        vertex_origin,
        lattice: l,
    })
}

/// `p` está sobre el tramo `a`-`b` (con tolerancia).
fn on_segment(a: P, b: P, p: P, tol: f64) -> bool {
    let e = sub(b, a);
    let largo = e.0.hypot(e.1);
    let w = sub(p, a);
    let t = (w.0 * e.0 + w.1 * e.1) / largo;
    cross(e, w).abs() / largo <= tol && t >= -tol && t <= largo + tol
}

/// Una `Reference` de la entrada que puede promoverse (con marcador M/V o ya `Flat`).
fn promotable(cp: &CreasePattern, roles: &[CreaseRole], i: CreaseId) -> bool {
    roles[i] == CreaseRole::Reference
        && matches!(
            cp.creases[i].assignment,
            CreaseAssignment::Mountain | CreaseAssignment::Valley | CreaseAssignment::Flat
        )
}

/// El patrón de trabajo + las candidatas, planarizado por el MISMO camino que el editor; cada
/// pliegue con su origen y su dominio: los de la entrada, el de su rol, salvo las `Reference`,
/// que aquí entran PROMOVIDAS (solo para calcular la propuesta); las candidatas, «pliega o no» con
/// M/V libre. Coste 1 por tramo: candidatas y referencias.
///
/// Si el planarizado falla en un sitio por donde pasa alguna candidata (en geometría con ruido,
/// una candidata que pisa un pliegue casi colineal o acaba en un cruce que no cuadra), esas
/// candidatas se DESCARTAN y se vuelve a planarizar (11.3a): una candidata es una sugerencia, no
/// lo dibujado, y no puede tumbar el cálculo. Solo si el fallo no toca ninguna candidata (es del
/// dibujo) se rinde. Lo que se minimiza después es entre las candidatas que quedan.
fn augment(
    work: &CreasePattern,
    roles: &[CreaseRole],
    candidates: &[Candidate],
) -> Result<Augmented, String> {
    let borde = border_polygon(work).ok_or("el borde del papel no es un ciclo simple")?;
    let originales = crease_segments(work, &|i| promotable(work, roles, i));
    // «Toca el sitio del fallo»: holgada respecto de `planar` (1e-12), muy por debajo del ruido.
    let toca = 1e3 * length_tolerance(work);
    let mut vivas: Vec<usize> = (0..candidates.len()).collect();
    let (cp, fuentes) = loop {
        let mut segs: Vec<Segment> = originales.iter().map(|(s, _)| *s).collect();
        let mut fuentes: Vec<(P, P, Origin)> =
            originales.iter().map(|(s, i)| (s.p1, s.p2, Origin::Original(*i))).collect();
        for &k in &vivas {
            let c = &candidates[k];
            segs.push(Segment::valley(c.a, c.b));
            fuentes.push((c.a, c.b, Origin::Candidate(k)));
        }
        let error = match planarize_with_border(&borde, &segs) {
            Ok(cp) => break (cp, fuentes),
            Err(e) => e,
        };
        let culpables: Vec<usize> = match error {
            PlanarError::ConflictingOverlap { x, y, .. }
            | PlanarError::DanglingCrease { x, y }
            | PlanarError::NonSimpleFace { x, y }
            | PlanarError::DegenerateFace { x, y, .. } => vivas
                .iter()
                .copied()
                .filter(|&k| on_segment(candidates[k].a, candidates[k].b, (x, y), toca))
                .collect(),
            PlanarError::OutOfPaper { segment }
            | PlanarError::DegenerateSegment { segment }
            | PlanarError::NonFiniteCoordinate { segment } => {
                segment.checked_sub(originales.len()).map(|j| vivas[j]).into_iter().collect()
            }
            _ => Vec::new(),
        };
        if culpables.is_empty() {
            return Err(error.to_string());
        }
        vivas.retain(|k| !culpables.contains(k));
    };
    let tol = 10.0 * length_tolerance(&cp);
    let mut origin = Vec::with_capacity(cp.creases.len());
    for c in &cp.creases {
        if c.assignment == CreaseAssignment::Border {
            origin.push(Origin::Border);
            continue;
        }
        let (p, q) = (pos(&cp, c.v0), pos(&cp, c.v1));
        let o = fuentes
            .iter()
            .find(|(a, b, _)| on_segment(*a, *b, p, tol) && on_segment(*a, *b, q, tol))
            .map(|f| f.2)
            .ok_or("un tramo del patrón aumentado no tiene origen")?;
        origin.push(o);
    }
    let candidata = CreaseDomain { fold: FoldDomain::Optional, mv: MvDomain::Free };
    let domains: Vec<Option<CreaseDomain>> = origin
        .iter()
        .zip(&cp.creases)
        .map(|(o, c)| match *o {
            Origin::Border => None,
            Origin::Candidate(_) => Some(candidata),
            Origin::Original(i) if promotable(work, roles, i) => crease_domain(roles[i], true),
            Origin::Original(i) => {
                c.assignment.is_fold().then(|| crease_domain(roles[i], false)).flatten()
            }
        })
        .collect();
    let costs = (0..cp.creases.len())
        .filter(|&i| match origin[i] {
            Origin::Candidate(_) => true,
            Origin::Original(o) => promotable(work, roles, o),
            Origin::Border => false,
        })
        .collect();
    Ok(Augmented { cp, origin, domains, costs })
}

/// Componentes conexas (por vértices compartidos) de los pliegues `ids` de `cp`, cada una en el
/// orden de `ids`.
fn components(cp: &CreasePattern, ids: &[CreaseId]) -> Vec<Vec<CreaseId>> {
    fn raiz(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    let mut padre: Vec<usize> = (0..ids.len()).collect();
    for i in 0..ids.len() {
        for j in i + 1..ids.len() {
            let (a, b) = (&cp.creases[ids[i]], &cp.creases[ids[j]]);
            if a.v0 == b.v0 || a.v0 == b.v1 || a.v1 == b.v0 || a.v1 == b.v1 {
                let (ri, rj) = (raiz(&mut padre, i), raiz(&mut padre, j));
                padre[ri.max(rj)] = ri.min(rj);
            }
        }
    }
    let mut grupos: Vec<Vec<CreaseId>> = Vec::new();
    let mut de_raiz: HashMap<usize, usize> = HashMap::new();
    for (i, &id) in ids.iter().enumerate() {
        let r = raiz(&mut padre, i);
        let g = *de_raiz.entry(r).or_insert_with(|| {
            grupos.push(Vec::new());
            grupos.len() - 1
        });
        grupos[g].push(id);
    }
    grupos
}

/// Tramo con los extremos en orden.
fn ordered(a: P, b: P) -> (P, P) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

/// El cálculo de propuestas como máquina de estados (D6/D7), con el patrón de `InterpretJob`:
/// `step(n)` hace `n` unidades y el resultado NO depende del troceo.
///
/// Unidades: el ajuste a la rejilla (una, con dos planarizados); un vértice de las tablas de lo
/// dibujado (sobre la geometría de trabajo: la ajustada si hay ajuste); una rebanada del SAT local (solo si
/// ninguna tabla está vacía: su núcleo da los vértices defectuosos); los rayos y el patrón
/// aumentado (una, con un planarizado); un vértice de las tablas del aumentado; una llamada del
/// descenso al mínimo ([`CountDescent`]).
///
/// Tope declarado: `sat_conflict_cap` en cada SAT; agotado ⇒ `TooExpensive`, NUNCA un
/// `NotFound` ni un mínimo falso.
pub struct ProposalJob {
    lattice: Option<Lattice>,
    params: ProposalParams,
    /// La geometría de trabajo: una copia de la entrada, o la AJUSTADA (virtual) si hay ajuste;
    /// re-planarizada, así que sus índices NO son los de la entrada.
    work: CreasePattern,
    /// Rol de cada pliegue de `work`.
    work_roles: Vec<CreaseRole>,
    /// Dominios de `work` (las `Reference` sin promover, fuera: como en `InterpretJob`).
    domains: Vec<Option<CreaseDomain>>,
    /// Con ajuste: pliegue y vértice de la ENTRADA de cada pliegue y vértice de `work`, para
    /// devolver las propuestas en índices de la entrada. Sin ajuste, la identidad.
    origin: Option<(Vec<Option<CreaseId>>, Vec<VertexId>)>,
    /// El ajuste propuesto, si lo hay (va el primero de las propuestas).
    snap: Option<Proposal>,
    state: State,
}

impl ProposalJob {
    /// `roles` va en paralelo a `cp.creases`. `lattice`: la rejilla detectada (`None` = sin
    /// rejilla: no hay direcciones por las que completar).
    pub fn new(
        cp: &CreasePattern,
        roles: &[CreaseRole],
        lattice: Option<Lattice>,
        params: ProposalParams,
    ) -> Result<ProposalJob, ProposalError> {
        if roles.len() != cp.creases.len() {
            return Err(ProposalError::LengthMismatch {
                creases: cp.creases.len(),
                roles: roles.len(),
            });
        }
        Ok(ProposalJob {
            lattice,
            params,
            domains: domains_of(cp, roles),
            work: cp.clone(),
            work_roles: roles.to_vec(),
            origin: None,
            snap: None,
            state: State::Snap,
        })
    }

    /// Hace hasta `max_units` unidades (mínimo 1) y dice cómo va.
    pub fn step(&mut self, max_units: u64) -> ProposalStatus {
        let mut budget = max_units.max(1);
        while budget > 0 && !matches!(self.state, State::Done(_)) {
            self.unit();
            budget -= 1;
        }
        self.status()
    }

    fn status(&self) -> ProposalStatus {
        let cap = self.params.sat_conflict_cap;
        let (phase, done, total) = match &self.state {
            State::Done(o) => return ProposalStatus::Done(o.clone()),
            State::Snap => (ProposalPhase::Snap, 0, 1),
            State::Tables(j) => (ProposalPhase::Tables, j.done(), self.work.vertices.len() as u64),
            State::LocalSat(r, _) => (ProposalPhase::LocalSat, r.explored().min(cap), cap),
            State::Candidates(_) => (ProposalPhase::Candidates, 0, 1),
            State::CandidateTables(j, a, _) => {
                (ProposalPhase::CandidateTables, j.done(), a.cp.vertices.len() as u64)
            }
            State::Minimize(d, ..) => (ProposalPhase::Minimize, d.explored().min(cap), cap),
        };
        ProposalStatus::Running { phase, done, total }
    }

    /// El veredicto, con el ajuste (si lo hay) delante: no depende del SAT, así que también va
    /// con `TooExpensive` o `NotFound`.
    fn done(&self, rest: Vec<Proposal>, completion: CompletionStatus) -> State {
        let mut proposals: Vec<Proposal> = self.snap.iter().cloned().collect();
        proposals.extend(rest.into_iter().map(|p| self.to_input(p)));
        let completion = match (completion, &self.origin) {
            (CompletionStatus::NotFound { vertices }, Some((_, vo))) => {
                let mut vertices: Vec<VertexId> = vertices.iter().map(|&w| vo[w]).collect();
                vertices.sort_unstable();
                vertices.dedup();
                CompletionStatus::NotFound { vertices }
            }
            (c, _) => c,
        };
        State::Done(ProposalOutcome { proposals, completion })
    }

    /// Una propuesta calculada sobre `work`, en índices de la ENTRADA.
    fn to_input(&self, p: Proposal) -> Proposal {
        match (p, &self.origin) {
            (Proposal::PromoteReference { creases, requires_snap }, Some((co, _))) => {
                let mut creases: Vec<CreaseId> = creases.iter().filter_map(|&c| co[c]).collect();
                creases.sort_unstable();
                creases.dedup();
                Proposal::PromoteReference { creases, requires_snap }
            }
            (p, _) => p,
        }
    }

    /// UNA unidad de trabajo.
    fn unit(&mut self) {
        let state = std::mem::replace(
            &mut self.state,
            State::Done(ProposalOutcome {
                proposals: Vec::new(),
                completion: CompletionStatus::NotNeeded,
            }),
        );
        self.state = match state {
            State::Snap => {
                if let Some(l) = self.lattice {
                    let ajuste = snap_proposal(
                        &self.work,
                        &self.work_roles,
                        &self.domains,
                        &l,
                        self.params.snap_max_move_cells,
                    );
                    if let Some(s) = ajuste {
                        self.snap = Some(s.proposal);
                        self.domains = domains_of(&s.cp, &s.roles);
                        self.work = s.cp;
                        self.work_roles = s.roles;
                        self.lattice = Some(s.lattice);
                        self.origin = Some((s.crease_origin, s.vertex_origin));
                    }
                }
                let job = TableJob::new(&self.work, &self.domains, self.params.tables)
                    .expect("domains y cp.creases van en paralelo por construccion");
                State::Tables(job)
            }
            State::Tables(mut job) => {
                if job.step(1) != TableStatus::Done {
                    State::Tables(job)
                } else {
                    let tables = job.into_tables().expect("TableStatus::Done implica tablas");
                    self.after_tables(&tables)
                }
            }
            State::LocalSat(mut run, activations) => match run.step() {
                None => State::LocalSat(run, activations),
                Some(SatResult::Sat) => self.done(Vec::new(), CompletionStatus::NotNeeded),
                Some(SatResult::Undef) => self
                    .done(Vec::new(), CompletionStatus::TooExpensive { explored: run.explored() }),
                Some(SatResult::Unsat) => {
                    let nucleo = run.solver.unsat_core();
                    let defectuosos = activations
                        .iter()
                        .filter(|a| nucleo.contains(&a.lit))
                        .map(|a| a.vertex)
                        .collect();
                    State::Candidates(defectuosos)
                }
            },
            State::Candidates(defectuosos) => self.candidates(defectuosos),
            State::CandidateTables(mut job, aug, defectuosos) => {
                if job.step(1) != TableStatus::Done {
                    State::CandidateTables(job, aug, defectuosos)
                } else {
                    let tables = job.into_tables().expect("TableStatus::Done implica tablas");
                    self.start_minimize(&tables, aug, defectuosos)
                }
            }
            State::Minimize(mut d, aug, folds, defectuosos) => match d.step() {
                DescentStatus::Running => State::Minimize(d, aug, folds, defectuosos),
                DescentStatus::Optimal { count } => self.minimal(&d, &aug, &folds, count),
                DescentStatus::Infeasible => {
                    self.done(Vec::new(), CompletionStatus::NotFound { vertices: defectuosos })
                }
                DescentStatus::TooExpensive { explored } => {
                    self.done(Vec::new(), CompletionStatus::TooExpensive { explored })
                }
            },
            done @ State::Done(_) => done,
        };
    }

    /// Tras las tablas de lo dibujado: los vértices con tabla vacía son los defectuosos; si no
    /// hay ninguno, decide el SAT local (con su núcleo, si es `Unsat`).
    fn after_tables(&self, tables: &LocalTables) -> State {
        let vacios: Vec<VertexId> = tables.not_flat().map(|(v, _)| v).collect();
        if !vacios.is_empty() {
            return State::Candidates(vacios);
        }
        let Encoding { solver, activations, .. } = encode(&self.work, &self.domains, tables)
            .expect("domains y cp.creases van en paralelo por construccion");
        let asunciones = activations.iter().map(|a| a.lit).collect();
        let run =
            SatRun::new(solver, asunciones, self.params.sat_slice, self.params.sat_conflict_cap);
        State::LocalSat(Box::new(run), activations)
    }

    /// Rayos desde los defectuosos y el patrón aumentado.
    fn candidates(&self, defectuosos: Vec<VertexId>) -> State {
        let rayos =
            self.lattice.map(|l| candidate_rays(&self.work, &defectuosos, &l)).unwrap_or_default();
        let hay_referencias =
            (0..self.work_roles.len()).any(|i| promotable(&self.work, &self.work_roles, i));
        if rayos.is_empty() && !hay_referencias {
            return self.done(Vec::new(), CompletionStatus::NotFound { vertices: defectuosos });
        }
        match augment(&self.work, &self.work_roles, &rayos) {
            Err(e) => self.done(Vec::new(), CompletionStatus::Unavailable(e)),
            Ok(aug) => {
                let job = TableJob::new(&aug.cp, &aug.domains, self.params.tables)
                    .expect("domains y cp.creases van en paralelo por construccion");
                State::CandidateTables(job, Box::new(aug), defectuosos)
            }
        }
    }

    /// Codifica el aumentado (lo que tiene coste prueba primero «sin plegar») y arranca el
    /// descenso. Un vértice con la tabla vacía en el aumentado no lo arregla ninguna elección.
    fn start_minimize(
        &self,
        tables: &LocalTables,
        aug: Box<Augmented>,
        defectuosos: Vec<VertexId>,
    ) -> State {
        if tables.not_flat().next().is_some() {
            return self.done(Vec::new(), CompletionStatus::NotFound { vertices: defectuosos });
        }
        let mut primero_sin_plegar = vec![false; aug.cp.creases.len()];
        for &c in &aug.costs {
            primero_sin_plegar[c] = true;
        }
        let Encoding { solver, creases, activations, .. } =
            encode_preferring(&aug.cp, &aug.domains, tables, &primero_sin_plegar)
                .expect("domains y cp.creases van en paralelo por construccion");
        let folds: Vec<Lit> = aug
            .costs
            .iter()
            .map(|&c| creases[c].expect("un pliegue con coste participa").fold)
            .collect();
        let asunciones = activations.iter().map(|a| a.lit).collect();
        let d = CountDescent::new(
            solver,
            asunciones,
            folds.clone(),
            self.params.sat_slice,
            self.params.sat_conflict_cap,
        );
        State::Minimize(Box::new(d), aug, folds, defectuosos)
    }

    /// Las propuestas del mínimo: cada grupo CONEXO de referencias elegidas es una promoción, y
    /// cada grupo CONEXO de tramos candidatos elegidos, una completación (aceptar medio grupo
    /// dejaría un vértice impar). Orden: promociones, luego completaciones.
    fn minimal(&self, d: &CountDescent, aug: &Augmented, folds: &[Lit], count: usize) -> State {
        let requires_snap = self.snap.is_some();
        if count == 0 {
            return self.done(Vec::new(), CompletionStatus::NotNeeded);
        }
        let elegidos: Vec<CreaseId> = aug
            .costs
            .iter()
            .zip(folds)
            .filter(|(_, &f)| d.best_value(f))
            .map(|(&c, _)| c)
            .collect();
        let (refs, nuevos): (Vec<CreaseId>, Vec<CreaseId>) =
            elegidos.into_iter().partition(|&c| matches!(aug.origin[c], Origin::Original(_)));
        let mut out = Vec::new();
        for grupo in components(&aug.cp, &refs) {
            let mut creases: Vec<CreaseId> = grupo
                .iter()
                .filter_map(|&c| match aug.origin[c] {
                    Origin::Original(i) => Some(i),
                    _ => None,
                })
                .collect();
            creases.sort_unstable();
            creases.dedup();
            out.push(Proposal::PromoteReference { creases, requires_snap });
        }
        out.sort_by_key(|p| match p {
            Proposal::PromoteReference { creases, .. } => creases.first().copied(),
            _ => None,
        });
        let mut completaciones: Vec<(Vec<(P, P)>, Proposal)> = components(&aug.cp, &nuevos)
            .into_iter()
            .map(|grupo| {
                let mut segments: Vec<(P, P)> = grupo
                    .iter()
                    .map(|&c| {
                        let c = &aug.cp.creases[c];
                        ordered(pos(&aug.cp, c.v0), pos(&aug.cp, c.v1))
                    })
                    .collect();
                segments.sort_by(|x, y| x.partial_cmp(y).expect("coordenadas finitas"));
                (segments.clone(), Proposal::Completion { segments, requires_snap })
            })
            .collect();
        completaciones.sort_by(|x, y| x.0.partial_cmp(&y.0).expect("coordenadas finitas"));
        out.extend(completaciones.into_iter().map(|(_, p)| p));
        self.done(out, CompletionStatus::Minimal { tramos: count })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assignment::job::{
        InterpretJob, InterpretOutcome, InterpretParams, InterpretStatus,
    };
    use crate::assignment::role::CreaseRole;
    use crate::cp::CreasePattern;
    use crate::planar::{planarize, Segment};

    type P = (f64, f64);

    fn cerca(a: P, b: P) -> bool {
        (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
    }

    /// Índice del vértice en `p`.
    fn v(cp: &CreasePattern, p: P) -> usize {
        cp.vertices
            .iter()
            .position(|x| cerca((x.position.x, x.position.y), p))
            .unwrap_or_else(|| panic!("no hay vértice en {p:?}"))
    }

    /// Papel `n`×`n` con las rectas x = 1..n-1 e y = 1..n-1 (un plisado cruzado), SIN los
    /// tramos de `quitar` (cada uno entre dos vértices vecinos de la rejilla).
    pub(crate) fn plisado(n: usize, quitar: &[(P, P)]) -> CreasePattern {
        let mut segs = Vec::new();
        for k in 1..n {
            let k = k as f64;
            for j in 0..n {
                let (j0, j1) = (j as f64, j as f64 + 1.0);
                for (a, b) in [((k, j0), (k, j1)), ((j0, k), (j1, k))] {
                    let fuera = quitar.iter().any(|&(p, q)| {
                        (cerca(p, a) && cerca(q, b)) || (cerca(p, b) && cerca(q, a))
                    });
                    if !fuera {
                        segs.push(Segment::valley(a, b));
                    }
                }
            }
        }
        planarize(n as f64, &segs).expect("planariza")
    }

    fn tiene(c: &[Candidate], a: P, b: P, level: u8) -> bool {
        c.iter().any(|x| {
            x.level == level
                && ((cerca(x.a, a) && cerca(x.b, b)) || (cerca(x.a, b) && cerca(x.b, a)))
        })
    }

    #[test]
    fn candidatas_rayos_por_direcciones_de_rejilla() {
        let ortogonal = Lattice { origin: (0.0, 0.0), cell: (1.0, 1.0), diagonals: false };
        let con_diagonales = Lattice { diagonals: true, ..ortogonal };

        // (1) Plisado 4×4 sin el tramo (1,2)-(2,2): sus dos extremos son impares. Con la rejilla
        // ortogonal la ÚNICA dirección libre de cada uno es la del tramo que falta, y el rayo se
        // para en el SIGUIENTE vértice: una sola candidata (las dos coinciden), de nivel 1.
        let cp = plisado(4, &[((1.0, 2.0), (2.0, 2.0))]);
        let defectuosos = [v(&cp, (1.0, 2.0)), v(&cp, (2.0, 2.0))];
        let c = candidate_rays(&cp, &defectuosos, &ortogonal);
        assert_eq!(c.len(), 1, "{c:?}");
        assert!(tiene(&c, (1.0, 2.0), (2.0, 2.0), 1));

        // (2) Un rayo que choca con el INTERIOR de un pliegue se para ahí (punto en T, nuevo
        // vértice impar) y sigue un nivel más, hasta el siguiente pliegue; NO hay tercer nivel.
        let cp = planarize(
            4.0,
            &[
                Segment::valley((2.0, 0.0), (2.0, 4.0)),
                Segment::valley((0.0, 1.0), (2.0, 1.0)),
                Segment::valley((3.0, 0.0), (3.0, 4.0)),
                Segment::valley((3.5, 0.0), (3.5, 4.0)),
            ],
        )
        .expect("planariza");
        let c = candidate_rays(&cp, &[v(&cp, (2.0, 1.0))], &ortogonal);
        assert_eq!(c.len(), 2, "{c:?}");
        assert!(tiene(&c, (2.0, 1.0), (3.0, 1.0), 1));
        assert!(tiene(&c, (3.0, 1.0), (3.5, 1.0), 2));

        // (3) Con diagonales: las ocho direcciones de la rejilla, cada rayo hasta lo PRIMERO que
        // toca (vértice, pliegue o borde), y el segundo nivel desde los extremos interiores.
        let cp = plisado(4, &[((1.0, 2.0), (2.0, 2.0))]);
        let defectuosos = [v(&cp, (1.0, 2.0)), v(&cp, (2.0, 2.0))];
        let c = candidate_rays(&cp, &defectuosos, &con_diagonales);
        for (a, b) in [
            ((1.0, 2.0), (2.0, 2.0)),
            ((1.0, 2.0), (2.0, 3.0)),
            ((1.0, 2.0), (2.0, 1.0)),
            ((1.0, 2.0), (0.0, 3.0)),
            ((1.0, 2.0), (0.0, 1.0)),
            ((2.0, 2.0), (3.0, 3.0)),
            ((2.0, 2.0), (3.0, 1.0)),
            ((2.0, 2.0), (1.0, 3.0)),
            ((2.0, 2.0), (1.0, 1.0)),
        ] {
            assert!(tiene(&c, a, b, 1), "falta {a:?}-{b:?} de nivel 1: {c:?}");
        }
        assert_eq!(c.iter().filter(|x| x.level == 1).count(), 9, "{c:?}");
        // Desde (2,3), extremo interior de un nivel 1: las diagonales que no son la de vuelta.
        assert!(tiene(&c, (2.0, 3.0), (3.0, 4.0), 2));
        assert!(tiene(&c, (2.0, 3.0), (1.0, 4.0), 2));
        assert!(tiene(&c, (2.0, 3.0), (3.0, 2.0), 2));
        // Desde un extremo en el BORDE no sale nada.
        assert!(!c
            .iter()
            .any(|x| x.level == 2 && (cerca(x.a, (0.0, 3.0)) || cerca(x.b, (0.0, 3.0)))));
        // Todas por direcciones de la rejilla, de un solo paso (ningún pliegue las corta por
        // dentro) y con los extremos sobre lo dibujado.
        for x in &c {
            let (dx, dy) = (x.b.0 - x.a.0, x.b.1 - x.a.1);
            assert!(dx.abs() < 1e-9 || dy.abs() < 1e-9 || (dx.abs() - dy.abs()).abs() < 1e-9);
            assert!(x.level == 1 || x.level == 2);
            for p in [x.a, x.b] {
                assert!((p.0 - p.0.round()).abs() < 1e-9 && (p.1 - p.1.round()).abs() < 1e-9);
            }
            let largo = dx.abs().max(dy.abs());
            assert!((largo - 1.0).abs() < 1e-9, "en este plisado todo rayo mide una celda: {x:?}");
        }
    }

    fn ortogonal() -> Lattice {
        Lattice { origin: (0.0, 0.0), cell: (1.0, 1.0), diagonals: false }
    }

    fn con_diagonales() -> Lattice {
        Lattice { diagonals: true, ..ortogonal() }
    }

    /// Rol `rol` en los pliegues M/V y `Border` en el resto.
    fn roles_de(cp: &CreasePattern, rol: CreaseRole) -> Vec<CreaseRole> {
        cp.creases
            .iter()
            .map(|c| if c.assignment.is_fold() { rol } else { CreaseRole::Border })
            .collect()
    }

    /// Índice del pliegue entre `a` y `b`.
    fn pliegue(cp: &CreasePattern, a: P, b: P) -> usize {
        let (va, vb) = (v(cp, a), v(cp, b));
        cp.creases
            .iter()
            .position(|c| (c.v0 == va && c.v1 == vb) || (c.v0 == vb && c.v1 == va))
            .unwrap_or_else(|| panic!("no hay pliegue {a:?}-{b:?}"))
    }

    fn correr_con(
        cp: &CreasePattern,
        roles: &[CreaseRole],
        lattice: Option<Lattice>,
        params: ProposalParams,
        por_paso: u64,
    ) -> ProposalOutcome {
        let mut job = ProposalJob::new(cp, roles, lattice, params).expect("job");
        for _ in 0..1_000_000 {
            if let ProposalStatus::Done(o) = job.step(por_paso) {
                return o;
            }
        }
        panic!("no termina");
    }

    /// El veredicto con `step(1)` y con `step(∞)`: tienen que ser el MISMO.
    fn correr(
        cp: &CreasePattern,
        roles: &[CreaseRole],
        lattice: Option<Lattice>,
    ) -> ProposalOutcome {
        let params = ProposalParams::default();
        let a = correr_con(cp, roles, lattice, params, 1);
        let b = correr_con(cp, roles, lattice, params, u64::MAX);
        assert_eq!(a, b, "el troceo cambió el resultado");
        a
    }

    /// Huella de la geometría (la regla de oro: la entrada no cambia).
    fn huella(cp: &CreasePattern) -> String {
        serde_json::to_string(cp).expect("serializa")
    }

    /// Las completaciones del veredicto, con su `requires_snap`.
    fn completaciones(o: &ProposalOutcome) -> Vec<(Vec<(P, P)>, bool)> {
        o.proposals
            .iter()
            .filter_map(|p| match p {
                Proposal::Completion { segments, requires_snap } => {
                    Some((segments.clone(), *requires_snap))
                }
                _ => None,
            })
            .collect()
    }

    /// Mismas completaciones (las coordenadas salen de `planar`: iguales salvo ULPs).
    fn mismas(a: &[(Vec<(P, P)>, bool)], b: &[(Vec<(P, P)>, bool)]) -> bool {
        a.len() == b.len()
            && a.iter().zip(b).all(|((sa, ra), (sb, rb))| {
                ra == rb
                    && sa.len() == sb.len()
                    && sa.iter().zip(sb).all(|(x, y)| cerca(x.0, y.0) && cerca(x.1, y.1))
            })
    }

    #[test]
    fn completacion_minima_propone_ese_pliegue() {
        // Quitar UN tramo de un plisado cruzado deja sus dos extremos impares; la completación
        // mínima (1 tramo) es ESE tramo, con o sin diagonales en la rejilla (con diagonales hay
        // más candidatas, y ninguna de un solo tramo cierra los dos).
        for (quitado, rejilla) in [
            (((1.0, 2.0), (2.0, 2.0)), ortogonal()),
            (((1.0, 2.0), (2.0, 2.0)), con_diagonales()),
            (((2.0, 1.0), (2.0, 2.0)), con_diagonales()),
            (((3.0, 2.0), (3.0, 3.0)), con_diagonales()),
        ] {
            let cp = plisado(4, &[quitado]);
            let antes = huella(&cp);
            let roles = roles_de(&cp, CreaseRole::Ridge);
            let o = correr(&cp, &roles, Some(rejilla));
            assert_eq!(o.completion, CompletionStatus::Minimal { tramos: 1 }, "{quitado:?}");
            assert_eq!(o.proposals.len(), 1, "{o:?}");
            assert!(mismas(&completaciones(&o), &[(vec![quitado], false)]), "{quitado:?}: {o:?}");
            assert_eq!(huella(&cp), antes, "la entrada no cambia");
        }
        // Dos tramos que faltan, lejos uno del otro: DOS propuestas (aceptables por separado),
        // y el mínimo cuenta los dos.
        let quitados = [((1.0, 2.0), (2.0, 2.0)), ((3.0, 3.0), (3.0, 4.0))];
        let cp = plisado(5, &quitados);
        let roles = roles_de(&cp, CreaseRole::Ridge);
        let o = correr(&cp, &roles, Some(con_diagonales()));
        assert_eq!(o.completion, CompletionStatus::Minimal { tramos: 2 });
        assert_eq!(o.proposals.len(), 2, "{o:?}");
        let esperadas: Vec<(Vec<(P, P)>, bool)> =
            quitados.iter().map(|&q| (vec![q], false)).collect();
        assert!(mismas(&completaciones(&o), &esperadas), "{o:?}");
        // Dos tramos SEGUIDOS que faltan: (2,2) queda par y los extremos, impares. El mínimo son
        // los dos tramos, y van en UNA propuesta (aceptar medio dejaría (2,2) impar).
        let seguidos = [((1.0, 2.0), (2.0, 2.0)), ((2.0, 2.0), (3.0, 2.0))];
        let cp = plisado(4, &seguidos);
        let roles = roles_de(&cp, CreaseRole::Ridge);
        let o = correr(&cp, &roles, Some(ortogonal()));
        assert_eq!(o.completion, CompletionStatus::Minimal { tramos: 2 });
        assert!(mismas(&completaciones(&o), &[(seguidos.to_vec(), false)]), "{o:?}");
        // Sin rejilla no hay candidatas: no se inventa ninguna dirección.
        let cp = plisado(4, &[((1.0, 2.0), (2.0, 2.0))]);
        let roles = roles_de(&cp, CreaseRole::Ridge);
        let o = correr(&cp, &roles, None);
        assert!(o.proposals.is_empty());
        assert!(matches!(o.completion, CompletionStatus::NotFound { .. }), "{:?}", o.completion);
    }

    #[test]
    fn promover_referencia_solo_en_propuesta() {
        // El tramo (1,2)-(2,2) del plisado está, pero es una REFERENCIA (gris): sin promover no
        // participa, así que el cálculo de asignación ve dos impares.
        let rejilla = Some(con_diagonales());
        for como_flat in [false, true] {
            let mut cp = plisado(4, &[]);
            let gris = pliegue(&cp, (1.0, 2.0), (2.0, 2.0));
            if como_flat {
                // El caso `.cp` código 4: la referencia llega ya sin M/V.
                cp.creases[gris].assignment = CreaseAssignment::Flat;
            }
            let mut roles = roles_de(&cp, CreaseRole::Ridge);
            roles[gris] = CreaseRole::Reference;
            let antes = huella(&cp);
            // Para la PROPUESTA entra como candidata (y sale más barata que cualquier rayo nuevo,
            // que además no puede ir por donde ella ya está).
            let o = correr(&cp, &roles, rejilla);
            assert_eq!(o.completion, CompletionStatus::Minimal { tramos: 1 }, "flat {como_flat}");
            assert_eq!(
                o.proposals,
                vec![Proposal::PromoteReference { creases: vec![gris], requires_snap: false }],
                "flat {como_flat}"
            );
            assert_eq!(huella(&cp), antes, "proponer no promueve nada");
            // Y el cálculo de asignación la sigue dejando FUERA: los dos impares siguen ahí.
            let mut job = InterpretJob::new(&cp, &roles, InterpretParams::default()).expect("job");
            let veredicto = loop {
                if let InterpretStatus::Done(o) = job.step(u64::MAX) {
                    break o;
                }
            };
            match veredicto {
                InterpretOutcome::NotFlat { vertices, .. } => {
                    let mut vs: Vec<usize> = vertices.iter().map(|x| x.vertex).collect();
                    vs.sort_unstable();
                    let mut esperados = vec![v(&cp, (1.0, 2.0)), v(&cp, (2.0, 2.0))];
                    esperados.sort_unstable();
                    assert_eq!(vs, esperados, "flat {como_flat}");
                }
                otro => panic!("la referencia sin promover no participa: {otro:?}"),
            }
            assert_eq!(job.pending_references(), vec![gris]);
        }
        // Una referencia que NO hace falta no se propone: el patrón ya cierra sin ella.
        let cp = planarize(
            4.0,
            &[
                Segment::valley((2.0, 0.0), (2.0, 4.0)),
                Segment::valley((0.0, 2.0), (4.0, 2.0)),
                Segment {
                    p1: (0.0, 0.0),
                    p2: (2.0, 2.0),
                    assignment: crate::planar::SegmentAssignment::Unfolded,
                },
            ],
        )
        .expect("planariza");
        let mut roles = roles_de(&cp, CreaseRole::Ridge);
        for (i, c) in cp.creases.iter().enumerate() {
            if c.assignment == CreaseAssignment::Flat {
                roles[i] = CreaseRole::Reference;
            }
        }
        let o = correr(&cp, &roles, rejilla);
        assert_eq!(
            o,
            ProposalOutcome { proposals: Vec::new(), completion: CompletionStatus::NotNeeded }
        );
    }

    /// Mueve los vértices de `cp` que están en `ruido` (posición exacta → desplazamiento): el
    /// ruido de un import (la topología es la curada; las coordenadas, no).
    fn con_ruido(cp: &CreasePattern, ruido: &[(P, P)]) -> CreasePattern {
        let mut out = cp.clone();
        for &(p, d) in ruido {
            let i = v(cp, p);
            out.vertices[i].position = nalgebra::Point2::new(p.0 + d.0, p.1 + d.1);
        }
        out
    }

    fn snap_de(o: &ProposalOutcome) -> Option<(&[VertexMove], usize, usize)> {
        o.proposals.iter().find_map(|p| match p {
            Proposal::Snap { moves, kawasaki_before, kawasaki_after } => {
                Some((moves.as_slice(), *kawasaki_before, *kawasaki_after))
            }
            _ => None,
        })
    }

    #[test]
    fn ajuste_a_rejilla_una_propuesta() {
        let ruido =
            [((1.0, 1.0), (0.03, -0.02)), ((2.0, 2.0), (-0.04, 0.01)), ((3.0, 2.0), (0.02, 0.05))];
        // (1) Ruido ≤ umbral en un plisado que pliega: UNA propuesta con TODOS los movimientos
        // (de la posición ruidosa al punto exacto), que baja Kawasaki a cero; nada más.
        let limpio = plisado(4, &[]);
        let cp = con_ruido(&limpio, &ruido);
        let antes = huella(&cp);
        let roles = roles_de(&cp, CreaseRole::Ridge);
        let o = correr(&cp, &roles, Some(ortogonal()));
        assert_eq!(o.proposals.len(), 1, "{o:?}");
        let (moves, kb, ka) = snap_de(&o).expect("propuesta de ajuste");
        assert_eq!(moves.len(), ruido.len());
        for &(p, d) in &ruido {
            let m = moves.iter().find(|m| m.vertex == v(&limpio, p)).expect("movimiento");
            assert!(cerca(m.to, p) && cerca(m.from, (p.0 + d.0, p.1 + d.1)), "{m:?}");
        }
        assert!(kb > 0 && ka == 0, "baja Kawasaki: {kb} → {ka}");
        assert_eq!(o.completion, CompletionStatus::NotNeeded);
        assert_eq!(huella(&cp), antes, "proponer no mueve nada");

        // (2) Ruido + un tramo que falta: el ajuste, y la completación calculada sobre la
        // geometría AJUSTADA (virtual), con sus coordenadas exactas y `requires_snap`.
        let cp = con_ruido(&plisado(4, &[((1.0, 2.0), (2.0, 2.0))]), &ruido);
        let roles = roles_de(&cp, CreaseRole::Ridge);
        let o = correr(&cp, &roles, Some(con_diagonales()));
        assert!(snap_de(&o).is_some(), "{o:?}");
        assert_eq!(o.completion, CompletionStatus::Minimal { tramos: 1 });
        assert_eq!(o.proposals.len(), 2, "{o:?}");
        assert!(matches!(o.proposals[0], Proposal::Snap { .. }), "el ajuste va el primero");
        assert!(mismas(&completaciones(&o), &[(vec![((1.0, 2.0), (2.0, 2.0))], true)]), "{o:?}");

        // (3) Ruido por ENCIMA del umbral: no es esta rejilla; no hay ajuste.
        let cp = con_ruido(&limpio, &[((2.0, 2.0), (0.3, 0.0))]);
        let roles = roles_de(&cp, CreaseRole::Ridge);
        assert!(snap_de(&correr(&cp, &roles, Some(ortogonal()))).is_none());

        // (4) Un ajuste que NO baja Kawasaki no se propone: una recta paralela desplazada
        // (sin vértices interiores) no tiene nada que arreglar.
        let cp = planarize(4.0, &[Segment::valley((2.03, 0.0), (2.03, 4.0))]).expect("planariza");
        let roles = roles_de(&cp, CreaseRole::Ridge);
        let o = correr(&cp, &roles, Some(ortogonal()));
        assert!(o.proposals.is_empty(), "{o:?}");

        // (5) DEGENERADO: dos trazos a 0,04 celdas caerían uno ENCIMA del otro (no es un muñón
        // que colapsa: es solape con longitud). Aunque otro vértice ruidoso sí mejoraría, no se
        // propone (11.1: no se funden trazos, solo puntos).
        let base = planarize(
            4.0,
            &[
                Segment::valley((2.0, 0.0), (2.0, 4.0)),
                Segment::valley((2.04, 0.0), (2.04, 4.0)),
                Segment::valley((1.0, 0.0), (1.0, 4.0)),
                Segment::valley((0.0, 1.0), (4.0, 1.0)),
            ],
        )
        .expect("planariza");
        let cp = con_ruido(&base, &[((1.0, 1.0), (0.03, 0.02))]);
        let roles = roles_de(&cp, CreaseRole::Ridge);
        assert!(snap_de(&correr(&cp, &roles, Some(ortogonal()))).is_none());

        // (6) Un extremo que caería sobre el INTERIOR de otro trazo tampoco: lo partiría y el
        // ajustado tendría MÁS pliegues que la entrada (11.1: el ajuste solo puede quitar), aunque
        // el ruido de (1,3) sí mejoraría.
        let base = planarize(
            4.0,
            &[
                Segment::valley((1.0, 0.0), (1.0, 4.0)),
                Segment::valley((0.0, 3.0), (4.0, 3.0)),
                Segment::valley((1.04, 2.0), (4.0, 2.0)),
                Segment::valley((1.04, 2.0), (4.0, 1.0)),
            ],
        )
        .expect("planariza");
        let cp = con_ruido(&base, &[((1.0, 3.0), (0.03, 0.02))]);
        let roles = roles_de(&cp, CreaseRole::Ridge);
        assert!(snap_de(&correr(&cp, &roles, Some(ortogonal()))).is_none());
    }

    /// 11.1 (decisión del usuario en la PARADA C): el ajuste mueve los EXTREMOS de los trazos
    /// (las rectas máximas del dibujo), re-planariza (los cruces se recalculan) y admite el
    /// COLAPSO de un muñón o la FUSIÓN de dos vértices que caen en el mismo punto de rejilla si
    /// los defectos bajan; con la celda CUADRADA cuando |cx − cy| es ruido; umbral 0,15 celdas.
    #[test]
    fn ajuste_por_extremos_colapsa_munones_y_usa_celda_cuadrada() {
        assert_eq!(SNAP_MAX_MOVE_CELLS, 0.15, "umbral fijado en la PARADA C");
        let munon = (1.97, 2.02);

        // (A) MUÑÓN: la recta y = 2 llega con ruido a (1,97, 2,02) y un tramo diminuto la une a
        // (2, 2). Ajustar los extremos lleva los dos al mismo punto: el muñón COLAPSA, el cruce
        // queda recto y Kawasaki baja de 2 a 0. UNA propuesta.
        let cp = planarize(
            4.0,
            &[
                Segment::valley((2.0, 0.0), (2.0, 4.0)),
                Segment::valley((2.0, 2.0), (4.0, 2.0)),
                Segment::valley((0.0, 2.0), munon),
                Segment::valley(munon, (2.0, 2.0)),
            ],
        )
        .expect("planariza");
        let antes = huella(&cp);
        let roles = roles_de(&cp, CreaseRole::Ridge);
        let o = correr(&cp, &roles, Some(ortogonal()));
        assert_eq!(o.proposals.len(), 1, "{o:?}");
        let (moves, kb, ka) = snap_de(&o).expect("el muñón se ofrece ajustar");
        let m = moves.iter().find(|m| m.vertex == v(&cp, munon)).expect("mueve el muñón");
        assert!(cerca(m.to, (2.0, 2.0)), "{m:?}");
        assert_eq!((kb, ka), (2, 0));
        assert_eq!(o.completion, CompletionStatus::NotNeeded);
        assert_eq!(huella(&cp), antes, "proponer no mueve nada");

        // (B) Tras el colapso, lo que se propone sobre la geometría AJUSTADA habla en índices de
        // la ENTRADA: la referencia gris que cierra el impar en (2, 2) es el pliegue de la
        // entrada, aunque el ajustado se haya re-planarizado con un pliegue menos.
        let cp = planarize(
            4.0,
            &[
                Segment::valley((2.0, 0.0), (2.0, 4.0)),
                Segment { p1: (2.0, 2.0), p2: (4.0, 2.0), assignment: SegmentAssignment::Unfolded },
                Segment::valley((0.0, 2.0), munon),
                Segment::valley(munon, (2.0, 2.0)),
            ],
        )
        .expect("planariza");
        let gris = pliegue(&cp, (2.0, 2.0), (4.0, 2.0));
        let mut roles = roles_de(&cp, CreaseRole::Ridge);
        roles[gris] = CreaseRole::Reference;
        let o = correr(&cp, &roles, Some(ortogonal()));
        assert!(snap_de(&o).is_some(), "{o:?}");
        assert_eq!(o.completion, CompletionStatus::Minimal { tramos: 1 }, "{o:?}");
        assert!(
            o.proposals
                .contains(&Proposal::PromoteReference { creases: vec![gris], requires_snap: true }),
            "{o:?}"
        );

        // (C) Celda CUADRADA: la rejilla inferida trae 2e-5 de diferencia entre lados (ruido).
        // Un vértice de grado 4 con rayos a 0°, 45°, 135° y 270° cumple Kawasaki en una rejilla
        // cuadrada; con la celda de la caja (no cuadrada) las diagonales se tuercen y NO. Se
        // ajusta a la cuadrada (todos los destinos en ella) y Kawasaki baja a 0.
        let cp = planarize(
            4.0,
            &[
                Segment::valley(munon, (4.0, 2.0)),
                Segment::valley(munon, (4.0, 4.0)),
                Segment::valley(munon, (0.0, 4.0)),
                Segment::valley(munon, (2.0, 0.0)),
            ],
        )
        .expect("planariza");
        let roles = roles_de(&cp, CreaseRole::Ridge);
        let caja = Lattice { cell: (1.0, 1.0 + 2e-5), ..con_diagonales() };
        let o = correr(&cp, &roles, Some(caja));
        let (moves, kb, ka) = snap_de(&o).expect("se ofrece con la celda cuadrada");
        assert_eq!((kb, ka), (1, 0));
        let c = 1.0 + 1e-5;
        for m in moves {
            for x in [m.to.0 / c, m.to.1 / c] {
                assert!(
                    (x - x.round()).abs() < 1e-9,
                    "destino fuera de la rejilla cuadrada: {m:?}"
                );
            }
        }

        // (E) Una fusión que cambia un defecto por otro NO se ofrece aunque el total baje: dos
        // impares que se funden en (2, 2) dejan un vértice de grado 4 que rompe Kawasaki
        // (impares 2 → 0, Kawasaki 0 → 1). Ningún defecto puede subir.
        let cp = planarize(
            4.0,
            &[
                Segment::valley((2.0, 0.0), (2.0, 2.0)),
                Segment::valley((2.0, 2.0), (4.0, 2.0)),
                Segment::valley(munon, (2.0, 2.0)),
                Segment::valley((0.0, 2.0), munon),
                Segment::valley(munon, (3.0, 4.0)),
            ],
        )
        .expect("planariza");
        let roles = roles_de(&cp, CreaseRole::Ridge);
        assert!(snap_de(&correr(&cp, &roles, Some(ortogonal()))).is_none());

        // (F) Lo mismo con Maekawa cuando la M/V está FIJADA (`MvReal`): los dos impares se funden
        // en un cruce recto de cuatro valles. Con M/V libre (crestas) se ofrece; fijada, no.
        let cp = planarize(
            4.0,
            &[
                Segment::valley((2.0, 0.0), (2.0, 2.0)),
                Segment::valley((2.0, 2.0), (4.0, 2.0)),
                Segment::valley(munon, (2.0, 2.0)),
                Segment::valley((0.0, 2.0), munon),
                Segment::valley(munon, (2.0, 4.0)),
            ],
        )
        .expect("planariza");
        let crestas = roles_de(&cp, CreaseRole::Ridge);
        assert!(snap_de(&correr(&cp, &crestas, Some(ortogonal()))).is_some());
        let fijadas = roles_de(&cp, CreaseRole::MvReal);
        assert!(snap_de(&correr(&cp, &fijadas, Some(ortogonal()))).is_none());

        // (G) Un vértice que el ajustado no puede cerrar se informa con su índice de la ENTRADA:
        // tras colapsar el muñón, (2, 2) queda de grado 5 con las cuatro direcciones de la
        // rejilla ocupadas, así que no hay completación.
        let cp = planarize(
            4.0,
            &[
                Segment::valley((2.0, 0.0), (2.0, 4.0)),
                Segment::valley((2.0, 2.0), (4.0, 2.0)),
                Segment::valley((0.0, 2.0), munon),
                Segment::valley(munon, (2.0, 2.0)),
                Segment::valley((2.0, 2.0), (3.0, 4.0)),
            ],
        )
        .expect("planariza");
        let roles = roles_de(&cp, CreaseRole::Ridge);
        let o = correr(&cp, &roles, Some(ortogonal()));
        assert!(snap_de(&o).is_some(), "{o:?}");
        let CompletionStatus::NotFound { vertices } = &o.completion else {
            panic!("sin completación posible: {o:?}")
        };
        assert_eq!(vertices.len(), 1, "{o:?}");
        let p = pos(&cp, vertices[0]);
        assert!((p.0 - 2.0).hypot(p.1 - 2.0) < 0.05, "el vértice de la entrada en (2, 2): {p:?}");

        // (D) El umbral es 0,15 celdas sobre los extremos: 0,12 se ofrece, 0,16 no.
        let limpio = plisado(4, &[]);
        let roles = roles_de(&limpio, CreaseRole::Ridge);
        let cp = con_ruido(&limpio, &[((2.0, 2.0), (0.12, 0.0))]);
        assert!(snap_de(&correr(&cp, &roles, Some(ortogonal()))).is_some());
        let cp = con_ruido(&limpio, &[((2.0, 2.0), (0.16, 0.0))]);
        assert!(snap_de(&correr(&cp, &roles, Some(ortogonal()))).is_none());
    }

    /// 11.3a (de la 5.8b): en el dragón de Lang la completación salía
    /// `Unavailable("Mountain sobre Valley")`: un rayo de nivel 2 salía de un punto en T sobre un
    /// pliegue CASI colineal con la rejilla (inclinado por el ruido del dibujo) y corría pegado a
    /// él, a milésimas; el planarizado los veía solapados con asignaciones distintas y el cálculo
    /// se rendía. Una dirección de la rejilla que sigue un pliegue dentro del RUIDO de la rejilla
    /// (`SNAP_MAX_MOVE_CELLS` celdas de desvío en su extremo) está OCUPADA: no hay candidata ahí.
    #[test]
    fn completacion_con_candidata_casi_colineal() {
        // Papel 4×4, rejilla de 1. Un monte A casi horizontal (y = 2 → 2,0004 de borde a borde:
        // 1e-4 rad, ruido de dibujo) y dos valles verticales en x = 1 y x = 3. El vértice (2,1)
        // (un valle que baja al borde y otro que va a x = 1) es defectuoso; su rayo hacia arriba
        // toca A por DENTRO en (2; 2,0002) y de ese punto en T saldrían rayos de nivel 2 a lo
        // largo de A, a 1e-4 de él.
        let inclinado = 4e-4;
        let cp = planarize(
            4.0,
            &[
                Segment::mountain((0.0, 2.0), (4.0, 2.0 + inclinado)),
                Segment::valley((1.0, 0.0), (1.0, 4.0)),
                Segment::valley((3.0, 0.0), (3.0, 4.0)),
                Segment::valley((2.0, 0.0), (2.0, 1.0)),
                Segment::valley((2.0, 1.0), (1.0, 1.0)),
            ],
        )
        .expect("planariza");
        let defectuoso = v(&cp, (2.0, 1.0));
        let c = candidate_rays(&cp, &[defectuoso], &ortogonal());
        let t = (2.0, 2.0 + inclinado / 2.0);
        assert!(tiene(&c, (2.0, 1.0), t, 1), "el rayo hacia arriba se para en A: {c:?}");
        // Ninguna candidata corre pegada a A: su desvío respecto de la recta de A es ruido.
        let sobre_a = |p: P| (p.1 - (2.0 + inclinado * p.0 / 4.0)).abs() < 1e-3;
        for x in &c {
            assert!(
                !(sobre_a(x.a) && sobre_a(x.b)),
                "candidata casi colineal con un pliegue dibujado: {x:?}"
            );
        }
        // Y el cálculo de propuestas no se rinde (`Unavailable`): o propone o dice que no hay.
        let roles = roles_de(&cp, CreaseRole::Ridge);
        let o = correr(&cp, &roles, Some(ortogonal()));
        assert!(!matches!(o.completion, CompletionStatus::Unavailable(_)), "{:?}", o.completion);
    }

    /// 11.3a: una candidata que no planariza con lo dibujado (aquí, un valle encima de un monte)
    /// se DESCARTA y el aumentado se rehace con las demás; no tumba el cálculo.
    #[test]
    fn aumentado_descarta_la_candidata_que_no_planariza() {
        let cp = planarize(
            4.0,
            &[Segment::mountain((0.0, 2.0), (4.0, 2.0)), Segment::valley((1.0, 0.0), (1.0, 2.0))],
        )
        .expect("planariza");
        let roles = roles_de(&cp, CreaseRole::Ridge);
        let encima = Candidate { a: (1.0, 2.0), b: (2.0, 2.0), level: 1 };
        let buena = Candidate { a: (2.0, 0.0), b: (2.0, 2.0), level: 1 };
        // Un tramo de largo nulo (`planar` lo rechaza por su índice, no por un sitio).
        let nula = Candidate { a: (3.0, 0.0), b: (3.0, 1e-14), level: 1 };
        let aug = augment(&cp, &roles, &[encima, buena, nula]).expect("se descartan las malas");
        assert!(aug.origin.contains(&Origin::Candidate(1)), "la buena sigue: {:?}", aug.origin);
        assert!(!aug.origin.contains(&Origin::Candidate(0)), "la que choca, fuera");
        assert!(!aug.origin.contains(&Origin::Candidate(2)), "la nula, fuera");
        // Una candidata colgante (acaba en el aire) también se descarta.
        let roto = planarize(4.0, &[Segment::mountain((0.0, 2.0), (4.0, 2.0))]).expect("planariza");
        let roles = roles_de(&roto, CreaseRole::Ridge);
        let colgante = Candidate { a: (1.0, 2.0), b: (1.0, 3.0), level: 1 };
        assert!(augment(&roto, &roles, &[colgante]).is_ok_and(|a| a.costs.is_empty()));
    }

    #[test]
    fn patron_limpio_sin_propuestas() {
        let vacio =
            ProposalOutcome { proposals: Vec::new(), completion: CompletionStatus::NotNeeded };
        // Miura 3×3 (fixture): con su M/V real y con M/V libre; sin rejilla y con una rejilla que
        // no es la suya (algún vértice queda lejos de todo punto: no hay ajuste).
        let miura = CreasePattern::from_json_str(include_str!("../tests/fixtures/miura_3x3.json"))
            .expect("fixture");
        for rol in [CreaseRole::MvReal, CreaseRole::Free, CreaseRole::Ridge] {
            let roles = roles_de(&miura, rol);
            for rejilla in
                [None, Some(Lattice { origin: (0.0, 0.0), cell: (0.25, 0.25), diagonals: true })]
            {
                assert_eq!(correr(&miura, &roles, rejilla), vacio, "miura {rol:?} {rejilla:?}");
            }
        }
        // Waterbomb sintético (dos diagonales y dos medianas) sobre SU rejilla, con diagonales:
        // todo está ya en la rejilla y pliega.
        let waterbomb = planarize(
            2.0,
            &[
                Segment::valley((0.0, 0.0), (2.0, 2.0)),
                Segment::valley((0.0, 2.0), (2.0, 0.0)),
                Segment::mountain((1.0, 0.0), (1.0, 2.0)),
                Segment::mountain((0.0, 1.0), (2.0, 1.0)),
            ],
        )
        .expect("planariza");
        for rol in [CreaseRole::Free, CreaseRole::Ridge] {
            let roles = roles_de(&waterbomb, rol);
            for rejilla in [None, Some(con_diagonales())] {
                assert_eq!(correr(&waterbomb, &roles, rejilla), vacio, "waterbomb {rol:?}");
            }
        }
        // Y el plisado cruzado completo.
        let cp = plisado(4, &[]);
        let roles = roles_de(&cp, CreaseRole::Ridge);
        assert_eq!(correr(&cp, &roles, Some(con_diagonales())), vacio);
    }

    #[test]
    fn proposal_job_independiente_del_troceo() {
        let ruido = [((1.0, 1.0), (0.03, -0.02)), ((2.0, 2.0), (-0.04, 0.01))];
        let mut casos: Vec<(CreasePattern, Vec<CreaseRole>, Option<Lattice>)> = Vec::new();
        // Plisados con tramos que faltan (sueltos, seguidos, varios), con y sin ruido.
        let quitas: [&[(P, P)]; 4] = [
            &[((1.0, 2.0), (2.0, 2.0))],
            &[((1.0, 2.0), (2.0, 2.0)), ((2.0, 2.0), (3.0, 2.0))],
            &[((1.0, 1.0), (1.0, 2.0)), ((2.0, 3.0), (3.0, 3.0)), ((3.0, 1.0), (3.0, 2.0))],
            &[((1.0, 2.0), (2.0, 2.0)), ((2.0, 2.0), (2.0, 3.0))],
        ];
        for quita in quitas {
            for n in [4, 5] {
                let cp = plisado(n, quita);
                let r = roles_de(&cp, CreaseRole::Ridge);
                casos.push((cp.clone(), r.clone(), Some(con_diagonales())));
                casos.push((con_ruido(&cp, &ruido), r, Some(con_diagonales())));
            }
        }
        // La referencia gris (marcador `Flat`).
        let mut gris = plisado(4, &[]);
        let g = pliegue(&gris, (1.0, 2.0), (2.0, 2.0));
        gris.creases[g].assignment = CreaseAssignment::Flat;
        let mut r = roles_de(&plisado(4, &[]), CreaseRole::Ridge);
        r[g] = CreaseRole::Reference;
        casos.push((gris, r, Some(con_diagonales())));

        let mut caros = 0;
        for (k, (cp, roles, rejilla)) in casos.iter().enumerate() {
            // Troceo: el mismo veredicto con cualquier `step(n)` (y con la rebanada mínima).
            let base = correr_con(cp, roles, *rejilla, ProposalParams::default(), u64::MAX);
            assert!(
                matches!(base.completion, CompletionStatus::Minimal { .. }),
                "caso {k}: {base:?}"
            );
            for por_paso in [1, 3] {
                let o = correr_con(cp, roles, *rejilla, ProposalParams::default(), por_paso);
                assert_eq!(o, base, "caso {k}, step({por_paso})");
            }
            let fina = ProposalParams { sat_slice: 1, ..ProposalParams::default() };
            assert_eq!(correr_con(cp, roles, *rejilla, fina, 1), base, "caso {k}, rebanada 1");
            // Tope declarado (0 conflictos): o decide igual sin necesitar ninguno, o dice
            // `TooExpensive`; NUNCA otro veredicto. Y el ajuste, que no es del SAT, se conserva.
            let tope =
                ProposalParams { sat_slice: 1, sat_conflict_cap: 0, ..ProposalParams::default() };
            let o = correr_con(cp, roles, *rejilla, tope, 1);
            assert_eq!(
                o,
                correr_con(cp, roles, *rejilla, tope, u64::MAX),
                "caso {k}, tope troceado"
            );
            match o.completion {
                CompletionStatus::TooExpensive { explored } => {
                    assert!(explored >= 1, "caso {k}");
                    caros += 1;
                    let ajustes = |x: &ProposalOutcome| {
                        x.proposals.iter().filter(|p| matches!(p, Proposal::Snap { .. })).count()
                    };
                    assert_eq!(ajustes(&o), ajustes(&base), "caso {k}: el ajuste se conserva");
                    assert_eq!(
                        o.proposals.len(),
                        ajustes(&o),
                        "caso {k}: ni una completación a medias"
                    );
                }
                _ => assert_eq!(o, base, "caso {k}: con tope, otro veredicto"),
            }
        }
        assert!(caros > 0, "el test no es vacío: algún caso necesita conflictos");
    }
}
