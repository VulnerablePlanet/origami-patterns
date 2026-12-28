//! Estudio: zonas ANCHAS en el generador de rejilla, para una espalda con escamas. No lo usa la
//! aplicación; sus cifras están en `docs/estudio-zonas-anchas.md`.
//!
//! La idea: con las puntas del tronco sobre el eje del papel, el eje se pliega como una recta en el
//! BORDE de la tira. Se puede cortar por ahí, intercalar una franja lisa y abrir las dos mitades a sus
//! lados: la franja es la espalda y las patas salen de sus bordes. En el papel cuadrado, la franja
//! ocupa lo que las puntas dejen libre a los lados.
//!
//! `cargo run -p editor-core --example wide_study [ancho|escamas|3d|motor]`

use std::time::{Duration, Instant};

use engine::cp::CreasePattern;
use engine::flat_figure::job::{
    FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus,
};
use engine::flat_fold::local_flat_foldability_check;
use engine::flat_layers::job::{FlatLayerJob, FlatLayers, JobStatus, LayerParams};
use engine::fold_track::{FoldTrackJob, FoldTrackParams, StageMode, TrackStep};
use engine::grid_design::folding::UnitCrease;
use engine::grid_design::layers::solve;
use engine::grid_design::{
    design_on_grid, Folding, GridDesignError, GridDesignOptions, GridDesigner, GridTree, Placement,
};
use engine::planar::{planarize_with_border, PlanarError, Segment, SegmentAssignment};
use engine::tree::{Tree, TreeEdge};

/// Un árbol simétrico: huesos `(a, b, longitud)`; de cada pareja, el nodo izquierdo y el derecho.
struct Figure {
    name: &'static str,
    bones: Vec<(usize, usize, i32)>,
    pairs: Vec<(usize, usize)>,
    /// Huesos del tronco que llevan escamas: `(hueso, filas, unidades escondidas)`.
    rows: Vec<(usize, u32, i32)>,
}

impl Figure {
    /// Con el papel que esconden las filas ya sumado a sus huesos.
    fn tree(&self, rows: bool) -> Tree {
        let hidden = |k: usize| {
            let of = self.rows.iter().filter(|r| rows && r.0 == k);
            of.map(|r| r.2).sum::<i32>()
        };
        let edge = |(k, &(a, b, l)): (usize, &(usize, usize, i32))| {
            TreeEdge::new(a, b, f64::from(l + hidden(k)))
        };
        let edges: Vec<_> = self.bones.iter().enumerate().map(edge).collect();
        Tree::new(edges.len() + 1, &edges).unwrap()
    }
}

fn figures() -> Vec<Figure> {
    vec![
        // 0 hombros, 1 cabeza, 2-3 patas, 4 cadera, 5 cola, 6-7 patas de atrás.
        Figure {
            name: "tortuga",
            bones: vec![
                (0, 1, 1),
                (0, 2, 1),
                (0, 3, 1),
                (0, 4, 2),
                (4, 5, 1),
                (4, 6, 1),
                (4, 7, 1),
            ],
            pairs: vec![(2, 3), (6, 7)],
            rows: vec![(3, 3, 1)],
        },
        Figure {
            name: "pangolin",
            bones: vec![
                (0, 1, 2),
                (0, 2, 1),
                (0, 3, 1),
                (0, 4, 4),
                (4, 5, 4),
                (4, 6, 1),
                (4, 7, 1),
            ],
            pairs: vec![(2, 3), (6, 7)],
            rows: vec![(3, 4, 2), (4, 4, 2)],
        },
        Figure {
            name: "perro",
            bones: vec![
                (0, 1, 2),
                (0, 2, 2),
                (0, 3, 2),
                (0, 4, 3),
                (4, 5, 3),
                (4, 6, 2),
                (4, 7, 2),
            ],
            pairs: vec![(2, 3), (6, 7)],
            rows: vec![(3, 3, 1)],
        },
        // Además, 8 pecho y dos patas en medio.
        Figure {
            name: "escarabajo",
            bones: vec![
                (0, 1, 1),
                (0, 2, 2),
                (0, 3, 2),
                (0, 8, 1),
                (8, 9, 2),
                (8, 10, 2),
                (8, 4, 1),
                (4, 5, 2),
                (4, 6, 2),
                (4, 7, 2),
            ],
            pairs: vec![(2, 3), (6, 7), (9, 10)],
            rows: vec![(7, 3, 1)],
        },
    ]
}

