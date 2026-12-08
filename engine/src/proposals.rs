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

/// Movimiento máximo del ajuste a rejilla, en CELDAS (la menor de las dos). PROVISIONAL: es el punto
/// ÚNICO de calibración del ajuste que nombra el diseño (D7); lo fija la 11.1
/// (`calibrar_ajuste_a_rejilla`, PARADA C) con el corpus. 0,1 deja margen ×2 sobre lo medido en el
/// dragón (0,05 celdas) y sigue siendo «≪ celda».
pub const SNAP_MAX_MOVE_CELLS: f64 = 0.1;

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
    /// (a) Ajuste de extremos a la rejilla: UNA propuesta con TODOS los movimientos. Solo si cada
    /// uno es ≤ `snap_max_move_cells` celdas, BAJA los vértices con Kawasaki por encima de la
    /// tolerancia local y no crea impares ni degenerados (rehecho por `planar`, mismos vértices y
    /// pliegues: nada se funde, nada cae sobre otro pliegue). Cuentas antes y después.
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

/// `cp` rehecho por `planar` (el mismo camino que el editor). `None` si no se puede.
fn replanarize(cp: &CreasePattern) -> Option<CreasePattern> {
    let borde = border_polygon(cp)?;
    let segs: Vec<Segment> = crease_segments(cp, &|_| false).into_iter().map(|(s, _)| s).collect();
    planarize_with_border(&borde, &segs).ok()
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

/// (a) El ajuste a la rejilla, si cumple TODO lo de [`Proposal::Snap`]: la propuesta y la
/// geometría ajustada (VIRTUAL: una copia; la entrada no se toca). Si un solo vértice queda a más
/// del umbral, la rejilla no es la de este patrón y no se propone nada (no se ajusta a medias).
fn snap_proposal(
    cp: &CreasePattern,
    domains: &[Option<CreaseDomain>],
    lattice: &Lattice,
    max_cells: f64,
) -> Option<(Proposal, CreasePattern)> {
    let limite = max_cells * lattice.cell.0.min(lattice.cell.1);
    let tol = length_tolerance(cp);
    let mut ajustado = cp.clone();
    let mut moves = Vec::new();
    for (i, v) in cp.vertices.iter().enumerate() {
        let p = (v.position.x, v.position.y);
        let q = lattice.nearest(p);
        let d = (q.0 - p.0).hypot(q.1 - p.1);
        if d > limite {
            return None;
        }
        if d > tol {
            moves.push(VertexMove { vertex: i, from: p, to: q });
            ajustado.vertices[i].position = nalgebra::Point2::new(q.0, q.1);
        }
    }
    if moves.is_empty() {
        return None;
    }
    // Sin degenerados ni cambio de topología: rehecho por `planar`, el ajustado tiene los mismos
    // vértices y pliegues (dos vértices al mismo punto se fundirían; uno sobre el interior de otro
    // pliegue lo partiría; un pliegue de largo cero no planariza) y no más impares.
    let (antes, despues) = (replanarize(cp)?, replanarize(&ajustado)?);
    if antes.vertices.len() != despues.vertices.len()
        || antes.creases.len() != despues.creases.len()
        || odd_vertices(&despues) > odd_vertices(&antes)
    {
        return None;
    }
    let kawasaki_before = kawasaki_count(cp, domains);
    let kawasaki_after = kawasaki_count(&ajustado, domains);
    (kawasaki_after < kawasaki_before)
        .then_some((Proposal::Snap { moves, kawasaki_before, kawasaki_after }, ajustado))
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
    roles: Vec<CreaseRole>,
    lattice: Option<Lattice>,
    params: ProposalParams,
    /// Dominios de lo dibujado (las `Reference` sin promover, fuera: como en `InterpretJob`).
    domains: Vec<Option<CreaseDomain>>,
    /// La geometría de trabajo: una copia de la entrada, o la AJUSTADA (virtual) si hay ajuste.
    work: CreasePattern,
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
        let domains: Vec<Option<CreaseDomain>> = roles
            .iter()
            .zip(&cp.creases)
            .map(|(&r, c)| c.assignment.is_fold().then(|| crease_domain(r, false)).flatten())
            .collect();
        Ok(ProposalJob {
            roles: roles.to_vec(),
            lattice,
            params,
            domains,
            work: cp.clone(),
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
        proposals.extend(rest);
        State::Done(ProposalOutcome { proposals, completion })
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
                        &self.domains,
                        &l,
                        self.params.snap_max_move_cells,
                    );
                    if let Some((p, ajustado)) = ajuste {
                        self.snap = Some(p);
                        self.work = ajustado;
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
        let hay_referencias = (0..self.roles.len()).any(|i| promotable(&self.work, &self.roles, i));
        if rayos.is_empty() && !hay_referencias {
            return self.done(Vec::new(), CompletionStatus::NotFound { vertices: defectuosos });
        }
        match augment(&self.work, &self.roles, &rayos) {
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

        // (5) DEGENERADO: dos rectas a 0,04 celdas caerían una sobre otra (sus vértices, al mismo
        // punto). Aunque otro vértice ruidoso sí mejoraría, no se propone.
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

        // (6) Un vértice que caería sobre el INTERIOR de otro pliegue (cambia la topología: el
        // pliegue se partiría) tampoco, aunque el ruido de (1,3) sí mejoraría.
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
