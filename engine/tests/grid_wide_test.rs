//! El cuerpo ancho (`grid_design::GridDesigner::with_body_width`).

use engine::flat_fold::local_flat_foldability_check;
use engine::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams};
use engine::grid_design::{
    Axis, GridDesign, GridDesignError, GridDesignOptions, GridDesigner, GridTree, Mirror,
    RingsAsked,
};
use engine::tree::{Tree, TreeEdge};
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

fn bench() -> Vec<Case> {
    let read = |text| serde_json::from_str::<Vec<Case>>(text).unwrap();
    let mut all = read(include_str!("fixtures/grid_design/banco_a.json"));
    all.extend(read(include_str!("fixtures/grid_design/banco_b.json")));
    all
}

fn wide(
    tree: &Tree,
    width: f64,
    rings: &[RingsAsked],
    keep_going: &mut dyn FnMut() -> bool,
) -> Result<GridDesign, GridDesignError> {
    let mut designer = GridDesigner::with_rings(tree, 1.0, GridDesignOptions::default(), rings)?;
    if tree.edges() == dog().edges() {
        // Su cabeza mide lo que sus patas: hay que decir cuál es cuál.
        designer = designer.with_twins(vec![0, 1, 3, 2, 4, 5, 7, 6]);
    }
    designer = designer.with_body_width(tree, width)?;
    loop {
        if let Some(done) = designer.step(keep_going) {
            return done;
        }
    }
}

/// Todos los árboles simétricos de los dos bancos.
#[test]
#[ignore = "medidor: cargo test -p engine --test grid_wide_test -- --ignored --nocapture"]
fn measure_the_symmetric_trees() {
    // Para mirar solo algunos, con más tiempo: `ONLY=insecto,b013 SECONDS=30`.
    let only = std::env::var("ONLY").unwrap_or_default();
    let limit = std::env::var("SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(4);
    let cases: Vec<Case> = bench()
        .into_iter()
        .filter(|c| only.is_empty() || only.split(',').any(|o| o == c.name))
        .filter(|c| Mirror::find(&GridTree::new(&c.tree())).is_some())
        .collect();
    let (next, out) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                while let Some(case) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let tree = case.tree();
                    let mirror = Mirror::find(&GridTree::new(&tree)).unwrap();
                    let ends = [mirror.spine[0], *mirror.spine.last().unwrap()];
                    let tips = ends.iter().filter(|e| tree.leaves().contains(e)).count();
                    if tips < 2 || mirror.spine.len() < 3 {
                        continue;
                    }
                    let plain = {
                        let mut d = GridDesigner::new(&tree, 1.0, Default::default()).unwrap();
                        loop {
                            if let Some(d) = d.step(&mut || true) {
                                break d.map_or(0, |d| d.grid);
                            }
                        }
                    };
                    let mut line = format!(
                        "{} puntas={} columna={} extremos={tips} normal={plain}",
                        case.name,
                        tree.leaves().len(),
                        mirror.spine.len()
                    );
                    for width in [3.0, 5.0] {
                        let start = Instant::now();
                        let late = &mut || start.elapsed() < Duration::from_secs(limit);
                        let text = match wide(&tree, width, &[], late) {
                            Ok(d) => format!(
                                "{} ({} probadas, +{:?})",
                                d.grid,
                                d.tried,
                                d.longer.iter().map(|l| l.1).collect::<Vec<_>>()
                            ),
                            Err(e) => e.to_string(),
                        };
                        line += &format!(
                            " | ancho {width}: {text} {:.1}s",
                            start.elapsed().as_secs_f64()
                        );
                    }
                    out.lock().unwrap().push((tips, line));
                }
            });
        }
    });
    let mut out = out.into_inner().unwrap();
    out.sort();
    out.iter().for_each(|o| println!("{}", o.1));
}

/// GARANTIZA que cualquier figura simétrica con cabeza y cola puede tener el cuerpo ancho. Los de más
/// puntas, en el medidor.
#[test]
fn symmetric_trees_with_both_ends_can_be_wide() {
    let cases: Vec<Case> = bench()
        .into_iter()
        .filter(|c| c.edges.len() < 11)
        .filter(|c| {
            let tree = c.tree();
            Mirror::find(&GridTree::new(&tree)).is_some_and(|m| {
                let ends = [m.spine[0], m.spine[m.spine.len() - 1]];
                m.spine.len() > 2 && ends.iter().all(|e| tree.leaves().contains(e))
            })
        })
        .collect();
    assert!(cases.len() > 15, "{}", cases.len());
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while let Some(case) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let d = wide(&case.tree(), 3.0, &[], &mut || true)
                        .unwrap_or_else(|e| panic!("{}: {e}", case.name));
                    assert!(d.body_width.is_some());
                    local_flat_foldability_check(&d.pattern, 1e-9).unwrap();
                }
            });
        }
    });
}

