//! PROTOTIPO del estudio de crestas.
use super::*;
use crate::tree::TreeEdge;
use std::time::{Duration, Instant};

/// Cocodrilo con el tronco y la cola partidos en tramos, y una cresta de `d` en cada corte. Longitudes por `m`.
fn crocodile(m: i32, trunk: i32, tail: i32, d: i32) -> (Tree, Mirror) {
    let mut e = vec![(0usize, 1usize, 3 * m)];
    let mut twin = vec![0, 1];
    let mut spine = vec![1, 0];
    let mut n = 2;
    let mut ridges = vec![];
    let mut chain = |e: &mut Vec<_>, twin: &mut Vec<usize>, mut at: usize, len: i32, k: i32| {
        // k crestas: k + 1 tramos lo más iguales posible.
        for i in 0..=k {
            let l = len * (i + 1) / (k + 1) - len * i / (k + 1);
            e.push((at, n, l));
            twin.push(n);
            spine.push(n);
            at = n;
            n += 1;
            if i < k {
                e.push((at, n, d));
                twin.push(n);
                ridges.push(n);
                n += 1;
            }
        }
        at
    };
    let hips = chain(&mut e, &mut twin, 0, 3 * m, trunk);
    chain(&mut e, &mut twin, hips, 5 * m, tail);
    for at in [0, hips] {
        for s in 0..2 {
            e.push((at, n + s, 2 * m));
            twin.push(n + 1 - s);
        }
        n += 2;
    }
    let e: Vec<_> = e.into_iter().map(|(a, b, l)| TreeEdge::new(a, b, f64::from(l))).collect();
    (Tree::new(n, &e).unwrap(), Mirror { twin, spine })
}

#[test]
#[ignore = "estudio"]
fn ridges() {
    let cases = [
        (1, 0, 0, 0),
        (1, 1, 0, 1),
        (1, 2, 0, 1),
        (1, 2, 4, 1),
        (2, 0, 0, 0),
        (2, 2, 0, 1),
        (2, 5, 0, 1),
        (2, 5, 9, 1),
        (2, 2, 4, 2),
        (3, 5, 0, 1),
        (3, 5, 9, 1),
    ];
    std::thread::scope(|s| {
        for (m, trunk, tail, d) in cases {
            s.spawn(move || {
                let (tree, mirror) = crocodile(m, trunk, tail, d);
                let t = Instant::now();
                let mut job = GridDesigner::new(&tree, 1.0, GridDesignOptions { thinner_tries: 24, ..Default::default() }).unwrap();
                let whole = job.plan.tree.leaves.len();
                job.plan = Plan::new(job.plan.tree.clone(), Some(mirror));
                let mut job = job.with_body_width(&tree, f64::from(3 * m)).unwrap();
                let r = loop {
                    if let Some(r) = job.step(&mut || t.elapsed() < Duration::from_secs(50)) { break r; }
                };
                let head = format!("x{m} crestas {trunk}+{tail} de {d} ({whole} puntas)");
                match r {
                    Ok(g) => {
                        let f = crate::refold::Folded::new(&g.pattern, None).unwrap();
                        println!("{head}: rejilla {} = {:.1} de las de antes, capas {:?}, media {}, lineas {}, longer {:?}, {} probadas {:.1}s", g.grid, f64::from(g.grid) / f64::from(m), f.thickness(), g.folding.thickness(), g.pattern.creases.len(), g.longer, g.tried, t.elapsed().as_secs_f64());
                    }
                    Err(e) => println!("{head}: NO {e} ({} probadas) {:.1}s", job.tried, t.elapsed().as_secs_f64()),
                }
            });
        }
    });
}
