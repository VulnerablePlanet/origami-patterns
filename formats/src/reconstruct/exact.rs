//! Vértices exactos: lo medido en la imagen tiene un error de décimas de píxel, y el motor pide
//! que los ángulos de cada vértice cuadren con seis decimales.
//!
//! Se mueve todo lo menos posible hasta que se cumplen unas reglas, por Gauss-Newton con el paso
//! de norma mínima:
//!
//! * en cada vértice los ángulos alternos suman 180 grados (Kawasaki);
//! * dos ángulos seguidos casi iguales son iguales. Si no, uno de los dos sería el pequeño y los
//!   colores de sus pliegues tendrían que ser distintos por una centésima de grado;
//! * si el dibujo va por múltiplos de un ángulo, cada pliegue lleva su dirección exacta;
//! * lo que con la hoja doblada cae casi junto, cae junto ([`super::folded`]).

use super::folded::{Coincidence, Folded};
use super::graph::{Graph, Place};
use super::sheet::Sheet;
use super::trace::{along, dist, dot, sub, P};
use std::f64::consts::PI;

/// Movimiento, en píxeles, a partir del cual ya no es un error de medida.
const MAX_MOVE: f64 = 3.0;
/// Error de un vértice, en píxeles, con el que se decide si dos ángulos son el mismo.
const BLUR: f64 = 0.6;
/// A estas distancias, en píxeles y con la hoja doblada, dos cosas caen juntas.
const TOUCH: [f64; 6] = [0.06, 0.12, 0.25, 0.5, 0.8, 1.2];
/// Para sumar píxeles con radianes: una décima de píxel pesa como una diezmilésima de radián.
const TOGETHER: f64 = 1e-3;
/// Tope de operaciones de un ajuste: del orden de un segundo.
const MAX_WORK: usize = 300_000_000;
/// Vueltas de un ajuste fino, y pasos de cada una.
const FINE: (usize, usize) = (12, 2000);
/// Con más reglas que estas se empieza con un tanteo...
const MANY: usize = 800;
/// ...en el que lo que queda por debajo de esto, en radianes, no es una contradicción.
const ROUGH: f64 = 5e-4;
/// Lo que puede quedar sin cumplir de una regla, en radianes.
const MET: f64 = 1e-9;
/// Los ángulos de los sistemas habituales de diseño, en grados.
const SYSTEMS: [f64; 2] = [22.5, 15.0];

/// `Σ peso · dirección(node → otro) = target`, en radianes y salvo vueltas enteras.
struct Rule {
    node: usize,
    terms: Vec<(usize, f64)>,
    target: f64,
    /// Kawasaki: si no se cumple, el vértice no pliega. Las demás solo ayudan.
    vital: bool,
}

/// Lo que se le pide a los vértices.
enum Want {
    Angle(Rule),
    /// Con la hoja doblada, un vértice cae justo en una línea.
    Together(Coincidence),
}

/// Los vértices, y cómo puede moverse cada uno.
struct Points {
    start: Vec<P>,
    place: Vec<Place>,
    /// Los lados del papel.
    sides: Vec<(P, P)>,
    round: bool,
    folded: Option<Folded>,
}

impl Points {
    /// Un extremo que se ha deslizado más allá de su lado sigue por el de al lado. `true` = hay
    /// alguno, y hay que volver a cuadrarlo todo.
    fn reseat(&mut self, at: &[P]) -> bool {
        let n = self.sides.len();
        let mut any = false;
        for (k, &p) in at.iter().enumerate() {
            let Place::Side(s) = self.place[k] else { continue };
            let (a, b) = self.sides[s];
            let l = dist(a, b);
            let t = dot(sub(p, a), sub(b, a)) / l;
            let (next, over) = if t < -1e-9 {
                ((s + n - 1) % n, -t)
            } else if t > l + 1e-9 {
                ((s + 1) % n, t - l)
            } else {
                continue;
            };
            let (c, d) = self.sides[next];
            let along_next = (over / dist(c, d)).min(0.5);
            let f = if t < 0.0 { 1.0 - along_next } else { along_next };
            self.start[k] = along(c, sub(d, c), f);
            self.place[k] = Place::Side(next);
            any = true;
        }
        any
    }
}

impl Want {
    fn vital(&self) -> bool {
        matches!(self, Want::Angle(r) if r.vital)
    }

    fn off(&self, points: &Points, at: &[P]) -> f64 {
        match self {
            Want::Angle(r) => r.off(at),
            Want::Together(c) => {
                points.folded.as_ref().map_or(0.0, |f| f.pull(at, *c, None) * TOGETHER)
            }
        }
    }

