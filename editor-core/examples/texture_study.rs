//! Estudio: ¿se puede dar textura a UNA aleta? Mide las dos maneras de componer un plisado con un
//! patrón ya diseñado. No lo usa la aplicación; sus cifras están en `docs/estudio-texturas.md`.
//!
//! `cargo run -p editor-core --example texture_study [despues|antes|papel|vista|3d]`

use std::time::{Duration, Instant};

use editor_core::generators::tree_pattern;
use editor_core::tree_parts::{sketch_from_parts, Part};
use editor_core::tree_sketch::TreeSketch;
use editor_core::tree_templates::TreeTemplate;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::flat_figure::job::{
    FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus,
};
use engine::flat_layers::job::{FlatLayerJob, FlatLayers, JobStatus, LayerParams};
use engine::fold_track::{FoldTrackJob, FoldTrackParams, StageMode, TrackStep};
use engine::grid_design::{design_on_grid, GridDesign, GridDesignOptions};
use engine::planar::{planarize_with_border, Segment, SegmentAssignment};
use engine::validate::{validate_crease_pattern, StageStatus, ValidationConfig};

type P = (f64, f64);

/// Un papel rectangular con sus pliegues.
#[derive(Clone)]
struct Sheet {
    size: P,
    lines: Vec<Segment>,
}

fn opposite(a: SegmentAssignment) -> SegmentAssignment {
    match a {
        SegmentAssignment::Mountain => SegmentAssignment::Valley,
        SegmentAssignment::Valley => SegmentAssignment::Mountain,
        other => other,
    }
}

impl Sheet {
    /// El patrón en MEDIAS unidades de rejilla: sus vértices caen en enteros, sin redondeos.
    fn new(design: &GridDesign) -> Sheet {
        let side = f64::from(design.folding.side);
        let far = design.pattern.vertices.iter().map(|v| v.position.x).fold(0.0, f64::max);
        let at = |v: usize| {
            let p = design.pattern.vertices[v].position;
            ((p.x / far * side).round(), (p.y / far * side).round())
        };
        let line = |c: &engine::cp::Crease| match c.assignment {
            CreaseAssignment::Mountain => Some(Segment::mountain(at(c.v0), at(c.v1))),
            CreaseAssignment::Valley => Some(Segment::valley(at(c.v0), at(c.v1))),
            _ => None,
        };
        let lines = design.pattern.creases.iter().filter_map(line).collect();
        Sheet { size: (side, side), lines }
    }

