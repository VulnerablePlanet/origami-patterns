//! Qué hace el visor 3D con los patrones que salen del árbol por la rejilla
//! (`engine::grid_design`): la figura plegada con sus capas y la pista de plegado.

use engine::fold_track::{FoldTrackParams, TrackStatus};
use engine::grid_design::{design_on_grid, GridDesignOptions};
use engine::tree::{Tree, TreeEdge};
use figure_protocol::{run_job_and_track, FigureRequest, FigureVerdict, TrackRequest, PROTOCOL};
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

fn report((name, nodes, edges): Case) -> (bool, Option<TrackStatus>) {
    let edges: Vec<TreeEdge> = edges.iter().map(|&(a, b, l)| TreeEdge::new(a, b, l)).collect();
    let tree = Tree::new(nodes, &edges).unwrap();
    let d = design_on_grid(&tree, 2.0, &GridDesignOptions::default(), &mut || true).unwrap();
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
    let mut figure_at = 0.0;
    let out = run_job_and_track(
        &req,
        |_| figure_at = start.elapsed().as_secs_f64(),
        |_| {},
        || start.elapsed().as_secs() < 200,
    );
    let Some(out) = out else {
        println!("{name}: caras={} CORTADO; figura a los {figure_at:.1}s", d.folding.faces());
        return (false, None);
    };
    let ok = matches!(out.report.verdict, FigureVerdict::Figure(_));
    println!(
        "{name}: caras={} figura={ok} a los {figure_at:.1}s, total {:.1}s {:?}\n   {:?}",
        d.folding.faces(),
        start.elapsed().as_secs_f64(),
        out.track.as_ref().map(|t| t.status.clone()),
        out.track.as_ref().map(|t| &t.metrics),
    );
    (ok, out.track.map(|t| t.status))
}

#[test]
#[ignore = "medidor"]
fn measure_the_track_of_grid_designs() {
    std::thread::scope(|s| {
        for c in [STAR4, STAR5, BIRD, FOUR_LEGS, INSECT] {
            s.spawn(move || report(c));
        }
    });
}