    fn slopes(&self, points: &Points, at: &[P], out: &mut Vec<(usize, P)>) {
        match self {
            Want::Angle(r) => r.slopes(at, out),
            Want::Together(c) => {
                if let Some(f) = &points.folded {
                    f.pull(at, *c, Some(out));
                    out.iter_mut().for_each(|(_, g)| *g = (g.0 * TOGETHER, g.1 * TOGETHER));
                }
            }
        }
    }
}

/// Mueve los nudos del grafo. Devuelve cuántos vértices se han quedado sin poder plegarse.
pub(super) fn settle(graph: &mut Graph, sheet: &mut Sheet) {
    // Qué vértice es cada esquina, si llega algún pliegue.
    let corners: Vec<Option<usize>> = (sheet.corners.iter())
        .map(|&c| graph.nodes.iter().position(|n| n.place == Place::Corner && n.at == c))
        .collect();
    if sheet.loose {
        // Un lado por el que se deslizan pliegues se queda donde está.
        let n = corners.len();
        let busy = |s: usize| graph.nodes.iter().any(|n| n.place == Place::Side(s));
        let still: Vec<bool> = (0..n).map(|i| busy(i) || busy((i + n - 1) % n)).collect();
        for (corner, still) in corners.iter().zip(still) {
            if let (Some(c), false) = (*corner, still) {
                graph.nodes[c].place = Place::Loose;
            }
        }
    }
    let edges: Vec<(usize, usize)> = graph.edges.iter().map(|e| (e.a, e.b)).collect();
    let folds = |k: usize| edges.iter().filter(|&&(a, b)| a == k || b == k).count();
    let mut points = Points {
        start: graph.nodes.iter().map(|n| n.at).collect(),
        // Una curva no se mueve. Donde la cruza otro pliegue sí, lo justo para que ese pliegue cuadre
        // en su otra punta.
        place: (graph.nodes.iter().enumerate())
            .map(|(k, n)| match n.place {
                Place::Inside if n.bend && folds(k) > 2 => Place::Loose,
                _ if n.bend => Place::Corner,
                place => place,
            })
            .collect(),
        sides: sheet.sides().collect(),
        round: sheet.round,
        folded: None,
    };
    let mut left_out = 0;
    let mut wants = angle_rules(&points, &edges, &mut left_out);
    wants.extend(direction_rules(&points.start, &edges));
    let (at, dropped) = satisfy(&mut points, &mut wants);
    left_out += dropped;
    place(graph, sheet, &corners, &at);
    // Con pliegues curvos la hoja no se puede aplastar.
    if left_out == 0 && !graph.edges.iter().any(|e| e.curved) {
        let at = fold_together(sheet, &mut points, &edges, wants, at);
        place(graph, sheet, &corners, &at);
    }
}

fn place(graph: &mut Graph, sheet: &mut Sheet, corners: &[Option<usize>], at: &[P]) {
    for (n, &p) in graph.nodes.iter_mut().zip(at) {
        n.at = p;
    }
    for (corner, node) in sheet.corners.iter_mut().zip(corners) {
        if let Some(node) = node {
            *corner = at[*node];
        }
    }
}