    fn pattern(&self) -> CreasePattern {
        let (w, h) = self.size;
        planarize_with_border(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)], &self.lines).unwrap()
    }

    /// ¿Queda del revés el papel en `p`, una vez plegado? La paridad de los pliegues que se cruzan
    /// desde una esquina: en un plegado plano no depende del camino.
    fn flipped(&self, p: P) -> bool {
        let o = (1.234_567e-4 * self.size.0, 0.765_432e-4 * self.size.1);
        let side = |a: P, b: P, c: P| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0) > 0.0;
        let crosses = |s: &&Segment| {
            side(o, p, s.p1) != side(o, p, s.p2) && side(s.p1, s.p2, o) != side(s.p1, s.p2, p)
        };
        self.lines.iter().filter(crosses).count() % 2 == 1
    }

    /// Un pliegue que atraviesa todas las capas: el segmento `a`-`b` del papel, partido donde lo
    /// cruzan los pliegues que ya hay, valle en el papel del derecho y monte en el del revés.
    fn through(&self, a: P, b: P, up: bool) -> Vec<Segment> {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let mut cuts = vec![0.0, 1.0];
        for s in &self.lines {
            let side = |p: P| dx * (p.1 - a.1) - dy * (p.0 - a.0);
            let (u, v) = (side(s.p1), side(s.p2));
            if (u > 0.0) != (v > 0.0) {
                let k = u / (u - v);
                let at = (s.p1.0 + k * (s.p2.0 - s.p1.0), s.p1.1 + k * (s.p2.1 - s.p1.1));
                let t = ((at.0 - a.0) * dx + (at.1 - a.1) * dy) / (dx * dx + dy * dy);
                if t > 1e-9 && t < 1.0 - 1e-9 {
                    cuts.push(t);
                }
            }
        }
        cuts.sort_by(f64::total_cmp);
        cuts.dedup_by(|x, y| (*x - *y).abs() < 1e-9);
        let at = |t: f64| (a.0 + t * dx, a.1 + t * dy);
        let piece = |w: &[f64]| {
            let make = if self.flipped(at((w[0] + w[1]) / 2.0)) == up {
                Segment::mountain
            } else {
                Segment::valley
            };
            make(at(w[0]), at(w[1]))
        };
        cuts.windows(2).map(piece).collect()
    }

    /// DESPUÉS de plegar: `rings` pliegues dobles que cruzan la aleta entera. `gap` es lo que se ve
    /// entre dos y `depth` lo que esconde cada uno, dos veces.
    fn segmented(&self, all: &[Tip], k: usize, rings: usize, gap: f64, depth: f64) -> Sheet {
        let mut out = self.clone();
        for ring in 0..rings {
            // Nunca a una altura entera: ahí puede haber ya un pliegue, donde el papel da la vuelta.
            let near = gap + 1.0 / 64.0 + ring as f64 * (gap + 2.0 * depth);
            for (r, up) in [(near, false), (near + depth, true)] {
                for (a, b) in contour(all, k, r, self.size.0) {
                    out.lines.extend(self.through(a, b, up));
                }
            }
        }
        out
    }

    fn turned(&self) -> Sheet {
        let t = |p: P| (p.1, p.0);
        let line = |s: &Segment| Segment { p1: t(s.p1), p2: t(s.p2), assignment: s.assignment };
        Sheet { size: t(self.size), lines: self.lines.iter().map(line).collect() }
    }

    /// ANTES de plegar: el papel llega con un doblez horizontal que esconde `2·depth` a la altura
    /// `y0`, de lado a lado, y se pliega como si fuera más grueso.
    fn pre_pleated(&self, y0: f64, depth: f64) -> Sheet {
        let (w, h) = self.size;
        let top = y0 + depth;
        let clip = |s: &Segment, lo: f64, hi: f64| {
            let (a, b) = if s.p1.1 <= s.p2.1 { (s.p1, s.p2) } else { (s.p2, s.p1) };
            let at = |y: f64| (a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0), y);
            if a.1 >= hi || b.1 <= lo {
                return None;
            }
            Some((if a.1 < lo { at(lo) } else { a }, if b.1 > hi { at(hi) } else { b }))
        };
        let mut lines = Vec::new();
        for s in &self.lines {
            let same = |(p1, p2)| Segment { p1, p2, assignment: s.assignment };
            lines.extend(clip(s, -1.0, top).map(same));
            let back = |p: P| (p.0, 2.0 * top - p.1);
            lines.extend(clip(s, y0, top).map(|(a, b)| Segment {
                p1: back(a),
                p2: back(b),
                assignment: opposite(s.assignment),
            }));
            let up = |p: P| (p.0, p.1 + 2.0 * depth);
            lines.extend(clip(s, y0, h + 1.0).map(|(a, b)| same((up(a), up(b)))));
        }
        // Es un doblez del papel, anterior a todo: el mismo monte y el mismo valle de lado a lado.
        lines.push(Segment::mountain((0.0, top), (w, top)));
        lines.push(Segment::valley((0.0, top + depth), (w, top + depth)));
        Sheet { size: (w, h + 2.0 * depth), lines }
    }
}

/// Una punta: dónde está, a qué distancia de la raíz y cuánto mide su aleta, en medias unidades.
#[derive(Clone, Copy)]
struct Tip {
    at: P,
    depth: f64,
    length: f64,
}

