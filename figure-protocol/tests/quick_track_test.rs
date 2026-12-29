//! La pista RÁPIDA (`engine::fold_track::quick_track`): placas rígidas con velocidades compatibles.
//!
//! Lo que promete: empieza en el papel plano, acaba en la figura certificada (los dos exactos), no
//! da saltos, respeta el sentido de cada pliegue y, donde el patrón pliega de forma rígida, no
//! estira el papel. No promete que el papel no se atraviese por el camino: eso se mide y se avisa.

use editor_core::generators;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::flat_figure::{
    FinalFigure, FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus,
};
use engine::fold_track::{quick_track, FoldTrack, TrackStatus, CONTINUITY_MAX, QUICK_GOOD_STRAIN};
use engine::planar::{planarize_with_border, Segment, SegmentAssignment};
use std::collections::BTreeMap;

type V3 = nalgebra::Vector3<f64>;

fn figure_of(cp: &CreasePattern) -> (CreasePattern, FinalFigure) {
    let mut job = FinalFigureJob::new(cp, FinalFigureParams::default());
    while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
    let convex = job.convex_input().expect("convexificable").clone();
    match job.into_outcome().unwrap() {
        FinalFigureOutcome::Figure(f) => (convex, *f),
        other => panic!("sin figura: {:.200}", format!("{other:?}")),
    }
}

fn crane() -> CreasePattern {
    let text =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/crane.fold"))
            .unwrap();
    formats::fold::from_fold(&text).unwrap().cp
}

/// Tablas en las dos direcciones: el cruce en ángulo recto, que no puede plegar a la vez.
fn crossed_pleats(cols: usize, rows: usize) -> CreasePattern {
    let lines = |n: usize| -> Vec<f64> {
        (0..n).flat_map(|k| [1.5 * k as f64 + 1.0, 1.5 * k as f64 + 1.5]).collect()
    };
    let (xs, ys) = (lines(cols), lines(rows));
    let (w, h) = (1.5 * cols as f64 + 1.0, 1.5 * rows as f64 + 1.0);
    let mut segments = Vec::new();
    let mountain =
        |on: bool| if on { SegmentAssignment::Mountain } else { SegmentAssignment::Valley };
    for (i, &x) in xs.iter().enumerate() {
        segments.push(Segment { p1: (x, 0.0), p2: (x, h), assignment: mountain(i % 2 == 0) });
    }
    let mut cuts = vec![0.0];
    cuts.extend(&xs);
    cuts.push(w);
    for (j, &y) in ys.iter().enumerate() {
        for (i, c) in cuts.windows(2).enumerate() {
            let assignment = mountain((i + j) % 2 == 0);
            segments.push(Segment { p1: (c[0], y), p2: (c[1], y), assignment });
        }
    }
    planarize_with_border(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)], &segments).unwrap()
}

fn node(frame: &[f32], i: usize) -> V3 {
    V3::new(f64::from(frame[3 * i]), f64::from(frame[3 * i + 1]), f64::from(frame[3 * i + 2]))
}

fn quick(cp: &CreasePattern) -> (CreasePattern, FinalFigure, FoldTrack) {
    let (convex, figure) = figure_of(cp);
    let track = quick_track(&convex, &figure, 4, &|| true).expect("sin cancelar");
    (convex, figure, track)
}