/// Con todos los vértices plegables, la hoja se puede doblar: lo que cae casi junto, junto.
fn fold_together(
    sheet: &Sheet,
    points: &mut Points,
    edges: &[(usize, usize)],
    mut wants: Vec<Want>,
    mut at: Vec<P>,
) -> Vec<P> {
    use engine::planar::{planarize_with_border, Segment};
    // Los vértices del papel sin pliegues también cuentan; no se mueven.
    let extra: Vec<P> = (sheet.corners.iter().copied())
        .filter(|&c| at.iter().all(|&p| dist(p, c) > 1e-6))
        .collect();
    at.extend(&extra);
    points.start.extend(&extra);
    points.place.extend(extra.iter().map(|_| Place::Corner));
    let segments: Vec<Segment> =
        edges.iter().map(|&(a, b)| Segment::mountain(at[a], at[b])).collect();
    let Ok(mut cp) = planarize_with_border(&sheet.corners, &segments) else { return at };
    // Los vértices del patrón, con los números de aquí.
    let mut number = Vec::with_capacity(cp.vertices.len());
    for v in &cp.vertices {
        let p = (v.position.x, v.position.y);
        let near = (0..at.len()).min_by(|&a, &b| dist(at[a], p).total_cmp(&dist(at[b], p)));
        match near {
            Some(k) if dist(at[k], p) < 1e-3 => number.push(k),
            _ => return at,
        }
    }
    for c in &mut cp.creases {
        (c.v0, c.v1) = (number[c.v0], number[c.v1]);
    }
    for v in cp.faces.iter_mut().flat_map(|f| &mut f.vertices) {
        *v = number[*v];
    }
    let mut vertices = vec![cp.vertices[0].clone(); at.len()];
    for (old, &new) in number.iter().enumerate() {
        vertices[new] = cp.vertices[old].clone();
    }
    cp.vertices = vertices;
    let Some(folded) = Folded::new(&cp) else { return at };
    points.folded = Some(folded);

    let mut seen = std::collections::BTreeSet::new();
    // Primero lo que cae más cerca: al cuadrarlo se ve mejor si lo siguiente es verdad o casualidad.
    for reach in TOUCH {
        let Some(folded) = &points.folded else { break };
        // Dos arcos del borde de un papel redondo se cruzan muy de refilón: no van juntos.
        let edge = |k: usize| points.place[k] != Place::Inside;
        let new: Vec<Coincidence> = (folded.coincidences(&at, reach).into_iter())
            .filter(|c| !(points.round && edge(c.v) && edge(c.a) && edge(c.b)))
            .filter(|c| seen.insert(*c))
            .collect();
        if new.iter().all(|c| folded.pull(&at, *c, None).abs() * TOGETHER <= MET) {
            continue;
        }
        wants.extend(new.into_iter().map(Want::Together));
        let (moved, dropped) = satisfy(points, &mut wants);
        if dropped > 0 {
            break;
        }
        at = moved;
    }
    at
}

/// Mueve los vértices hasta que se cumple todo. Si algo no se puede cumplir, o hay que mover
/// demasiado para cumplirlo, no era un error de medida: se sueltan las peores peticiones y se
/// vuelve a empezar. Devuelve también cuántas de las soltadas eran vitales.
fn satisfy(points: &mut Points, wants: &mut Vec<Want>) -> (Vec<P>, usize) {
    let mut dropped = 0;
    let mut work = 0;
    // Cada vez se sueltan más de golpe: con muchas que no cuadran, de una en una no se acaba.
    let (mut bar, mut rounds) = (0.5, 0);
    let mut rough = wants.len() > MANY && wants.iter().any(|w| !w.vital());
    loop {
        if work >= MAX_WORK {
            // Sin tiempo para averiguar qué ayudas se contradicen: se acaba sin ninguna.
            let all = wants.len();
            wants.retain(Want::vital);
            if wants.len() == all {
                break;
            }
            (work, bar, rounds, rough) = (0, 0.5, 0, false);
        }
        // Con muchas reglas, primero un tanteo: basta para ver cuáles se contradicen, y un ajuste
        // fino con ellas dentro no converge.
        if rough {
            let (at, _) = relax(points, wants, &mut work, (3, 150));
            let off: Vec<f64> = wants.iter().map(|w| w.off(points, &at).abs()).collect();
            let top = off.iter().copied().fold(0.0, f64::max);
            let near = neighbours(points, wants);
            let blame = worst_around(wants, &near, &off, at.len(), (0.1 * top).max(ROUGH));
            rough = !blame.is_empty();
            for w in blame.into_iter().rev() {
                wants.swap_remove(w);
            }
            rounds += 1;
            continue;
        }
        let (at, force) = relax(points, wants, &mut work, FINE);
        let sane = at.iter().all(|p| p.0.is_finite() && p.1.is_finite());
        let off: Vec<f64> =
            wants.iter().map(|w| if sane { w.off(points, &at).abs() } else { 1.0 }).collect();
        let worst = off.iter().copied().fold(0.0, f64::max);
        let moved = at.iter().zip(&points.start).map(|(p, q)| dist(*p, *q)).fold(0.0, f64::max);
        // Lo que cuesta cada petición: con el movimiento mínimo, el cuadrado de lo movido es la
        // suma de la fuerza de cada una por lo que le faltaba.
        let cost: Vec<f64> = if worst > MET {
            off
        } else if moved > MAX_MOVE {
            wants.iter().zip(&force).map(|(w, f)| f * w.off(points, &points.start)).collect()
        } else if points.reseat(&at) {
            continue;
        } else {
            return (at, dropped);
        };
        let dearest = |vital: bool| {
            (0..wants.len())
                .filter(|&w| wants[w].vital() == vital)
                .map(|w| cost[w])
                .fold(0.0, f64::max)
        };
        // Antes una ayuda que una vital, si algo tiene que ver.
        let (help, vital) = (dearest(false), dearest(true));
        let from_help = help > 0.1 * vital;
        let limit = bar * if from_help { help } else { vital };
        rounds += 1;
        if rounds > 15 {
            bar *= 0.8;
        }
        // Cada zona del dibujo tiene sus contradicciones: además de las más caras de todas, se
        // sueltan las ayudas más caras de su alrededor.
        let mut blame: Vec<usize> = (0..wants.len())
            .filter(|&w| wants[w].vital() != from_help && cost[w] >= limit)
            .collect();
        if from_help {
            let near = neighbours(points, wants);
            blame.extend(worst_around(wants, &near, &cost, points.start.len(), 0.1 * limit));
            blame.sort_unstable();
            blame.dedup();
        }
        if limit <= 0.0 {
            break;
        }
        if blame.is_empty() {
            break;
        }
        for w in blame.into_iter().rev() {
            dropped += usize::from(wants[w].vital());
            wants.swap_remove(w);
        }
    }
    // Sin tiempo para más: lo que se haya cuadrado, y donde se iba lejos, lo medido.
    let (mut at, _) = relax(points, wants, &mut 0, FINE);
    for (p, &q) in at.iter_mut().zip(&points.start) {
        if !(p.0.is_finite() && p.1.is_finite() && dist(*p, q) <= MAX_MOVE) {
            *p = q;
        }
    }
    // Los extremos, en su lado: unas décimas más allá ya es fuera del papel.
    for (p, place) in at.iter_mut().zip(&points.place) {
        if let Place::Side(s) = *place {
            let (a, b) = points.sides[s];
            let l = dist(a, b).max(1e-9);
            let u = ((b.0 - a.0) / l, (b.1 - a.1) / l);
            *p = along(a, u, dot(sub(*p, a), u).clamp(0.0, l));
        }
    }
    let unmet = wants.iter().filter(|w| w.vital() && w.off(points, &at).abs() > MET).count();
    (at, dropped + unmet)
}