fn tips(design: &GridDesign) -> Vec<Tip> {
    let (tree, side) = (&design.tree, f64::from(design.folding.side));
    let far = design.pattern.vertices.iter().map(|v| v.position.x).fold(0.0, f64::max);
    let tip = |&(n, p): &(usize, _)| {
        let p: nalgebra::Point2<f64> = p;
        let joins = if n == tree.root() { tree.children()[n][0] } else { tree.parent[n] };
        Tip {
            at: ((p.x / far * side).round(), (p.y / far * side).round()),
            depth: 2.0 * f64::from(tree.depth[n]),
            length: 2.0 * f64::from((tree.depth[n] - tree.depth[joins]).abs()),
        }
    };
    design.tips.iter().map(tip).collect()
}

/// Los puntos del papel a distancia `r` de la punta `k`, medida en la figura plegada. Para casi
/// todas es un cuadrado; para la raíz, el contorno de lo que dejan los cuadrados de las demás.
fn contour(all: &[Tip], k: usize, r: f64, side: f64) -> Vec<(P, P)> {
    let root = all[k].depth == 0.0;
    let height = if root { r } else { all[k].depth - r };
    let g = |t: &Tip, p: P| t.depth - (p.0 - t.at.0).abs().max((p.1 - t.at.1).abs());
    let mut out = Vec::new();
    for (i, t) in all.iter().enumerate() {
        let d = t.depth - height;
        if d <= 0.0 || (!root && i != k) {
            continue;
        }
        let mut marks: Vec<f64> = vec![0.0, side];
        for o in all.iter().filter(|o| o.depth > height) {
            for c in [o.at.0, o.at.1] {
                marks.extend([c - (o.depth - height), c + (o.depth - height)]);
            }
        }
        marks.retain(|m| (0.0..=side).contains(m));
        marks.sort_by(f64::total_cmp);
        marks.dedup();
        for (fixed, vertical) in
            [(t.at.0 - d, true), (t.at.0 + d, true), (t.at.1 - d, false), (t.at.1 + d, false)]
        {
            if fixed <= 0.0 || fixed >= side {
                continue;
            }
            let at = |v: f64| if vertical { (fixed, v) } else { (v, fixed) };
            for w in marks.windows(2) {
                let mid = at((w[0] + w[1]) / 2.0);
                let on = g(t, mid) == height;
                let hidden = all.iter().any(|o| g(o, mid) > height);
                let repeated = all[..i].iter().any(|o| g(o, mid) == height);
                if on && !hidden && (!root || !repeated) {
                    out.push((at(w[0]), at(w[1])));
                }
            }
        }
    }
    out
}

fn designed(sketch: &TreeSketch) -> GridDesign {
    let tree = sketch.to_tree().unwrap();
    design_on_grid(&tree, 1.0, &GridDesignOptions::default(), &mut || true).unwrap()
}

/// ¿Pliega? Primero cada vértice y después la figura entera, con sus montes y valles.
fn verdict(sheet: &Sheet) -> String {
    let cp = sheet.pattern();
    let report = validate_crease_pattern(&cp, &ValidationConfig::default());
    let local = match report.local_flat_foldability {
        StageStatus::Passed => "bien".to_string(),
        other => format!(
            "{other:?}, Kawasaki {:?} {:?}, Maekawa {:?}",
            report.kawasaki,
            report.kawasaki_violations.first(),
            report.maekawa_violations.first()
        ),
    };
    let start = Instant::now();
    let mut job = match FlatLayerJob::new(&cp, LayerParams::default()) {
        Ok(job) => job,
        Err(e) => {
            return format!("vértices {local}; sin estado plano {e:?}").chars().take(260).collect()
        }
    };
    while job.step(200) != JobStatus::Done {
        if start.elapsed() > Duration::from_secs(8) {
            return format!(
                "vértices {local}; figura SIN DECIDIR en 8 s; {} pliegues",
                cp.creases.len()
            );
        }
    }
    let whole = match job.result() {
        Some(Ok(FlatLayers::Solved(_))) => "PLIEGA".to_string(),
        Some(Ok(FlatLayers::Unsatisfiable(_))) => "NO PLIEGA".to_string(),
        Some(Ok(FlatLayers::TooHard { .. })) => "demasiado difícil".to_string(),
        Some(Err(e)) => format!("error {e:?}").chars().take(160).collect(),
        None => "sin resultado".to_string(),
    };
    let ms = start.elapsed().as_millis();
    format!("vértices {local}; figura {whole} ({ms} ms); {} pliegues", cp.creases.len())
}

