//! LINEA BASE RE-MEDIDA de estado-plano-con-capas (lote F0-B, tareas B.2-B.4).
//!
//! Mide, por patron, que tan cerca esta un crease pattern de ser plegable PLANO
//! antes de construir ningun diagnostico: nada de lo que se imprime aqui sale de
//! cifras de exploraciones anteriores (spec F0-B1: prohibido reutilizarlas).
//!
//! # Corpus
//!
//! * De TERCEROS (Bookman, GenericMan16, hutao, dragon de Lang): FOLD exportados
//!   FUERA del repo en `ORIGAMI_FOLD_DIR` (defecto
//!   `C:\Users\sergi\OneDrive\Pictures\origami\fold\`) con un sidecar
//!   `*.meta.json` (commit del import 6cf167a, vertices bloqueantes, avisos).
//!   Nunca entran al repo (I5): si faltan, se SALTAN con mensaje y no hay fallo.
//! * GENERADOS por `editor-core`: waterbomb, Miura, acordeon box pleating y
//!   estrella del metodo del arbol. Estos corren siempre.
//!
//! # Columnas (una fila por patron)
//!
//! (f) vertices / creases / caras; (a) `reflected_fold_frame`: Ok o `FoldMismatch`
//! (crease, desviacion) y la tolerancia minima con la que cierra; (b) holonomia
//! por vertice interior (helper LOCAL a este test: el diagnostico del motor aun
//! no existe y, cuando exista, se contrastara con este); (c) violaciones de
//! `local_flat_foldability_check`; (d) creases degeneradas; (e) vertices
//! bloqueantes del sidecar (informativo); (g) CAUSA clasificada; y los residuos a
//! rejilla con su hueco (insumo del snap).
//!
//! # Regla de clasificacion (g), por vertice MALO
//!
//! Vertice malo = interior con desplazamiento de holonomia > `CULPRIT_REL`·D
//! (D = diagonal del papel) o que viola `local_flat_foldability_check` a 1e-6 rad.
//! Cada vertice malo recibe UNA clase, en este orden:
//!
//! 1. `pliegues perdidos`: grado de pliegues M/V IMPAR (falta o sobra un pliegue:
//!    Kawasaki es imposible) o vertice bloqueante del sidecar.
//! 2. `auxiliares`: el import ignoro lineas grises de construccion cerca de el
//!    (aviso `AuxiliaryAtBlockingVertex` del sidecar, a `AUX_NEAR_REL`·D).
//! 3. `jitter corregible`: tras llevar a la rejilla detectada los vertices a
//!    `paso/20` o menos (el snap MAS GENEROSO que la politica admitiria), el vertice
//!    deja de ser malo. MEDIDO aplicando ese ajuste y recalculando, no supuesto.
//! 4. `error real`: el resto (geometria o asignacion incoherentes que ninguna
//!    rejilla arregla).
//!
//! La causa del patron es la clase MAS FRECUENTE entre sus vertices malos (empate:
//! el orden de arriba) y la fila imprime el desglose completo; sin vertices malos
//! y con el desarrollo cerrado, `ninguna`. Ademas cada fila con vertices malos y
//! rejilla trae un BARRIDO del snap por decadas de tau (cuantos vertices se mueven
//! y cuantos siguen malos): es la medida con la que se decide el umbral de B.5.
//!
//! Hueco de residuos: mayor salto logaritmico entre residuos consecutivos
//! (> `RESIDUAL_FLOOR`) con al menos `GAP_MIN_SIDE` puntos a cada lado, para que una
//! cola de uno o dos vertices no fabrique un hueco. La `cola` de los mayores
//! residuos se imprime aparte porque ahi es donde se ven los vertices fuera de rejilla.
//!
//! Comando (perfil ci, siempre `-j 2` en esta maquina):
//! `cargo test -p formats --profile ci -j 2 --test flat_baseline_test -- --ignored --nocapture`

use editor_core::generators;
use engine::cp::{CreaseAssignment, CreasePattern, VertexId};
use engine::flat_fold::{local_flat_foldability_check, FlatFoldViolationKind};
use engine::fold_state::{reflected_fold_frame, ReflectedFrameError};
use formats::fold::from_fold;
use std::path::PathBuf;

#[path = "../../editor-core/tests/support/miura_mal_asignado.rs"]
mod miura_support;
use miura_support::miura_mal_asignado;

/// Un vertice es CULPABLE de holonomia si su desplazamiento supera esta fraccion
/// del diametro. Es una cota de MEDICION de la tabla, no el umbral D* de B.5.
const CULPRIT_REL: f64 = 1e-6;
/// Crease degenerada: longitud menor que esta fraccion del diametro.
const DEGENERATE_REL: f64 = 1e-6;
/// Cercania (fraccion del diametro) a la que una linea auxiliar ignorada por el
/// import «explica» un vertice culpable.
const AUX_NEAR_REL: f64 = 0.02;
/// Tolerancias angulares (rad) de `local_flat_foldability_check`: una casi exacta
/// y otra de 0.57 grados, para ver ruido frente a defecto.
const LOCAL_TOL_FINE: f64 = 1e-6;
const LOCAL_TOL_COARSE: f64 = 1e-2;
/// Rejillas candidatas del snap (spec F0-S2: N <= 64).
const MAX_GRID_N: usize = 64;
/// Suelo de los residuos para el cociente del hueco (fraccion del lado del papel):
/// por debajo, un residuo es «cero» y el cociente no mide nada.
const RESIDUAL_FLOOR: f64 = 1e-9;

// ------------------------------------------------------------------ holonomia

/// Rotacion/reflexion acumulada alrededor de un vertice.
#[derive(Debug, Clone, Copy, PartialEq)]
enum HoloKind {
    /// Sin pliegues M/V incidentes (solo auxiliares/bordes): no hay holonomia.
    NoFolds,
    /// Numero PAR de pliegues: la composicion es una rotacion de angulo `theta`.
    Rotation { theta: f64 },
    /// Numero IMPAR: la composicion es una reflexion, nunca la identidad.
    OddReflection,
}

#[derive(Debug, Clone, Copy)]
struct Holonomy {
    vertex: VertexId,
    kind: HoloKind,
    /// Desplazamiento lineal `theta·D` (rotacion) o `2·D` (reflexion: un punto a
    /// distancia D del vertice puede acabar a 2D de donde estaba).
    displacement: f64,
}