/// Kawasaki en cada vértice interior, y los ángulos seguidos que son iguales.
/// Los vértices de cada petición.
fn neighbours(points: &Points, wants: &[Want]) -> Vec<Vec<usize>> {
    let mut row = Vec::new();
    let nodes = |w: &Want| {
        w.slopes(points, &points.start, &mut row);
        row.iter().map(|&(k, _)| k).collect()
    };
    wants.iter().map(nodes).collect()
}

/// Las ayudas que más cuestan de todas las que comparten vértice con ellas, desde `least`.
fn worst_around(
    wants: &[Want],
    near: &[Vec<usize>],
    cost: &[f64],
    nodes: usize,
    least: f64,
) -> Vec<usize> {
    let mut top = vec![0.0f64; nodes];
    for w in (0..wants.len()).filter(|&w| !wants[w].vital()) {
        for &k in &near[w] {
            top[k] = top[k].max(cost[w]);
        }
    }
    (0..wants.len())
        .filter(|&w| !wants[w].vital() && cost[w] >= least)
        .filter(|&w| near[w].iter().all(|&k| cost[w] >= top[k]))
        .collect()
}

fn angle_rules(points: &Points, edges: &[(usize, usize)], left_out: &mut usize) -> Vec<Want> {
    let at = &points.start[..];
    let mut around: Vec<Vec<usize>> = vec![Vec::new(); at.len()];
    for &(a, b) in edges {
        around[a].push(b);
        around[b].push(a);
    }
    let mut rules = Vec::new();
    for (node, mut near) in around.into_iter().enumerate() {
        if points.place[node] != Place::Inside || near.is_empty() {
            continue;
        }
        let angle = |k: usize| {
            let d = sub(at[k], at[node]);
            d.1.atan2(d.0)
        };
        near.sort_by(|&a, &b| angle(a).total_cmp(&angle(b)));
        let n = near.len();
        let blur = |k: usize| BLUR / dist(at[k], at[node]).max(1.0);
        let terms = (0..n).map(|k| (near[k], if k % 2 == 1 { 1.0 } else { -1.0 })).collect();
        let kawasaki = Rule { node, terms, target: PI, vital: true };
        let allowed = 0.03 + 2.5 * near.iter().map(|&k| blur(k)).sum::<f64>();
        if n % 2 == 1 || n < 4 || kawasaki.off(at).abs() > allowed.min(0.6) {
            *left_out += 1;
        } else {
            rules.push(Want::Angle(kawasaki));
        }
        for k in 0..n {
            let (a, b, c) = (near[k], near[(k + 1) % n], near[(k + 2) % n]);
            let rule = Rule {
                node,
                terms: vec![(a, -1.0), (b, 2.0), (c, -1.0)],
                target: 0.0,
                vital: false,
            };
            let allowed = 0.005 + blur(a) + 2.0 * blur(b) + blur(c);
            if n >= 3 && rule.off(at).abs() <= allowed.min(0.05) {
                rules.push(Want::Angle(rule));
            }
        }
    }
    rules
}