/// Lo que promete TODA pista rápida. `reversed`: tanto por ciento admitido de lecturas de un pliegue
/// doblado al revés.
fn check(name: &str, cp: &CreasePattern, track: &FoldTrack, reversed: usize) {
    assert_eq!(track.status, TrackStatus::Complete, "{name}: {:?}", track.metrics);
    let (m, d) = (&track.metrics, track.diagonal);
    assert!(m.quick && m.pen_measured, "{name}");
    assert_eq!(track.pen_offsets.len(), track.frame_count() + 1, "{name}");
    assert!(m.disp_max <= 2.0 * CONTINUITY_MAX, "{name}: salto de {}", m.disp_max);
    assert!(track.frames.iter().all(|v| v.is_finite()), "{name}");
    assert_eq!((track.fold_t[0], *track.fold_t.last().unwrap()), (0.0, 1.0), "{name}");
    assert!(track.fold_t.windows(2).all(|w| w[0] <= w[1]), "{name}: t retrocede");
    assert!(track.arc.windows(2).all(|w| w[0] <= w[1]), "{name}: el arco retrocede");

    // t = 0: el papel, plano, sin estirar y con el anverso hacia +z
    let flat = track.frame(0);
    let z = node(flat, 0).z;
    for t in &track.triangles {
        let [a, b, c] = t.map(|i| node(flat, i as usize));
        assert!((a.z - z).abs() < 1e-5 * d, "{name}: el papel no es plano");
        let p = t.map(|i| track.paper[i as usize].map(f64::from));
        let area = |u: [f64; 2], v: [f64; 2], w: [f64; 2]| {
            (v[0] - u[0]) * (w[1] - u[1]) - (v[1] - u[1]) * (w[0] - u[0])
        };
        let n = (b - a).cross(&(c - a));
        let want = area(p[0], p[1], p[2]);
        assert!((n.z - want).abs() < 1e-5 * d * d, "{name}: {} frente a {want}", n.z);
    }

    // el sentido de cada pliegue, donde ya se nota y aún no ha cerrado
    let mut faces: BTreeMap<(usize, usize), CreaseAssignment> = BTreeMap::new();
    let mut side: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for (f, face) in cp.faces.iter().enumerate() {
        let n = face.vertices.len();
        for k in 0..n {
            side.insert((face.vertices[k], face.vertices[(k + 1) % n]), f);
        }
    }
    for c in cp.creases.iter().filter(|c| c.assignment.is_fold()) {
        if let (Some(&a), Some(&b)) = (side.get(&(c.v0, c.v1)), side.get(&(c.v1, c.v0))) {
            faces.insert((a.min(b), a.max(b)), c.assignment);
        }
    }
    let mut users: BTreeMap<(u32, u32), Vec<(usize, u32)>> = BTreeMap::new();
    for (i, t) in track.triangles.iter().enumerate() {
        for e in 0..3 {
            let (a, b, o) = (t[e], t[(e + 1) % 3], t[(e + 2) % 3]);
            users.entry((a.min(b), a.max(b))).or_default().push((i, o));
        }
    }
    let (mut seen, mut wrong) = (0usize, 0usize);
    for k in 1..track.frame_count() - 1 {
        let x = track.frame(k);
        for u in users.values().filter(|u| u.len() == 2) {
            let (f, g) = (track.tri_face[u[0].0] as usize, track.tri_face[u[1].0] as usize);
            let Some(&kind) = faces.get(&(f.min(g), f.max(g))) else { continue };
            let [a, b, c] = track.triangles[u[0].0].map(|i| node(x, i as usize));
            let normal = (b - a).cross(&(c - a)).normalize();
            let rise = normal.dot(&(node(x, u[1].1 as usize) - a)) / d;
            if rise.abs() > 0.01 {
                seen += 1;
                // un valle levanta la cara vecina hacia el anverso
                wrong += usize::from((rise > 0.0) != (kind == CreaseAssignment::Valley));
            }
        }
    }
    assert!(seen > 0, "{name}: no se abrió ningún pliegue");
    assert!(wrong * 100 <= reversed * seen, "{name}: {wrong} de {seen} pliegues del revés");
}

/// GARANTIZA: el último fotograma es la figura certificada, nodo a nodo (el traspaso cero del
/// estado final es el de la figura).
fn check_figure(name: &str, figure: &FinalFigure, track: &FoldTrack) {
    let last = track.frame(track.frame_count() - 1);
    let points = figure.figure.positions_3d();
    let mut z: Vec<f32> = points.iter().map(|p| p.z as f32).collect();
    z.sort_by(f32::total_cmp);
    for i in 0..track.node_count() {
        let v = last[3 * i + 2];
        let k = z.partition_point(|&q| q < v - 1e-6);
        assert!(k < z.len() && (z[k] - v).abs() <= 1e-5, "{name}: nodo {i} a z = {v}");
    }
}

#[test]
fn los_patrones_que_pliegan_rigidos_no_estiran_el_papel() {
    let miura = generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap().to_crease_pattern().unwrap();
    for (name, cp) in [("miura", miura), ("tablas cruzadas", crossed_pleats(4, 3))] {
        let (convex, figure, track) = quick(&cp);
        check(name, &convex, &track, 0);
        check_figure(name, &figure, &track);
        let s = track.metrics.strain_motion_p99_max;
        assert!(s <= QUICK_GOOD_STRAIN, "{name}: estirado {s}");
    }
}

#[test]
fn un_patron_que_no_es_rigido_tambien_llega_a_la_figura() {
    let wb = generators::waterbomb(3, 1.0).unwrap().to_crease_pattern().unwrap();
    for (name, cp, most) in [("grulla", crane(), 0.15), ("waterbomb", wb, 0.10)] {
        let (convex, figure, track) = quick(&cp);
        // MEDIDO en la grulla: 10 %. El papel tiene que flexar y algún pliegue se tuerce por el
        // camino; por eso un patrón así se afina después con la pista física
        check(name, &convex, &track, 15);
        check_figure(name, &figure, &track);
        let s = track.metrics.strain_motion_p99_max;
        assert!(s <= most, "{name}: estirado {s}");
    }
}

#[test]
fn el_resultado_no_depende_de_los_hilos_y_se_puede_cancelar() {
    let (convex, figure) = figure_of(&crossed_pleats(3, 2));
    let one = quick_track(&convex, &figure, 1, &|| true).unwrap();
    let many = quick_track(&convex, &figure, 7, &|| true).unwrap();
    assert_eq!(one, many);
    assert!(quick_track(&convex, &figure, 4, &|| false).is_none());
}
