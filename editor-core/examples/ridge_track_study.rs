//! Estudio: cómo queda la barra 3D con crestas en el lomo. No lo usa la aplicación; sus cifras están en
//! `docs/estudio-escamas-lomo.md`.
//!
//! `SECONDS=600 cargo run -p editor-core --example ridge_track_study [figura] [crestas]`
//!
//! Con `DETAIL=1`, además, qué pasa en cada etapa. `STAGED_CAP` cambia el tope de trabajo de la barra.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use engine::flat_figure::job::{
    FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus,
};
use engine::fold_track::{FoldTrack, FoldTrackJob, FoldTrackParams, StageMode, TrackStep};
use engine::grid_design::{GridDesign, GridDesigner, Ridge};
use engine::tree::{Tree, TreeEdge};

/// 0 hombros, 1 cabeza, 2-3 patas, 4 cadera, 5 cola, 6-7 patas de atrás.
struct Figure {
    name: &'static str,
    /// Cabeza, tronco, cola y patas.
    lengths: [f64; 4],
    width: f64,
}

const FIGURES: [Figure; 4] = [
    Figure { name: "cocodrilo", lengths: [3.0, 3.0, 5.0, 2.0], width: 3.0 },
    Figure { name: "tortuga", lengths: [2.0, 5.0, 1.0, 2.0], width: 5.0 },
    Figure { name: "lagarto", lengths: [2.0, 5.0, 6.0, 2.0], width: 3.0 },
    Figure { name: "pangolin", lengths: [3.0, 5.0, 5.0, 1.0], width: 3.0 },
];

const TWINS: [usize; 8] = [0, 1, 3, 2, 4, 5, 7, 6];

/// La mitad en la cola si es larga; las demás, en el tronco.
fn ridges(figure: &Figure, count: usize) -> Vec<Ridge> {
    let tail = if figure.lengths[2] >= 3.0 { count / 2 } else { 0 };
    let on = |bone: [usize; 2], k: usize| {
        (1..=k).map(move |i| Ridge { bone, at: i as f64 / (k as f64 + 1.0), height: 1.0 })
    };
    on([0, 4], count - tail).chain(on([4, 5], tail)).collect()
}

fn design(figure: &Figure, count: usize) -> Result<GridDesign, String> {
    let [head, trunk, tail, leg] = figure.lengths;
    let bones = [
        (0, 1, head),
        (0, 2, leg),
        (0, 3, leg),
        (0, 4, trunk),
        (4, 5, tail),
        (4, 6, leg),
        (4, 7, leg),
    ];
    let edges: Vec<_> = bones.iter().map(|&(a, b, l)| TreeEdge::new(a, b, l)).collect();
    let tree = Tree::new(8, &edges).unwrap();
    let mut job = GridDesigner::new(&tree, 1.0, Default::default())
        .and_then(|d| {
            d.with_twins(TWINS.to_vec()).with_body(&tree, figure.width, &ridges(figure, count))
        })
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    loop {
        if let Some(done) = job.step(&mut || start.elapsed() < Duration::from_secs(20)) {
            return done.map_err(|e| e.to_string());
        }
    }
}

/// Qué pliega cada etapa y, de las aproximadas, por qué lo son y cuánto estiran.
fn stages(track: &FoldTrack) -> String {
    let m = &track.metrics;
    let mut out = format!(
        "\n  lo peor en t={:.3}; estirado propio del movimiento {:.2} %",
        m.strain_p99_max_t,
        100.0 * m.strain_motion_p99_max
    );
    for h in &m.milestones {
        out += &format!(
            "\n  hito {}: fotograma {}, t={:.3}, {} plegados; {:?}, {} pliegues, {} caras",
            h.index,
            h.frame,
            h.t,
            h.folded,
            h.op,
            h.creases.len(),
            h.faces.len()
        );
    }
    for a in &m.approximate {
        out += &format!(
            "\n  aproximada {}/{}: fotogramas {}-{}, {:?} por {:?}; estirado {:.2} %, salto {:.3}, \
             por caras {}, puente {}, {} unidades",
            a.stage,
            a.stages,
            a.frame_first,
            a.frame_last,
            a.kind,
            a.limit,
            100.0 * a.strain_p99,
            a.disp_max,
            a.by_face,
            a.is_seam_bridge(),
            a.physical_units
        );
    }
    out
}

/// La barra 3D del editor, como la pide la aplicación.
fn bar(design: &GridDesign, limit: Duration) -> String {
    let start = Instant::now();
    let mut job = FinalFigureJob::new(&design.pattern, FinalFigureParams::default());
    while let FinalStatus::Running { .. } = job.step(200) {
        if start.elapsed() > limit {
            return format!("sin figura en {} s", limit.as_secs());
        }
    }
    let convex = job.convex_input().cloned();
    let (Some(FinalFigureOutcome::Figure(figure)), Some(convex)) = (job.into_outcome(), convex)
    else {
        return "NO HAY FIGURA".to_string();
    };
    let flat = start.elapsed().as_secs_f64();
    let (stack, faces) = (figure.figure.stats.max_stack, convex.faces.len());
    let cap = std::env::var("STAGED_CAP").ok().and_then(|c| c.parse().ok());
    let params =
        FoldTrackParams { staged: StageMode::Auto, staged_cap: cap, ..FoldTrackParams::default() };
    let mut job = FoldTrackJob::with_layers(&convex, &figure, params).with_threads(2);
    while let TrackStep::Running { .. } = job.step(8) {
        if start.elapsed() > limit {
            let at = job.stage_progress();
            return format!("{faces} caras, {stack} capas; SIN ACABAR, etapas {at:?}");
        }
    }
    let Some(track) = job.into_outcome() else { return "sin pista".to_string() };
    let m = &track.metrics;
    let detail = if std::env::var_os("DETAIL").is_some() { stages(&track) } else { String::new() };
    format!(
        "{faces} caras, {stack} capas; {:?}, llega a t={:.2}; figura {flat:.1} s, todo {:.0} s; {} etapas, \
         {} aproximadas; estirado {:.2} %; traspaso en {} de {} fotogramas; \
         {} unidades{detail}",
        track.status,
        m.t_reached,
        start.elapsed().as_secs_f64(),
        m.stages,
        m.approximate.len(),
        100.0 * m.strain_p99_max,
        m.pen_frames,
        m.frames,
        m.work_units
    )
}

fn main() {
    let only = std::env::args().nth(1).unwrap_or_default();
    let ridges: Option<usize> = std::env::args().nth(2).and_then(|n| n.parse().ok());
    let seconds = std::env::var("SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(600);
    let cases: Vec<(&Figure, usize)> = FIGURES
        .iter()
        .filter(|f| only.is_empty() || f.name == only)
        .flat_map(|f| [0, 2, 4].map(|n| (f, n)))
        .filter(|c| ridges.is_none_or(|n| n == c.1))
        .collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while let Some(&(figure, count)) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let text = match design(figure, count) {
                        Ok(d) => format!(
                            "rejilla {}, {} crestas, asoma {}; {}",
                            d.grid,
                            d.ridges.len(),
                            f64::from(d.sides_past) / 2.0,
                            bar(&d, Duration::from_secs(seconds))
                        ),
                        Err(e) => format!("no se diseña: {e}"),
                    };
                    println!("{} con {count}: {text}", figure.name);
                }
            });
        }
    });
}