fn dog(tail: f64) -> TreeSketch {
    let part = |name: &str, from: &str, length, pair| Part {
        name: name.into(),
        from: Some(from.into()),
        length,
        pair,
    };
    sketch_from_parts(&[
        part("head", "body", 2.0, false),
        part("leg", "body", 2.0, true),
        part("hips", "body", 3.0, false),
        part("tail", "hips", tail, false),
        part("hind leg", "hips", 2.0, true),
    ])
    .unwrap()
}

/// Cada caso en su hilo; se escriben en orden.
fn in_parallel(
    cases: &[(String, TreeSketch)],
    measure: impl Fn(&str, &TreeSketch) -> String + Sync,
) {
    std::thread::scope(|scope| {
        let measure = &measure;
        let start = |(name, sketch): &'_ (String, TreeSketch)| (name.clone(), sketch.clone());
        let all: Vec<_> = cases
            .iter()
            .map(start)
            .map(|(name, sketch)| scope.spawn(move || measure(&name, &sketch)))
            .collect();
        for one in all {
            println!("{}", one.join().unwrap());
        }
    });
}

/// De cada aleta, cuántas capas tiene, si están juntas en el montón y de cuántas caras se compone lo
/// que se ve por delante y por detrás.
fn outside(design: &GridDesign) -> String {
    let (folding, tree) = (&design.folding, &design.tree);
    let owner_of_face: Vec<u32> = {
        let mut owner = vec![0; folding.flipped.len()];
        for (t, &face) in folding.face_of.iter().enumerate() {
            owner[face as usize] = folding.owner_of[t];
        }
        owner
    };
    let mut out = String::new();
    for (k, (tip, _)) in design.tips.iter().enumerate() {
        if *tip == tree.root() {
            continue;
        }
        let joint = 2 * tree.depth[tree.parent[*tip]];
        let (mut most, mut together) = (0, true);
        let (mut front, mut back) = (Vec::new(), Vec::new());
        for (cell, stack) in design.layers.stacks.iter().enumerate() {
            let height = engine::grid_design::folding::cell_height(cell as u32, folding.side);
            let own: Vec<usize> = (0..stack.len())
                .filter(|&i| owner_of_face[stack[i] as usize] == k as u32)
                .collect();
            if height < joint || own.is_empty() {
                continue;
            }
            most = most.max(own.len());
            together &= own.windows(2).all(|w| w[1] == w[0] + 1);
            front.push(stack[own[own.len() - 1]]);
            back.push(stack[own[0]]);
        }
        for side in [&mut front, &mut back] {
            side.sort_unstable();
            side.dedup();
        }
        let length = tree.depth[*tip] - joint / 2;
        out += &format!(
            "\n  {length} u de largo × 0,5 de ancho: {most} capas, juntas {together}; caras a la vista {} y {}",
            front.len(),
            back.len()
        );
    }
    out
}

/// Cómo queda la barra 3D del editor.
fn bar(sheet: &Sheet) -> String {
    let start = Instant::now();
    let late = || start.elapsed() > Duration::from_secs(60);
    let mut job = FinalFigureJob::new(&sheet.pattern(), FinalFigureParams::default());
    while let FinalStatus::Running { .. } = job.step(200) {
        if late() {
            return "sin figura en 60 s".to_string();
        }
    }
    let convex = job.convex_input().cloned();
    let (Some(FinalFigureOutcome::Figure(figure)), Some(convex)) = (job.into_outcome(), convex)
    else {
        return "sin figura".to_string();
    };
    let params = FoldTrackParams { staged: StageMode::Always, ..FoldTrackParams::default() };
    let mut job = FoldTrackJob::with_layers(&convex, &figure, params).with_threads(2);
    while let TrackStep::Running { .. } = job.step(8) {
        if late() {
            return format!("SIN ACABAR en 60 s; etapas {:?}", job.stage_progress());
        }
    }
    let Some(track) = job.into_outcome() else { return "sin pista".to_string() };
    let m = &track.metrics;
    format!(
        "{:?} en {:.0} s; {} etapas, {} aproximadas; estirado {:.2} %; {} fotogramas con traspaso",
        track.status,
        start.elapsed().as_secs_f64(),
        m.stages,
        m.approximate.len(),
        100.0 * m.strain_p99_max,
        m.pen_frames
    )
}

