//! Doblar una figura plegada: la geometría cierra siempre y el orden de capas es el pedido.

use engine::cp::{CreaseAssignment, CreasePattern};
use engine::flat_layers::job::{FlatLayers, JobStatus, LayerParams};
use engine::mv_assign::{assign_mountain_valley, AssignOutcome, AssignParams};
use engine::planar::{planarize, Segment, SegmentAssignment};
use engine::refold::{cut_at, inside, Folded, Hold, Line, Piece, Refold, RefoldError, Toward, P};

/// Una hoja que se va doblando, sin documento de por medio.
struct Sheet {
    lines: Vec<Segment>,
    hold: Option<Hold>,
    moved: Vec<Vec<P>>,
}

impl Sheet {
    fn new() -> Sheet {
        Sheet { lines: Vec::new(), hold: None, moved: Vec::new() }
    }

    fn cp(&self) -> CreasePattern {
        planarize(1.0, &self.lines).unwrap()
    }

    fn figure(&self) -> Folded {
        Folded::new(&self.cp(), self.hold).unwrap()
    }

    fn fold(&mut self, line: Line, toward: Toward, pick: impl Fn(&Piece) -> bool) {
        let figure = self.figure();
        let line = figure.settle(line);
        let pieces: Vec<Piece> = figure.pieces(&line).into_iter().filter(pick).collect();
        let made = figure.refold(&line, &pieces, toward).unwrap();
        assert!(made.change.is_empty(), "este banco no cambia pliegues que ya estaban");
        self.draw(&made);
        (self.hold, self.moved) = (Some(made.hold), made.moved);
    }

    /// Los pliegues nuevos, partiendo los que ya estaban donde acaban.
    fn draw(&mut self, made: &Refold) {
        let ends: Vec<P> = made.add.iter().flat_map(|l| [l.0, l.1]).collect();
        let old = std::mem::take(&mut self.lines);
        for line in old {
            let chain = cut_at(line.p1.into(), line.p2.into(), &ends, 1e-10);
            let part = |w: &[P]| Segment { p1: w[0].into(), p2: w[1].into(), ..line };
            self.lines.extend(chain.windows(2).map(part));
        }
        self.lines.extend(made.add.iter().map(|&(a, b, kind)| Segment {
            p1: a.into(),
            p2: b.into(),
            assignment: match kind {
                CreaseAssignment::Valley => SegmentAssignment::Valley,
                _ => SegmentAssignment::Mountain,
            },
        }));
    }

    /// Las capas en un punto de la figura, de delante atrás: `true` si enseña el dorso.
    fn stack(&self, p: P) -> Vec<bool> {
        let figure = self.figure();
        let mut job = figure.layers(LayerParams::default());
        while job.step(u64::MAX) != JobStatus::Done {}
        let Some(Ok(FlatLayers::Solved(done))) = job.into_result() else { panic!("no pliega") };
        let graph = done.graph();
        let cell = graph.cells_points.iter().position(|cell| {
            let poly: Vec<P> = cell.iter().map(|&i| graph.points[i]).collect();
            inside(&poly, p, -1e-9)
        });
        let Some(cell) = cell else { return Vec::new() };
        done.state.stacks[cell].iter().map(|&f| figure.shows_back(f as usize)).collect()
    }
}

fn vertical(x: f64, toward: f64) -> Line {
    Line::through([x, 0.0], [x, 1.0], [toward, 0.5]).unwrap()
}

fn all(_: &Piece) -> bool {
    true
}

/// GARANTIZA que hacia delante deja el dorso a la vista y hacia atrás no, sin mover el resto.
#[test]
fn front_is_toward_the_viewer() {
    for (toward, expected) in [(Toward::Front, [true, false]), (Toward::Back, [false, true])] {
        let mut sheet = Sheet::new();
        sheet.fold(vertical(0.75, 1.0), toward, all);
        assert_eq!(sheet.lines.len(), 1);
        assert_eq!(sheet.stack([0.6, 0.5]), expected);
        assert_eq!(sheet.stack([0.2, 0.5]), [false]);
        assert!(sheet.stack([0.8, 0.5]).is_empty());
    }
}