/// Holonomia del vertice `v`: composicion, en orden angular, de las reflexiones
/// de las creases M/V incidentes (las `Flat` y las `Border` no reflejan, igual
/// que en `reflected_fold_frame`). La identidad = el vertice cierra al desarrollar.
///
/// Helper LOCAL del test (usa `atan2`: la prohibicion de libm es para el motor
/// nuevo, no para este medidor).
fn vertex_holonomy(cp: &CreasePattern, v: VertexId, diameter: f64) -> Holonomy {
    let origin = cp.vertices[v].position;
    let mut angles: Vec<f64> = cp
        .creases
        .iter()
        .filter(|c| c.assignment.is_fold() && (c.v0 == v || c.v1 == v))
        .filter_map(|c| {
            let other = if c.v0 == v { c.v1 } else { c.v0 };
            let d = cp.vertices[other].position - origin;
            (d.norm() > 0.0).then(|| d.y.atan2(d.x))
        })
        .collect();
    if angles.is_empty() {
        return Holonomy { vertex: v, kind: HoloKind::NoFolds, displacement: 0.0 };
    }
    angles.sort_by(f64::total_cmp);
    // Matriz 2x2 de la reflexion en la recta de angulo phi: [[c2, s2], [s2, -c2]].
    let mut m = [[1.0_f64, 0.0], [0.0, 1.0]];
    for &phi in &angles {
        let (s2, c2) = (2.0 * phi).sin_cos();
        let r = [[c2, s2], [s2, -c2]];
        m = [
            [m[0][0] * r[0][0] + m[0][1] * r[1][0], m[0][0] * r[0][1] + m[0][1] * r[1][1]],
            [m[1][0] * r[0][0] + m[1][1] * r[1][0], m[1][0] * r[0][1] + m[1][1] * r[1][1]],
        ];
    }
    if angles.len() % 2 == 1 {
        return Holonomy { vertex: v, kind: HoloKind::OddReflection, displacement: 2.0 * diameter };
    }
    let theta = m[1][0].atan2(m[0][0]);
    Holonomy { vertex: v, kind: HoloKind::Rotation { theta }, displacement: theta.abs() * diameter }
}

/// Holonomia de TODOS los vertices interiores, en orden de indice.
fn holonomies(cp: &CreasePattern, diameter: f64) -> Vec<Holonomy> {
    cp.interior_vertices().map(|v| vertex_holonomy(cp, v, diameter)).collect()
}

/// Diagonal de la caja envolvente de los vertices: el diametro D del papel.
fn paper_diameter(cp: &CreasePattern) -> f64 {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for v in &cp.vertices {
        x0 = x0.min(v.position.x);
        y0 = y0.min(v.position.y);
        x1 = x1.max(v.position.x);
        y1 = y1.max(v.position.y);
    }
    ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt()
}

// -------------------------------------------------------------------- rejilla

/// Estadistica de los residuos de un patron a su rejilla.
#[derive(Debug, Clone, PartialEq)]
enum GridFit {
    /// Ninguna N <= 64 explica al menos la mitad de los vertices a `paso/20`.
    NoGrid { best_coverage: f64 },
    /// Todos los vertices caen en la rejilla de `n` (residuo <= suelo): patron EXACTO.
    Exact { n: usize },
    Grid {
        n: usize,
        /// Cuantiles de los residuos (fraccion del lado): p10, p50, p90, p99, max.
        quantiles: [f64; 5],
        /// Fraccion de vertices a `paso/20` o menos (el tope del snap).
        within_cap: f64,
        /// Los mayores residuos (fraccion del lado), de mayor a menor: la COLA donde
        /// se ven los vertices fuera de la rejilla frente al ruido del import.
        tail: Vec<f64>,
        /// Mayor hueco logaritmico entre residuos > suelo con >= `GAP_MIN_SIDE`
        /// puntos a cada lado (para que una cola de 1-2 puntos no lo fabrique).
        gap: Option<Gap>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Gap {
    n_noise: usize,
    n_feature: usize,
    noise_max: f64,
    feature_min: f64,
    decades: f64,
}

/// Puntos minimos a cada lado de un hueco para tomarlo en serio.
const GAP_MIN_SIDE: usize = 5;
/// Cuantos de los mayores residuos se imprimen.
const TAIL_LEN: usize = 12;

/// Lado del papel (el mayor de la caja) y esquina minima: origen de la rejilla.
fn paper_frame(cp: &CreasePattern) -> ((f64, f64), f64) {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for v in &cp.vertices {
        x0 = x0.min(v.position.x);
        y0 = y0.min(v.position.y);
        x1 = x1.max(v.position.x);
        y1 = y1.max(v.position.y);
    }
    ((x0, y0), (x1 - x0).max(y1 - y0))
}

/// Residuo de cada vertice a la rejilla de `n` divisiones del lado, normalizado
/// por el lado. Distancia euclidea al nodo mas cercano.
fn grid_residuals(cp: &CreasePattern, n: usize) -> Vec<f64> {
    let ((ox, oy), side) = paper_frame(cp);
    let step = side / n as f64;
    cp.vertices
        .iter()
        .map(|v| {
            let fx = (v.position.x - ox) / step;
            let fy = (v.position.y - oy) / step;
            let dx = (fx - fx.round()) * step;
            let dy = (fy - fy.round()) * step;
            (dx * dx + dy * dy).sqrt() / side
        })
        .collect()
}

/// Mayor hueco logaritmico entre residuos consecutivos ordenados, con al menos
/// `GAP_MIN_SIDE` puntos a cada lado. Devuelve (indice del ultimo «ruido», decadas).
fn largest_log_gap(sorted: &[f64]) -> Option<(usize, f64)> {
    if sorted.len() < 2 * GAP_MIN_SIDE {
        return None;
    }
    (GAP_MIN_SIDE - 1..sorted.len() - GAP_MIN_SIDE)
        .map(|k| (k, (sorted[k + 1] / sorted[k]).log10()))
        .fold(None, |best: Option<(usize, f64)>, cur| match best {
            Some(b) if b.1 >= cur.1 => Some(b),
            _ => Some(cur),
        })
}

/// Cuantil `q` (0..=1) de una lista ORDENADA (rango mas cercano).
fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    sorted[((sorted.len() - 1) as f64 * q).round() as usize]
}

/// Rejilla del patron: la MENOR N cuya cobertura (vertices a `paso/20`) llega al
/// 90 % de la maxima y esta es >= 50 %; sobre ella, la distribucion de residuos.
fn fit_grid(cp: &CreasePattern) -> GridFit {
    let (_, side) = paper_frame(cp);
    if cp.vertices.is_empty() || side <= 0.0 {
        return GridFit::NoGrid { best_coverage: 0.0 };
    }
    let coverage: Vec<f64> = (1..=MAX_GRID_N)
        .map(|n| {
            let cap = 1.0 / n as f64 / 20.0;
            let inside = grid_residuals(cp, n).iter().filter(|&&r| r <= cap).count();
            inside as f64 / cp.vertices.len() as f64
        })
        .collect();
    let best = coverage.iter().cloned().fold(0.0, f64::max);
    if best < 0.5 {
        return GridFit::NoGrid { best_coverage: best };
    }
    let n = (1..=MAX_GRID_N).find(|&n| coverage[n - 1] >= 0.9 * best).expect("existe el maximo");
    let mut res = grid_residuals(cp, n);
    res.sort_by(f64::total_cmp);
    if res.last().is_some_and(|&r| r <= RESIDUAL_FLOOR) {
        return GridFit::Exact { n };
    }
    let above: Vec<f64> = res.iter().copied().filter(|&r| r > RESIDUAL_FLOOR).collect();
    let gap = largest_log_gap(&above).map(|(k, decades)| Gap {
        n_noise: k + 1,
        n_feature: above.len() - k - 1,
        noise_max: above[k],
        feature_min: above[k + 1],
        decades,
    });
    let quantiles = [0.1, 0.5, 0.9, 0.99, 1.0].map(|q| quantile(&res, q));
    GridFit::Grid {
        n,
        quantiles,
        within_cap: coverage[n - 1],
        tail: res.iter().rev().take(TAIL_LEN).copied().collect(),
        gap,
    }
}

/// Copia del CP con los vertices cuyo residuo (fraccion del lado) es <= `tau`
/// llevados al nodo de la rejilla de `n` divisiones. Devuelve la copia y cuantos
/// vertices se movieron de verdad (prototipo del snap, solo para MEDIR).
fn snapped_copy(cp: &CreasePattern, n: usize, tau: f64) -> (CreasePattern, usize) {
    let ((ox, oy), side) = paper_frame(cp);
    let step = side / n as f64;
    let res = grid_residuals(cp, n);
    let mut out = cp.clone();
    let mut moved = 0;
    for (v, r) in out.vertices.iter_mut().zip(res) {
        if r <= tau && r > 0.0 {
            v.position.x = ox + ((v.position.x - ox) / step).round() * step;
            v.position.y = oy + ((v.position.y - oy) / step).round() * step;
            moved += 1;
        }
    }
    (out, moved)
}

/// Decadas de `tau` (fraccion del lado) del barrido del snap.
const TAU_SWEEP: [f64; 6] = [1e-6, 1e-5, 1e-4, 1e-3, 1e-2, 1e-1];

/// Una fila del barrido: con ese `tau`, cuantos vertices se mueven y que queda mal.
#[derive(Debug, Clone, Copy, PartialEq)]
struct SweepPoint {
    tau: f64,
    moved: usize,
    bad_after: usize,
    /// Desplazamiento maximo aplicado (fraccion del lado).
    max_move: f64,
}

// ------------------------------------------------------------------- defectos

/// Vertices MALOS de un patron: culpables de holonomia (> `CULPRIT_REL`·D) u
/// ofensores de `local_flat_foldability_check` a 1e-6 rad. Orden de indice.
fn bad_vertices(cp: &CreasePattern, diameter: f64) -> Vec<VertexId> {
    let mut bad: Vec<VertexId> = holonomies(cp, diameter)
        .into_iter()
        .filter(|h| h.displacement > CULPRIT_REL * diameter)
        .map(|h| h.vertex)
        .collect();
    if let Err(v) = local_flat_foldability_check(cp, LOCAL_TOL_FINE) {
        bad.extend(v.into_iter().map(|v| v.vertex));
    }
    bad.sort_unstable();
    bad.dedup();
    bad
}

/// Paridad de los pliegues M/V que salen de `v`: impar = falta o sobra uno.
fn odd_fold_degree(cp: &CreasePattern, v: VertexId) -> bool {
    cp.creases.iter().filter(|c| c.assignment.is_fold() && (c.v0 == v || c.v1 == v)).count() % 2
        == 1
}

fn sweep(cp: &CreasePattern, n: usize, diameter: f64) -> Vec<SweepPoint> {
    let (_, side) = paper_frame(cp);
    TAU_SWEEP
        .iter()
        .map(|&tau| {
            let (snapped, moved) = snapped_copy(cp, n, tau);
            let max_move = cp
                .vertices
                .iter()
                .zip(&snapped.vertices)
                .map(|(a, b)| (a.position - b.position).norm())
                .fold(0.0, f64::max)
                / side;
            SweepPoint { tau, moved, bad_after: bad_vertices(&snapped, diameter).len(), max_move }
        })
        .collect()
}

// ------------------------------------------------------------------- causa

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Cause {
    PliegesPerdidos,
    Auxiliares,
    JitterCorregible,
    ErrorReal,
}

impl Cause {
    fn label(self) -> &'static str {
        match self {
            Cause::PliegesPerdidos => "pliegues perdidos",
            Cause::Auxiliares => "auxiliares",
            Cause::JitterCorregible => "jitter corregible",
            Cause::ErrorReal => "error real",
        }
    }
}

