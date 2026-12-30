//! Calcula montes y valles (con orden de capas) de un patron, fijando unos pliegues y dejando
//! libres otros. Sirve al prototipo que lee patrones desde una imagen: los colores claros se
//! fijan y los dudosos los decide el motor.
//!
//! `cargo run --release -p engine --example asignar_mv -- <entrada> <salida.cp> [tope] [segundos]`
//!
//! Cada linea de la entrada es `tipo x0 y0 x1 y1 libre`, con `tipo` 1 borde, 2 monte, 3 valle y
//! `libre` 0 o 1. La salida es un `.cp` normal.

use engine::cp::CreaseAssignment;
use engine::mv_assign::{AssignOutcome, AssignParams, AssignStatus, MvAssignJob};
use engine::planar::{planarize_with_border, Segment};
use std::fmt::Write as _;
use std::time::{Duration, Instant};

struct Line {
    kind: u8,
    a: (f64, f64),
    b: (f64, f64),
    free: bool,
}

impl Line {
    /// `p` cae dentro del segmento.
    fn holds(&self, p: (f64, f64)) -> bool {
        let (rx, ry) = (self.b.0 - self.a.0, self.b.1 - self.a.1);
        let len = rx.hypot(ry);
        let (dx, dy) = (p.0 - self.a.0, p.1 - self.a.1);
        let along = (dx * rx + dy * ry) / len;
        (dx * ry - dy * rx).abs() / len < 1e-6 && along > -1e-6 && along < len + 1e-6
    }
}

fn parse(text: &str) -> Vec<Line> {
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let v: Vec<f64> = l.split_whitespace().map(|x| x.parse().expect("numero")).collect();
            assert_eq!(v.len(), 6, "linea mal formada: {l}");
            Line { kind: v[0] as u8, a: (v[1], v[2]), b: (v[3], v[4]), free: v[5] != 0.0 }
        })
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, output, rest @ ..] = args.as_slice() else {
        eprintln!("uso: asignar_mv <entrada> <salida.cp> [tope] [segundos]");
        std::process::exit(2);
    };
    let cap: u64 = rest.first().and_then(|c| c.parse().ok()).unwrap_or(2000);
    let limit = Duration::from_secs(rest.get(1).and_then(|c| c.parse().ok()).unwrap_or(90));

    let lines = parse(&std::fs::read_to_string(input).expect("no se puede leer la entrada"));
    let w = lines.iter().flat_map(|l| [l.a.0, l.b.0]).fold(0.0, f64::max);
    let h = lines.iter().flat_map(|l| [l.a.1, l.b.1]).fold(0.0, f64::max);
    let segments: Vec<Segment> = lines
        .iter()
        .filter_map(|l| match l.kind {
            2 => Some(Segment::mountain(l.a, l.b)),
            3 => Some(Segment::valley(l.a, l.b)),
            _ => None,
        })
        .collect();
    let cp = planarize_with_border(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)], &segments)
        .expect("el dibujo no forma un patron plano");

    let at = |v: usize| (cp.vertices[v].position.x, cp.vertices[v].position.y);
    let free: Vec<bool> = cp
        .creases
        .iter()
        .map(|c| {
            let (a, b) = (at(c.v0), at(c.v1));
            let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            lines.iter().any(|l| l.free && l.holds(mid))
        })
        .collect();

    let params = AssignParams { work_cap: Some(cap), ..Default::default() };
    let mut job = MvAssignJob::new(&cp, &free, params);
    let start = Instant::now();
    while let AssignStatus::Running { phase, units_done } = job.step(256) {
        if start.elapsed() > limit {
            println!("CORTADO en {phase:?} tras {units_done} unidades ({:.1?})", start.elapsed());
            return;
        }
    }
    let assigned = match job.into_outcome() {
        Some(AssignOutcome::Assigned(a)) => a,
        other => {
            let text = format!("{other:?}");
            println!("SIN ASIGNACION ({:.1?}): {}", start.elapsed(), head(&text, 600));
            return;
        }
    };
    println!(
        "ASIGNADO en {:.1?}: {} libres, {} fijados, {:?}",
        start.elapsed(),
        assigned.free,
        assigned.pinned,
        assigned.solutions
    );

    let mut out = String::new();
    for (c, a) in cp.creases.iter().zip(&assigned.assignment) {
        let kind = match a {
            CreaseAssignment::Border => 1,
            CreaseAssignment::Mountain => 2,
            CreaseAssignment::Valley => 3,
            _ => 4,
        };
        let (p, q) = (at(c.v0), at(c.v1));
        writeln!(out, "{kind} {} {} {} {}", p.0, p.1, q.0, q.1).expect("cadena");
    }
    std::fs::write(output, out).expect("no se puede escribir la salida");
}

fn head(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}