/// GARANTIZA que un plisado son dos dobleces cualesquiera: el segundo mueve solo lo que movió el
/// primero, y otros encima, en otra dirección, siguen plegando.
#[test]
fn pleats_in_two_directions_come_from_plain_folds() {
    let mut sheet = Sheet::new();
    for k in 0..3 {
        let x = 0.7 - 0.2 * f64::from(k);
        sheet.fold(vertical(x, 1.0), Toward::Front, all);
        let last = sheet.moved.clone();
        let is_last = |p: &Piece| {
            let [a, b, c] = [p.paper[0][0], p.paper[0][1], p.paper[0][2]];
            let mid = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0];
            last.iter().any(|poly| inside(poly, mid, 1e-9))
        };
        sheet.fold(vertical(x - 0.06, x - 1.0), Toward::Front, is_last);
    }
    assert_eq!(sheet.lines.len(), 6, "ninguno cruza a otro");
    let level = |y: f64, toward: f64| Line::through([0.0, y], [1.0, y], [0.5, toward]).unwrap();
    sheet.fold(level(0.6, 1.0), Toward::Back, all);
    assert_eq!(sheet.cp().vertices.iter().filter(|v| v.position.y == 0.6).count(), 8);
    let deepest = (0..60).map(|k| sheet.stack([0.005 + 0.01 * f64::from(k), 0.5]).len()).max();
    assert_eq!(deepest, Some(6));
}

/// GARANTIZA que la punta de un papel doblado por la mitad se puede hundir entre las dos capas:
/// por delante no cabe sin cambiar los pliegues de la punta, y con `Any` se encuentran.
#[test]
fn a_tip_can_be_reversed_by_leaving_its_folds_free() {
    let mut sheet = Sheet::new();
    sheet.fold(Line::through([0.0, 0.0], [1.0, 1.0], [1.0, 0.0]).unwrap(), Toward::Front, all);
    // Una punta de dos capas, unidas por la diagonal, que se inclina hacia un lado.
    let tilted = Line::through([0.7, 0.7], [0.4, 1.0], [1.0, 1.0]).unwrap();
    sheet.fold(tilted, Toward::Any, all);
    let cp = sheet.cp();
    let free: Vec<bool> = cp
        .creases
        .iter()
        .map(|c| {
            let [a, b] = [c.v0, c.v1].map(|v| cp.vertices[v].position);
            let mid = [0.5 * (a.x + b.x), 0.5 * (a.y + b.y)];
            sheet.moved.iter().any(|poly| inside(poly, mid, 1e-9))
        })
        .collect();
    let AssignOutcome::Assigned(done) = assign_mountain_valley(&cp, &free, AssignParams::default())
    else {
        panic!("tiene solución")
    };
    assert_eq!(done.pinned, 1);
    assert_eq!(done.mountains + done.valleys, done.free);
}

/// GARANTIZA que cada capa suelta es un trozo aparte y que volver a doblar por el mismo sitio
/// deshace el pliegue.
#[test]
fn loose_layers_are_separate_pieces_and_a_fold_can_be_undone() {
    let mut sheet = Sheet::new();
    sheet.fold(vertical(0.5, 1.0), Toward::Front, all);
    let figure = sheet.figure();
    let pieces = figure.pieces(&vertical(0.2, 0.0));
    assert_eq!(pieces.len(), 2, "las dos capas están sueltas por la izquierda");
    let whole = figure.pieces(&vertical(0.2, 1.0));
    assert_eq!(whole.len(), 1, "por la derecha las une el pliegue");

    let hinge = vertical(0.5, 0.0);
    let one = figure.pieces(&hinge).into_iter().filter(|p| p.paper[0][0][0] >= 0.5);
    let back = figure.refold(&hinge, &one.collect::<Vec<_>>(), Toward::Front).unwrap();
    assert!(back.add.is_empty());
    assert!(matches!(back.change[..], [(_, CreaseAssignment::Flat)]));
}