/// Coloca las puntas a `margin` unidades o más de los lados, con el tronco en el eje del papel y sin
/// que ninguna otra punta gane al tronco en él.
fn place(
    tree: &GridTree,
    pairs: &[(usize, usize)],
    grid: i32,
    margin: i32,
    accept: &mut dyn FnMut(&Placement) -> bool,
) -> Option<Placement> {
    let twin = |n: usize| {
        let of = |&(a, b): &(usize, usize)| (a == n).then_some(b).or((b == n).then_some(a));
        pairs.iter().find_map(of).unwrap_or(n)
    };
    // El tronco primero: es lo que decide la altura del eje.
    let mut order: Vec<usize> = (0..tree.leaves.len()).collect();
    order.retain(|&i| tree.leaves[i] <= twin(tree.leaves[i]));
    order.sort_by_key(|&i| (twin(tree.leaves[i]) != tree.leaves[i], -tree.depth[tree.leaves[i]]));
    let mut at: Vec<Option<[i32; 2]>> = vec![None; tree.leaves.len()];
    let index = |n: usize| tree.leaves.iter().position(|&l| l == n).unwrap();
    let twins: Vec<usize> = tree.leaves.iter().map(|&l| index(twin(l))).collect();

    fn go(
        tree: &GridTree,
        twins: &[usize],
        order: &[usize],
        (grid, margin): (i32, i32),
        at: &mut Vec<Option<[i32; 2]>>,
        budget: &mut u32,
        accept: &mut dyn FnMut(&Placement) -> bool,
    ) -> bool {
        let Some((&i, rest)) = order.split_first() else {
            let tips = at.iter().copied().flatten().collect();
            return straight(tree, at, grid) && accept(&Placement { grid, tips });
        };
        let mid = grid / 2;
        let xs = if twins[i] == i { mid..=mid } else { margin..=mid };
        for x in xs {
            for y in 0..=grid {
                if *budget == 0 {
                    return false;
                }
                *budget -= 1;
                let (p, q) = ([x, y], [grid - x, y]);
                let far = |p: [i32; 2], k: usize, j: usize, o: [i32; 2]| {
                    (p[0] - o[0]).abs().max((p[1] - o[1]).abs()) >= tree.between[k][j]
                };
                let clear = at.iter().enumerate().all(|(j, o)| o.is_none_or(|o| far(p, i, j, o)));
                if !clear || (twins[i] != i && !far(p, i, twins[i], q)) {
                    continue;
                }
                (at[i], at[twins[i]]) = (Some(p), Some(q));
                if go(tree, twins, rest, (grid, margin), at, budget, accept) {
                    return true;
                }
                (at[i], at[twins[i]]) = (None, None);
            }
        }
        false
    }
    let mut budget = 3_000_000;
    go(tree, &twins, &order, (grid, margin), &mut at, &mut budget, accept)
        .then(|| Placement { grid, tips: at.into_iter().flatten().collect() })
}

/// ¿Se pliega el eje como una recta? En cada tramo tiene que mandar una punta por su distancia a lo
/// largo del eje.
fn straight(tree: &GridTree, at: &[Option<[i32; 2]>], grid: i32) -> bool {
    // En cuartos de unidad: el centro de cada medio tramo.
    (0..2 * grid).all(|k| {
        let y = 2 * k + 1;
        let of = |(p, &l): (&Option<[i32; 2]>, &usize)| {
            let p = p.unwrap();
            let (dx, dy) = ((4 * p[0] - 2 * grid).abs(), (4 * p[1] - y).abs());
            (4 * tree.depth[l] - dx.max(dy), dy > dx)
        };
        at.iter().zip(&tree.leaves).map(of).max().is_some_and(|best| best.1)
    })
}

/// La figura con su franja, en medias unidades de rejilla.
struct Wide {
    side: f64,
    lines: Vec<Segment>,
    /// Capas de una mitad en su montón más grueso.
    layers: usize,
    /// Dobleces que cruzan la franja: con uno, en la raíz, al abrirla tiene una sola capa.
    across: usize,
}

fn opposite(a: SegmentAssignment) -> SegmentAssignment {
    match a {
        SegmentAssignment::Mountain => SegmentAssignment::Valley,
        SegmentAssignment::Valley => SegmentAssignment::Mountain,
        other => other,
    }
}

/// ¿Queda el triángulo `t` entre el recorte y el eje?
fn kept(side: i32, cut: i32, t: usize) -> bool {
    (cut..side / 2).contains(&((t / 2) as i32 % side))
}

