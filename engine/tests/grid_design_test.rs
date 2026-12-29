//! Diseño del árbol en rejilla (`engine::grid_design`): los bancos fijos y sus criterios.
//!
//! * Banco A: 69 árboles (9 con nombre y 60 al azar), los que se midieron para la propuesta.
//! * Banco B: 200 árboles de 3 a 16 puntas, generados con otra semilla ANTES de escribir el
//!   algoritmo. No se usa para ajustar nada.
//!
//! El medidor completo: `cargo test -p engine --test grid_design_test -- --ignored --nocapture`.

use engine::flat_diagnosis::{diagnose_flat, FlatVerdict};
use engine::flat_fold::local_flat_foldability_check;
use engine::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams};
use engine::grid_design::{
    design_on_grid, layers, place, Axis, Folding, GridDesign, GridDesignError, GridDesignOptions,
    GridDesigner, GridTree, LayerFailure, Mirror, Placement, Style,
};
use engine::kawasaki::kawasaki_check;
use engine::maekawa::maekawa_check;
use engine::packing::{packing_search, SearchOptions, SquarePaper};
use engine::refold::Folded;
use engine::tree::{Tree, TreeEdge};
use nalgebra::Point2;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(serde::Deserialize)]
struct Case {
    name: String,
    nodes: usize,
    edges: Vec<(usize, usize, u32)>,
}

impl Case {
    fn tree(&self) -> Tree {
        let edges: Vec<TreeEdge> =
            self.edges.iter().map(|&(a, b, l)| TreeEdge::new(a, b, f64::from(l))).collect();
        Tree::new(self.nodes, &edges).unwrap()
    }
}

fn bench_a() -> Vec<Case> {
    serde_json::from_str(include_str!("fixtures/grid_design/banco_a.json")).unwrap()
}

fn bench_b() -> Vec<Case> {
    serde_json::from_str(include_str!("fixtures/grid_design/banco_b.json")).unwrap()
}

fn design(case: &Case) -> GridDesign {
    design_on_grid(&case.tree(), 1.0, &GridDesignOptions::default(), &mut || true)
        .unwrap_or_else(|e| panic!("{}: {e}", case.name))
}