#[test]
fn a_line_that_misses_says_so_and_one_that_grazes_a_vertex_passes_through_it() {
    let sheet = Sheet::new();
    let figure = sheet.figure();
    let outside = vertical(1.5, 2.0);
    assert_eq!(
        figure.refold(&outside, &figure.pieces(&outside), Toward::Front),
        Err(RefoldError::NothingBeyond)
    );
    let all_of_it = vertical(1.5, 0.0);
    assert_eq!(
        figure.refold(&all_of_it, &figure.pieces(&all_of_it), Toward::Front),
        Err(RefoldError::NothingStays)
    );
    assert_eq!(Line::through([0.1, 0.1], [0.1, 0.1], [1.0, 1.0]), Err(RefoldError::BadLine));
    let rough = Line::through([0.0002, 0.0], [1.0, 0.9998], [1.0, 0.0]).unwrap();
    let exact = figure.settle(rough);
    assert!(exact.beyond([0.0, 0.0]).abs() < 1e-15 && exact.beyond([1.0, 1.0]).abs() < 1e-15);
    let made = figure.refold(&exact, &figure.pieces(&exact), Toward::Front).unwrap();
    assert_eq!(made.add.len(), 1);
}

/// GARANTIZA que por cualquier recta, moviendo cualquier trozo, el papel cierra: es la promesa que
/// permite doblar sin recetas. Aquí no se mira si las capas caben.
#[test]
fn any_fold_of_any_piece_leaves_a_pattern_that_closes() {
    let mut seed = 7_u64;
    let mut random = || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as f64 / f64::from(u32::MAX >> 1)
    };
    for case in 0..200 {
        let mut sheet = Sheet::new();
        for step in 0..5 {
            let figure = sheet.figure();
            let [a, b] =
                [0, 1].map(|_| figure.at[(random() * 0.999 * figure.at.len() as f64) as usize]);
            let through = [0.3 * a[0] + 0.7 * random(), 0.3 * b[1] + 0.7 * random()];
            let angle = std::f64::consts::TAU * random();
            let (s, c) = angle.sin_cos();
            let line = Line::through(
                through,
                [through[0] + c, through[1] + s],
                [through[0] - s, through[1] + c],
            );
            let line = figure.settle(line.unwrap());
            let pieces = figure.pieces(&line);
            if pieces.is_empty() {
                continue;
            }
            let one = pieces[(random() * 0.999 * pieces.len() as f64) as usize].clone();
            let Ok(made) = figure.refold(&line, &[one], Toward::Front) else { continue };
            // Los que se deshacen: la línea sigue, pero sin plegar.
            let cp = sheet.cp();
            let at = |v: usize| [cp.vertices[v].position.x, cp.vertices[v].position.y];
            let ends = |i: usize| [cp.creases[i].v0, cp.creases[i].v1].map(at);
            let undone: Vec<P> = made.change.iter().flat_map(|c| ends(c.0)).collect();
            let old = std::mem::take(&mut sheet.lines);
            for line in old {
                for w in cut_at(line.p1.into(), line.p2.into(), &undone, 1e-10).windows(2) {
                    let mid = [0.5 * (w[0][0] + w[1][0]), 0.5 * (w[0][1] + w[1][1])];
                    let gone = made.change.iter().find(|c| {
                        let [a, b] = ends(c.0);
                        cut_at(a, b, &[mid], 1e-10).len() == 3
                    });
                    let assignment = match gone.map(|c| c.1) {
                        Some(CreaseAssignment::Flat) => SegmentAssignment::Unfolded,
                        Some(_) => SegmentAssignment::Valley,
                        None => line.assignment,
                    };
                    sheet.lines.push(Segment { p1: w[0].into(), p2: w[1].into(), assignment });
                }
            }
            sheet.draw(&made);
            sheet.hold = Some(made.hold);
            let cp = planarize(1.0, &sheet.lines)
                .unwrap_or_else(|e| panic!("caso {case}, doblez {step}: {e}"));
            if let Err(e) = Folded::new(&cp, sheet.hold) {
                panic!("caso {case}, doblez {step}: {e}");
            }
        }
    }
}