/// La mitad izquierda del papel desde el recorte, abierta por el eje. Donde estaba el pliegue del eje,
/// el papel sigue recto hacia la franja: por ahí no puede pasar otro doblez.
fn left_half(all: &Folding, cut: i32) -> Folding {
    let side = all.side;
    let mine: Vec<usize> = (0..all.face_of.len()).filter(|&t| kept(side, cut, t)).collect();
    let mut number = vec![u32::MAX; all.flipped.len()];
    let (mut face_of, mut flipped) = (Vec::new(), Vec::new());
    for &t in &mine {
        let face = all.face_of[t] as usize;
        if number[face] == u32::MAX {
            number[face] = flipped.len() as u32;
            flipped.push(all.flipped[face]);
        }
        face_of.push(number[face]);
    }
    let (mut creases, mut flats) = (Vec::new(), Vec::new());
    // Los lados de celda en el mismo orden que `Folding::new`: unos son pliegues y otros, lisos.
    let mut next_flat = all.flats.iter();
    let mut next_crease = all.creases.iter().peekable();
    let id = |cx: i32, cy: i32, which: usize| (2 * (cy * side + cx)) as usize + which;
    for cy in 0..side {
        for cx in 0..side {
            let main = (cx + cy) % 2 == 0;
            let mut edges = vec![(
                [id(cx, cy, 0), id(cx, cy, 1)],
                if main { [[cx, cy], [cx + 1, cy + 1]] } else { [[cx + 1, cy], [cx, cy + 1]] },
            )];
            if cx + 1 < side {
                let ends = [[cx + 1, cy], [cx + 1, cy + 1]];
                let which = usize::from(!main);
                edges.push(([id(cx, cy, which), id(cx + 1, cy, which)], ends));
            }
            if cy + 1 < side {
                let ends = [[cx, cy + 1], [cx + 1, cy + 1]];
                edges.push(([id(cx, cy, 1), id(cx, cy + 1, 0)], ends));
            }
            for (sides, ends) in edges {
                let inside = sides.map(|t| kept(side, cut, t));
                let new = |f: u32| number[f as usize];
                if let Some(c) = next_crease.next_if(|c| c.ends == ends) {
                    match inside {
                        [true, true] => {
                            creases.push(UnitCrease { faces: c.faces.map(new), ..*c });
                        }
                        // El eje, no el recorte: allí se acaba el papel.
                        [true, false] => flats.push((new(c.faces[0]), c.folded)),
                        _ => {}
                    }
                } else if let Some(&(face, at)) = next_flat.next() {
                    if inside == [true, true] {
                        flats.push((new(face), at));
                    }
                }
            }
        }
    }
    Folding {
        side,
        columns: cut..side / 2,
        face_of,
        owner_of: mine.iter().map(|&t| all.owner_of[t]).collect(),
        cell_of: mine.iter().map(|&t| all.cell_of[t]).collect(),
        flipped,
        creases,
        flats,
    }
}