/// Puerta de la fase 1: el plegado casa en TODOS los árboles de los dos bancos, con varias
/// colocaciones (`Folding::new` lo comprueba en cada lado de cada celda), y conserva el papel.
#[test]
fn every_tree_folds_the_whole_paper_consistently() {
    for case in bench_a().iter().chain(&bench_b()) {
        let tree = GridTree::new(&case.tree());
        for (seed, style) in [(0, Style::Compact), (1, Style::Border), (2, Style::Border)] {
            let placement = place(&tree, style, 0, seed, &mut || true).unwrap();
            for (i, a) in placement.tips.iter().enumerate() {
                for (j, b) in placement.tips[..i].iter().enumerate() {
                    let d = (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
                    assert!(d >= tree.between[i][j], "{}: puntas {i} y {j}", case.name);
                }
            }
            Folding::new(&tree, &placement).unwrap_or_else(|e| panic!("{}: {e}", case.name));
        }
    }
}

/// Un veredicto que NO comparte código con `grid_design`: los teoremas de cada vértice y
/// el resolvedor de capas general, que solo ve el patrón y sus montes y valles.
fn certify(d: &GridDesign) -> Result<(), String> {
    kawasaki_check(&d.pattern, 1e-9).map_err(|v| format!("kawasaki: {v:?}"))?;
    maekawa_check(&d.pattern).map_err(|v| format!("maekawa: {v:?}"))?;
    local_flat_foldability_check(&d.pattern, 1e-9).map_err(|v| format!("local: {v:?}"))?;
    match solve_flat_layers(&d.pattern, &LayerParams::default()) {
        Ok(FlatLayers::Solved(_)) => Ok(()),
        Ok(FlatLayers::Unsatisfiable(_)) => Err("el resolvedor general dice que NO pliega".into()),
        Ok(FlatLayers::TooHard { .. }) => Err("el resolvedor general agota su tope".into()),
        Err(e) => Err(format!("{e:?}")),
    }
}

/// Los árboles con nombre salen (el dragón, con el banco A), y lo que sale es un patrón plano-plegable según el resto del motor, no solo según este módulo.
#[test]
fn the_named_trees_give_a_certified_pattern() {
    for case in bench_a().iter().take(8) {
        let d = design(case);
        assert_eq!(diagnose_flat(&d.pattern, &Default::default()).verdict, FlatVerdict::Flat);
        certify(&d).unwrap_or_else(|e| panic!("{}: {e}", case.name));
        assert_eq!(d.length_error, 0.0, "{}", case.name);
        assert_eq!(d.tips.len(), case.tree().leaves().len());
    }
}

/// El patrón, reflejado en su eje, es el mismo: cada pliegue con el suyo y del mismo tipo. Se mira
/// el patrón terminado, sin usar nada de la búsqueda.
fn looks_the_same_reflected(d: &GridDesign) -> Result<(), String> {
    let axis = d.axis.ok_or("salió sin simetría")?;
    let lines = |reflect: bool| {
        let at = |v: usize| {
            let p = d.pattern.vertices[v].position;
            let (x, y) = match (reflect, axis) {
                (false, _) => (p.x, p.y),
                (true, Axis::Middle) => (1.0 - p.x, p.y),
                (true, Axis::Diagonal) => (p.y, p.x),
            };
            [(x * 1e6).round() as i64, (y * 1e6).round() as i64]
        };
        let mut all: Vec<_> = d
            .pattern
            .creases
            .iter()
            .map(|c| {
                let (a, b) = (at(c.v0), at(c.v1));
                (a.min(b), a.max(b), format!("{:?}", c.assignment))
            })
            .collect();
        all.sort();
        all
    };
    if lines(false) == lines(true) {
        Ok(())
    } else {
        Err(format!("el patrón no es simétrico respecto a {axis:?}"))
    }
}

/// Criterio 11: todo árbol simétrico con nombre da un patrón simétrico y certificado; si se pide
/// sin simetría, sale por el camino libre. (El banco A entero, en su propia prueba.)
#[test]
fn a_symmetric_tree_gives_a_symmetric_pattern() {
    let mut seen = 0;
    for case in bench_a().iter().take(8) {
        let d = design(case);
        if Mirror::find(&GridTree::new(&case.tree())).is_some() {
            looks_the_same_reflected(&d).unwrap_or_else(|e| panic!("{}: {e}", case.name));
            certify(&d).unwrap();
            seen += 1;
        }
        let free = GridDesignOptions { symmetric: false, ..Default::default() };
        let d = design_on_grid(&case.tree(), 1.0, &free, &mut || true).unwrap();
        assert_eq!(d.axis, None);
    }
    assert_eq!(seen, 8);
}

/// Si ninguna colocación simétrica sirve, se sigue con las libres antes de rendirse.
#[test]
fn without_a_symmetric_answer_it_tries_the_free_ones() {
    let count = |symmetric| {
        let none =
            GridDesignOptions { extra_grid: 0, conflicts: 0, symmetric, ..Default::default() };
        match design_on_grid(&bench_a()[0].tree(), 1.0, &none, &mut || true) {
            Err(GridDesignError::NoLayers { tried, .. }) => tried,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(count(true), 2 * count(false));
}

/// En una estrella hay muchas simetrías: manda la que se pide.
#[test]
fn the_requested_twins_are_the_ones_that_mirror() {
    let tree = bench_a()[2].tree();
    let twin = vec![0, 3, 2, 1, 5, 4];
    let mut designer =
        GridDesigner::new(&tree, 1.0, Default::default()).unwrap().with_twins(twin.clone());
    let d = loop {
        if let Some(d) = designer.step(&mut || true) {
            break d.unwrap();
        }
    };
    let at = |n: usize| d.tips.iter().find(|t| t.0 == n).unwrap().1;
    for (n, &m) in twin.iter().enumerate().skip(1) {
        let p = at(m);
        let q = if d.axis == Some(Axis::Middle) { [1.0 - p.x, p.y] } else { [p.y, p.x] };
        assert!((at(n) - Point2::from(q)).norm() < 1e-9, "{n} y {m}");
    }
}

/// Ocho puntas en anillo cerrado alrededor de un hueco: demostrado que alguna queda atrapada.
/// Es la razón de que existan las colocaciones por el borde, que dejan el anillo abierto.
#[test]
fn a_closed_ring_of_tips_cannot_be_separated() {
    let star = &bench_a()[4];
    let tree = GridTree::new(&star.tree());
    let ring = [[0, 0], [2, 0], [4, 0], [4, 2], [4, 4], [2, 4], [0, 4], [0, 2]];
    let folding = Folding::new(&tree, &Placement { grid: 4, tips: ring.to_vec() }).unwrap();
    let result = layers::solve(&tree, &folding, None, 10_000, &mut || true);
    assert!(matches!(result, Err((LayerFailure::Impossible, _))), "{result:?}");
    // En ese mismo papel caben con otro reparto: alguna hacia dentro, y el anillo se abre.
    let free = GridDesignOptions { symmetric: false, ..Default::default() };
    let d = design_on_grid(&star.tree(), 1.0, &free, &mut || true).unwrap();
    let inside = |p: &Point2<f64>| p.x > 0.0 && p.x < 1.0 && p.y > 0.0 && p.y < 1.0;
    assert_eq!(d.grid, 4);
    certify(&d).unwrap();
    assert!(d.tips.iter().any(|(_, p)| inside(p)), "{:?}", d.tips);
}

/// El certificado rechaza un orden estropeado, también cuando lo único malo es que las puntas
/// quedan entrelazadas.
#[test]
fn the_certificate_rejects_a_spoiled_order() {
    let case = &bench_a()[2];
    let d = design(case);
    let tree = d.tree.clone();
    let (mut rejected, mut tangled) = (0, 0);
    for f in 0..d.folding.faces() as u32 {
        for g in 0..f {
            let mut spoiled = d.layers.clone();
            let mut together = false;
            for stack in &mut spoiled.stacks {
                let at = |x: u32| stack.iter().position(|&y| y == x);
                if let (Some(a), Some(b)) = (at(f), at(g)) {
                    stack.swap(a, b);
                    together = true;
                }
            }
            if let (true, Err(why)) = (together, spoiled.check(&tree, &d.folding)) {
                rejected += 1;
                tangled += usize::from(why.contains("entrelazadas"));
            }
        }
    }
    assert!(rejected > 100 && tangled > 0, "{rejected} rechazados, {tangled} entrelazados");
    let mut missing = d.layers.clone();
    missing.stacks.iter_mut().find(|s| !s.is_empty()).unwrap().pop();
    assert!(missing.check(&tree, &d.folding).is_err());
}

#[test]
fn it_stops_when_told_and_refuses_a_bad_paper() {
    let tree = bench_a()[8].tree();
    let mut calls = 0;
    let stopped = design_on_grid(&tree, 1.0, &GridDesignOptions::default(), &mut || {
        calls += 1;
        calls < 5
    });
    assert_eq!(stopped.unwrap_err(), GridDesignError::Cancelled);
    for paper in [0.0, -1.0, f64::NAN] {
        let r = design_on_grid(&tree, paper, &GridDesignOptions::default(), &mut || true);
        assert!(matches!(r, Err(GridDesignError::InvalidPaper(_))));
    }
}

/// El árbol más pequeño: un solo hueso, dos puntas y ninguna bifurcación.
#[test]
fn a_single_bone_works() {
    let tree = Tree::new(2, &[TreeEdge::new(0, 1, 3.0)]).unwrap();
    let d = design_on_grid(&tree, 1.0, &GridDesignOptions::default(), &mut || true).unwrap();
    certify(&d).unwrap();
}

/// Misma entrada, mismo patrón en Windows y en Linux (el CI): las coordenadas son enteras y la
/// búsqueda no depende del reloj.
#[test]
fn the_pattern_is_the_same_on_every_platform() {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for case in [&bench_a()[5], &bench_a()[7]] {
        let d = design(case);
        let text = format!("{} {:?}", d.grid, d.folding.strokes(Some(&d.layers)));
        for b in text.bytes() {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
    }
    assert_eq!(hash, 0xa054_8b01_58d5_7632, "{hash:#x}");
}

/// El pangolín que diseñó un modelo, con tres dedos en cada pata: 12 puntas diminutas.
fn toed_pangolin() -> Tree {
    let mut edges = vec![
        (0, 1, 2.0),
        (0, 2, 1.6),
        (0, 3, 1.6),
        (0, 4, 3.0),
        (4, 5, 1.6),
        (4, 6, 1.6),
        (4, 7, 6.0),
    ];
    let mut n = 8;
    for leg in [2, 3, 5, 6] {
        edges.push((leg, n, 0.4));
        edges.extend((1..4).map(|k| (n, n + k, 0.5)));
        n += 4;
    }
    let edges: Vec<_> = edges.into_iter().map(|(a, b, l)| TreeEdge::new(a, b, l)).collect();
    Tree::new(n, &edges).unwrap()
}

/// GARANTIZA que entre las colocaciones que caben en el mismo papel se da una más fina que la primera, y
/// que el grosor que se cuenta es el de la figura.
#[test]
fn the_thinner_pattern_wins_without_more_paper() {
    let tree = toed_pangolin();
    let run = |thinner_tries: usize| {
        let options = GridDesignOptions { thinner_tries, ..Default::default() };
        let mut job =
            GridDesigner::new(&tree, 1.0, options).unwrap().with_body_width(&tree, 2.0).unwrap();
        let made = loop {
            if let Some(made) = job.step(&mut || true) {
                break made.unwrap();
            }
        };
        let layers = Folded::new(&made.pattern, None).unwrap().thickness().unwrap();
        (made.grid, made.folding.thickness(), layers)
    };
    let (first, thin) = (run(0), run(48));
    println!("grosor: {first:?} -> {thin:?}");
    assert!(thin.0 <= first.0 && thin.1 < first.1, "{first:?} {thin:?}");
    assert!(thin.2 < first.2, "{first:?} {thin:?}");
    let d = design(&bench_a()[5]);
    assert_eq!(Folded::new(&d.pattern, None).unwrap().thickness(), Some(d.folding.thickness()));
}

/// Cuánto adelgazan los patrones, y qué cuesta: el banco A y uno de cada cuatro del B.
#[test]
#[ignore = "medidor: grosor en los dos bancos"]
fn measure_thickness() {
    let some_b = bench_b().into_iter().step_by(4).collect();
    for (name, cases) in [("A", bench_a()), ("B", some_b)] {
        let sums = Mutex::new([0.0_f64; 3]);
        measure(name, &cases, |case| {
            let run = |thinner_tries| {
                let start = Instant::now();
                let options = GridDesignOptions { thinner_tries, ..Default::default() };
                let d = design_on_grid(&case.tree(), 1.0, &options, &mut || true).unwrap();
                (d.grid, d.folding.thickness(), start.elapsed().as_secs_f64())
            };
            let (a, b) = (run(0), run(GridDesignOptions::default().thinner_tries));
            if b.0 > a.0 || b.1 > a.1 {
                return Err(format!("{a:?} {b:?}"));
            }
            let mut sums = sums.lock().unwrap();
            for (sum, v) in sums.iter_mut().zip([b.1 as f64 / a.1 as f64, a.2, b.2]) {
                *sum += v;
            }
            Ok(format!("N={} capas {} -> {} en {:.2} -> {:.2}s", b.0, a.1, b.1, a.2, b.2))
        });
        let [ratio, before, after] = *sums.lock().unwrap();
        let n = cases.len() as f64;
        println!("GROSOR {name}: {:.0} %; {before:.0} s -> {after:.0} s", 100.0 * ratio / n);
    }
}

fn percentile(sorted: &[Duration], p: usize) -> Duration {
    sorted
        .get((sorted.len() * p / 100).min(sorted.len().saturating_sub(1)))
        .copied()
        .unwrap_or_default()
}

/// Imprime el informe y devuelve cuántos fallan.
fn measure(
    name: &str,
    cases: &[Case],
    run: impl Fn(&Case) -> Result<String, String> + Sync,
) -> usize {
    let (next, out) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(case) = cases.get(i) else { break };
                let start = Instant::now();
                let result = run(case);
                eprintln!("listo {} {:.1}s", case.name, start.elapsed().as_secs_f64());
                out.lock().unwrap().push((i, start.elapsed(), result));
            });
        }
    });
    let mut out = out.into_inner().unwrap();
    out.sort_by_key(|o| o.0);
    for (i, t, r) in &out {
        let tips = cases[*i].tree().leaves().len();
        let (tag, text) = match r {
            Ok(t) => ("SI", t),
            Err(t) => ("NO", t),
        };
        println!("{tag} {} puntas={tips} {:.2}s {text}", cases[*i].name, t.as_secs_f64());
    }
    for (label, range) in [("hasta 10 puntas", 0..11), ("11 a 16 puntas", 11..17)] {
        let of: Vec<_> =
            out.iter().filter(|o| range.contains(&cases[o.0].tree().leaves().len())).collect();
        if of.is_empty() {
            continue;
        }
        let mut times: Vec<Duration> = of.iter().map(|o| o.1).collect();
        times.sort_unstable();
        println!(
            "TOTAL {name}, {label}: {} de {}; mediana {:.2}s, p95 {:.2}s, peor {:.2}s",
            of.iter().filter(|o| o.2.is_ok()).count(),
            of.len(),
            percentile(&times, 50).as_secs_f64(),
            percentile(&times, 95).as_secs_f64(),
            times.last().unwrap().as_secs_f64(),
        );
    }
    out.iter().filter(|o| o.2.is_err()).count()
}

