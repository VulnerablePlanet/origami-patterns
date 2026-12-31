//! De trazos sueltos a un patrón: dónde se cruzan, qué tramos hay de verdad y de qué color son.

use super::curve::Curve;
use super::evidence::{Ink, INK};
use super::sheet::Sheet;
use super::trace::{along, center, cross, dist, dot, normal, Stroke, P};
use engine::cp::CreaseAssignment;

/// A esta distancia, en píxeles, una recta pasa por un nudo.
const THROUGH: f64 = 1.6;
/// Dos nudos a menos de esto son el mismo.
const TWIN: f64 = 1.5;
/// Seno mínimo entre dos trazos que se cruzan; con menos, son casi el mismo.
const MIN_SINE: f64 = 0.06;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Place {
    Inside,
    /// En un lado del papel, por el que puede deslizarse.
    Side(usize),
    /// En una esquina: no se mueve.
    Corner,
    /// Una esquina que puede ajustarse: el contorno no es una figura exacta.
    Loose,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Node {
    pub at: P,
    pub place: Place,
    /// Por aquí pasa un pliegue curvo: ni se mueve ni se le piden las reglas de las rectas.
    pub bend: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Edge {
    pub a: usize,
    pub b: usize,
    /// `None` = el color no dice si es monte o valle.
    pub kind: Option<CreaseAssignment>,
    pub weak: bool,
    /// Es un trozo de un pliegue curvo.
    pub curved: bool,
}

#[derive(Default)]
pub(super) struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

/// Un trazo entero: puede venir de varias rayas de una línea discontinua.
struct Line {
    stroke: Stroke,
    /// Hueco sin tinta que se le consiente.
    gap: f64,
    /// Lo que puede quedarse corto un extremo: en una línea discontinua, un hueco y una raya a
    /// medias, que es demasiado corta para seguirla.
    short: f64,
}

impl Graph {
    pub fn build(
        ink: &Ink,
        sheet: &Sheet,
        strokes: &[Stroke],
        curves: &[Curve],
        width: f64,
    ) -> Graph {
        let lines = join(strokes.to_vec(), width);
        let mut graph = Graph::default();
        let mut on_line: Vec<Vec<(f64, usize)>> = vec![Vec::new(); lines.len()];
        graph.place_nodes(sheet, &lines, width);
        graph.merge_twins();
        let paths: Vec<Vec<usize>> =
            curves.iter().map(|c| graph.place_curve(sheet, &lines, c, width)).collect();
        for (i, line) in lines.iter().enumerate() {
            for (k, node) in graph.nodes.iter().enumerate() {
                let (t, d) = line.stroke.locate(node.at);
                let s = &line.stroke;
                let slack = 2.0 * width + 3.0 + line.short;
                if d.abs() <= THROUGH && t >= s.from - slack && t <= s.to + slack {
                    on_line[i].push((t, k));
                }
            }
            on_line[i].sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        let mut seen = std::collections::BTreeSet::new();
        for (line, nodes) in lines.iter().zip(&on_line) {
            for w in nodes.windows(2) {
                let (a, b) = (w[0].1, w[1].1);
                let (p, q) = (graph.nodes[a].at, graph.nodes[b].at);
                if a != b
                    && !on_same_side(sheet, p, q)
                    && inked(ink, p, q, width, line.gap)
                    && seen.insert((a.min(b), a.max(b)))
                {
                    let (kind, weak) = color(ink, p, q, width);
                    graph.edges.push(Edge { a, b, kind, weak, curved: false });
                }
            }
        }
        for path in paths {
            graph.add_curve(ink, &path, width, &mut seen);
        }
        let gap = lines.iter().map(|l| l.gap).fold(0.0, f64::max);
        for _ in 0..2 {
            graph.fill_missing(ink, sheet, width, gap, &mut seen);
        }
        graph.drop_ghosts(width);
        graph.tidy();
        graph
    }

    /// Los cruces de los trazos entre sí y con el borde, juntando los que son el mismo.
    fn place_nodes(&mut self, sheet: &Sheet, lines: &[Line], width: f64) {
        for &c in if sheet.round { &[][..] } else { &sheet.corners[..] } {
            self.nodes.push(Node { at: c, place: Place::Corner, bend: false });
        }
        let corners = self.nodes.len();
        let mut members: Vec<Vec<usize>> = vec![Vec::new(); corners];
        let sides: Vec<(P, P)> = sheet.sides().collect();
        // Cruces: seno, punto, trazo, y el otro trazo o el lado.
        let mut crossings: Vec<(f64, P, usize, Result<usize, usize>)> = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let s = &line.stroke;
            for (j, other) in lines.iter().enumerate().skip(i + 1) {
                let o = &other.stroke;
                let sine = cross(s.dir, o.dir);
                if sine.abs() < MIN_SINE {
                    continue;
                }
                let d = (o.at.0 - s.at.0, o.at.1 - s.at.1);
                let (t, u) = (cross(d, o.dir) / sine, cross(d, s.dir) / sine);
                let slack = ((width / 2.0 + 1.0) / sine.abs()).min(5.0 * width) + 2.5;
                let near = |t: f64, l: &Line| {
                    let slack = slack + l.short;
                    t >= l.stroke.from - slack && t <= l.stroke.to + slack
                };
                if near(t, line) && near(u, other) {
                    crossings.push((sine.abs(), s.point(t), i, Ok(j)));
                }
            }
            for (k, &(a, b)) in sides.iter().enumerate() {
                let l = dist(a, b);
                let e = ((b.0 - a.0) / l, (b.1 - a.1) / l);
                let sine = cross(s.dir, e);
                if sine.abs() < MIN_SINE {
                    continue;
                }
                let d = (a.0 - s.at.0, a.1 - s.at.1);
                let (t, u) = (cross(d, e) / sine, cross(d, s.dir) / sine);
                let slack = ((width + 1.0) / sine.abs()).min(5.0 * width) + 3.0 + line.short;
                if t >= s.from - slack && t <= s.to + slack && u >= -0.5 && u <= l + 0.5 {
                    crossings.push((sine.abs(), s.point(t), i, Err(k)));
                }
            }
        }
        // Los del borde mandan, y dentro de cada clase los más claros.
        crossings.sort_by(|a, b| a.3.is_ok().cmp(&b.3.is_ok()).then(b.0.total_cmp(&a.0)));
        for (sine, p, i, other) in crossings {
            let through = |k: usize, n: &Node| lines[k].stroke.locate(n.at).1.abs() <= THROUGH;
            let reach = 2.0 + 1.0 / sine;
            let same = (self.nodes.iter().enumerate())
                .filter(|(_, n)| match (other, n.place) {
                    (Err(k), Place::Side(side)) => sheet.round || side == k,
                    (Err(_), place) => place == Place::Corner,
                    (Ok(j), _) => through(j, n),
                })
                .filter(|(_, n)| dist(n.at, p) <= reach && through(i, n))
                .min_by(|a, b| dist(a.1.at, p).total_cmp(&dist(b.1.at, p)))
                .map(|(k, _)| k);
            let k = same.unwrap_or_else(|| {
                let place = other.err().map_or(Place::Inside, Place::Side);
                self.nodes.push(Node { at: p, place, bend: false });
                members.push(Vec::new());
                self.nodes.len() - 1
            });
            for line in [Some(i), other.ok()].into_iter().flatten() {
                if !members[k].contains(&line) {
                    members[k].push(line);
                }
            }
            // El nudo, donde mejor pasan todos sus trazos.
            if self.nodes[k].place == Place::Inside && members[k].len() > 2 {
                self.nodes[k].at = meeting_point(members[k].iter().map(|&m| &lines[m].stroke), p);
            }
        }
    }

    /// Los nudos por los que pasa una curva, en orden: sus vértices y donde corta a lo demás.
    fn place_curve(
        &mut self,
        sheet: &Sheet,
        lines: &[Line],
        curve: &Curve,
        width: f64,
    ) -> Vec<usize> {
        let mut points = curve.points.clone();
        let n = points.len();
        if curve.closed {
            points.push(points[0]);
        } else {
            // Las puntas se alargan un poco, para que lleguen a lo que tocan.
            let reach = 2.0 * width + 4.0;
            for (tip, before) in [(0, 1), (n - 1, n - 2)] {
                let l = dist(points[tip], points[before]).max(1e-9);
                let d = (points[tip].0 - points[before].0, points[tip].1 - points[before].1);
                points[tip] = along(points[tip], d, reach / l);
            }
        }
        // Vértices y cortes, con su sitio a lo largo de la curva.
        let mut stops: Vec<(f64, P, Option<usize>, bool)> = Vec::new();
        for (i, w) in points.windows(2).enumerate() {
            let (p, q) = (w[0], w[1]);
            stops.push((i as f64, p, None, false));
            let mut cut = |a: P, b: P, slack: f64, side: Option<usize>| {
                let (d, e) = ((q.0 - p.0, q.1 - p.1), (b.0 - a.0, b.1 - a.1));
                let k = cross(d, e);
                let l = e.0.hypot(e.1);
                if k.abs() < 1e-9 || l < 1e-9 {
                    return;
                }
                let r = (a.0 - p.0, a.1 - p.1);
                let (t, u) = (cross(r, e) / k, cross(r, d) / k);
                let over = slack / l;
                if (0.0..1.0).contains(&t) && (-over..=1.0 + over).contains(&u) {
                    stops.push((i as f64 + t, along(p, d, t), side, true));
                }
            };
            for l in lines {
                let s = &l.stroke;
                cut(s.point(s.from), s.point(s.to), 2.0 * width + 3.0 + l.short, None);
            }
            for (k, (a, b)) in sheet.sides().enumerate() {
                cut(a, b, 0.0, Some(k));
            }
            let others: Vec<Edge> = self.edges.iter().filter(|e| e.curved).copied().collect();
            for e in others {
                cut(self.nodes[e.a].at, self.nodes[e.b].at, 0.0, None);
            }
        }
        stops.push(((points.len() - 1) as f64, points[points.len() - 1], None, false));
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        if !curve.closed {
            // Lo que sobresale del primer y del último corte era el alargue.
            let first = stops.iter().position(|s| s.3 && s.0 < 1.0);
            let last = stops.iter().rposition(|s| s.3 && s.0 > (points.len() - 2) as f64);
            let last = last.map_or(stops.len(), |l| l + 1);
            stops = stops[first.unwrap_or(0).min(last)..last].to_vec();
        }
        let mut path: Vec<usize> = Vec::new();
        for (_, p, side, is_cut) in stops {
            // Un vértice de la curva pegado a un corte sobra: basta el corte.
            let reach = if is_cut { 2.5 } else { 3.0 };
            let near = (0..self.nodes.len())
                .filter(|&k| dist(self.nodes[k].at, p) <= reach)
                .min_by(|&a, &b| dist(self.nodes[a].at, p).total_cmp(&dist(self.nodes[b].at, p)));
            let k = near.unwrap_or_else(|| {
                let place = side.map_or(Place::Inside, Place::Side);
                self.nodes.push(Node { at: p, place, bend: true });
                self.nodes.len() - 1
            });
            self.nodes[k].bend = true;
            if path.last() != Some(&k) {
                path.push(k);
            }
        }
        path
    }

    /// Los tramos de una curva. Entre dos cruces no puede pasar de monte a valle: decide la mayoría.
    fn add_curve(
        &mut self,
        ink: &Ink,
        path: &[usize],
        width: f64,
        seen: &mut std::collections::BTreeSet<(usize, usize)>,
    ) {
        use CreaseAssignment::{Mountain, Valley};
        let mut crossed = vec![false; self.nodes.len()];
        for e in &self.edges {
            crossed[e.a] = true;
            crossed[e.b] = true;
        }
        // Una curva cerrada se empieza en un cruce, si lo hay, para no partir un tramo en dos.
        let mut path = path.to_vec();
        if path.len() > 2 && path[0] == path[path.len() - 1] {
            path.pop();
            let first = path.iter().position(|&k| crossed[k]).unwrap_or(0);
            path.rotate_left(first);
            path.push(path[0]);
        }
        let mut run: Vec<Edge> = Vec::new();
        for (i, w) in path.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            if a != b && seen.insert((a.min(b), a.max(b))) {
                let (kind, weak) = color(ink, self.nodes[a].at, self.nodes[b].at, width);
                run.push(Edge { a, b, kind, weak, curved: true });
            }
            if crossed[b] || i + 2 == path.len() {
                let votes = |kind| {
                    (run.iter().filter(|e| e.kind == Some(kind)))
                        .map(|e| dist(self.nodes[e.a].at, self.nodes[e.b].at))
                        .sum::<f64>()
                };
                let (m, v) = (votes(Mountain), votes(Valley));
                let kind = (m + v > 0.0).then_some(if m >= v { Mountain } else { Valley });
                self.edges.extend(run.drain(..).map(|e| Edge { kind, ..e }));
            }
        }
    }

    /// Junta los nudos que han acabado en el mismo sitio al recolocarlos.
    fn merge_twins(&mut self) {
        let mut kept: Vec<Node> = Vec::with_capacity(self.nodes.len());
        for n in std::mem::take(&mut self.nodes) {
            // Los del borde van antes que los de dentro, así que se queda el que manda.
            let twin = |m: &Node| {
                dist(m.at, n.at) <= TWIN && (n.place == Place::Inside || m.place == n.place)
            };
            if !kept.iter().any(twin) {
                kept.push(n);
            }
        }
        kept.sort_by_key(|n| n.place == Place::Inside);
        self.nodes = kept;
    }

    /// Tramos que no se han podido seguir: entre dos vértices a los que les falta algo, con tinta
    /// en medio. `gap` es el hueco que se consiente a los largos; a los cortos, ninguno.
    fn fill_missing(
        &mut self,
        ink: &Ink,
        sheet: &Sheet,
        width: f64,
        gap: f64,
        seen: &mut std::collections::BTreeSet<(usize, usize)>,
    ) {
        let short = 5.0 * width + 6.0;
        let wrong = self.wrong();
        let mut degree = vec![0usize; self.nodes.len()];
        for e in &self.edges {
            degree[e.a] += 1;
            degree[e.b] += 1;
        }
        // Con muchos vértices mal, el dibujo no es de los que se arreglan así: solo los cortos.
        let few = wrong.iter().filter(|&&w| w).count() <= 300;
        let mut pairs = Vec::new();
        for a in 0..self.nodes.len() {
            for b in a + 1..self.nodes.len() {
                let d = dist(self.nodes[a].at, self.nodes[b].at);
                if !few && d > short {
                    continue;
                }
                if (wrong[a] || wrong[b]) && d > width + 1.0 && !seen.contains(&(a, b)) {
                    pairs.push((d, a, b));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (d, a, b) in pairs {
            let odd = |k: usize| {
                self.nodes[k].place != Place::Inside
                    || degree[k] % 2 == 1
                    || (wrong[k] && d > short)
            };
            if !odd(a) || !odd(b) {
                continue;
            }
            let (p, q) = (self.nodes[a].at, self.nodes[b].at);
            if on_same_side(sheet, p, q)
                || !inked(ink, p, q, width, if d <= short { 1.0 } else { gap })
                || (d > short && !runs_along(ink, p, q, width))
            {
                continue;
            }
            let u = ((q.0 - p.0) / d, (q.1 - p.1) / d);
            // Otra línea del mismo nudo casi en la misma dirección ya explica esa tinta.
            let apart = self.edges.iter().all(|e| {
                [(e.a, e.b), (e.b, e.a)].iter().all(|&(from, to)| {
                    let base = if from == a { p } else { q };
                    let sign = if from == a { 1.0 } else { -1.0 };
                    if from != a && from != b {
                        return true;
                    }
                    let l = dist(base, self.nodes[to].at).max(1e-9);
                    let v = (
                        (self.nodes[to].at.0 - base.0) / l * sign,
                        (self.nodes[to].at.1 - base.1) / l * sign,
                    );
                    dot(u, v) < 0.0 || cross(u, v).abs() * d.min(l) > width + 1.0
                })
            });
            // Con un nudo en medio, los que valen son los dos trozos.
            let clear =
                self.nodes.iter().enumerate().all(|(k, n)| {
                    k == a || k == b || super::sheet::from_segment(n.at, p, q) > THROUGH
                });
            if apart && clear {
                let (kind, weak) = color(ink, p, q, width);
                self.edges.push(Edge { a, b, kind, weak, curved: false });
                seen.insert((a, b));
                degree[a] += 1;
                degree[b] += 1;
            }
        }
    }

    /// Parte de los vértices interiores que no cuadran ni contando con el error de medida.
    pub fn crooked(&self) -> f64 {
        let inside = self.nodes.iter().filter(|n| n.place == Place::Inside).count();
        self.wrong().iter().filter(|&&w| w).count() as f64 / inside.max(1) as f64
    }

    /// Los vértices interiores que así no pueden plegarse: grado impar o ángulos que no cuadran.
    fn wrong(&self) -> Vec<bool> {
        let mut around: Vec<Vec<f64>> = vec![Vec::new(); self.nodes.len()];
        for e in &self.edges {
            for (k, o) in [(e.a, e.b), (e.b, e.a)] {
                let (p, q) = (self.nodes[k].at, self.nodes[o].at);
                around[k].push((q.1 - p.1).atan2(q.0 - p.0));
            }
        }
        (around.into_iter().zip(&self.nodes))
            .map(|(mut angles, n)| {
                angles.sort_by(f64::total_cmp);
                let sum: f64 =
                    angles.iter().enumerate().map(|(i, a)| if i % 2 == 1 { *a } else { -a }).sum();
                n.place == Place::Inside
                    && !n.bend
                    && (angles.len() % 2 == 1
                        || (!angles.is_empty() && (sum - std::f64::consts::PI).abs() > 0.15))
            })
            .collect()
    }

    /// Fuera los vértices que no existen: donde dos trazos cortos se cruzan al prolongarlos, pegados
    /// a la línea que de verdad une a sus vecinos. Pasa en los anillos pequeños.
    fn drop_ghosts(&mut self, width: f64) {
        let mut near: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
        for e in &self.edges {
            near[e.a].push(e.b);
            near[e.b].push(e.a);
        }
        let ghost: Vec<bool> = (self.nodes.iter().zip(&near))
            .map(|(n, around)| {
                let [a, b] = around[..] else { return false };
                n.place == Place::Inside
                    && !n.bend
                    && near[a].contains(&b)
                    && super::sheet::from_segment(n.at, self.nodes[a].at, self.nodes[b].at)
                        <= 2.0 * width + 4.0
            })
            .collect();
        self.edges.retain(|e| !ghost[e.a] && !ghost[e.b]);
    }

    /// Fuera los pliegues que mueren en el papel y los nudos por los que solo pasa una línea.
    fn tidy(&mut self) {
        loop {
            let mut at: Vec<Vec<usize>> = vec![Vec::new(); self.nodes.len()];
            for (i, e) in self.edges.iter().enumerate() {
                at[e.a].push(i);
                at[e.b].push(i);
            }
            let inside = |k: usize| self.nodes[k].place == Place::Inside;
            if let Some(k) = (0..at.len()).find(|&k| inside(k) && at[k].len() == 1) {
                self.edges.swap_remove(at[k][0]);
                continue;
            }
            let straight = (0..at.len()).find(|&k| {
                inside(k) && !self.nodes[k].bend && at[k].len() == 2 && {
                    let [u, v] = [at[k][0], at[k][1]].map(|i| {
                        let e = self.edges[i];
                        let far = self.nodes[if e.a == k { e.b } else { e.a }].at;
                        let l = dist(far, self.nodes[k].at).max(1e-9);
                        ((far.0 - self.nodes[k].at.0) / l, (far.1 - self.nodes[k].at.1) / l, l)
                    });
                    let bend = cross((u.0, u.1), (v.0, v.1)).abs();
                    dot((u.0, u.1), (v.0, v.1)) < 0.0 && bend * u.2.min(v.2) < 2.5
                }
            });
            let Some(k) = straight else { break };
            let (i, j) = (at[k][0].min(at[k][1]), at[k][0].max(at[k][1]));
            let far = |e: Edge| if e.a == k { e.b } else { e.a };
            let (e, f) = (self.edges[i], self.edges[j]);
            let length = |e: Edge| dist(self.nodes[e.a].at, self.nodes[e.b].at);
            let main = if length(e) >= length(f) { e } else { f };
            let weak = e.weak || f.weak || e.kind != f.kind;
            self.edges.swap_remove(j);
            self.edges.swap_remove(i);
            let (a, b) = (far(e), far(f));
            let there =
                self.edges.iter().any(|g| (g.a, g.b) == (a, b) || (g.a, g.b) == (b, a)) || a == b;
            if !there {
                self.edges.push(Edge { a, b, weak, ..main });
            }
        }
        // Los nudos que se han quedado sin pliegues.
        let mut new = vec![usize::MAX; self.nodes.len()];
        for e in &self.edges {
            new[e.a] = 0;
            new[e.b] = 0;
        }
        let mut kept = Vec::new();
        for (k, n) in self.nodes.iter().enumerate() {
            if new[k] == 0 {
                new[k] = kept.len();
                kept.push(*n);
            }
        }
        self.nodes = kept;
        for e in &mut self.edges {
            (e.a, e.b) = (new[e.a], new[e.b]);
        }
    }
}

/// El punto que menos se aparta de todas las rectas.
fn meeting_point<'a>(strokes: impl Iterator<Item = &'a Stroke>, fallback: P) -> P {
    let (mut xx, mut xy, mut yy, mut x, mut y) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for s in strokes {
        let n = normal(s.dir);
        // Un trazo largo está mejor medido que uno corto.
        let w = s.len().min(200.0);
        let c = dot(n, s.at);
        xx += w * n.0 * n.0;
        xy += w * n.0 * n.1;
        yy += w * n.1 * n.1;
        x += w * c * n.0;
        y += w * c * n.1;
    }
    let det = xx * yy - xy * xy;
    if det <= 1e-6 * (xx + yy) * (xx + yy) {
        return fallback;
    }
    ((x * yy - y * xy) / det, (y * xx - x * xy) / det)
}

fn on_same_side(sheet: &Sheet, p: P, q: P) -> bool {
    let near = |r: P| {
        sheet.sides().any(|(a, b)| super::sheet::from_segment(r, a, b) <= super::sheet::ON_BORDER)
    };
    near(p) && near(q) && near(along(p, (q.0 - p.0, q.1 - p.1), 0.5))
}

/// Junta los trazos que son la misma recta: las rayas de una línea discontinua, o los trozos que
/// deja un cruce con mucha tinta.
fn join(strokes: Vec<Stroke>, width: f64) -> Vec<Line> {
    let mut order = strokes;
    order.sort_by(|a, b| b.len().total_cmp(&a.len()));
    let mut used = vec![false; order.len()];
    let mut joined: Vec<(Stroke, Vec<f64>)> = Vec::new();
    for i in 0..order.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut s = order[i];
        let mut gaps: Vec<f64> = Vec::new();
        loop {
            // El trozo alineado más cercano a cualquiera de los dos extremos.
            let next = (0..order.len())
                .filter(|&j| !used[j])
                .filter_map(|j| {
                    let o = &order[j];
                    let (t0, d0) = s.locate(o.point(o.from));
                    let (t1, d1) = s.locate(o.point(o.to));
                    let (lo, hi) = (t0.min(t1), t0.max(t1));
                    let gap = (s.from - hi).max(lo - s.to).max(0.0);
                    // Cuanto más lejos, más se nota el error de la dirección.
                    let spread = 1.2 + 0.8 * (gap + o.len()) / s.len().max(1.0);
                    let short = s.len().min(o.len());
                    let allowed = (3.0 * width + 3.0).max(1.2 * short).min(8.0 * width + 8.0);
                    (d0.abs() <= spread.min(2.5) && d1.abs() <= spread.min(2.5) && gap <= allowed)
                        .then_some((gap, j))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((gap, j)) = next else { break };
            used[j] = true;
            if gap > 0.0 {
                gaps.push(gap);
            }
            s = through(&s, &order[j]);
        }
        joined.push((s, gaps));
    }
    // El hueco de las rayas es el mismo en todo el dibujo. Con pocos no son rayas: son cruces.
    let mut all: Vec<f64> = joined.iter().flat_map(|(_, gaps)| gaps.iter().copied()).collect();
    all.sort_by(f64::total_cmp);
    let dash = if all.len() >= 6 { all[all.len() / 2] } else { 0.0 };
    let solid = width + 3.0;
    joined
        .into_iter()
        .map(|(stroke, gaps)| {
            // Un trozo corto y suelto puede ser una sola raya.
            let dashed = !gaps.is_empty() || stroke.len() < 6.0 * dash;
            let (gap, short) =
                if dashed { ((1.6 * dash + 2.0).max(solid), 2.5 * dash) } else { (solid, 0.0) };
            Line { stroke, gap, short }
        })
        .collect()
}

/// La recta que mejor pasa por los dos trazos, de punta a punta.
fn through(s: &Stroke, o: &Stroke) -> Stroke {
    let ends = [s.point(s.from), s.point(s.to), o.point(o.from), o.point(o.to)];
    let weights = [s.len(), s.len(), o.len(), o.len()];
    let sum: f64 = weights.iter().sum::<f64>().max(1e-9);
    let mean =
        |f: &dyn Fn(P) -> f64| ends.iter().zip(weights).map(|(&p, w)| w * f(p)).sum::<f64>() / sum;
    let c = (mean(&|p| p.0), mean(&|p| p.1));
    let xx = mean(&|p| (p.0 - c.0).powi(2));
    let yy = mean(&|p| (p.1 - c.1).powi(2));
    let xy = mean(&|p| (p.0 - c.0) * (p.1 - c.1));
    let a = 0.5 * (2.0 * xy).atan2(xx - yy);
    let line = Stroke { at: c, dir: (a.cos(), a.sin()), from: 0.0, to: 0.0 };
    let t = ends.map(|p| line.locate(p).0);
    let from = t.iter().copied().fold(f64::INFINITY, f64::min);
    let to = t.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Stroke { from, to, ..line }
}

/// La tinta más fuerte junto a `p`, en la perpendicular.
fn beside(ink: &Ink, p: P, n: P) -> (f64, P) {
    [-1.5, -1.0, -0.5, 0.0, 0.5, 1.0, 1.5]
        .iter()
        .map(|&d| {
            let q = along(p, n, d);
            (ink.strength_at(q), q)
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .expect("siete muestras")
}

/// ¿Hay tinta de `p` a `q` sin huecos mayores que `gap`? Las puntas no se miran: ahí hay cruces.
fn inked(ink: &Ink, p: P, q: P, width: f64, gap: f64) -> bool {
    let l = dist(p, q);
    if l < 1.0 {
        return false;
    }
    let u = ((q.0 - p.0) / l, (q.1 - p.1) / l);
    let trim = (width / 2.0 + 1.0).min(0.3 * l);
    let n = ((l - 2.0 * trim) / 0.5).ceil().max(3.0) as usize;
    let step = (l - 2.0 * trim) / n as f64;
    let (mut hole, mut dry) = (0.0f64, 0usize);
    for k in 0..=n {
        let at = along(p, u, trim + k as f64 * step);
        if beside(ink, at, normal(u)).0 > INK as f64 {
            hole = 0.0;
        } else {
            hole += step;
            dry += 1;
            if hole > gap {
                return false;
            }
        }
    }
    // Un tramo corto entero en un hueco permitido no tiene ninguna prueba a su favor.
    3 * dry <= 2 * (n + 1)
}

/// ¿La tinta corre de `p` a `q`, o solo la cruzan otras líneas?
fn runs_along(ink: &Ink, p: P, q: P, width: f64) -> bool {
    let l = dist(p, q);
    let u = ((q.0 - p.0) / l, (q.1 - p.1) / l);
    let n = l.ceil() as usize;
    let own = (0..n).filter(|&k| {
        let at = along(p, u, (k as f64 + 0.5) * l / n as f64);
        matches!(center(ink, width, at, normal(u)), Some((d, true)) if d.abs() <= 1.0)
    });
    own.count() as f64 >= 0.4 * n as f64
}

/// Monte o valle por el color de la tinta: rojo o azul. Otros colores, o el negro, no lo dicen.
fn color(ink: &Ink, p: P, q: P, width: f64) -> (Option<CreaseAssignment>, bool) {
    let l = dist(p, q).max(1e-9);
    let u = ((q.0 - p.0) / l, (q.1 - p.1) / l);
    let trim = (width + 1.0).min(0.3 * l);
    let n = ((l - 2.0 * trim) / 0.7).ceil().max(3.0) as usize;
    let mut sum = [0.0; 3];
    for k in 0..=n {
        let at = along(p, u, trim + k as f64 * (l - 2.0 * trim) / n as f64);
        let (strength, at) = beside(ink, at, normal(u));
        if strength > INK as f64 {
            for (s, c) in sum.iter_mut().zip(ink.color_at(at)) {
                *s += c;
            }
        }
    }
    let strength = sum.iter().fold(0.0f64, |m, c| m.max(c.abs()));
    if strength <= 0.0 {
        return (None, false);
    }
    let [r, g, b] = sum.map(|c| c / strength);
    let warm = r - b;
    // Verdes, naranjas y morados se usan para otras cosas: marcas, pliegues sin decidir…
    let green = g - (r + b) / 2.0;
    let plain = green < 0.12 && green > -0.95 && warm.abs() > 0.12;
    let kind = if warm > 0.0 { CreaseAssignment::Mountain } else { CreaseAssignment::Valley };
    (plain.then_some(kind), warm.abs() < 0.3)
}
