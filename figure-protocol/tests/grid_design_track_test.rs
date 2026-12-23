//! Qué hace el visor 3D con los patrones que salen del árbol por la rejilla
//! (`engine::grid_design`): la figura plegada con sus capas y la pista de plegado.

use engine::fold_track::{FoldTrack, FoldTrackParams, TrackStatus};
use engine::grid_design::{design_on_grid, GridDesignOptions};
use engine::tree::{Tree, TreeEdge};
use figure_protocol::{run_job_and_track, FigureRequest, FigureVerdict, TrackRequest, PROTOCOL};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

type Case = (&'static str, usize, &'static [(usize, usize, f64)]);

const STAR4: Case = ("estrella4", 5, &[(0, 1, 2.0), (0, 2, 2.0), (0, 3, 2.0), (0, 4, 2.0)]);
const STAR5: Case =
    ("estrella5", 6, &[(0, 1, 2.0), (0, 2, 2.0), (0, 3, 2.0), (0, 4, 2.0), (0, 5, 2.0)]);
const BIRD: Case =
    ("pajaro", 6, &[(0, 1, 1.0), (1, 2, 2.0), (0, 3, 2.0), (0, 4, 3.0), (0, 5, 3.0)]);
const FOUR_LEGS: Case = (
    "cuadrupedo",
    8,
    &[(0, 1, 2.0), (0, 2, 2.0), (0, 3, 2.0), (1, 4, 2.0), (1, 5, 2.0), (1, 6, 1.0), (0, 7, 1.0)],
);
const INSECT: Case = (
    "insecto",
    11,
    &[
        (0, 1, 1.0),
        (1, 2, 1.0),
        (0, 3, 3.0),
        (0, 4, 3.0),
        (1, 5, 3.0),
        (1, 6, 3.0),
        (2, 7, 3.0),
        (2, 8, 3.0),
        (2, 9, 1.0),
        (0, 10, 2.0),
    ],
);

fn tree(nodes: usize, edges: &[(usize, usize, f64)]) -> Tree {
    let edges: Vec<TreeEdge> = edges.iter().map(|&(a, b, l)| TreeEdge::new(a, b, l)).collect();
    Tree::new(nodes, &edges).unwrap()
}

struct Seen {
    figure: bool,
    /// Sin pista = se cortó por tiempo.
    track: Option<FoldTrack>,
    text: String,
}

fn run(name: &str, tree: &Tree, limit: u64) -> Seen {
    let d = design_on_grid(tree, 2.0, &GridDesignOptions::default(), &mut || true).unwrap();
    let faces = d.folding.faces();
    let start = Instant::now();
    let req = TrackRequest {
        figure: FigureRequest {
            protocol: PROTOCOL,
            job: 1,
            cp: d.pattern,
            work_cap: None,
            thickness: None,
        },
        track: FoldTrackParams::default(),
    };
    let out = run_job_and_track(&req, |_| {}, |_| {}, || start.elapsed().as_secs() < limit);
    let secs = start.elapsed().as_secs_f64();
    let Some(out) = out else {
        return Seen { figure: false, track: None, text: format!("{name} caras={faces} CORTADO") };
    };
    let mut text = format!("{name} caras={faces} {secs:.0}s");
    if let Some(t) = &out.track {
        let m = &t.metrics;
        let approx: f32 = m
            .approximate
            .iter()
            .map(|a| t.arc[a.frame_last as usize] - t.arc[a.frame_first as usize])
            .sum();
        let worst = m.approximate.iter().map(|a| a.strain_p99).fold(m.strain_p99_max, f64::max);
        let bins: Vec<String> = (0..10).map(|b| {
            let r = (b as f32 / 10.0, (b as f32 + 1.0) / 10.0);
            let fs: Vec<usize> = (0..t.frame_count()).filter(|&f| t.arc[f] >= r.0 && t.arc[f] <= r.1).map(|f| t.penetrating(f).len()).collect();
            format!("{:.0}", fs.iter().sum::<usize>() as f64 / fs.len().max(1) as f64)
        }).collect();
        text += &format!(" [triangulos por decimo de barra: {}]", bins.join(" "));
        let status = match &t.status {
            TrackStatus::Complete => "COMPLETA".to_string(),
            other => format!("{other:?}").chars().take(90).collect(),
        };
        text += &format!(
            " etapas={} aprox={:.0}% estirado={:.0}% traspaso={}/{} {status}",
            m.stages,
            100.0 * approx,
            100.0 * worst,
            m.pen_frames,
            m.frames,
        );
    }
    let figure = matches!(out.report.verdict, FigureVerdict::Figure(_));
    Seen { figure, track: out.track, text }
}

/// La barra llega SIEMPRE al 100 %: del papel plano a la figura. El cuadrúpedo se quedaba en el
/// último cuarto porque su tramo aproximado saltaba y se tiraba con todo lo anterior.
#[test]
fn the_bar_covers_the_whole_fold() {
    let (name, nodes, edges) = FOUR_LEGS;
    let seen = run(name, &tree(nodes, edges), 600);
    assert!(seen.figure);
    let track = seen.track.unwrap();
    assert_eq!(track.status, TrackStatus::Complete, "{}", seen.text);
    let jump = (1..track.frame_count())
        .map(|k| {
            let (a, b) = (track.frame(k - 1), track.frame(k));
            let far = a.chunks(3).zip(b.chunks(3));
            far.map(|(p, q)| p.iter().zip(q).map(|(x, y)| (x - y).powi(2)).sum::<f32>().sqrt())
                .fold(0.0, f32::max)
        })
        .fold(0.0, f32::max);
    assert!(f64::from(jump) <= 0.021 * track.diagonal, "salta {jump}");
}

#[derive(serde::Deserialize)]
struct Bench {
    name: String,
    nodes: usize,
    edges: Vec<(usize, usize, f64)>,
}

/// La pista de los árboles con nombre y los primeros del banco A.
#[test]
#[ignore = "medidor"]
fn measure_the_track_of_grid_designs() {
    let bench: Vec<Bench> =
        serde_json::from_str(include_str!("../../engine/tests/fixtures/grid_design/banco_a.json"))
            .unwrap();
    let mut cases: Vec<(String, Tree)> = [STAR4, STAR5, BIRD, FOUR_LEGS, INSECT]
        .iter()
        .map(|&(n, k, e)| (n.to_string(), tree(k, e)))
        .collect();
    let more = bench.iter().skip(9).filter(|b| b.nodes <= 9).take(11);
    cases.extend(more.map(|b| (b.name.clone(), tree(b.nodes, &b.edges))));
    if let Ok(only) = std::env::var("T_SOLO") {
        cases.retain(|c| only.split(',').any(|o| o == c.0));
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                while let Some((name, t)) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    println!("PISTA {}", run(name, t, 240).text);
                }
            });
        }
    });
}