fn on_grid(case: &Case) -> Result<String, String> {
    let start = Instant::now();
    // Con margen: el criterio es el percentil 95, no este límite.
    let limit = Duration::from_secs(40);
    let options = GridDesignOptions::default();
    match design_on_grid(&case.tree(), 1.0, &options, &mut || start.elapsed() < limit) {
        Ok(d) => Ok(format!(
            "N={} intentos={} conflictos={} caras={}",
            d.grid,
            d.tried,
            d.conflicts,
            d.folding.faces()
        )),
        Err(e) => Err(e.to_string()),
    }
}

/// El certificado independiente de cada patrón entregado.
fn on_grid_certified(case: &Case) -> Result<String, String> {
    let d = design_on_grid(&case.tree(), 1.0, &GridDesignOptions::default(), &mut || true)
        .map_err(|e| e.to_string())?;
    if Mirror::find(&GridTree::new(&case.tree())).is_some() {
        looks_the_same_reflected(&d)?;
    }
    certify(&d).map(|()| format!("caras={}", d.folding.faces()))
}

/// Papel frente al mejor empaquetado de círculos que encuentra el motor.
fn paper_lost(case: &Case) -> Result<String, String> {
    let tree = case.tree();
    let d = design_on_grid(&tree, 1.0, &GridDesignOptions::default(), &mut || true)
        .map_err(|e| e.to_string())?;
    let circles = packing_search(&tree, &SquarePaper::new(1.0).unwrap(), &SearchOptions::default())
        .map_err(|e| format!("círculos: {e:?}"))?
        .best_found_scale();
    let grid_tree = GridTree::new(&tree);
    let [a, b] = [grid_tree.leaves[0], grid_tree.leaves[1]];
    let units = f64::from(grid_tree.between[0][1]) / tree.path_length(a, b).unwrap();
    let scale = units / f64::from(d.grid);
    Ok(format!("N={} perdida={:.1}", d.grid, 100.0 * (1.0 - scale / circles)))
}