fn main() {
    let mut cases = vec![("perro".to_string(), dog(3.0))];
    cases.extend(TreeTemplate::ALL.map(|t| (t.label(), t.build())));
    let only = std::env::args().nth(1).unwrap_or_default();
    let wanted = |part: &str| only.is_empty() || only == part;
    if wanted("despues") {
        println!("# Después de plegar: anillos en cada aleta\n");
        in_parallel(&cases, |name, sketch| {
            let made = designed(sketch);
            let (sheet, all) = (Sheet::new(&made), tips(&made));
            let mut out =
                format!("{name}: rejilla {}, sin textura: {}", made.grid, verdict(&sheet));
            for (k, flap) in all.iter().enumerate() {
                // Tres anillos que ocupan la aleta: se ven 4/16 de ella y se esconden 6/16.
                let part = flap.length / 16.0;
                let t = verdict(&sheet.segmented(&all, k, 3, part, part));
                let name = sketch.handle(made.tips[k].0);
                out += &format!("\n  {name} ({:.0} u): {t}", flap.length / 2.0);
            }
            out
        });
    }
    if wanted("antes") {
        println!("\n# Antes de plegar: dobleces de lado a lado\n");
        in_parallel(&cases[..4], |name, sketch| {
            let mut rows = Sheet::new(&designed(sketch));
            for k in 0..3 {
                rows = rows.pre_pleated(2.3125 + 0.625 * f64::from(k), 0.125);
            }
            let mut both = rows.turned();
            for k in 0..2 {
                both = both.pre_pleated(2.1875 + 0.4375 * f64::from(k), 0.0625);
            }
            format!("{name}: 3 filas: {}\n  y 2 columnas: {}", verdict(&rows), verdict(&both))
        });
    }
    if wanted("papel") {
        println!("\n# Papel que cuesta alargar la cola del perro (3 unidades a la vista)\n");
        let head = |tail: f64| {
            let made = tree_pattern(&dog(tail), 1.0).unwrap();
            let flaps = made.document.flaps();
            let head = flaps.iter().find(|f| f.name == "head").unwrap().length;
            (made.grid, head, made.length_error)
        };
        let (_, before, _) = head(3.0);
        for hidden in [0.0, 1.0, 2.0, 3.0, 4.0, 6.0] {
            let (grid, now, error) = head(3.0 + hidden);
            println!(
                "  {hidden} escondidas: rejilla {grid}; el resto de la figura al {:.0} % ({:.0} % de error)",
                100.0 * now / before,
                100.0 * error
            );
        }
    }
    if wanted("vista") {
        println!("\n# Lo que se ve de cada aleta: caras de fuera de su paquete de capas\n");
        for (name, sketch) in &cases[..4] {
            println!("{name}: {}", outside(&designed(sketch)));
        }
    }
    if wanted("3d") {
        println!("\n# La barra 3D, con un minuto por caso\n");
        std::thread::scope(|scope| {
            for (name, sketch, k) in
                [("perro", dog(3.0), 3), ("estrella", TreeTemplate::Star(5).build(), 3)]
            {
                for rings in [0, 1, 3] {
                    let sketch = sketch.clone();
                    scope.spawn(move || {
                        let made = designed(&sketch);
                        let all = tips(&made);
                        let part = all[k].length / 16.0;
                        let sheet = Sheet::new(&made).segmented(&all, k, rings, part, part);
                        println!("{name}, {rings} anillos: {}", bar(&sheet));
                    });
                }
            }
        });
    }
}