/// La dirección de cada pliegue, si casi todos van por múltiplos del mismo ángulo.
fn direction_rules(at: &[P], edges: &[(usize, usize)]) -> Vec<Want> {
    for system in SYSTEMS {
        let step = system.to_radians();
        let rules: Vec<Want> = (edges.iter())
            .filter_map(|&(a, b)| {
                let d = sub(at[b], at[a]);
                let angle = d.1.atan2(d.0);
                let target = (angle / step).round() * step;
                let allowed = 0.005 + 2.0 * BLUR / dist(at[a], at[b]).max(1.0);
                ((angle - target).abs() <= allowed.min(0.06)).then(|| {
                    Want::Angle(Rule { node: a, terms: vec![(b, 1.0)], target, vital: false })
                })
            })
            .collect();
        if 10 * rules.len() >= 9 * edges.len() {
            return rules;
        }
    }
    Vec::new()
}

/// Parte de los vértices interiores en los que lo leído no puede plegarse: en un patrón de verdad
/// son pocos, y en unas líneas inventadas, casi todos. `border` y `lines`, en las mismas unidades;
/// los vértices tienen que ser puntas de línea.
pub(super) fn crooked(border: &[P], lines: &[super::solve::Line]) -> f64 {
    use std::collections::BTreeMap;
    let size = border.iter().flat_map(|p| [p.0.abs(), p.1.abs()]).fold(1e-9, f64::max);
    let key = |p: P| [p.0, p.1].map(|v| (v / size * 1e7).round() as i64);
    let curved: std::collections::BTreeSet<[i64; 2]> =
        lines.iter().filter(|l| l.curved).flat_map(|l| [key(l.a), key(l.b)]).collect();
    let mut around: BTreeMap<[i64; 2], (P, Vec<f64>)> = BTreeMap::new();
    for l in lines {
        for (p, q) in [(l.a, l.b), (l.b, l.a)] {
            let d = sub(q, p);
            around.entry(key(p)).or_insert((p, Vec::new())).1.push(d.1.atan2(d.0));
        }
    }
    let on_border = |p: P| {
        (0..border.len()).any(|i| {
            let (a, b) = (border[i], border[(i + 1) % border.len()]);
            super::sheet::from_segment(p, a, b) <= 1e-6 * size
        })
    };
    let (mut bad, mut all) = (0usize, 0usize);
    for (p, mut angles) in around.into_values() {
        if on_border(p) {
            continue;
        }
        all += 1;
        // Por una curva la hoja no se aplasta, y no por eso está mal leída.
        if curved.contains(&key(p)) {
            continue;
        }
        angles.sort_by(f64::total_cmp);
        let n = angles.len();
        let sum: f64 =
            (0..n).step_by(2).map(|k| (angles[(k + 1) % n] - angles[k]).rem_euclid(2.0 * PI)).sum();
        bad += usize::from(n % 2 == 1 || (sum - PI).abs() > 1e-4);
    }
    bad as f64 / all.max(1) as f64
}

impl Rule {
    /// Cuánto le falta para cumplirse.
    fn off(&self, at: &[P]) -> f64 {
        let sum: f64 = (self.terms.iter())
            .map(|&(k, w)| {
                let d = sub(at[k], at[self.node]);
                w * d.1.atan2(d.0)
            })
            .sum();
        let off = (sum - self.target).rem_euclid(2.0 * PI);
        if off > PI {
            off - 2.0 * PI
        } else {
            off
        }
    }

    /// Lo que cambia `off` al mover cada nudo.
    fn slopes(&self, at: &[P], out: &mut Vec<(usize, P)>) {
        out.clear();
        let mut center = (0.0, 0.0);
        for &(other, w) in &self.terms {
            let d = sub(at[other], at[self.node]);
            let l2 = (d.0 * d.0 + d.1 * d.1).max(1e-9);
            let g = (-w * d.1 / l2, w * d.0 / l2);
            center = (center.0 - g.0, center.1 - g.1);
            out.push((other, g));
        }
        out.push((self.node, center));
    }
}