const CAUSES: [Cause; 4] =
    [Cause::PliegesPerdidos, Cause::Auxiliares, Cause::JitterCorregible, Cause::ErrorReal];

/// Datos del sidecar del import (solo patrones de terceros).
#[derive(Debug, Default, Clone)]
struct Sidecar {
    import_commit: String,
    blocking: Vec<VertexId>,
    /// Posiciones de las lineas grises ignoradas que parten de un bloqueante.
    aux_positions: Vec<(f64, f64)>,
}

/// Lee los numeros de `AuxiliaryAtBlockingVertex { positions: [(x, y), ...] }`.
fn aux_positions_from_notes(notes: &[String]) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    for n in notes.iter().filter(|n| n.starts_with("AuxiliaryAtBlockingVertex")) {
        let Some(start) = n.find('[') else { continue };
        let nums: Vec<f64> = n[start..]
            .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e'))
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse().ok())
            .collect();
        out.extend(nums.chunks_exact(2).map(|p| (p[0], p[1])));
    }
    out
}

fn parse_sidecar(text: &str) -> Result<Sidecar, String> {
    let j: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let notes: Vec<String> = j["import_notes"]
        .as_array()
        .map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect())
        .unwrap_or_default();
    Ok(Sidecar {
        import_commit: j["import_commit"].as_str().unwrap_or("?").to_string(),
        blocking: j["rigid_blocking_vertices"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_u64().map(|v| v as usize)).collect())
            .unwrap_or_default(),
        aux_positions: aux_positions_from_notes(&notes),
    })
}

/// Clase de cada vertice malo. Ver la regla en la cabecera del archivo.
fn classify(
    cp: &CreasePattern,
    bad: &[VertexId],
    diameter: f64,
    grid: &GridFit,
    side: &Sidecar,
) -> Vec<(VertexId, Cause)> {
    // Jitter: el snap MAS GENEROSO que la politica admitiria (`paso/20`) y quien
    // sigue malo despues. Sin rejilla no hay snap.
    let still_bad: Option<Vec<VertexId>> = match grid {
        GridFit::Grid { n, .. } | GridFit::Exact { n } => {
            let (snapped, _) = snapped_copy(cp, *n, 1.0 / *n as f64 / 20.0);
            Some(bad_vertices(&snapped, diameter))
        }
        GridFit::NoGrid { .. } => None,
    };
    bad.iter()
        .map(|&v| {
            let p = cp.vertices[v].position;
            let near_aux = side.aux_positions.iter().any(|&(x, y)| {
                ((p.x - x).powi(2) + (p.y - y).powi(2)).sqrt() <= AUX_NEAR_REL * diameter
            });
            let cause = if odd_fold_degree(cp, v) || side.blocking.contains(&v) {
                Cause::PliegesPerdidos
            } else if near_aux {
                Cause::Auxiliares
            } else if still_bad.as_ref().is_some_and(|b| !b.contains(&v)) {
                Cause::JitterCorregible
            } else {
                Cause::ErrorReal
            };
            (v, cause)
        })
        .collect()
}

// -------------------------------------------------------------------- medida

#[derive(Debug, Clone)]
struct FrameColumn {
    /// `Some((crease, desviacion))` = FoldMismatch; otros errores van en `other`.
    mismatch: Option<(usize, f64)>,
    other: Option<String>,
    /// Menor tolerancia relativa (a D) con la que el desarrollo cierra, si la hay
    /// en [1e-9, 1e-2].
    min_ok_rel_tol: Option<f64>,
}

