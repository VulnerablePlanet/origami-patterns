//! Anillos en los huesos (`grid_design::RingsAsked`): que la figura entera siga plegando.

use engine::flat_fold::local_flat_foldability_check;
use engine::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams};
use engine::grid_design::{
    Axis, GridDesign, GridDesignError, GridDesignOptions, GridDesigner, RingsAsked,
};
use engine::tree::{Tree, TreeEdge};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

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

fn bench() -> Vec<Case> {
    serde_json::from_str(include_str!("fixtures/grid_design/banco_a.json")).unwrap()
}

fn ringed(tree: &Tree, rings: &[RingsAsked]) -> Result<GridDesign, GridDesignError> {
    let mut designer = GridDesigner::with_rings(tree, 1.0, GridDesignOptions::default(), rings)?;
    loop {
        if let Some(done) = designer.step(&mut || true) {
            return done;
        }
    }
}

fn rings(bone: usize, count: u32, hidden: f64) -> RingsAsked {
    RingsAsked { bone, count, hidden }
}

/// Cada `(árbol, anillos)` en paralelo; lo que falla, con su nombre.
fn failures(jobs: &[(&Case, Vec<RingsAsked>)]) -> Vec<String> {
    let (next, out) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                while let Some((case, asked)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let result = ringed(&case.tree(), asked).map_err(|e| e.to_string());
                    let result = result.and_then(|d| {
                        assert!(d.ring_layers >= 3);
                        // Con el papel en coordenadas de verdad, los ángulos siguen dentro de lo que
                        // el editor da por bueno.
                        local_flat_foldability_check(&d.pattern, 1e-9)
                            .map_err(|v| format!("rejilla {}: {:?}", d.grid, v[0]))
                    });
                    if let Err(e) = result {
                        out.lock().unwrap().push(format!("{} {asked:?}: {e}", case.name));
                    }
                }
            });
        }
    });
    out.into_inner().unwrap()
}

/// GARANTIZA que se puede segmentar cualquier hueso, también los del tronco.
#[test]
fn every_bone_of_the_named_trees_can_have_rings() {
    let cases = bench();
    let jobs: Vec<_> = cases
        .iter()
        .take(8)
        .flat_map(|c| {
            let count = |bone: usize| [1, 3, 6][bone % 3];
            (0..c.edges.len()).map(move |b| (c, vec![rings(b, count(b), 0.5)]))
        })
        .collect();
    let bad = failures(&jobs);
    assert!(bad.is_empty(), "{} de {}: {bad:#?}", bad.len(), jobs.len());
}

/// Con varios huesos a la vez y todo el papel que se puede esconder, en árboles al azar.
#[test]
#[ignore = "medidor: cargo test -p engine --test grid_rings_test -- --ignored --nocapture"]
fn random_trees_can_have_rings() {
    let cases = bench();
    let jobs: Vec<_> = cases
        .iter()
        .skip(9)
        .enumerate()
        .map(|(i, c)| {
            let n = c.edges.len();
            let (first, second) = (i % n, (i + n / 2) % n);
            let mut asked = vec![rings(first, 1 + i as u32 % 6, 1.0)];
            if first != second {
                asked.push(rings(second, 2, 0.3));
            }
            (c, asked)
        })
        .collect();
    let bad = failures(&jobs);
    println!("{} de {} fallan: {bad:#?}", bad.len(), jobs.len());
    assert!(bad.is_empty());
}

fn dog() -> Tree {
    // 0 cuerpo, 1 cabeza, 2 y 3 patas, 4 cadera, 5 cola, 6 y 7 patas de atrás.
    let bones = [(0, 1, 2), (0, 2, 2), (0, 3, 2), (0, 4, 3), (4, 5, 3), (4, 6, 2), (4, 7, 2)];
    let edges: Vec<_> = bones.map(|(a, b, l)| TreeEdge::new(a, b, f64::from(l))).to_vec();
    Tree::new(8, &edges).unwrap()
}

/// GARANTIZA que el papel escondido se reserva: la rejilla crece y la longitud a la vista es la
/// pedida, sin afinar la unidad.
#[test]
fn the_hidden_paper_is_reserved() {
    let plain = ringed(&dog(), &[]).unwrap();
    assert_eq!(plain.ring_layers, 0);
    let tail = ringed(&dog(), &[rings(4, 3, 0.5)]).unwrap();
    let length = |d: &GridDesign| (d.tree.depth[5] - d.tree.depth[4]).abs();
    assert_eq!((length(&plain), length(&tail)), (3, 5));
    assert_eq!(tail.length_error, 0.0);
    assert!(tail.grid > plain.grid && tail.grid <= plain.grid + 3, "{}", tail.grid);
    assert!(tail.pattern.creases.len() > plain.pattern.creases.len());
}

/// GARANTIZA que con las dos patas anilladas el patrón sigue simétrico, montes y valles incluidos.
#[test]
fn twin_rings_keep_the_pattern_symmetric() {
    let d = ringed(&dog(), &[rings(1, 2, 0.5), rings(2, 2, 0.5)]).unwrap();
    let axis = d.axis.expect("simétrico");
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
        let line = |c: &engine::cp::Crease| {
            let (a, b) = (at(c.v0), at(c.v1));
            (a.min(b), a.max(b), format!("{:?}", c.assignment))
        };
        let mut all: Vec<_> = d.pattern.creases.iter().map(line).collect();
        all.sort();
        all
    };
    assert_eq!(lines(false), lines(true));
    // Lo que certifica el diseño lo dice también el resolvedor llamado desde fuera.
    let whole = solve_flat_layers(&d.pattern, &LayerParams::default());
    assert!(matches!(whole, Ok(FlatLayers::Solved(_))));
}

#[test]
fn impossible_rings_are_refused_and_the_check_can_be_cancelled() {
    for bad in [rings(9, 1, 0.5), rings(0, 0, 0.5), rings(0, 7, 0.5), rings(0, 1, 0.0)]
        .into_iter()
        .chain([1.1, f64::NAN].map(|h| rings(0, 1, h)))
    {
        assert!(matches!(ringed(&dog(), &[bad]), Err(GridDesignError::InvalidRings(_))), "{bad:?}");
    }
    let options = GridDesignOptions::default();
    let mut designer = GridDesigner::with_rings(&dog(), 1.0, options, &[rings(4, 3, 0.5)]).unwrap();
    let stopped = loop {
        if let Some(done) = designer.step(&mut || false) {
            break done;
        }
    };
    assert!(matches!(stopped, Err(GridDesignError::Cancelled)));
}