/// Los vértices movidos, y con cuánta fuerza ha tenido que tirar cada regla.
fn relax(
    points: &Points,
    rules: &[Want],
    work: &mut usize,
    (steps, inner_steps): (usize, usize),
) -> (Vec<P>, Vec<f64>) {
    let mut at = points.start.clone();
    let helped = rules.iter().any(|r| !r.vital());
    let mut force = vec![0.0; rules.len()];
    let mut rows: Vec<Vec<(usize, P)>> = vec![Vec::new(); rules.len()];
    for _ in 0..steps {
        let off: Vec<f64> = rules.iter().map(|r| r.off(points, &at)).collect();
        if off.iter().all(|o| o.abs() < 1e-12) {
            break;
        }
        for (row, rule) in rows.iter_mut().zip(rules) {
            rule.slopes(points, &at, row);
            for (k, g) in row.iter_mut() {
                // Los del borde solo se deslizan por él; las esquinas no se mueven.
                *g = match points.place[*k] {
                    Place::Inside | Place::Loose => *g,
                    Place::Corner => (0.0, 0.0),
                    Place::Side(s) => {
                        let (a, b) = points.sides[s];
                        let l = dist(a, b);
                        let u = ((b.0 - a.0) / l, (b.1 - a.1) / l);
                        let along = g.0 * u.0 + g.1 * u.1;
                        (along * u.0, along * u.1)
                    }
                };
            }
        }
        // (J·Jᵀ + ε)·y = off, por gradiente conjugado, y el paso es -Jᵀ·y.
        let spread = |y: &[f64]| {
            let mut out = vec![(0.0, 0.0); at.len()];
            for (row, &y) in rows.iter().zip(y) {
                for &(k, g) in row {
                    out[k].0 += y * g.0;
                    out[k].1 += y * g.1;
                }
            }
            out
        };
        let gather = |v: &[P]| -> Vec<f64> {
            rows.iter()
                .map(|row| row.iter().map(|&(k, g)| g.0 * v[k].0 + g.1 * v[k].1).sum())
                .collect()
        };
        let inner = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
        // Precondicionado por la diagonal: los tramos cortos pesan mucho más que los largos.
        let diagonal: Vec<f64> = rows
            .iter()
            .map(|row| row.iter().map(|(_, g)| g.0 * g.0 + g.1 * g.1).sum::<f64>().max(1e-12))
            .collect();
        let mut y = vec![0.0; rules.len()];
        let mut r = off.clone();
        let mut z: Vec<f64> = r.iter().zip(&diagonal).map(|(r, d)| r / d).collect();
        let mut p = z.clone();
        let mut rz = inner(&r, &z);
        let goal = 1e-12 * rz.max(1e-300);
        let size: usize = rows.iter().map(Vec::len).sum();
        for _ in 0..(4 * rules.len()).clamp(20, inner_steps) {
            *work += size;
            if rz <= goal || *work > MAX_WORK {
                break;
            }
            let ap: Vec<f64> = gather(&spread(&p))
                .iter()
                .zip(&p)
                .zip(&diagonal)
                .map(|((a, p), d)| a + 1e-10 * d * p)
                .collect();
            let alpha = rz / inner(&p, &ap).max(1e-300);
            for i in 0..y.len() {
                y[i] += alpha * p[i];
                r[i] -= alpha * ap[i];
                z[i] = r[i] / diagonal[i];
            }
            let next = inner(&r, &z);
            let beta = next / rz;
            rz = next;
            for (p, z) in p.iter_mut().zip(&z) {
                *p = z + beta * *p;
            }
        }
        let step = spread(&y);
        // Un paso enorme sale de un vértice casi degenerado: se acorta y se vuelve a mirar. Con
        // solo las vitales, se acorta el suyo y no el de todos: en un dibujo grande siempre hay.
        let long = |s: &P| s.0.hypot(s.1).max(1.0);
        let scale = if helped { 1.0 / step.iter().map(long).fold(1.0, f64::max) } else { 1.0 };
        for (p, s) in at.iter_mut().zip(&step) {
            *p = along(*p, *s, if helped { -scale } else { -1.0 / long(s) });
        }
        for (f, y) in force.iter_mut().zip(&y) {
            *f += scale * y;
        }
    }
    (at, force)
}