#[derive(Debug, Clone)]
struct Row {
    name: String,
    origin: &'static str,
    vertices: usize,
    creases: usize,
    faces: usize,
    diameter: f64,
    frame: FrameColumn,
    interior: usize,
    culprits: Vec<Holonomy>,
    max_disp_rel: f64,
    /// Histograma por DECADA del desplazamiento de holonomia (·D): (exponente k,
    /// vertices con desp en [10^k, 10^(k+1))); k = -15 agrupa todo lo menor.
    disp_hist: Vec<(i32, usize)>,
    local_fine: usize,
    local_coarse: usize,
    /// Violaciones locales a 1e-6 rad por clase.
    local_kinds: [usize; 5],
    max_kawasaki_rad: f64,
    degenerate: Vec<(usize, f64)>,
    blocking: Option<Vec<VertexId>>,
    sidecar_commit: Option<String>,
    grid: GridFit,
    sweep: Vec<SweepPoint>,
    bad: usize,
    classes: Vec<(VertexId, Cause)>,
}

const KIND_LABELS: [&str; 5] = ["Kawasaki", "BLB", "BLB-gen", "Crimp", "otras"];

fn frame_column(cp: &CreasePattern, diameter: f64) -> FrameColumn {
    let probe = |rel: f64| reflected_fold_frame(cp, rel * diameter);
    let first = probe(1e-9);
    let (mismatch, other) = match &first {
        Ok(_) => (None, None),
        Err(ReflectedFrameError::FoldMismatch { crease, distance }) => {
            (Some((*crease, *distance)), None)
        }
        Err(e) => (None, Some(e.to_string())),
    };
    // Biseccion en escala log de la menor tolerancia que cierra.
    let min_ok_rel_tol = if other.is_some() {
        None
    } else if first.is_ok() {
        Some(1e-9)
    } else if probe(1e-2).is_err() {
        None
    } else {
        let (mut lo, mut hi) = (1e-9_f64.ln(), 1e-2_f64.ln());
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if probe(mid.exp()).is_ok() {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        Some(hi.exp())
    };
    FrameColumn { mismatch, other, min_ok_rel_tol }
}

/// Mide un patron. `sidecar` es `Some` solo para los de terceros.
fn measure(name: &str, origin: &'static str, cp: &CreasePattern, sidecar: Option<&Sidecar>) -> Row {
    let diameter = paper_diameter(cp);
    let holos = holonomies(cp, diameter);
    let culprits: Vec<Holonomy> =
        holos.iter().copied().filter(|h| h.displacement > CULPRIT_REL * diameter).collect();
    let max_disp_rel = holos.iter().map(|h| h.displacement).fold(0.0, f64::max) / diameter;
    let mut disp_hist: Vec<(i32, usize)> = Vec::new();
    for h in &holos {
        let rel = h.displacement / diameter;
        let k = if rel < 1e-15 { -15 } else { rel.log10().floor() as i32 };
        match disp_hist.iter_mut().find(|(e, _)| *e == k) {
            Some((_, n)) => *n += 1,
            None => disp_hist.push((k, 1)),
        }
    }
    disp_hist.sort_unstable();

    let local = |tol: f64| match local_flat_foldability_check(cp, tol) {
        Ok(()) => Vec::new(),
        Err(v) => v,
    };
    let fine = local(LOCAL_TOL_FINE);
    let coarse = local(LOCAL_TOL_COARSE);
    let mut local_kinds = [0usize; 5];
    for v in &fine {
        local_kinds[match v.kind {
            FlatFoldViolationKind::Kawasaki { .. } => 0,
            FlatFoldViolationKind::BigLittleBig { .. } => 1,
            FlatFoldViolationKind::GeneralizedBigLittleBig { .. } => 2,
            FlatFoldViolationKind::CrimpStuck { .. } => 3,
            _ => 4,
        }] += 1;
    }
    let max_kawasaki_rad = fine
        .iter()
        .filter_map(|v| match v.kind {
            FlatFoldViolationKind::Kawasaki { residual } => Some(residual),
            _ => None,
        })
        .fold(0.0, f64::max);

    let degenerate: Vec<(usize, f64)> = cp
        .creases
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let len = (cp.vertices[c.v1].position - cp.vertices[c.v0].position).norm();
            (len < DEGENERATE_REL * diameter).then_some((i, len))
        })
        .collect();

    let grid = fit_grid(cp);
    let empty = Sidecar::default();
    let bad = bad_vertices(cp, diameter);
    let classes = classify(cp, &bad, diameter, &grid, sidecar.unwrap_or(&empty));
    let sweep_rows = match &grid {
        GridFit::Grid { n, .. } if !bad.is_empty() => sweep(cp, *n, diameter),
        _ => Vec::new(),
    };

    Row {
        name: name.to_string(),
        origin,
        vertices: cp.vertices.len(),
        creases: cp.creases.len(),
        faces: cp.faces.len(),
        diameter,
        frame: frame_column(cp, diameter),
        interior: cp.interior_vertices().count(),
        culprits,
        max_disp_rel,
        disp_hist,
        local_fine: fine.len(),
        local_coarse: coarse.len(),
        local_kinds,
        max_kawasaki_rad,
        degenerate,
        blocking: sidecar.map(|s| s.blocking.clone()),
        sidecar_commit: sidecar.map(|s| s.import_commit.clone()),
        grid,
        sweep: sweep_rows,
        bad: bad.len(),
        classes,
    }
}

/// Causa del patron: la clase mas frecuente entre sus vertices malos.
fn primary_cause(row: &Row) -> String {
    if row.classes.is_empty() {
        return if row.frame.mismatch.is_none() && row.frame.other.is_none() {
            "ninguna".to_string()
        } else {
            "SIN VERTICE MALO PERO EL DESARROLLO NO CIERRA (ver (a))".to_string()
        };
    }
    let count = |c: Cause| row.classes.iter().filter(|(_, k)| *k == c).count();
    let best = CAUSES.iter().copied().max_by_key(|&c| (count(c), std::cmp::Reverse(c))).unwrap();
    best.label().to_string()
}