/// `columns` dobleces verticales en la franja, que esconden entre todos la mitad de ella.
fn widen(
    figure: &Figure,
    tree: &GridTree,
    placement: &Placement,
    margin: i32,
    columns: u32,
    rows: bool,
) -> Result<Wide, String> {
    let folding = left_half(&Folding::new(tree, placement)?, 2 * margin);
    let (layers, _) = solve(tree, &folding, None, 200_000, &mut || true)
        .map_err(|e| format!("sin orden de capas: {:?}", e.0))?;
    let mut lines = folding.strokes(Some(&layers));
    if rows {
        for &(bone, count, hidden) in &figure.rows {
            let (a, b, _) = figure.bones[bone];
            let new = contours(tree, placement, &folding, (a, b), count, hidden, margin);
            lines = split_at(lines, &new);
            lines.extend(new);
        }
    }
    let side = f64::from(folding.side);
    let (axis, cut) = (side / 2.0, 2.0 * f64::from(margin));
    let mut out = Vec::new();
    // Los pliegues que llegan al eje cruzan la franja rectos.
    let mut crossing: Vec<(f64, SegmentAssignment)> = Vec::new();
    for s in &lines {
        let (l, r) = if s.p1.0 <= s.p2.0 { (s.p1, s.p2) } else { (s.p2, s.p1) };
        if l.0 >= axis || r.0 <= cut {
            continue;
        }
        let slope = (r.1 - l.1) / (r.0 - l.0).max(1e-300);
        let to = |x: f64| (x, l.1 + slope * (x - l.0));
        let (l, r) = (if l.0 < cut { to(cut) } else { l }, if r.0 > axis { to(axis) } else { r });
        if r.0 == axis && r.1 > 0.0 && r.1 < side && cut > 0.0 {
            crossing.push((r.1, s.assignment));
        }
        // La mitad izquierda se pega al borde del papel y la derecha es su reflejo.
        let (p, q) = ((l.0 - cut, l.1), (r.0 - cut, r.1));
        let mirror = |p: (f64, f64)| (side - p.0, p.1);
        out.push(Segment { p1: p, p2: q, assignment: s.assignment });
        out.push(Segment { p1: mirror(p), p2: mirror(q), assignment: s.assignment });
    }
    let (from, width) = (axis - cut, 2.0 * cut);
    let mut stops = vec![from];
    let step = width / f64::from(4 * columns.max(1));
    for k in 0..columns {
        // Visto, doblado, doblado, visto.
        let x = from + step * f64::from(4 * k + 1);
        out.push(Segment::mountain((x, 0.0), (x, side)));
        out.push(Segment::valley((x + step, 0.0), (x + step, side)));
        stops.extend([x, x + step]);
    }
    stops.push(from + width);
    crossing.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut across = 0;
    for at in crossing.chunk_by(|a, b| a.0 == b.0) {
        across += 1;
        // Por el eje llegan tres: el horizontal y dos diagonales. El cuarto lo dice Maekawa.
        let sum: i32 =
            at.iter().map(|c| if c.1 == SegmentAssignment::Mountain { 1 } else { -1 }).sum();
        let mountain = match sum {
            1 | -3 => true,
            -1 | 3 => false,
            _ => return Err(format!("al eje llegan {} pliegues que suman {sum}", at.len())),
        };
        let y = at[0].0;
        let assignment =
            if mountain { SegmentAssignment::Mountain } else { SegmentAssignment::Valley };
        for (k, w) in stops.windows(2).enumerate() {
            let a = if k % 2 == 1 { opposite(assignment) } else { assignment };
            out.push(Segment { p1: (w[0], y), p2: (w[1], y), assignment: a });
        }
    }
    let layers = layers.stacks.iter().map(Vec::len).max().unwrap_or(0);
    Ok(Wide { side, lines: out, layers, across })
}

/// Los pliegues de la rejilla, partidos en el punto EXACTO donde les llega una fila: si no, el mismo
/// punto sale en dos sitios por redondeo.
fn split_at(lines: Vec<Segment>, rows: &[Segment]) -> Vec<Segment> {
    let ends: Vec<_> = rows.iter().flat_map(|r| [r.p1, r.p2]).collect();
    let split = |s: Segment| {
        let (d, at) = ((s.p2.0 - s.p1.0, s.p2.1 - s.p1.1), s.p1);
        let along = |p: &(f64, f64)| (p.0 - at.0) * d.0 + (p.1 - at.1) * d.1;
        let on = |p: &&(f64, f64)| {
            (p.0 - at.0) * d.1 == (p.1 - at.1) * d.0
                && along(p) > 0.0
                && along(p) < d.0 * d.0 + d.1 * d.1
        };
        let mut stops: Vec<_> = ends.iter().filter(on).copied().chain([s.p1, s.p2]).collect();
        stops.sort_by(|p, q| along(p).total_cmp(&along(q)));
        stops.dedup();
        stops.windows(2).map(|w| Segment { p1: w[0], p2: w[1], ..s }).collect::<Vec<_>>()
    };
    lines.into_iter().flat_map(split).collect()
}