/// GARANTIZA que una punta del tronco solo se alarga cuando no hay otra manera, y que se dice cuál.
#[test]
fn a_short_end_is_made_longer_only_when_needed() {
    // Patas más largas que la cabeza y la cola, y aun así cabe.
    let bones = [(0, 1, 1), (0, 2, 3), (0, 3, 3), (0, 4, 2), (4, 5, 2), (4, 6, 3), (4, 7, 3)];
    let edges: Vec<_> = bones.map(|(a, b, l)| TreeEdge::new(a, b, f64::from(l))).to_vec();
    let d = wide(&Tree::new(8, &edges).unwrap(), 2.0, &[], &mut || true).unwrap();
    assert!(d.longer.is_empty(), "{:?}", d.longer);

    let insect = bench().into_iter().find(|c| c.name == "insecto").unwrap().tree();
    let mirror = Mirror::find(&GridTree::new(&insect)).unwrap();
    let d = wide(&insect, 3.0, &[], &mut || true).unwrap();
    let [(tip, 1)] = d.longer[..] else { panic!("{:?}", d.longer) };
    assert!(tip == mirror.spine[0] || Some(&tip) == mirror.spine.last());
}

fn dog() -> Tree {
    // 0 cuerpo, 1 cabeza, 2 y 3 patas, 4 cadera, 5 cola, 6 y 7 patas de atrás.
    let bones = [(0, 1, 2), (0, 2, 2), (0, 3, 2), (0, 4, 3), (4, 5, 3), (4, 6, 2), (4, 7, 2)];
    let edges: Vec<_> = bones.map(|(a, b, l)| TreeEdge::new(a, b, f64::from(l))).to_vec();
    Tree::new(8, &edges).unwrap()
}

/// GARANTIZA que el patrón es simétrico y pliega según quien no sabe nada de la franja, y que en el
/// centro queda papel sin más pliegues que los que lo cruzan rectos.
#[test]
fn a_wide_body_folds_and_leaves_a_clean_back() {
    for width in [1.0, 2.0, 4.0, 7.0] {
        let d = wide(&dog(), width, &[], &mut || true).unwrap();
        assert_eq!((d.body_width, d.axis), (Some(width as i32), Some(Axis::Middle)));
        local_flat_foldability_check(&d.pattern, 1e-9).unwrap();
        let whole = solve_flat_layers(&d.pattern, &LayerParams::default());
        assert!(matches!(whole, Ok(FlatLayers::Solved(_))), "{width}");

        // La franja mide el ancho menos la media unidad que pone cada mitad.
        let half = (width - 1.0) / 2.0 / f64::from(d.grid);
        for c in d.pattern.creases.iter().filter(|c| c.assignment.is_fold()) {
            let (p, q) = (d.pattern.vertices[c.v0].position, d.pattern.vertices[c.v1].position);
            let mid = (p.x + q.x) / 2.0 - 0.5;
            if mid.abs() < half - 1e-9 {
                assert_eq!(p.y, q.y, "un pliegue en la espalda: {p} {q}");
            }
        }
        let tip = |n: usize| d.tips.iter().find(|t| t.0 == n).unwrap().1;
        for (a, b) in [(2, 3), (6, 7)] {
            assert!((tip(a).x + tip(b).x - 1.0).abs() < 1e-9 && (tip(a).y - tip(b).y).abs() < 1e-9);
            // Las patas quedan fuera de la franja.
            assert!((tip(a).x - 0.5).abs() > half);
        }
    }
}

#[test]
fn a_wide_body_can_have_rings() {
    let rings = |bone| RingsAsked { bone, count: 2, hidden: 0.5 };
    for asked in [vec![rings(3)], vec![rings(4)], vec![rings(1), rings(2)]] {
        let d = wide(&dog(), 4.0, &asked, &mut || true).unwrap();
        assert!(d.ring_layers >= 3);
        local_flat_foldability_check(&d.pattern, 1e-9).unwrap();
    }
}

#[test]
fn what_cannot_be_wide_says_why() {
    let error = |tree: &Tree, width| wide(tree, width, &[], &mut || true).unwrap_err();
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(matches!(error(&dog(), bad), GridDesignError::InvalidWidth(_)));
    }
    let edges = [(0, 1, 1.0), (0, 2, 2.0), (0, 3, 3.0)].map(|(a, b, l)| TreeEdge::new(a, b, l));
    let odd = Tree::new(4, &edges).unwrap();
    assert_eq!(error(&odd, 2.0), GridDesignError::WideNotSymmetric);
    let star = Tree::new(5, &[1, 2, 3, 4].map(|k| TreeEdge::new(0, k, 1.0))).unwrap();
    assert_eq!(error(&star, 2.0), GridDesignError::WideWithoutEnds);
    assert_eq!(wide(&dog(), 4.0, &[], &mut || false).unwrap_err(), GridDesignError::Cancelled);
}