/// Fila de texto determinista (sin tiempos ni rutas).
fn render_row(row: &Row) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    writeln!(s, "## {} [{}]", row.name, row.origin).unwrap();
    writeln!(
        s,
        "  (f) vertices={} creases={} caras={} interiores={} D={:.6e}",
        row.vertices, row.creases, row.faces, row.interior, row.diameter
    )
    .unwrap();
    let frame = match (&row.frame.mismatch, &row.frame.other) {
        (None, None) => "Ok".to_string(),
        (Some((c, d)), _) => format!("FoldMismatch(crease={c}, desv={d:.3e})"),
        (None, Some(e)) => format!("Error({e})"),
    };
    let tol = row
        .frame
        .min_ok_rel_tol
        .map(|t| format!("{t:.3e}·D"))
        .unwrap_or_else(|| "no cierra hasta 1e-2·D".to_string());
    writeln!(s, "  (a) reflected_fold_frame(1e-9·D): {frame}; tolerancia minima que cierra: {tol}")
        .unwrap();
    let odd = row.culprits.iter().filter(|h| matches!(h.kind, HoloKind::OddReflection)).count();
    writeln!(
        s,
        "  (b) holonomia: culpables={} (impares={}) max_desp={:.3e}·D; ids={:?}",
        row.culprits.len(),
        odd,
        row.max_disp_rel,
        row.culprits.iter().map(|h| h.vertex).collect::<Vec<_>>()
    )
    .unwrap();
    let hist: Vec<String> = row
        .disp_hist
        .iter()
        .map(|(k, n)| if *k == -15 { format!("<1e-15:{n}") } else { format!("1e{k}:{n}") })
        .collect();
    writeln!(s, "      histograma de desplazamientos (decada·D: vertices): {}", hist.join(" "))
        .unwrap();
    let kinds: Vec<String> = KIND_LABELS
        .iter()
        .zip(row.local_kinds)
        .filter(|(_, n)| *n > 0)
        .map(|(l, n)| format!("{l}={n}"))
        .collect();
    writeln!(
        s,
        "  (c) local_flat_foldability: violaciones a 1e-6 rad={} {:?}; a 1e-2 rad={}; max Kawasaki={:.3e} rad",
        row.local_fine, kinds, row.local_coarse, row.max_kawasaki_rad
    )
    .unwrap();
    writeln!(
        s,
        "  (d) creases degeneradas (<{DEGENERATE_REL:.0e}·D): {} {:?}",
        row.degenerate.len(),
        row.degenerate.iter().map(|(i, l)| format!("{i}:{l:.2e}")).collect::<Vec<_>>()
    )
    .unwrap();
    match (&row.blocking, &row.sidecar_commit) {
        (Some(b), Some(c)) => {
            writeln!(s, "  (e) bloqueantes (sidecar, import {c}): {} {:?}", b.len(), b).unwrap()
        }
        _ => writeln!(s, "  (e) bloqueantes: n/a (generado, sin sidecar)").unwrap(),
    }
    match &row.grid {
        GridFit::NoGrid { best_coverage } => writeln!(
            s,
            "  rejilla: SIN rejilla N<={MAX_GRID_N} (mejor cobertura a paso/20 = {best_coverage:.3})"
        )
        .unwrap(),
        GridFit::Exact { n } => {
            writeln!(s, "  rejilla: EXACTA N={n} (todo vertice a <= {RESIDUAL_FLOOR:.0e}·lado)")
                .unwrap()
        }
        GridFit::Grid { n, quantiles: q, within_cap, tail, gap } => {
            writeln!(
                s,
                "  rejilla: N={n} cobertura a paso/20={within_cap:.3} residuos(·lado) p10={:.2e} p50={:.2e} p90={:.2e} p99={:.2e} max={:.2e}",
                q[0], q[1], q[2], q[3], q[4]
            )
            .unwrap();
            match gap {
                Some(g) => writeln!(
                    s,
                    "  hueco: {:.2} decadas entre ruido_max={:.2e} ({} vert.) y rasgo_min={:.2e} ({} vert.)",
                    g.decades, g.noise_max, g.n_noise, g.feature_min, g.n_feature
                )
                .unwrap(),
                None => writeln!(s, "  hueco: indeterminado (<{} residuos utiles)", 2 * GAP_MIN_SIDE)
                    .unwrap(),
            }
            let cola: Vec<String> = tail.iter().map(|r| format!("{r:.1e}")).collect();
            writeln!(s, "  cola de residuos (mayores primero): {}", cola.join(" ")).unwrap();
        }
    }
    if !row.sweep.is_empty() {
        let pts: Vec<String> = row
            .sweep
            .iter()
            .map(|p| {
                format!(
                    "tau={:.0e}: mueve {} (max {:.1e}) -> malos {}",
                    p.tau, p.moved, p.max_move, p.bad_after
                )
            })
            .collect();
        writeln!(s, "  barrido snap (malos hoy={}): {}", row.bad, pts.join(" | ")).unwrap();
    }
    let breakdown: Vec<String> = CAUSES
        .iter()
        .map(|&c| format!("{}={}", c.label(), row.classes.iter().filter(|(_, k)| *k == c).count()))
        .collect();
    writeln!(s, "  (g) causa: {} [{}]", primary_cause(row), breakdown.join(", ")).unwrap();
    s
}

// -------------------------------------------------------------------- corpus

fn fold_dir() -> PathBuf {
    std::env::var("ORIGAMI_FOLD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Users\sergi\OneDrive\Pictures\origami\fold"))
}

/// Los FOLD de terceros del directorio: (nombre, cp, sidecar), en orden de
/// nombre. Los que falten NO fallan: se devuelven como `skipped` con motivo.
fn load_third_party(dir: &std::path::Path) -> (Vec<(String, CreasePattern, Sidecar)>, Vec<String>) {
    const NAMES: [&str; 4] = ["bookman", "genericman16", "hutao", "dragon_drop_cp"];
    let (mut found, mut skipped) = (Vec::new(), Vec::new());
    for name in NAMES {
        let fold = dir.join(format!("{name}.fold"));
        let meta = dir.join(format!("{name}.meta.json"));
        let (Ok(fold_text), Ok(meta_text)) =
            (std::fs::read_to_string(&fold), std::fs::read_to_string(&meta))
        else {
            skipped.push(format!("SALTADO {name}: faltan {fold:?} / {meta:?}"));
            continue;
        };
        match (from_fold(&fold_text), parse_sidecar(&meta_text)) {
            (Ok(o), Ok(sc)) => found.push((name.to_string(), o.cp, sc)),
            (Err(e), _) => skipped.push(format!("SALTADO {name}: FOLD ilegible ({e})")),
            (_, Err(e)) => skipped.push(format!("SALTADO {name}: sidecar ilegible ({e})")),
        }
    }
    (found, skipped)
}

/// Los patrones GENERADOS por editor-core: corren siempre (CI incluido).
fn generated() -> Vec<(String, CreasePattern)> {
    let cp = |doc: Result<editor_core::document::EditorDocument, generators::GeneratorError>,
              what: &str| {
        doc.unwrap_or_else(|e| panic!("{what}: {e}"))
            .to_crease_pattern()
            .unwrap_or_else(|e| panic!("{what} no planariza: {e}"))
    };
    vec![
        ("waterbomb_3".to_string(), cp(generators::waterbomb(3, 1.0), "waterbomb 3")),
        ("waterbomb_5".to_string(), cp(generators::waterbomb(5, 1.0), "waterbomb 5")),
        ("miura_4x4".to_string(), cp(generators::miura(4, 4, 0.9, 0.6, 0.5), "miura 4x4")),
        // MEDIDO en F0-B: con beta=1.2 el Miura generado viola BLB generalizado (6 de 9).
        (
            "miura_4x4_beta12".to_string(),
            miura_mal_asignado(
                cp(generators::miura(4, 4, 1.2, 0.8, 1.0), "miura 4x4 beta 1.2"),
                1.0,
            ),
        ),
        ("box_pleating_acordeon".to_string(), cp(generators::accordion(4, 2, 3, 1.0), "acordeon")),
        ("tree_star_5".to_string(), cp(generators::tree_star(5, 1.0), "tree_star 5")),
    ]
}