/// Criterios 1, 2, 5 y 10: los 69 árboles, dragón incluido, con las puntas separables y el
/// certificado independiente.
#[test]
fn the_whole_bench_a_is_solved_and_certified() {
    assert_eq!(measure("A", &bench_a(), on_grid_certified), 0);
}

#[test]
#[ignore = "medidor: banco B, certificado"]
fn certify_bench_b() {
    assert_eq!(measure("B", &bench_b(), on_grid_certified), 0);
}

/// Cuántos árboles simétricos salen simétricos, y el papel que cuesta frente al camino libre.
#[test]
#[ignore = "medidor: simetría en los dos bancos"]
fn measure_symmetry() {
    for (name, cases) in [("A", bench_a()), ("B", bench_b())] {
        let cases: Vec<Case> = cases
            .into_iter()
            .filter(|c| Mirror::find(&GridTree::new(&c.tree())).is_some())
            .collect();
        let bad = measure(name, &cases, |case| {
            let d = design(case);
            let free = GridDesignOptions { symmetric: false, ..Default::default() };
            let f = design_on_grid(&case.tree(), 1.0, &free, &mut || true).unwrap();
            let text =
                format!("eje={:?} N={} libre={} intentos={}", d.axis, d.grid, f.grid, d.tried);
            certify(&d)?;
            d.axis.map(|_| text.clone()).ok_or(text)
        });
        println!("SIMETRIA {name}: {} de {}", cases.len() - bad, cases.len());
    }
}

#[test]
#[ignore = "medidor: banco A por la rejilla"]
fn measure_bench_a() {
    measure("A", &bench_a(), on_grid);
}

#[test]
#[ignore = "medidor: banco B por la rejilla"]
fn measure_bench_b() {
    measure("B", &bench_b(), on_grid);
}

#[test]
#[ignore = "medidor: papel de los dos bancos"]
fn measure_paper() {
    measure("A", &bench_a(), paper_lost);
    measure("B", &bench_b(), paper_lost);
}

/// La línea base: el camino de círculos y molécula sobre los mismos árboles.
#[test]
#[ignore = "medidor: camino de círculos"]
fn measure_circle_packing() {
    for (name, cases) in [("A", bench_a()), ("B", bench_b())] {
        measure(name, &cases, |case| {
            engine::design::design_from_tree(&case.tree(), 2.0, &Default::default(), 1e-6)
                .map(|_| String::new())
                .map_err(|e| format!("{e:?}").chars().take(60).collect())
        });
    }
}
