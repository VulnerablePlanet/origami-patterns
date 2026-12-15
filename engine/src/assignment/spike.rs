//! Mediciones del spike BatSat (Lote 0). Todo es `#[ignore]`: necesita los
//! fixtures REALES de terceros, que no viven en el repo.
//!
//! Uso (los fixtures son los `.origami` ya importados, en la carpeta que diga
//! `ORIGAMI_FIXTURES`):
//!
//! ```text
//! ORIGAMI_FIXTURES=<carpeta> cargo test -p engine --release spike_ -- --ignored --nocapture
//! ```
//!
//! La codificacion del spike es la del diseno (D2), reducida a lo imprescindible
//! para medir: variable `m` por crease (polaridad inicial = color dibujado), y por
//! vertice un selector por tupla PERMITIDA con sus clausulas de soporte.

use super::sat::{Lit, SatResult, SatSolver};
use crate::cp::{CreaseAssignment, CreasePattern};
use crate::flat_fold::{vertex_flat_foldable, MAX_COUNT_DEGREE};
use crate::kawasaki::kawasaki_check;
use crate::planar::{planarize, planarize_with_border, Segment, SegmentAssignment};
use std::time::Instant;

/// 0,1 grados: la tolerancia que el cliente pasara al asignador (D3).
const TOL_ASIGNADOR: f64 = 0.1 * std::f64::consts::PI / 180.0;

fn cargar(nombre: &str) -> Option<CreasePattern> {
    let dir = match std::env::var("ORIGAMI_FIXTURES") {
        Ok(d) => d,
        Err(_) => {
            eprintln!("ORIGAMI_FIXTURES sin definir: se omite {nombre}");
            return None;
        }
    };
    let texto = std::fs::read_to_string(std::path::Path::new(&dir).join(nombre)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&texto).ok()?;
    let doc = &v["document"];
    let punto = |p: &serde_json::Value| (p[0].as_f64().unwrap(), p[1].as_f64().unwrap());
    let segs: Vec<Segment> = doc["elements"]
        .as_array()?
        .iter()
        .filter_map(|e| {
            let c = e["kind"].get("Crease")?;
            let asignacion = match c["assignment"].as_str()? {
                "Mountain" => SegmentAssignment::Mountain,
                "Valley" => SegmentAssignment::Valley,
                _ => return None,
            };
            Some(Segment { p1: punto(&c["p1"]), p2: punto(&c["p2"]), assignment: asignacion })
        })
        .collect();
    let papel = &doc["paper"];
    let cp = if let Some(s) = papel.get("Square") {
        planarize(s["size"].as_f64()?, &segs)
    } else {
        let borde: Vec<(f64, f64)> =
            papel["Polygon"]["outline"].as_array()?.iter().map(punto).collect();
        planarize_with_border(&borde, &segs)
    };
    Some(cp.expect("el fixture debe planarizar"))
}

/// Tabla de un vertice: creases en orden polar y mascaras (montana = bit i)
/// plegables. `None` si el grado supera `MAX_COUNT_DEGREE` (vertice sin comprobar).
fn tabla(cp: &mut CreasePattern, v: usize, tol: f64) -> Option<(Vec<usize>, Vec<u32>)> {
    let ids = cp.vertex_star(v);
    let d = ids.len();
    if d > MAX_COUNT_DEGREE {
        return None;
    }
    if d % 2 == 1 {
        return Some((ids, Vec::new()));
    }
    let guardadas: Vec<CreaseAssignment> = ids.iter().map(|&i| cp.creases[i].assignment).collect();
    let mut permitidas = Vec::new();
    for mask in 0u32..(1u32 << d) {
        for (k, &i) in ids.iter().enumerate() {
            cp.creases[i].assignment = if mask & (1 << k) != 0 {
                CreaseAssignment::Mountain
            } else {
                CreaseAssignment::Valley
            };
        }
        if vertex_flat_foldable(cp, v, tol).is_ok() {
            permitidas.push(mask);
        }
    }
    for (&i, a) in ids.iter().zip(guardadas) {
        cp.creases[i].assignment = a;
    }
    Some((ids, permitidas))
}

#[test]
#[ignore = "necesita ORIGAMI_FIXTURES (dragon_now.origami)"]
fn spike_medicion_dragon() {
    let Some(mut cp) = cargar("dragon_now.origami") else { return };
    for modo in MODOS {
        medir_s1("dragon", &mut cp, *modo);
    }
}

#[test]
#[ignore = "necesita ORIGAMI_FIXTURES (hutao_now.origami)"]
fn spike_medicion_hu_tao() {
    let Some(mut cp) = cargar("hutao_now.origami") else { return };
    for modo in MODOS {
        medir_s1("hu_tao", &mut cp, *modo);
    }
}

/// Polaridad inicial de cada `m`. Con la del dibujo el patron cuasi-correcto se
/// resuelve por propagacion (0 conflictos: no mide nada); `Invertida` y `Azar(semilla)`
/// obligan al solver a buscar de verdad sobre las MISMAS tablas reales.
#[derive(Clone, Copy, Debug)]
enum Modo {
    Dibujada,
    Invertida,
    Azar(u64),
}

const MODOS: &[Modo] = &[
    Modo::Dibujada,
    Modo::Invertida,
    Modo::Azar(1),
    Modo::Azar(2),
    Modo::Azar(3),
    Modo::Azar(4),
    Modo::Azar(5),
];