/// La tabla completa (texto determinista) y los patrones saltados.
fn baseline_table(dir: &std::path::Path) -> (String, Vec<String>, Vec<Row>) {
    let (third, skipped) = load_third_party(dir);
    let mut rows = Vec::new();
    for (name, cp, sc) in &third {
        rows.push(measure(name, "tercero (FOLD exportado)", cp, Some(sc)));
    }
    for (name, cp) in generated() {
        rows.push(measure(&name, "generado", &cp, None));
    }
    let table = rows.iter().map(render_row).collect::<String>();
    (table, skipped, rows)
}

// -------------------------------------------------------------------- tests

/// La TABLA de la linea base (B.2/B.4): una fila por patron con las columnas
/// (a)-(g) sin vacios; dos corridas idénticas; corpus ausente = salta sin fallo.
#[test]
#[ignore = "linea base local: lee el corpus de terceros de ORIGAMI_FOLD_DIR"]
fn flat_baseline() {
    let dir = fold_dir();
    let t0 = std::time::Instant::now();
    let (table, skipped, rows) = baseline_table(&dir);
    let whole = t0.elapsed();
    let (table2, _, _) = baseline_table(&dir);
    assert_eq!(table, table2, "dos corridas deben dar filas identicas");
    for s in &skipped {
        eprintln!("{s}");
    }
    eprintln!("=== LINEA BASE ({} patrones) ===\n{table}", rows.len());
    // PROCEDENCIA y tiempos: fuera de la tabla, que debe ser identica entre corridas.
    let commit = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();
    eprintln!("commit del motor: {}", commit.trim());
    let (third, _) = load_third_party(&dir);
    let imports: Vec<String> =
        third.iter().map(|(n, _, sc)| format!("{n}={}", sc.import_commit)).collect();
    eprintln!("commit del import (sidecars): {}", imports.join(" "));
    eprintln!("tiempo de TODA la medicion (10 patrones, helpers ingenuos O(V*C)): {whole:?}");
    // Hueco GLOBAL de la holonomia (todos los patrones): ruido numerico frente a
    // defecto. Insumo de la tolerancia de holonomia de B.5.
    let mut all: Vec<f64> = Vec::new();
    for cp in third.iter().map(|(_, cp, _)| cp).chain(generated().iter().map(|(_, cp)| cp)) {
        let d = paper_diameter(cp);
        all.extend(holonomies(cp, d).iter().map(|h| h.displacement / d).filter(|&r| r > 1e-12));
    }
    all.sort_by(f64::total_cmp);
    match largest_log_gap(&all) {
        Some((k, dec)) => eprintln!(
            "hueco GLOBAL de holonomia: {dec:.2} decadas entre {:.3e}·D ({} vertices por debajo) y {:.3e}·D ({} por encima)",
            all[k], k + 1, all[k + 1], all.len() - k - 1
        ),
        None => eprintln!("hueco GLOBAL de holonomia: indeterminado"),
    }
    if let Some((name, cp, _)) = third.iter().max_by_key(|(_, cp, _)| cp.creases.len()) {
        let d = paper_diameter(cp);
        let t = std::time::Instant::now();
        let h = holonomies(cp, d);
        let f = reflected_fold_frame(cp, 1e-9 * d).is_ok();
        eprintln!(
            "tiempo holonomia+reflected_fold_frame en el patron mayor ({name}, {} creases): {:?} (frame ok={f}, {} vertices medidos)",
            cp.creases.len(),
            t.elapsed(),
            h.len()
        );
    }
    // Ninguna columna vacia: cada fila imprime las siete etiquetas.
    for tag in ["(f)", "(a)", "(b)", "(c)", "(d)", "(e)", "(g)", "rejilla:"] {
        let needle = format!("{}  {tag} ", '\n');
        assert_eq!(table.matches(&needle).count(), rows.len(), "columna {tag} incompleta");
    }
}

/// Sin corpus, los de terceros se SALTAN con mensaje y los generados siguen
/// midiendose (escenario F0-B 2).
#[test]
fn sin_corpus_se_saltan_los_de_terceros_y_los_generados_se_miden() {
    let vacio = std::env::temp_dir().join("origami-baseline-directorio-inexistente");
    let (table, skipped, rows) = baseline_table(&vacio);
    assert_eq!(skipped.len(), 4, "los 4 de terceros se saltan con mensaje: {skipped:?}");
    assert!(skipped.iter().all(|s| s.starts_with("SALTADO")));
    assert_eq!(rows.len(), 6, "los 6 generados se miden igual");
    assert!(table.contains("waterbomb_3") && table.contains("tree_star_5"));
}

/// Los generados son plegables planos exactos: holonomia trivial y el
/// desarrollo cierra (la otra mitad del teorema, medida en el corpus CI).
#[test]
fn los_generados_plegables_tienen_holonomia_trivial() {
    for (name, cp) in generated() {
        if name == "tree_star_5" || name == "box_pleating_acordeon" {
            continue; // su plegabilidad plana no es el contrato aqui: se MIDE en la tabla
        }
        let d = paper_diameter(&cp);
        let bad: Vec<_> =
            holonomies(&cp, d).into_iter().filter(|h| h.displacement > CULPRIT_REL * d).collect();
        assert!(bad.is_empty(), "{name}: holonomia no trivial en {bad:?}");
        assert!(reflected_fold_frame(&cp, 1e-9 * d).is_ok(), "{name}: el desarrollo no cierra");
    }
}

/// El helper marca el vertice perturbado: un waterbomb (plegable plano) con UN
/// vertice interior desplazado deja de cerrar en ese vertice.
#[test]
fn el_helper_de_holonomia_marca_el_vertice_perturbado() {
    let (_, cp) = generated().into_iter().find(|(n, _)| n == "waterbomb_3").unwrap();
    let d = paper_diameter(&cp);
    // Un vertice interior con grado >= 4 que no sea el centro simetrico: el
    // primero por indice con 8 creases (waterbomb) o el primero interior.
    let v = cp.interior_vertices().next().expect("hay vertices interiores");
    let mut bad = cp.clone();
    bad.vertices[v].position.x += 0.013;
    bad.vertices[v].position.y -= 0.007;
    let culprits: Vec<VertexId> = holonomies(&bad, d)
        .into_iter()
        .filter(|h| h.displacement > CULPRIT_REL * d)
        .map(|h| h.vertex)
        .collect();
    assert!(culprits.contains(&v), "el vertice perturbado {v} debe estar entre {culprits:?}");
    // Solo el y sus vecinos por crease pueden salir (vecindad cerrada N[v]).
    let mut closed = vec![v];
    for c in &bad.creases {
        if c.v0 == v {
            closed.push(c.v1);
        }
        if c.v1 == v {
            closed.push(c.v0);
        }
    }
    assert!(
        culprits.iter().all(|u| closed.contains(u)),
        "culpables {culprits:?} fuera de N[{v}] = {closed:?}"
    );
    // Y el desarrollo ya no cierra con la tolerancia fina: la equivalencia del teorema.
    assert!(matches!(
        reflected_fold_frame(&bad, 1e-9 * d),
        Err(ReflectedFrameError::FoldMismatch { .. })
    ));
}