/// Las filas: los mismos anillos de `engine::grid_design::rings`, en segmentos sueltos.
fn contours(
    tree: &GridTree,
    placement: &Placement,
    folding: &Folding,
    (a, b): (usize, usize),
    count: u32,
    hidden: i32,
    margin: i32,
) -> Vec<Segment> {
    let end = if tree.parent[a] == b { a } else { b };
    let (top, low) = (tree.depth[end], tree.depth[tree.parent[end]]);
    let beyond = |leaf: usize| {
        let mut n = leaf;
        while n != end && n != tree.root() {
            n = tree.parent[n];
        }
        n == end
    };
    let g = |p: [i32; 2]| {
        let of = |(t, &l): (&[i32; 2], &usize)| {
            2 * tree.depth[l] - (p[0] - 2 * t[0]).abs().max((p[1] - 2 * t[1]).abs())
        };
        f64::from(placement.tips.iter().zip(&tree.leaves).map(of).max().unwrap())
    };
    let gap = 2.0 * f64::from(top - low - hidden) / f64::from(count + 1);
    let depth = f64::from(hidden) / f64::from(count);
    // Lejos de las alturas enteras, donde puede haber ya un pliegue; en dieciseisavos.
    let place = |r: f64| r.floor() + ((r.fract() * 16.0).round() / 16.0).clamp(0.125, 0.875);
    let mut out = Vec::new();
    for k in 0..count {
        let near = gap + f64::from(k) * (gap + 2.0 * depth);
        for (r, up) in [(place(near), false), (place(near + depth), true)] {
            let height = f64::from(2 * top) - r;
            let whole = 0..(2 * folding.side * folding.side) as usize;
            let mine = whole.filter(|&t| kept(folding.side, 2 * margin, t));
            for (t, place) in mine.enumerate() {
                if !beyond(tree.leaves[folding.owner_of[t] as usize]) {
                    continue;
                }
                let at = triangle(folding.side, place).map(|p| (p, g(p)));
                let mut cut = Vec::new();
                for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                    let ((p, hp), (q, hq)) = (at[i], at[j]);
                    if (hp < height) != (hq < height) {
                        let k = (height - hp) / (hq - hp);
                        let mix = |i: usize| f64::from(p[i]) + k * f64::from(q[i] - p[i]);
                        cut.push((mix(0), mix(1)));
                    }
                }
                if let [p, q] = cut[..] {
                    let mountain = folding.flipped[folding.face_of[t] as usize] == up;
                    let make = if mountain { Segment::mountain } else { Segment::valley };
                    out.push(make(p, q));
                }
            }
        }
    }
    out
}

/// Los vértices del triángulo `t`, como en `engine::grid_design::folding`.
fn triangle(side: i32, t: usize) -> [[i32; 2]; 3] {
    let cell = (t / 2) as i32;
    let (cx, cy) = (cell % side, cell / side);
    let [a, b, c, d] = [[cx, cy], [cx + 1, cy], [cx + 1, cy + 1], [cx, cy + 1]];
    match ((cx + cy) % 2 == 0, t % 2) {
        (true, 0) => [a, b, c],
        (true, _) => [a, c, d],
        (false, 0) => [a, b, d],
        (false, _) => [b, c, d],
    }
}

fn pattern(wide: &Wide) -> Result<CreasePattern, PlanarError> {
    let s = wide.side;
    planarize_with_border(&[(0.0, 0.0), (s, 0.0), (s, s), (0.0, s)], &wide.lines)
}

/// Lo que dicen los que no saben nada de esta construcción: cada vértice y la figura entera.
fn verdict(wide: &Wide) -> String {
    let cp = match pattern(wide) {
        Ok(cp) => cp,
        Err(e) => return format!("no se dibuja: {e:?}"),
    };
    let local = match local_flat_foldability_check(&cp, 1e-9) {
        Ok(()) => "vértices bien".to_string(),
        Err(v) => format!("{} VÉRTICES MAL {:?}", v.len(), v[0]),
    };
    let start = Instant::now();
    let mut job = match FlatLayerJob::new(&cp, LayerParams::default()) {
        Ok(job) => job,
        Err(e) => return format!("{local}; sin estado plano {e:?}"),
    };
    while job.step(200) != JobStatus::Done {
        if start.elapsed() > Duration::from_secs(20) {
            return format!("{local}; figura SIN DECIDIR en 20 s");
        }
    }
    let whole = match job.into_result() {
        Some(Ok(FlatLayers::Solved(_))) => "PLIEGA",
        Some(Ok(FlatLayers::Unsatisfiable(_))) => "NO PLIEGA",
        _ => "no se pudo decidir",
    };
    let ms = start.elapsed().as_millis();
    format!("{local}; figura {whole} ({ms} ms); {} pliegues", cp.creases.len())
}

/// La menor rejilla con al menos `margin` unidades libres a cada lado y orden de capas. Se rinde en
/// cada tamaño tras unas cuantas colocaciones, como el generador.
fn smallest(figure: &Figure, tree: &GridTree, margin: i32) -> Option<Placement> {
    let clock = Instant::now();
    (2..=16).take_while(|_| clock.elapsed() < Duration::from_secs(25)).find_map(|half| {
        let mut tried = 0;
        place(tree, &figure.pairs, 2 * half, margin, &mut |p| {
            tried += 1;
            tried <= 150 && widen(figure, tree, p, margin, 0, false).is_ok()
        })
    })
}