fn polaridad(modo: Modo, dibujada_montana: bool, i: usize) -> bool {
    match modo {
        Modo::Dibujada => dibujada_montana,
        Modo::Invertida => !dibujada_montana,
        Modo::Azar(semilla) => {
            // SplitMix64: determinista, sin dependencias.
            let mut z = semilla.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (i as u64 + 1);
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            (z ^ (z >> 31)) & 1 == 1
        }
    }
}

fn medir_s1(nombre: &str, cp: &mut CreasePattern, modo: Modo) {
    let t0 = Instant::now();
    let interiores: Vec<usize> = cp.interior_vertices().collect();
    let mut s = SatSolver::new();
    // Una variable `m` por crease que no sea de borde; polaridad = color dibujado.
    let mut m: Vec<Option<usize>> = vec![None; cp.creases.len()];
    for (i, c) in cp.creases.iter().enumerate() {
        if matches!(c.assignment, CreaseAssignment::Mountain | CreaseAssignment::Valley) {
            m[i] = Some(s.new_var(polaridad(modo, c.assignment == CreaseAssignment::Mountain, i)));
        }
    }
    let (mut rotos_geometria, mut sin_comprobar, mut con_tabla) = (0, 0, 0);
    let mut tuplas = 0usize;
    for &v in &interiores {
        match tabla(cp, v, TOL_ASIGNADOR) {
            None => sin_comprobar += 1,
            Some((_, p)) if p.is_empty() => rotos_geometria += 1,
            Some((ids, permitidas)) => {
                con_tabla += 1;
                tuplas += permitidas.len();
                let selectores: Vec<Lit> =
                    permitidas.iter().map(|_| Lit::pos(s.new_var(false))).collect();
                for (&mask, &sel) in permitidas.iter().zip(&selectores) {
                    for (k, &id) in ids.iter().enumerate() {
                        let lit = Lit::pos(m[id].expect("crease plegable"));
                        s.add_clause(&[!sel, if mask & (1 << k) != 0 { lit } else { !lit }]);
                    }
                }
                s.add_clause(&selectores);
            }
        }
    }
    let t_codif = t0.elapsed();
    eprintln!(
        "[{nombre} {modo:?}] vertices interiores {} | con tabla {con_tabla} ({tuplas} tuplas) | rotos por geometria {rotos_geometria} | sin comprobar {sin_comprobar} | codificar {:?}",
        interiores.len(),
        t_codif
    );
    // El dibujo roto por geometria hace Unsat trivial (clausula vacia, 0 conflictos):
    // eso es justo el `Infeasible` de S1 y NO sirve para medir velocidad. Aqui los
    // vertices sin tabla se han OMITIDO (equivale a S2 con ellos como perdida
    // conocida), de modo que la busqueda es la del resto del patron.
    let t1 = Instant::now();
    let r = s.solve(&[], Some(2_000_000));
    let dt = t1.elapsed();
    let c = s.conflicts();
    eprintln!(
        "[{nombre} {modo:?}] resto del patron: {r:?} | {c} conflictos en {dt:?} | {:.2} us/conflicto",
        if c > 0 { dt.as_secs_f64() * 1e6 / c as f64 } else { f64::NAN }
    );
    assert_ne!(r, SatResult::Undef, "presupuesto agotado: {c} conflictos");
}

#[test]
#[ignore = "necesita ORIGAMI_FIXTURES (dragon_now.origami, hutao_now.origami)"]
fn spike_residuo_kawasaki() {
    for nombre in ["dragon_now.origami", "hutao_now.origami"] {
        let Some(cp) = cargar(nombre) else { continue };
        let interiores = cp.interior_vertices().count();
        let (mut banda, mut impares, mut sobre_tol, mut dentro_1e9) = (0, 0, 0, 0);
        let violaciones = match kawasaki_check(&cp, 1e-9) {
            Ok(()) => Vec::new(),
            Err(v) => v,
        };
        for viol in &violaciones {
            if cp.vertex_star(viol.vertex).len() % 2 == 1 {
                impares += 1;
            } else if viol.residual <= TOL_ASIGNADOR {
                banda += 1;
            } else {
                sobre_tol += 1;
            }
        }
        dentro_1e9 += interiores - violaciones.len();
        eprintln!(
            "[{nombre}] interiores {interiores} | residuo <= 1e-9: {dentro_1e9} | en (1e-9 rad, 0,1 grados]: {banda} | > 0,1 grados: {sobre_tol} | grado impar: {impares}"
        );
    }
}

/// Palomar PHP(n, n-1): carga SINTETICA densa en conflictos, la unica forma de medir
/// µs/conflicto porque los fixtures reales (dragon, Hu Tao) se resuelven con 0-2
/// conflictos. Mismo codigo en el arnes wasm de la tarea 0.4, para comparar.
#[test]
#[ignore = "medicion: ejecutar con --release"]
fn spike_conflictos_palomar() {
    for palomas in [9usize, 10] {
        let mut s = SatSolver::new();
        super::sat::tests::palomar(&mut s, palomas);
        let t = Instant::now();
        let r = s.solve(&[], Some(20_000));
        let dt = t.elapsed();
        let c = s.conflicts();
        eprintln!(
            "[palomar {palomas}] {r:?} | {c} conflictos en {dt:?} | {:.2} us/conflicto",
            dt.as_secs_f64() * 1e6 / c as f64
        );
    }
}