/// Un vertice con un numero IMPAR de pliegues es una reflexion: culpable siempre.
#[test]
fn un_pliegue_de_menos_da_holonomia_impar() {
    let (_, mut cp) = generated().into_iter().find(|(n, _)| n == "waterbomb_3").unwrap();
    let d = paper_diameter(&cp);
    let v = cp.interior_vertices().next().unwrap();
    let ci =
        cp.creases.iter().position(|c| c.assignment.is_fold() && (c.v0 == v || c.v1 == v)).unwrap();
    cp.creases[ci].assignment = CreaseAssignment::Flat;
    let h = vertex_holonomy(&cp, v, d);
    let degree =
        cp.creases.iter().filter(|c| c.assignment.is_fold() && (c.v0 == v || c.v1 == v)).count();
    if degree % 2 == 1 {
        assert_eq!(h.kind, HoloKind::OddReflection);
        assert!(h.displacement > 0.0);
    } else {
        // Waterbomb: grado par; quitar uno lo vuelve impar.
        panic!("se esperaba grado impar tras quitar un pliegue, hay {degree}");
    }
}

/// Un hueco de >= 1 decada se detecta; sin hueco, el cociente queda por debajo.
#[test]
fn el_hueco_logaritmico_se_mide_entre_residuos_ordenados() {
    let ruido_y_rasgos =
        [1e-8, 2e-8, 3e-8, 4e-8, 5e-8, 6e-8, 1e-7, 2e-2, 3e-2, 4e-2, 5e-2, 6e-2, 7e-2, 8e-2];
    let (k, dec) = largest_log_gap(&ruido_y_rasgos).unwrap();
    assert_eq!(k, 6, "el hueco esta entre el ruido (1e-7) y el primer rasgo (2e-2)");
    assert!(dec > 5.0, "{dec}");
    let continuo: Vec<f64> = (0..20).map(|i| 1e-3 * 1.2_f64.powi(i)).collect();
    let (_, dec) = largest_log_gap(&continuo).unwrap();
    assert!(dec < 0.1, "sin hueco: {dec}");
    // Una cola de 1-2 puntos NO fabrica un hueco: hacen falta >= 5 a cada lado.
    let cola = [1e-8, 1e-3, 1.1e-3, 1.2e-3, 1.3e-3, 1.4e-3, 1.5e-3, 1.6e-3, 1.7e-3, 1.8e-3];
    let (k, _) = largest_log_gap(&cola).unwrap();
    assert!(k >= 4, "el punto suelto 1e-8 no debe contar como lado: k={k}");
    assert!(largest_log_gap(&cola[..8]).is_none(), "menos de 10 residuos: indeterminado");
}

/// El sidecar se lee: commit del import, bloqueantes y posiciones auxiliares.
#[test]
fn el_sidecar_se_parsea() {
    let text = r#"{
      "import_commit": "6cf167a",
      "rigid_blocking_vertices": [3, 7],
      "import_notes": ["HealedGaps { count: 1 }",
        "AuxiliaryAtBlockingVertex { positions: [(280.815, 314.408), (94.074, 314.408)] }"]
    }"#;
    let s = parse_sidecar(text).unwrap();
    assert_eq!(s.import_commit, "6cf167a");
    assert_eq!(s.blocking, vec![3, 7]);
    assert_eq!(s.aux_positions, vec![(280.815, 314.408), (94.074, 314.408)]);
}

// ============================================================ F0-D: diagnostico
//
// Contraste de `engine::flat_diagnosis::diagnose_flat` con las medidas de esta
// linea base. El helper de holonomia de arriba (con `atan2`, local al test) es el
// ORACULO: los dos deben marcar los MISMOS vertices con el MISMO umbral.

use engine::flat_diagnosis::{
    diagnose_flat, DiagnoseConfig, FlatIssue, FlatVerdict, HolonomyKind, HOLONOMY_REL_TOLERANCE,
};

fn holonomy_culprits(issues: &[FlatIssue]) -> Vec<VertexId> {
    let mut v: Vec<VertexId> = issues
        .iter()
        .filter_map(|i| match i {
            FlatIssue::VertexHolonomy { vertex, .. } => Some(*vertex),
            _ => None,
        })
        .collect();
    v.sort_unstable();
    v
}

fn local_fold_vertices(issues: &[FlatIssue]) -> Vec<VertexId> {
    let mut v: Vec<VertexId> = issues
        .iter()
        .filter_map(|i| match i {
            FlatIssue::LocalFlatFold { vertex, .. } => Some(*vertex),
            _ => None,
        })
        .collect();
    v.sort_unstable();
    v
}

/// Vertices culpables segun el helper de la linea base con el umbral D* de B.5.
fn oracle_culprits(cp: &CreasePattern) -> Vec<VertexId> {
    let d = paper_diameter(cp);
    let mut v: Vec<VertexId> = holonomies(cp, d)
        .into_iter()
        .filter(|h| h.displacement > HOLONOMY_REL_TOLERANCE * d)
        .map(|h| h.vertex)
        .collect();
    v.sort_unstable();
    v
}

/// Las dos mitades del teorema sobre un patron: (1) sin culpables, el desarrollo del
/// motor cierra con la tolerancia del informe; (2) si el desarrollo del motor falla a
/// 1e-9·D con `FoldMismatch`, hay un vertice con holonomia por encima de `tau/n`
/// (contrapositiva de la cota `desajuste <= suma de desplazamientos`).
fn assert_theorem(name: &str, cp: &CreasePattern) {
    let d = diagnose_flat(cp, &DiagnoseConfig::default());
    let holo_free = holonomy_culprits(&d.issues).is_empty();
    let degenerate_free = !d.issues.iter().any(|i| matches!(i, FlatIssue::DegenerateCrease { .. }));
    if holo_free && degenerate_free {
        assert!(
            reflected_fold_frame(cp, d.frame_tolerance).is_ok(),
            "{name}: sin holonomia pero el desarrollo del motor no cierra a {:.3e}",
            d.frame_tolerance
        );
    }
    let tau = 1e-9 * d.scale;
    if let Err(ReflectedFrameError::FoldMismatch { crease, .. }) = reflected_fold_frame(cp, tau) {
        let n = cp.interior_vertices().count().max(1) as f64;
        let strict = DiagnoseConfig { rel_tolerance: tau / (n * d.scale), ..Default::default() };
        let strict_report = diagnose_flat(cp, &strict);
        assert!(
            !holonomy_culprits(&strict_report.issues).is_empty(),
            "{name}: FoldMismatch en la crease {crease} sin ningun vertice con holonomia"
        );
    }
}

/// CI: sobre los 6 generados, el diagnostico marca los mismos vertices que el helper,
/// cumple el teorema en ambos sentidos y da el veredicto medido en la linea base.
#[test]
fn el_diagnostico_coincide_con_el_helper_en_los_generados() {
    for (name, cp) in generated() {
        let d = diagnose_flat(&cp, &DiagnoseConfig::default());
        assert_eq!(holonomy_culprits(&d.issues), oracle_culprits(&cp), "{name}: culpables");
        assert_theorem(&name, &cp);
        // (c) de la linea base: las violaciones locales a 1e-6 rad son las mismas.
        let expected: Vec<VertexId> = match local_flat_foldability_check(&cp, LOCAL_TOL_FINE) {
            Ok(()) => Vec::new(),
            Err(vs) => vs.iter().map(|x| x.vertex).collect(),
        };
        assert_eq!(local_fold_vertices(&d.issues), expected, "{name}: violaciones locales");
        // Veredicto medido: solo el Miura mal asignado (6 BLB-gen) no es plano.
        let want =
            if name == "miura_4x4_beta12" { FlatVerdict::NotFlat } else { FlatVerdict::Flat };
        assert_eq!(d.verdict, want, "{name}: {:?}", d.issues);
        assert!(d.frame.is_some(), "{name}: el desarrollo cierra (frame Some)");
    }
}