fn widths(figure: &Figure) -> String {
    let tree = figure.tree(false);
    let usual = design_on_grid(&tree, 1.0, &GridDesignOptions::default(), &mut || true).unwrap();
    let most = usual.layers.stacks.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = format!("{}: hoy rejilla {}, {most} capas", figure.name, usual.grid);
    let tree = GridTree::new(&tree);
    for margin in 0..=4 {
        let Some(placement) = smallest(figure, &tree, margin) else {
            out += &format!("\n  franja {}: no cabe", 2 * margin);
            continue;
        };
        let (grid, text) = match widen(figure, &tree, &placement, margin, 0, false) {
            Ok(w) => (
                placement.grid,
                format!("{} capas, {} cruzan; {}", w.layers, w.across, verdict(&w)),
            ),
            Err(e) => (placement.grid, e),
        };
        let size = 100.0 * f64::from(usual.grid) / f64::from(grid);
        out += &format!("\n  franja {}: rejilla {grid} ({size:.0} %); {text}", 2 * margin);
    }
    out
}

/// Lo mismo con el generador de la aplicación, que nació de este prototipo.
fn engine(figure: &Figure) -> String {
    let tree = figure.tree(false);
    let mut twins: Vec<usize> = (0..tree.node_count()).collect();
    figure.pairs.iter().for_each(|&(a, b)| twins.swap(a, b));
    let run = |width: Option<f64>| {
        let start = Instant::now();
        let mut job =
            GridDesigner::new(&tree, 1.0, GridDesignOptions::default())?.with_twins(twins.clone());
        if let Some(width) = width {
            job = job.with_body_width(&tree, width)?;
        }
        loop {
            if let Some(done) = job.step(&mut || true) {
                return done.map(|d| (d.grid, d.longer, start.elapsed().as_millis()));
            }
        }
    };
    let mut out = figure.name.to_string();
    for width in [None, Some(1.0), Some(3.0), Some(5.0), Some(7.0)] {
        let text = match run(width) {
            Ok((grid, longer, ms)) => format!("rejilla {grid}, alargadas {longer:?}, {ms} ms"),
            Err(e) => GridDesignError::to_string(&e),
        };
        out += &format!("\n  cuerpo {width:?}: {text}");
    }
    out
}

fn scales(figure: &Figure) -> String {
    let tree = GridTree::new(&figure.tree(true));
    let margin = 2;
    let Some(placement) = smallest(figure, &tree, margin) else {
        return format!("{}: no cabe", figure.name);
    };
    let mut out = format!("{}: franja {}, rejilla {}", figure.name, 2 * margin, placement.grid);
    for (columns, rows) in [(3, false), (0, true), (3, true)] {
        let text = match widen(figure, &tree, &placement, margin, columns, rows) {
            Ok(w) => verdict(&w),
            Err(e) => e,
        };
        out += &format!("\n  {columns} columnas, filas {}: {text}", if rows { "sí" } else { "no" });
    }
    out
}

/// Cómo queda la barra 3D del editor.
fn bar(wide: &Wide) -> String {
    let start = Instant::now();
    let late = || start.elapsed() > Duration::from_secs(100);
    let mut job = FinalFigureJob::new(&pattern(wide).unwrap(), FinalFigureParams::default());
    while let FinalStatus::Running { .. } = job.step(200) {
        if late() {
            return "sin figura en 100 s".to_string();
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
            return format!("SIN ACABAR en 100 s; etapas {:?}", job.stage_progress());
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

fn track(figure: &Figure) -> String {
    let plain = GridTree::new(&figure.tree(false));
    let made = smallest(figure, &plain, 2).map(|p| widen(figure, &plain, &p, 2, 0, false));
    let Some(Ok(wide)) = made else { return format!("{}: no cabe", figure.name) };
    format!("{} con franja 4: {}", figure.name, bar(&wide))
}

type Measure = fn(&Figure) -> String;

fn main() {
    let only = std::env::args().nth(1).unwrap_or_default();
    let all = figures();
    let parts: [(&str, Measure); 4] =
        [("ancho", widths), ("escamas", scales), ("3d", track), ("motor", engine)];
    for (part, measure) in parts {
        if !only.is_empty() && only != part {
            continue;
        }
        println!("\n# {part}\n");
        std::thread::scope(|s| {
            let runs: Vec<_> = all.iter().map(|f| s.spawn(move || measure(f))).collect();
            for run in runs {
                println!("{}", run.join().unwrap_or_else(|_| "se rompió".into()));
            }
        });
    }
}
