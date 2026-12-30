//! El cuerpo ancho (`grid_design::GridDesigner::with_body_width`).

use engine::flat_fold::local_flat_foldability_check;
use engine::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams};
use engine::grid_design::{
    Axis, GridDesign, GridDesignError, GridDesignOptions, GridDesigner, GridTree, Mirror, Ridge,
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
    keep_going: &mut dyn FnMut() -> bool,
) -> Result<GridDesign, GridDesignError> {
    let mut designer = GridDesigner::new(tree, 1.0, GridDesignOptions::default())?;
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
                        let text = match wide(&tree, width, late) {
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
                    let d = wide(&case.tree(), 3.0, &mut || true)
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
    let d = wide(&Tree::new(8, &edges).unwrap(), 2.0, &mut || true).unwrap();
    assert!(d.longer.is_empty(), "{:?}", d.longer);

    let insect = bench().into_iter().find(|c| c.name == "insecto").unwrap().tree();
    let mirror = Mirror::find(&GridTree::new(&insect)).unwrap();
    let d = wide(&insect, 3.0, &mut || true).unwrap();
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
        let d = wide(&dog(), width, &mut || true).unwrap();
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
fn what_cannot_be_wide_says_why() {
    let error = |tree: &Tree, width| wide(tree, width, &mut || true).unwrap_err();
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(matches!(error(&dog(), bad), GridDesignError::InvalidWidth(_)));
    }
    let edges = [(0, 1, 1.0), (0, 2, 2.0), (0, 3, 3.0)].map(|(a, b, l)| TreeEdge::new(a, b, l));
    let odd = Tree::new(4, &edges).unwrap();
    assert_eq!(error(&odd, 2.0), GridDesignError::WideNotSymmetric);
    let star = Tree::new(5, &[1, 2, 3, 4].map(|k| TreeEdge::new(0, k, 1.0))).unwrap();
    assert_eq!(error(&star, 2.0), GridDesignError::WideWithoutEnds);
    assert_eq!(wide(&dog(), 4.0, &mut || false).unwrap_err(), GridDesignError::Cancelled);
}

/// Cabeza 0-1 (3), tronco 1-2 (4), cola 2-3 (6), patas de 2 en 1 y en 2.
fn crocodile() -> Tree {
    let bones =
        [(0, 1, 3.0), (1, 2, 4.0), (2, 3, 6.0), (1, 4, 2.0), (1, 5, 2.0), (2, 6, 2.0), (2, 7, 2.0)];
    let edges: Vec<TreeEdge> = bones.iter().map(|&(a, b, l)| TreeEdge::new(a, b, l)).collect();
    Tree::new(8, &edges).unwrap()
}

fn ridged(ridges: &[Ridge]) -> Result<GridDesign, GridDesignError> {
    let tree = crocodile();
    let designer = GridDesigner::new(&tree, 1.0, GridDesignOptions::default())?;
    let mut designer = designer.with_body(&tree, 3.0, ridges)?;
    loop {
        if let Some(done) = designer.step(&mut || true) {
            return done;
        }
    }
}

/// GARANTIZA que cada cresta es un pliegue que cruza la espalda, que la figura entera pliega, que van donde se
/// piden (redondeadas a la rejilla, que no se afina por ellas) y que apenas suben el grosor.
#[test]
fn ridges_cross_the_back() {
    let ridge = |bone, at, height| Ridge { bone, at, height };
    let plain = ridged(&[]).unwrap();
    assert!(plain.ridges.is_empty());
    // La segunda se cuenta desde la cola; la tercera, casi encima de ella, se aparta una unidad.
    let asked = [ridge([1, 2], 0.3, 1.0), ridge([3, 2], 0.5, 1.2), ridge([2, 3], 0.55, 0.2)];
    let made = ridged(&asked).unwrap();
    let placed: Vec<_> = made.ridges.iter().map(|r| (r.at, r.height)).collect();
    assert_eq!(placed, [(1, 1), (3, 1), (4, 1)]);
    assert_eq!(made.tips.len(), plain.tips.len() + 3);
    assert_eq!(made.length_error, plain.length_error);

    // En la punta de cada una, un pliegue que cruza la espalda por el centro.
    let at = |v: usize| made.pattern.vertices[v].position;
    for r in &made.ridges {
        let tip = made.tips.iter().find(|t| t.0 == r.tip).unwrap().1;
        assert!((tip.x - 0.5).abs() < 1e-9, "{tip:?}");
        let crosses = made.pattern.creases.iter().filter(|c| c.assignment.is_fold()).any(|c| {
            let (p, q) = (at(c.v0), at(c.v1));
            let level = [p, q].iter().all(|v| (v.y - tip.y).abs() < 1e-9);
            level && p.x.min(q.x) < 0.5 - 1e-9 && p.x.max(q.x) > 0.5 + 1e-9
        });
        assert!(crosses, "{r:?}");
    }
    assert!(made.sides_past > plain.sides_past, "{} y {}", made.sides_past, plain.sides_past);
    let solved = solve_flat_layers(&made.pattern, &LayerParams::default());
    assert!(matches!(solved, Ok(FlatLayers::Solved(_))));
}

#[test]
fn ridges_that_cannot_be_say_why() {
    let on = |bone, at, height| ridged(&[Ridge { bone, at, height }]).map(drop);
    assert_eq!(on([1, 4], 0.5, 1.0), Err(GridDesignError::RidgeOffTrunk));
    assert_eq!(on([1, 3], 0.5, 1.0), Err(GridDesignError::RidgeOffTrunk));
    assert_eq!(on([1, 2], 1.0, 1.0), Err(GridDesignError::InvalidRidge));
    assert_eq!(on([1, 2], 0.5, f64::NAN), Err(GridDesignError::InvalidRidge));
    let many = [0.2, 0.4, 0.6, 0.8].map(|at| Ridge { bone: [1, 2], at, height: 1.0 });
    assert_eq!(ridged(&many).map(drop), Err(GridDesignError::RidgesDontFit { room: 3 }));
}

/// `n` crestas de una unidad repartidas por los huesos del tronco, primero los más largos. Menos si no caben.
fn spread(tree: &Tree, n: usize) -> Vec<Ridge> {
    let spine = Mirror::find(&GridTree::new(tree)).unwrap().spine;
    let mut bones: Vec<([usize; 2], f64, usize)> = spine
        .windows(2)
        .map(|w| {
            let on = |e: &&TreeEdge| [e.a, e.b] == [w[0], w[1]] || [e.b, e.a] == [w[0], w[1]];
            ([w[0], w[1]], tree.edges().iter().find(on).unwrap().length, 0)
        })
        .collect();
    for _ in 0..n {
        let room = |b: &([usize; 2], f64, usize)| b.1 / (b.2 as f64 + 1.0);
        let most = bones.iter_mut().max_by(|a, b| room(a).total_cmp(&room(b))).unwrap();
        if room(most) >= 2.0 {
            most.2 += 1;
        }
    }
    let on = |&(bone, _, k): &([usize; 2], f64, usize)| {
        (1..=k).map(move |i| Ridge { bone, at: i as f64 / (k as f64 + 1.0), height: 1.0 })
    };
    bones.iter().flat_map(on).collect()
}

/// Qué cuestan las crestas en los árboles simétricos de los dos bancos.
#[test]
#[ignore = "medidor: cargo test -p engine --test grid_wide_test -- --ignored --nocapture ridges"]
fn measure_the_ridges() {
    let limit = std::env::var("SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(20);
    let cases: Vec<(String, Tree)> = bench()
        .into_iter()
        .map(|c| (c.name.clone(), c.tree()))
        .filter(|(_, tree)| Mirror::find(&GridTree::new(tree)).is_some())
        .filter(|(_, tree)| {
            let d = GridDesigner::new(tree, 1.0, Default::default()).unwrap();
            d.with_body_width(tree, 3.0).is_ok()
        })
        .collect();
    let (next, out) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                while let Some((name, tree)) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let mut line = format!("{name} puntas={}", tree.leaves().len());
                    for n in [0, 2, 4] {
                        let ridges = spread(tree, n);
                        let start = Instant::now();
                        let d = GridDesigner::new(tree, 1.0, Default::default()).unwrap();
                        let made = d.with_body(tree, 3.0, &ridges).and_then(|mut d| loop {
                            let late = &mut || start.elapsed() < Duration::from_secs(limit);
                            if let Some(done) = d.step(late) {
                                break done;
                            }
                        });
                        let text = match made {
                            Ok(d) => format!(
                                "rejilla {} media {} capas, asoma {}",
                                d.grid,
                                d.folding.thickness(),
                                f64::from(d.sides_past) / 2.0
                            ),
                            Err(e) => format!("NO: {e}"),
                        };
                        let took = start.elapsed().as_secs_f64();
                        line += &format!(" | {}: {text} {took:.1}s", ridges.len());
                    }
                    out.lock().unwrap().push(line);
                }
            });
        }
    });
    let mut out = out.into_inner().unwrap();
    out.sort();
    out.iter().for_each(|o| println!("{o}"));
}