/// D.3 sobre los generados: el frame coincide con `reflected_fold_frame` y el volteo
/// de las caras es la paridad del camino (cara 0 sin voltear; una crease Flat une
/// caras con el mismo volteo y una M/V, con volteo contrario).
#[test]
fn el_frame_del_diagnostico_coincide_con_el_desarrollo_del_motor() {
    for (name, cp) in generated() {
        let d = diagnose_flat(&cp, &DiagnoseConfig::default());
        let frame = d.frame.as_ref().expect("frame");
        let oracle = reflected_fold_frame(&cp, d.frame_tolerance).expect("el motor cierra");
        for (v, (a, b)) in frame.positions.iter().zip(&oracle.positions).enumerate() {
            let dist = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
            assert!(dist <= d.frame_tolerance.max(1e-9), "{name}: vertice {v} a {dist}");
        }
        assert!(!frame.face_flipped[0], "{name}: la cara 0 no se voltea");
        for c in &cp.creases {
            if c.assignment == CreaseAssignment::Border {
                continue;
            }
            let shared: Vec<usize> = cp
                .faces
                .iter()
                .enumerate()
                .filter(|(_, f)| f.vertices.contains(&c.v0) && f.vertices.contains(&c.v1))
                .map(|(i, _)| i)
                .collect();
            if let [a, b] = shared[..] {
                let same = frame.face_flipped[a] == frame.face_flipped[b];
                assert_eq!(same, c.assignment == CreaseAssignment::Flat, "{name}: crease {c:?}");
            }
        }
    }
}

/// D.7 sobre patrones generados: perturbar k = 1, 2, 3 vertices interiores no
/// adyacentes => el informe los contiene y esta dentro de la union de sus N[v].
#[test]
fn mutacion_en_los_generados_queda_en_la_vecindad_cerrada() {
    for (name, cp) in generated() {
        if name == "miura_4x4_beta12" || name == "tree_star_5" {
            continue; // el primero ya viola BLB-gen; el segundo no tiene vertices de grado alto
        }
        let interior: Vec<VertexId> = cp.interior_vertices().collect();
        let adjacent = |a: VertexId, b: VertexId| {
            cp.creases.iter().any(|c| (c.v0 == a && c.v1 == b) || (c.v0 == b && c.v1 == a))
        };
        // Elegir, de forma determinista, hasta 3 vertices interiores no adyacentes.
        let mut chosen: Vec<VertexId> = Vec::new();
        for &v in &interior {
            if chosen.len() == 3 {
                break;
            }
            if chosen.iter().all(|&u| !adjacent(u, v)) {
                chosen.push(v);
            }
        }
        for k in 1..=chosen.len() {
            let pick = &chosen[..k];
            let mut bad = cp.clone();
            for (i, &v) in pick.iter().enumerate() {
                bad.vertices[v].position.x += 0.011 + 0.002 * i as f64;
                bad.vertices[v].position.y -= 0.007;
            }
            let d = diagnose_flat(&bad, &DiagnoseConfig::default());
            let culprits = holonomy_culprits(&d.issues);
            for v in pick {
                assert!(culprits.contains(v), "{name}: {v} falta en {culprits:?}");
            }
            let mut allowed: Vec<VertexId> = Vec::new();
            for &v in pick {
                allowed.push(v);
                for c in &bad.creases {
                    if c.v0 == v {
                        allowed.push(c.v1);
                    }
                    if c.v1 == v {
                        allowed.push(c.v0);
                    }
                }
            }
            for r in culprits.iter().chain(local_fold_vertices(&d.issues).iter()) {
                assert!(allowed.contains(r), "{name}: {r} fuera de la union de N[v]");
            }
        }
    }
}

/// F0-D sobre el corpus de terceros (#[ignore], FOLD de `ORIGAMI_FOLD_DIR`): imprime
/// que localiza el diagnostico en cada patron frente a la linea base, exige que los
/// culpables coincidan con el helper y que el tiempo sea < 1 s.
#[test]
#[ignore = "corpus local: lee los FOLD exportados de ORIGAMI_FOLD_DIR"]
fn flat_diagnosis_corpus() {
    let dir = fold_dir();
    let (third, skipped) = load_third_party(&dir);
    for s in &skipped {
        eprintln!("{s}");
    }
    let mut worst = std::time::Duration::ZERO;
    for (name, cp, sc) in &third {
        let t = std::time::Instant::now();
        let d = diagnose_flat(cp, &DiagnoseConfig::default());
        let elapsed = t.elapsed();
        worst = worst.max(elapsed);
        let holo = holonomy_culprits(&d.issues);
        let odd = d
            .issues
            .iter()
            .filter(|i| {
                matches!(
                    i,
                    FlatIssue::VertexHolonomy { kind: HolonomyKind::OddReflection { .. }, .. }
                )
            })
            .count();
        let count = |f: fn(&FlatIssue) -> bool| d.issues.iter().filter(|i| f(i)).count();
        let blocking_flagged: Vec<VertexId> =
            sc.blocking.iter().copied().filter(|b| holo.contains(b)).collect();
        eprintln!(
            "{name}: veredicto {:?}; frame {}; holonomia {} (impares {odd}); localFlatFold {}; degeneradas {}; ciclos {}; no-isometricos {}; no conexo {}; bloqueantes del sidecar {:?} (con holonomia: {:?}); tol frame {:.3e}·D; tiempo {:?}",
            d.verdict,
            if d.frame.is_some() { "Some" } else { "None" },
            holo.len(),
            local_fold_vertices(&d.issues).len(),
            count(|i| matches!(i, FlatIssue::DegenerateCrease { .. })),
            count(|i| matches!(i, FlatIssue::CycleMismatch { .. })),
            count(|i| matches!(i, FlatIssue::NotIsometric { .. })),
            count(|i| matches!(i, FlatIssue::DisconnectedPaper { .. })),
            sc.blocking,
            blocking_flagged,
            d.frame_tolerance / d.scale,
            elapsed
        );
        assert_eq!(holo, oracle_culprits(cp), "{name}: culpables distintos del helper");
        assert_theorem(name, cp);
        assert!(elapsed < std::time::Duration::from_secs(1), "{name}: {elapsed:?} >= 1 s");
    }
    eprintln!("tiempo del peor patron: {worst:?}");
    // Contraste con la tabla de la linea base (#2355): Bookman es EXACTO.
    if let Some((_, cp, _)) = third.iter().find(|(n, _, _)| n == "bookman") {
        let d = diagnose_flat(cp, &DiagnoseConfig::default());
        assert!(d.issues.is_empty(), "bookman debe ser exacto: {:?}", d.issues);
        assert_eq!(d.verdict, FlatVerdict::Flat);
        assert!(d.frame.is_some());
    }
}
