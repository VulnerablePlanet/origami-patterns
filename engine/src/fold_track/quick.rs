//! Pista RÁPIDA: el plegado como movimiento de placas rígidas, sin minimizar energía.
//!
//! La pista física ([`super::FoldTrackJob`]) minimiza una energía por fotograma sobre la malla fina
//! de la figura: es muy buena y muy cara (una rejilla de pliegues de 63 caras, 77 s; una de 425, más
//! de 80 s sin acabar). Aquí el movimiento sale de la GEOMETRÍA del plegado:
//!
//! 1. **Velocidades compatibles.** Cada pliegue sigue `tan(θ/2) = k·s`, con `s` de 0 (papel) a ∞
//!    (figura). En un vértice de grado 4 plano-plegable esa ley es EXACTA y fija el cociente de las
//!    `k`; en uno de grado mayor lo son las dos condiciones de cierre de primer orden: `Σ ±k·d = 0`
//!    con las direcciones del papel y `Σ ±(1/k)·d' = 0` con las de la figura. Se resuelven todas a
//!    la vez en `κ = ln k` (Gauss-Newton con gradiente conjugado). Un cruce de pliegues
//!    perpendiculares pide `k = 0`: la solución lo separa en el tiempo, primero uno y luego el otro,
//!    que es como se pliega a mano.
//! 2. **Giros.** Con los ángulos, el giro de cada cara sale por un árbol de caras. `cos θ` y `sin θ`
//!    son racionales en `tan(θ/2)`: en los dos extremos no hay error de redondeo que se note.
//! 3. **Posiciones.** Las placas giradas se cosen por mínimos cuadrados (`Σ |x − c − R·q|²` por
//!    cara). La matriz NO depende del fotograma: se factoriza UNA vez y cada fotograma son tres
//!    sustituciones. Donde el patrón no es rígidamente plegable, unas vueltas local/global (cada cara
//!    busca su giro, se vuelve a coser) reparten la flexión del papel.
//!
//! 4. **Continuidad.** Cada fotograma se calcula solo (no parte del anterior), así que se reparten
//!    entre hilos y el resultado no depende de cuántos haya. Donde el patrón no es rígido, dos
//!    fotogramas seguidos pueden caer en dos formas distintas de repartir la flexión: el salto se
//!    rellena y la película entera se cose también EN EL TIEMPO (cada fotograma tira de sus dos
//!    vecinos), con otra matriz constante.
//!
//! t = 0 es el papel plano y t = 1 la figura certificada, los
//! dos exactos. Lo que no controla es el choque del papel consigo mismo por el camino: se MIDE
//! (`metrics.pen_*`) y se avisa, como en la pista física de un patrón complejo.

use super::math::V3;
use super::mesh::{build_mesh, SimMesh};
use super::{
    empty_track, measure, FoldTrack, TrackLimit, TrackMetrics, TrackStatus, CONTINUITY_MAX,
};
use crate::cp::{CreaseAssignment, CreasePattern};
use crate::flat_figure::FinalFigure;
use crate::flat_layers::job::LayerParams;
use faer::linalg::solvers::Solve;
use faer::sparse::linalg::solvers::Llt;
use faer::sparse::{SparseColMat, Triplet};
use faer::Mat;
use nalgebra::{Matrix3, Point2, Vector2};
use std::collections::{BTreeMap, VecDeque};

/// Estirado (percentil 99 de las aristas de cara) por debajo del cual una pista rápida es tan buena
/// como la física: no hace falta calcular la otra. La física ronda el 0,5 %.
pub const QUICK_GOOD_STRAIN: f64 = 0.01;
/// Mayor desplazamiento buscado entre dos fotogramas (fracción de D).
const STEP_MAX: f64 = 0.015;
/// Fotogramas de la película que se CALCULA y tope de valores (f64) de sus posturas: ~160 MB. Una
/// postura solo lleva los vértices y las caras del patrón, así que aun con miles de caras hay
/// fotogramas de sobra para seguir el movimiento sin saltos.
const FILM_FRAMES: usize = 240;
const FILM_FLOATS: usize = 20_000_000;
/// Tope de valores (3 por nodo) de los fotogramas que se GUARDAN, con la malla fina: ~100 MB en f32
/// (la cuarta parte en la web, donde la pista además se copia para pasar del worker a la ventana).
/// Si no caben todos los calculados se guardan los justos, repartidos, y la ventana interpola.
const KEPT_FLOATS: usize = if cfg!(target_arch = "wasm32") { 6_500_000 } else { 26_000_000 };
/// Los que se guardan como poco, aunque pasen de ese tope.
const MIN_KEPT: usize = if cfg!(target_arch = "wasm32") { 24 } else { 48 };
/// Muestras iniciales de la barra, antes de partir los tramos largos.
const FIRST_SAMPLES: usize = 48;
/// Margen (en `ln tan(θ/2)`) a cada extremo: `e^-7` son 0,1° de papel plano o de figura.
const TAIL: f64 = 7.0;
/// Regularización de `κ`: cuánto prefiere que todos los pliegues vayan a la vez.
const SPEED_EPS: f64 = 1e-4;
const SPEED_DAMP: f64 = 1e-3;
const SPEED_ROUNDS: usize = 30;
const SPEED_MAX: f64 = 40.0;
/// Peso con que el giro de una cara tira del de su vecina para sostener el ángulo del pliegue.
const HINGE_WEIGHT: f64 = 0.03;
/// Las vueltas local/global paran cuando el estirado baja de aquí.
const STRAIN_TARGET: f64 = 2e-3;
/// Hondura (fracción de D) a partir de la que dos caras cuentan como que se atraviesan: por debajo
/// son capas que se tocan.
const DEEP: f64 = 2e-3;
/// Tramo de la barra (en `u`) que ya no se parte: si el papel aún salta ahí, es un cambio de forma.
const SHORTEST: f64 = 0.02;
/// Cuánto tira cada fotograma de sus vecinos al coser la película, y vueltas de cosido.
const TIME_PULL: f64 = 30.0;
const TIME_ROUNDS: usize = 80;
/// Fotogramas en los que se mide el traspaso, como mucho.
const PEN_SAMPLES: usize = 48;

/// Pliegue entre dos caras: `left` lo recorre de `a` a `b`.
struct Fold {
    left: usize,
    right: usize,
    a: usize,
    b: usize,
    /// Dirección unidad `a → b` en el papel y largo (unidades de D).
    dir: Vector2<f64>,
    len: f64,
    /// +1 valle, −1 monte, 0 arista que no se pliega.
    sign: f64,
}

/// Giro de una cara, por columnas.
type Rot = [V3; 3];

fn mul(r: &Rot, c: V3) -> V3 {
    r[0] * c.x + r[1] * c.y + r[2] * c.z
}

/// `R·Q` con `Q` por columnas.
fn compose(r: &Rot, q: &Rot) -> Rot {
    [mul(r, q[0]), mul(r, q[1]), mul(r, q[2])]
}

fn transpose(q: &Rot) -> Rot {
    [
        V3::new(q[0].x, q[1].x, q[2].x),
        V3::new(q[0].y, q[1].y, q[2].y),
        V3::new(q[0].z, q[1].z, q[2].z),
    ]
}

/// El giro que lleva la cara derecha de `f` a la izquierda, con `(cos θ, sin θ)`: −θ sobre el eje
/// (un valle levanta la cara derecha hacia el anverso, +z).
fn hinge_rotation(f: &Fold, c: f64, s: f64) -> Rot {
    let (x, y, v, q) = (f.dir.x, f.dir.y, 1.0 - c, -s);
    [
        V3::new(c + v * x * x, v * x * y, -q * y),
        V3::new(v * x * y, c + v * y * y, q * x),
        V3::new(q * y, -q * x, c),
    ]
}

/// Posición de la barra: `s = e^u`, o uno de los dos extremos exactos.
#[derive(Clone, Copy, PartialEq, Debug)]
enum At {
    Paper,
    U(f64),
    Figure,
}

impl Fold {
    /// `(cos θ, sin θ)` con signo del pliegue en `at`; `k` es su `ln k`.
    fn angle(&self, at: At, k: f64) -> (f64, f64) {
        match at {
            _ if self.sign == 0.0 => (1.0, 0.0),
            At::Paper => (1.0, 0.0),
            At::Figure => (-1.0, 0.0),
            At::U(u) => {
                let t = (u + k).clamp(-60.0, 60.0).exp();
                let d = 1.0 + t * t;
                ((1.0 - t * t) / d, self.sign * 2.0 * t / d)
            }
        }
    }

    /// Fracción del ángulo (0 papel, 1 figura).
    fn progress(at: At, k: f64) -> f64 {
        match at {
            At::Paper => 0.0,
            At::Figure => 1.0,
            At::U(u) => 2.0 * (u + k).clamp(-60.0, 60.0).exp().atan() / std::f64::consts::PI,
        }
    }
}

/// Las placas: caras del patrón, cómo se tocan y la matriz de coserlas.
struct Panels {
    /// Vértices en el papel (unidades de D).
    p: Vec<Point2<f64>>,
    faces: Vec<Vec<usize>>,
    /// Por cara: vértices relativos a su centro y peso (inverso de su tamaño al cuadrado).
    local: Vec<Vec<Vector2<f64>>>,
    center: Vec<Vector2<f64>>,
    weight: Vec<f64>,
    folds: Vec<Fold>,
    face_folds: Vec<Vec<(usize, bool)>>,
    /// Árbol desde la raíz: (madre, hija, pliegue, ¿la hija es la derecha?).
    tree: Vec<(usize, usize, usize, bool)>,
    root: usize,
    /// Aristas de cara y su largo.
    edges: Vec<(usize, usize, f64)>,
    solver: Llt<usize, f64>,
}

/// Una postura: vértices y giro de cada cara, con la raíz quieta en el papel.
struct Pose {
    x: Vec<V3>,
    r: Vec<Rot>,
}

const IDENTITY: Rot = [V3::new(1.0, 0.0, 0.0), V3::new(0.0, 1.0, 0.0), V3::new(0.0, 0.0, 1.0)];

impl Panels {
    /// `None` si las caras no forman una sola pieza unida por aristas (un corte la parte) o el
    /// sistema no se puede resolver: entonces no hay pista rápida.
    fn new(cp: &CreasePattern, d: f64, flipped: &[bool]) -> Option<Panels> {
        if cp.faces.is_empty() || flipped.len() != cp.faces.len() {
            return None;
        }
        let p: Vec<Point2<f64>> = cp.vertices.iter().map(|v| v.position / d).collect();
        let mut faces = Vec::with_capacity(cp.faces.len());
        for f in &cp.faces {
            let mut vs = f.vertices.clone();
            if vs.len() < 3 || vs.iter().any(|&v| v >= p.len()) {
                return None;
            }
            let area: f64 = (0..vs.len())
                .map(|k| p[vs[k]].coords.perp(&p[vs[(k + 1) % vs.len()]].coords))
                .sum();
            if area < 0.0 {
                vs.reverse();
            }
            faces.push(vs);
        }
        let mut side: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        for (i, f) in faces.iter().enumerate() {
            for k in 0..f.len() {
                side.insert((f[k], f[(k + 1) % f.len()]), i);
            }
        }
        let mut folds = Vec::new();
        let mut face_folds = vec![Vec::new(); faces.len()];
        for c in &cp.creases {
            let (Some(&left), Some(&right)) = (side.get(&(c.v0, c.v1)), side.get(&(c.v1, c.v0)))
            else {
                continue;
            };
            let sign = match c.assignment {
                CreaseAssignment::Valley => 1.0,
                CreaseAssignment::Mountain => -1.0,
                CreaseAssignment::Cut => return None,
                _ => 0.0,
            };
            let e = p[c.v1] - p[c.v0];
            let len = e.norm();
            if len <= 0.0 || left == right {
                return None;
            }
            face_folds[left].push((folds.len(), true));
            face_folds[right].push((folds.len(), false));
            folds.push(Fold { left, right, a: c.v0, b: c.v1, dir: e / len, len, sign });
        }
        let mut center = Vec::with_capacity(faces.len());
        let mut local = Vec::with_capacity(faces.len());
        let mut weight = Vec::with_capacity(faces.len());
        for f in &faces {
            let c = f.iter().fold(Vector2::zeros(), |a, &v| a + p[v].coords) / f.len() as f64;
            let q: Vec<Vector2<f64>> = f.iter().map(|&v| p[v].coords - c).collect();
            let r2: f64 = q.iter().map(|q| q.norm_squared()).sum();
            if r2 <= 0.0 || r2.is_nan() {
                return None;
            }
            center.push(c);
            local.push(q);
            weight.push(1.0 / r2);
        }
        // la raíz mira hacia arriba en la figura (así también en el papel) y está en el centro
        let mid = p.iter().fold(Vector2::zeros(), |a, q| a + q.coords) / p.len() as f64;
        let root = (0..faces.len()).min_by(|&a, &b| {
            let key = |f: usize| (flipped[f], (center[f] - mid).norm_squared());
            let ((fa, da), (fb, db)) = (key(a), key(b));
            fa.cmp(&fb).then(da.total_cmp(&db))
        })?;
        if flipped[root] {
            return None;
        }
        let mut tree = Vec::with_capacity(faces.len());
        let mut seen = vec![false; faces.len()];
        seen[root] = true;
        let mut queue = VecDeque::from([root]);
        while let Some(f) = queue.pop_front() {
            for &(e, is_left) in &face_folds[f] {
                let g = if is_left { folds[e].right } else { folds[e].left };
                if !seen[g] {
                    seen[g] = true;
                    tree.push((f, g, e, is_left));
                    queue.push_back(g);
                }
            }
        }
        if seen.iter().any(|s| !s) {
            return None;
        }
        let mut lengths: BTreeMap<(usize, usize), f64> = BTreeMap::new();
        for f in &faces {
            for k in 0..f.len() {
                let (a, b) = (f[k], f[(k + 1) % f.len()]);
                lengths.insert((a.min(b), a.max(b)), (p[a] - p[b]).norm());
            }
        }
        let edges = lengths.into_iter().map(|((a, b), l)| (a, b, l)).collect();
        let solver = sew_matrix(&faces, &weight, root, p.len(), 0.0)?;
        Some(Panels {
            p,
            faces,
            local,
            center,
            weight,
            folds,
            face_folds,
            tree,
            root,
            edges,
            solver,
        })
    }

    /// Cose las caras giradas: la raíz, quieta en el papel.
    fn sew(&self, r: &[Rot]) -> Vec<V3> {
        self.sew_with(r, &self.solver, |_| V3::zeros())
    }

    /// Como [`Panels::sew`] con la matriz `solver` y un tirón `pull(v)` en cada vértice.
    fn sew_with(&self, r: &[Rot], solver: &Llt<usize, f64>, pull: impl Fn(usize) -> V3) -> Vec<V3> {
        let mut b = Mat::<f64>::zeros(self.p.len(), 3);
        for (f, vs) in self.faces.iter().enumerate() {
            let (rf, w) = (&r[f], self.weight[f]);
            let c = if f == self.root { self.center[f] } else { Vector2::zeros() };
            for (&v, q) in vs.iter().zip(&self.local[f]) {
                let t = (rf[0] * q.x + rf[1] * q.y + V3::new(c.x, c.y, 0.0)) * w;
                b[(v, 0)] += t.x;
                b[(v, 1)] += t.y;
                b[(v, 2)] += t.z;
            }
        }
        for v in 0..self.p.len() {
            let t = pull(v);
            b[(v, 0)] += t.x;
            b[(v, 1)] += t.y;
            b[(v, 2)] += t.z;
        }
        solver.solve_in_place(b.as_mut());
        (0..self.p.len()).map(|v| V3::new(b[(v, 0)], b[(v, 1)], b[(v, 2)])).collect()
    }

    /// Percentil 99 del estirado de las aristas de cara.
    fn strain(&self, x: &[V3]) -> f64 {
        let mut s: Vec<f64> = self
            .edges
            .iter()
            .filter(|e| e.2 >= 1e-3)
            .map(|&(a, b, l)| ((x[a] - x[b]).norm() / l - 1.0).abs())
            .collect();
        if s.is_empty() {
            return 0.0;
        }
        let k = ((s.len() as f64 * 0.99) as usize).min(s.len() - 1);
        *s.select_nth_unstable_by(k, |a, b| a.total_cmp(b)).1
    }

    /// El giro de cada pliegue en `at`.
    fn hinges(&self, k: &[f64], at: At) -> Vec<Rot> {
        let turn = |(f, &k): (&Fold, &f64)| {
            let (c, s) = f.angle(at, k);
            hinge_rotation(f, c, s)
        };
        self.folds.iter().zip(k).map(turn).collect()
    }

    /// La postura en `at` con las velocidades `k`, con hasta `rounds` vueltas local/global.
    fn pose(&self, k: &[f64], at: At, rounds: usize) -> Pose {
        let q = self.hinges(k, at);
        let mut r = vec![IDENTITY; self.faces.len()];
        for &(f, g, e, right) in &self.tree {
            r[g] = if right { compose(&r[f], &q[e]) } else { compose(&r[f], &transpose(&q[e])) };
        }
        let mut x = self.sew(&r);
        if matches!(at, At::Paper | At::Figure) {
            return Pose { x, r };
        }
        for _ in 0..rounds {
            if self.strain(&x) <= STRAIN_TARGET {
                break;
            }
            r = (0..self.faces.len()).map(|f| self.best_rotation(f, &x, &r, Some(&q))).collect();
            x = self.sew(&r);
        }
        Pose { x, r }
    }

    /// El giro que mejor lleva la cara `f` a donde están sus vértices y, con `q`, con un tirón flojo
    /// de sus vecinas por el ángulo del pliegue. Solo hacen falta las dos primeras columnas (la cara es
    /// plana): el par ortonormal más cercano a una matriz 3×2 tiene fórmula cerrada.
    fn best_rotation(&self, f: usize, x: &[V3], r: &[Rot], q: Option<&[Rot]>) -> Rot {
        let vs = &self.faces[f];
        let mean = vs.iter().fold(V3::zeros(), |a, &v| a + x[v]) / vs.len() as f64;
        let (mut s0, mut s1) = (V3::zeros(), V3::zeros());
        for (&v, l) in vs.iter().zip(&self.local[f]) {
            let dx = (x[v] - mean) * self.weight[f];
            s0 += dx * l.x;
            s1 += dx * l.y;
        }
        for (&(e, is_left), q) in self.face_folds[f].iter().flat_map(|e| q.map(|q| (e, q))) {
            let w = HINGE_WEIGHT * self.folds[e].len;
            let want = if is_left {
                let t = transpose(&q[e]);
                [mul(&r[self.folds[e].right], t[0]), mul(&r[self.folds[e].right], t[1])]
            } else {
                [mul(&r[self.folds[e].left], q[e][0]), mul(&r[self.folds[e].left], q[e][1])]
            };
            s0 += want[0] * w;
            s1 += want[1] * w;
        }
        let (a, b, d) = (s0.norm_squared(), s0.dot(&s1), s1.norm_squared());
        let det = (a * d - b * b).max(0.0).sqrt();
        let tr = (a + d + 2.0 * det).sqrt();
        if det <= 1e-12 * (a + d) || !tr.is_finite() {
            return r[f];
        }
        let i = 1.0 / (det * tr);
        let c0 = (s0 * (d + det) - s1 * b) * i;
        let c1 = (s1 * (a + det) - s0 * b) * i;
        [c0, c1, c0.cross(&c1)]
    }
}

/// La matriz de coser: por cara, cada vértice contra la media de la cara; la raíz, contra el sitio.
/// `pull` se suma a la diagonal (el tirón de los fotogramas vecinos).
fn sew_matrix(
    faces: &[Vec<usize>],
    weight: &[f64],
    root: usize,
    n: usize,
    pull: f64,
) -> Option<Llt<usize, f64>> {
    let mut t: Vec<Triplet<usize, usize, f64>> = Vec::new();
    let mut used = vec![false; n];
    for (f, vs) in faces.iter().enumerate() {
        let mean = if f == root { 0.0 } else { weight[f] / vs.len() as f64 };
        for (i, &a) in vs.iter().enumerate() {
            used[a] = true;
            for (j, &b) in vs.iter().enumerate() {
                let v = if i == j { weight[f] } else { 0.0 } - mean;
                if v != 0.0 {
                    t.push(Triplet::new(a, b, v));
                }
            }
        }
    }
    // un vértice sin cara no estorba: se queda en el origen
    t.extend((0..n).map(|v| Triplet::new(v, v, if used[v] { pull } else { 1.0 })));
    let m = SparseColMat::<usize, f64>::try_new_from_triplets(n, n, &t).ok()?;
    m.sp_cholesky(faer::Side::Lower).ok()
}

/// Media arista de un vértice interior: pliegue, sentido (sale o entra) y su dirección en el papel
/// y en la figura.
struct Spoke {
    vertex: usize,
    fold: usize,
    /// Dirección × sentido × signo del pliegue, en el papel y en la figura.
    dir: [Vector2<f64>; 2],
}

/// `ln k` de cada pliegue que mejor cierra los vértices, con las condiciones de los extremos
/// `ends` (`[papel, figura]`).
fn speeds(panels: &Panels, spokes: &[Spoke], vertices: usize, ends: [bool; 2]) -> Vec<f64> {
    let n = panels.folds.len();
    let mut k = vec![0.0; n];
    if spokes.is_empty() {
        return k;
    }
    let mut g: Vec<(usize, usize, Vector2<f64>)> = Vec::with_capacity(2 * spokes.len());
    for _ in 0..SPEED_ROUNDS {
        g.clear();
        for (e, sense) in [(0usize, 1.0f64), (1, -1.0)] {
            if !ends[e] {
                continue;
            }
            let mut top = vec![0.0f64; vertices];
            for s in spokes {
                top[s.vertex] = top[s.vertex].max((sense * k[s.fold]).exp());
            }
            for s in spokes {
                let v = (sense * k[s.fold]).exp() / top[s.vertex];
                g.push((e * vertices + s.vertex, s.fold, s.dir[e] * v));
            }
        }
        // residuo por vértice y extremo, y su derivada (∂/∂κ = ±el propio término)
        let sense = |row: usize| if row < vertices { 1.0 } else { -1.0 };
        let mut res = vec![Vector2::zeros(); 2 * vertices];
        for &(row, _, v) in &g {
            res[row] += v;
        }
        let mut rhs: Vec<f64> = k.iter().map(|k| -SPEED_EPS * k).collect();
        let mut diag = vec![SPEED_EPS + SPEED_DAMP; n];
        for &(row, f, v) in &g {
            rhs[f] -= sense(row) * v.dot(&res[row]);
            diag[f] += v.norm_squared();
        }
        let apply = |x: &[f64]| -> Vec<f64> {
            let mut jx = vec![Vector2::zeros(); 2 * vertices];
            for &(row, f, v) in &g {
                jx[row] += v * (sense(row) * x[f]);
            }
            let mut y: Vec<f64> = x.iter().map(|x| (SPEED_EPS + SPEED_DAMP) * x).collect();
            for &(row, f, v) in &g {
                y[f] += sense(row) * v.dot(&jx[row]);
            }
            y
        };
        let step = conjugate_gradient(apply, &rhs, &diag);
        let big = step.iter().fold(0.0f64, |m, s| m.max(s.abs()));
        if !big.is_finite() {
            break;
        }
        let scale = if big > 1.0 { 1.0 / big } else { 1.0 };
        for (k, s) in k.iter_mut().zip(&step) {
            *k = (*k + scale * s).clamp(-SPEED_MAX, SPEED_MAX);
        }
        if big < 1e-3 {
            break;
        }
    }
    // el centro de la barra, en el pliegue mediano
    let mut mid: Vec<f64> =
        k.iter().zip(&panels.folds).filter(|(_, f)| f.sign != 0.0).map(|(k, _)| *k).collect();
    if !mid.is_empty() {
        let h = mid.len() / 2;
        let m = *mid.select_nth_unstable_by(h, |a, b| a.total_cmp(b)).1;
        k.iter_mut().for_each(|k| *k -= m);
    }
    k
}

/// Gradiente conjugado con precondicionador diagonal.
fn conjugate_gradient(apply: impl Fn(&[f64]) -> Vec<f64>, b: &[f64], diag: &[f64]) -> Vec<f64> {
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let mut x = vec![0.0; b.len()];
    let mut r = b.to_vec();
    let mut z: Vec<f64> = r.iter().zip(diag).map(|(r, d)| r / d).collect();
    let mut p = z.clone();
    let mut rz = dot(&r, &z);
    let stop = 1e-8 * rz;
    for _ in 0..400 {
        if rz <= stop || rz <= 0.0 {
            break;
        }
        let ap = apply(&p);
        let a = rz / dot(&p, &ap);
        for i in 0..x.len() {
            x[i] += a * p[i];
            r[i] -= a * ap[i];
            z[i] = r[i] / diag[i];
        }
        let next = dot(&r, &z);
        let beta = next / rz;
        for (p, z) in p.iter_mut().zip(&z) {
            *p = z + beta * *p;
        }
        rz = next;
    }
    x
}

/// Las medias aristas de los vértices interiores y cuántos hay.
fn spokes_of(cp: &CreasePattern, panels: &Panels) -> (Vec<Spoke>, usize) {
    let folded = panels.pose(&vec![0.0; panels.folds.len()], At::Figure, 0).x;
    let mut index: BTreeMap<usize, usize> = BTreeMap::new();
    let mut out = Vec::new();
    for (i, f) in panels.folds.iter().enumerate() {
        if f.sign == 0.0 {
            continue;
        }
        let e = (folded[f.b] - folded[f.a]).xy();
        let to = if e.norm() > 0.0 { e / e.norm() } else { Vector2::zeros() };
        for (v, way) in [(f.a, f.sign), (f.b, -f.sign)] {
            if cp.vertices[v].is_boundary {
                continue;
            }
            let next = index.len();
            let vertex = *index.entry(v).or_insert(next);
            out.push(Spoke { vertex, fold: i, dir: [f.dir * way, to * way] });
        }
    }
    (out, index.len())
}

/// `f` sobre `items`, repartido entre `threads` hilos en nativo; el orden y el resultado no
/// dependen de cuántos.
fn spread<T: Sync, U: Send>(items: &[T], threads: usize, f: impl Fn(&T) -> U + Sync) -> Vec<U> {
    #[cfg(not(target_arch = "wasm32"))]
    if threads > 1 && items.len() > 1 {
        let next = std::sync::atomic::AtomicUsize::new(0);
        let workers = threads.min(items.len());
        let mut parts: Vec<(usize, U)> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    s.spawn(|| {
                        let mut mine = Vec::new();
                        loop {
                            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some(item) = items.get(i) else { break mine };
                            mine.push((i, f(item)));
                        }
                    })
                })
                .collect();
            handles.into_iter().flat_map(|h| h.join().expect("hilo de la pista rápida")).collect()
        });
        parts.sort_by_key(|p| p.0);
        return parts.into_iter().map(|p| p.1).collect();
    }
    let _ = threads;
    items.iter().map(f).collect()
}

/// Los nodos de la malla fina sobre las placas: cada uno, combinación de los vértices de su cara
/// (coordenadas de valor medio: exactas en las aristas, así que dos caras vecinas coinciden).
struct Skin {
    start: Vec<u32>,
    vertex: Vec<u32>,
    weight: Vec<f64>,
}

impl Skin {
    fn new(mesh: &SimMesh, panels: &Panels) -> Skin {
        let mut face = vec![usize::MAX; mesh.paper.len()];
        for (t, &f) in mesh.tris.iter().zip(&mesh.tri_face) {
            for &n in t {
                face[n] = face[n].min(f);
            }
        }
        let mut skin = Skin { start: vec![0], vertex: Vec::new(), weight: Vec::new() };
        for (p, &f) in mesh.paper.iter().zip(&face) {
            if let Some(vs) = panels.faces.get(f) {
                let poly: Vec<Point2<f64>> = vs.iter().map(|&v| panels.p[v]).collect();
                for (w, &v) in mean_value(&poly, *p).into_iter().zip(vs) {
                    if w != 0.0 {
                        skin.vertex.push(v as u32);
                        skin.weight.push(w);
                    }
                }
            }
            skin.start.push(skin.vertex.len() as u32);
        }
        skin
    }

    /// `Σ w·value(v)` del nodo `i`.
    fn at(&self, i: usize, value: impl Fn(usize) -> V3) -> V3 {
        let (a, b) = (self.start[i] as usize, self.start[i + 1] as usize);
        (a..b).fold(V3::zeros(), |s, j| s + value(self.vertex[j] as usize) * self.weight[j])
    }
}

/// Coordenadas de valor medio de `p` en el polígono convexo `poly`.
fn mean_value(poly: &[Point2<f64>], p: Point2<f64>) -> Vec<f64> {
    let n = poly.len();
    let mut w = vec![0.0; n];
    let d: Vec<Vector2<f64>> = poly.iter().map(|q| q - p).collect();
    let r: Vec<f64> = d.iter().map(|d| d.norm()).collect();
    const NEAR: f64 = 1e-9;
    if let Some(i) = (0..n).find(|&i| r[i] <= NEAR) {
        w[i] = 1.0;
        return w;
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let e = poly[j] - poly[i];
        let len = e.norm();
        let s = -d[i].dot(&e) / (len * len);
        if (e.perp(&d[i]) / len).abs() <= NEAR && (0.0..=1.0).contains(&s) {
            w[i] = 1.0 - s;
            w[j] = s;
            return w;
        }
    }
    let half: Vec<f64> = (0..n)
        .map(|i| {
            let j = (i + 1) % n;
            (r[i] * r[j] - d[i].dot(&d[j])) / d[i].perp(&d[j])
        })
        .collect();
    let mut sum = 0.0;
    for i in 0..n {
        w[i] = (half[(i + n - 1) % n] + half[i]) / r[i];
        sum += w[i];
    }
    w.iter_mut().for_each(|w| *w /= sum);
    w
}

/// ¿Se atraviesan a fondo? Cada triángulo deja a los dos lados del otro más de [`DEEP`].
fn deep(ta: [usize; 3], tb: [usize; 3], x: &[V3]) -> bool {
    let crosses = |s: [usize; 3], t: [usize; 3]| {
        let n = (x[s[1]] - x[s[0]]).cross(&(x[s[2]] - x[s[0]]));
        let l = n.norm();
        if l <= 0.0 {
            return false;
        }
        let h = t.map(|v| (x[v] - x[s[0]]).dot(&n) / l);
        let (lo, hi) = h.iter().fold((0.0f64, 0.0f64), |(a, b), &h| (a.min(h), b.max(h)));
        hi.min(-lo) > DEEP
    };
    crosses(ta, tb) && crosses(tb, ta)
}

/// La pista rápida de la figura certificada `figure` del patrón convexificado `cp`
/// (`FinalFigureJob::convex_input`).
///
/// `None` si `keep_going` dijo que no a mitad. Si el patrón no admite el método (papel partido por
/// un corte, malla que no se puede construir) la pista sale [`TrackStatus::Unavailable`].
///
/// El estirado del movimiento va en `metrics.strain_motion_p99_max`: por debajo de
/// [`QUICK_GOOD_STRAIN`] el patrón pliega de forma prácticamente rígida y esta pista vale por la
/// física.
pub fn quick_track(
    cp: &CreasePattern,
    figure: &FinalFigure,
    threads: usize,
    keep_going: &(dyn Fn() -> bool + Sync),
) -> Option<FoldTrack> {
    track_keeping(cp, figure, threads, keep_going, |nodes| {
        (KEPT_FLOATS / (3 * nodes.max(1))).max(MIN_KEPT)
    })
}

/// [`quick_track`] guardando `kept(nodos)` fotogramas como mucho.
fn track_keeping(
    cp: &CreasePattern,
    figure: &FinalFigure,
    threads: usize,
    keep_going: &(dyn Fn() -> bool + Sync),
    kept: impl Fn(usize) -> usize,
) -> Option<FoldTrack> {
    let none = |limit: TrackLimit| {
        let m = TrackMetrics { quick: true, ..Default::default() };
        Some(empty_track(TrackStatus::Unavailable { reason: limit }, m, 0.0))
    };
    let mesh = match build_mesh(cp, &figure.figure, LayerParams::default().rel_tolerance) {
        Ok(m) => m,
        Err(p) => return none(TrackLimit::BadMesh(p.into())),
    };
    if !keep_going() {
        return None;
    }
    let Some(panels) = Panels::new(cp, mesh.d, &figure.face_flipped) else {
        return none(TrackLimit::BadMesh(super::MeshKind::Empty));
    };
    let pose_floats = 3 * panels.p.len() + 9 * panels.faces.len();
    let cap = (FILM_FLOATS / pose_floats.max(1)).clamp(MIN_KEPT, FILM_FRAMES);
    let (spokes, vertices) = spokes_of(cp, &panels);
    // Las dos condiciones de cierre a la vez es lo correcto y un patrón rígido acaba ahí. Si no lo
    // es, no las cumple ninguna ley: se prueban también por separado y gana la película que, sin
    // saltos, menos estira el papel.
    let mut best: Option<(Film, (bool, f64))> = None;
    for ends in [[true, true], [true, false], [false, true]] {
        let k = speeds(&panels, &spokes, vertices, ends);
        let film = Film::shoot(&panels, k, cap, threads, keep_going)?;
        let score = (film.widest() > CONTINUITY_MAX, film.strain(&panels, threads));
        if best.as_ref().is_none_or(|b| score < b.1) {
            best = Some((film, score));
        }
        if best.as_ref().is_some_and(|b| !b.1 .0 && b.1 .1 <= 0.5 * QUICK_GOOD_STRAIN) {
            break;
        }
    }
    let (film, _) = best?;
    Some(build(cp, figure, &mesh, &panels, film, kept(mesh.paper.len()), threads))
}

/// Una película completa: las velocidades de los pliegues y sus posturas, del papel a la figura.
struct Film {
    k: Vec<f64>,
    frames: Vec<(At, Pose)>,
}

impl Film {
    /// Las posturas de la barra con las velocidades `k`, sin saltos y con `cap` fotogramas como
    /// mucho (alguno más si hay que rellenar un salto). `None` si se canceló.
    fn shoot(
        panels: &Panels,
        k: Vec<f64>,
        cap: usize,
        threads: usize,
        keep_going: &(dyn Fn() -> bool + Sync),
    ) -> Option<Film> {
        // vueltas local/global por fotograma: muchas en un patrón pequeño, pocas en uno enorme
        let rounds = (60_000 / panels.faces.len()).clamp(10, 200);
        let solve = |list: &[At]| {
            let one = |&a: &At| keep_going().then(|| panels.pose(&k, a, rounds));
            spread(list, threads, one).into_iter().collect::<Option<Vec<Pose>>>()
        };
        // muestras de la barra; los tramos cortos se funden y los largos se parten
        let reach = k.iter().fold(0.0f64, |m, k| m.max(k.abs())) + TAIL;
        let mut at = vec![At::Paper];
        at.extend(
            (0..FIRST_SAMPLES)
                .map(|i| -reach + 2.0 * reach * i as f64 / (FIRST_SAMPLES - 1) as f64)
                .map(At::U),
        );
        at.push(At::Figure);
        let poses = solve(&at)?;
        let mut frames: Vec<(At, Pose)> = at.into_iter().zip(poses).collect();
        thin(&mut frames);
        loop {
            let mut gaps: Vec<(f64, At)> = frames
                .windows(2)
                .filter_map(|w| match (w[0].0, w[1].0) {
                    (At::U(a), At::U(b)) if b - a > SHORTEST => {
                        Some((gap(&w[0].1, &w[1].1), At::U(0.5 * (a + b))))
                    }
                    _ => None,
                })
                .filter(|g| g.0 > STEP_MAX)
                .collect();
            let room = cap.saturating_sub(frames.len());
            if gaps.is_empty() || room == 0 {
                break;
            }
            gaps.sort_by(|a, b| b.0.total_cmp(&a.0).then(order(a.1).total_cmp(&order(b.1))));
            gaps.truncate(room);
            let list: Vec<At> = gaps.into_iter().map(|g| g.1).collect();
            let poses = solve(&list)?;
            frames.extend(list.into_iter().zip(poses));
            frames.sort_by(|a, b| order(a.0).total_cmp(&order(b.0)));
        }
        let mut film = Film { k, frames };
        film.sew_in_time(panels, cap, threads, keep_going)?;
        Some(film)
    }

    /// Mayor desplazamiento de un vértice entre dos fotogramas seguidos.
    fn widest(&self) -> f64 {
        self.frames.windows(2).map(|w| gap(&w[0].1, &w[1].1)).fold(0.0f64, f64::max)
    }

    /// Mayor estirado de sus fotogramas.
    fn strain(&self, panels: &Panels, threads: usize) -> f64 {
        spread(&self.frames, threads, |f| panels.strain(&f.1.x)).into_iter().fold(0.0f64, f64::max)
    }

    /// Quita los saltos: rellena cada uno con fotogramas intermedios y cose la película en el tiempo,
    /// alternando los fotogramas pares y los impares (así cada mitad se reparte entre hilos). No hace
    /// nada si no hay ninguno, que es lo normal en un patrón rígido. `None` si se canceló.
    fn sew_in_time(
        &mut self,
        panels: &Panels,
        cap: usize,
        threads: usize,
        keep_going: &(dyn Fn() -> bool + Sync),
    ) -> Option<()> {
        if self.widest() <= CONTINUITY_MAX {
            return Some(());
        }
        let total: f64 = self.frames.windows(2).map(|w| gap(&w[0].1, &w[1].1)).sum();
        let step = (0.8 * STEP_MAX).max(total / cap as f64);
        let mut film: Vec<(At, Pose)> = Vec::with_capacity(cap);
        for next in self.frames.drain(..) {
            if let Some((at, last)) = film.last() {
                let n = (gap(last, &next.1) / step).ceil().max(1.0) as usize;
                let u = |at: At, other: At| match (at, other) {
                    (At::U(u), _) => u,
                    (At::Paper, At::U(u)) => u - 1.0,
                    (_, At::U(u)) => u + 1.0,
                    _ => 0.0,
                };
                let (from, to) = (u(*at, next.0), u(next.0, *at));
                let between: Vec<(At, Pose)> = (1..n)
                    .map(|j| {
                        let a = j as f64 / n as f64;
                        let x = last.x.iter().zip(&next.1.x).map(|(p, q)| p * (1.0 - a) + q * a);
                        let near = if a < 0.5 { &last.r } else { &next.1.r };
                        (At::U(from + (to - from) * a), Pose { x: x.collect(), r: near.clone() })
                    })
                    .collect();
                film.extend(between);
            }
            film.push(next);
        }
        let solver =
            sew_matrix(&panels.faces, &panels.weight, panels.root, panels.p.len(), 2.0 * TIME_PULL);
        let Some(solver) = solver else {
            self.frames = film;
            return Some(());
        };
        let last = film.len() - 1;
        let rounds = (4_000_000 / (film.len() * panels.faces.len()).max(1)).clamp(10, TIME_ROUNDS);
        for _ in 0..rounds {
            for start in [1, 2] {
                if !keep_going() {
                    return None;
                }
                let turn: Vec<usize> = (start..last).step_by(2).collect();
                let moved = spread(&turn, threads, |&i| {
                    let old = &film[i].1;
                    let r: Vec<Rot> = (0..panels.faces.len())
                        .map(|f| panels.best_rotation(f, &old.x, &old.r, None))
                        .collect();
                    let (a, b) = (&film[i - 1].1.x, &film[i + 1].1.x);
                    let x = panels.sew_with(&r, &solver, |v| (a[v] + b[v]) * TIME_PULL);
                    Pose { x, r }
                });
                for (i, pose) in turn.into_iter().zip(moved) {
                    film[i].1 = pose;
                }
            }
        }
        self.frames = film;
        Some(())
    }
}

fn gap(a: &Pose, b: &Pose) -> f64 {
    measure::max_displacement(&a.x, &b.x)
}

fn order(at: At) -> f64 {
    match at {
        At::Paper => f64::NEG_INFINITY,
        At::U(u) => u,
        At::Figure => f64::INFINITY,
    }
}

/// Quita los fotogramas que casi repiten el anterior (los extremos se quedan).
fn thin(frames: &mut Vec<(At, Pose)>) {
    let mut kept: Vec<(At, Pose)> = Vec::with_capacity(frames.len());
    for f in frames.drain(..) {
        if f.0 == At::Figure {
            while kept.len() > 1
                && kept
                    .last()
                    .is_some_and(|l| measure::max_displacement(&l.1.x, &f.1.x) < 0.25 * STEP_MAX)
            {
                kept.pop();
            }
        } else if kept
            .last()
            .is_some_and(|l| measure::max_displacement(&l.1.x, &f.1.x) < 0.25 * STEP_MAX)
        {
            continue;
        }
        kept.push(f);
    }
    *frames = kept;
}

/// Qué fotogramas se guardan de una película que lleva recorrido `arc` en cada uno: todos si no
/// pasan de `most`; si no, `most` como mucho, repartidos por el recorrido y con los dos extremos.
fn pick(arc: &[f64], most: usize) -> Vec<usize> {
    let last = arc.len() - 1;
    if arc.len() <= most {
        return (0..=last).collect();
    }
    let mut out = vec![0];
    for i in 1..most.max(2) - 1 {
        let goal = arc[last] * i as f64 / (most.max(2) - 1) as f64;
        let at = arc.partition_point(|&a| a < goal).min(last - 1);
        if at > *out.last().expect("el primero ya está") {
            out.push(at);
        }
    }
    out.push(last);
    out
}

/// Mide la película, se queda con `most` fotogramas como mucho, los viste con la malla fina y los
/// lleva al sitio de la figura.
///
/// Los saltos y el estirado se miden en la película ENTERA: guardar menos fotogramas alarga los
/// pasos, pero no es un salto del movimiento y la ventana interpola entre ellos.
fn build(
    cp: &CreasePattern,
    figure: &FinalFigure,
    mesh: &SimMesh,
    panels: &Panels,
    film: Film,
    most: usize,
    threads: usize,
) -> FoldTrack {
    let d = mesh.d;
    let Film { k, frames } = film;
    let mut metrics = TrackMetrics {
        quick: true,
        nodes: mesh.paper.len() as u32,
        triangles: mesh.tris.len() as u32,
        nonmanifold_edges: mesh.nonmanifold_edges as u32,
        solves: frames.len() as u32,
        ..Default::default()
    };
    let strain = spread(&frames, threads, |f| panels.strain(&f.1.x));
    let total_len: f64 = panels.folds.iter().filter(|f| f.sign != 0.0).map(|f| f.len).sum();
    let fold_t: Vec<f32> = frames
        .iter()
        .map(|(at, _)| match at {
            At::Paper => 0.0,
            At::Figure => 1.0,
            _ if total_len <= 0.0 => 0.5,
            _ => {
                let s: f64 = panels
                    .folds
                    .iter()
                    .zip(&k)
                    .filter(|(f, _)| f.sign != 0.0)
                    .map(|(f, &k)| f.len * Fold::progress(*at, k))
                    .sum();
                (s / total_len) as f32
            }
        })
        .collect();
    for (i, &s) in strain.iter().enumerate().take(frames.len() - 1) {
        if s > metrics.strain_motion_p99_max {
            metrics.strain_motion_p99_max = s;
            metrics.strain_p99_max = s;
            metrics.strain_p99_max_t = fold_t[i];
        }
    }
    let mut arc = vec![0.0f64; frames.len()];
    for i in 1..frames.len() {
        let step = gap(&frames[i - 1].1, &frames[i].1);
        arc[i] = arc[i - 1] + step;
        if step > metrics.disp_max {
            metrics.disp_max = step;
            metrics.disp_max_t = fold_t[i];
        }
    }
    // con el tope de fotogramas alcanzado los pasos salen algo más largos: solo un salto de verdad
    // (el doble de lo admitido) tumba la pista, y entonces no hay película que vestir
    if metrics.disp_max > 2.0 * CONTINUITY_MAX {
        let reason = TrackLimit::Discontinuous { disp_max: metrics.disp_max };
        return empty_track(TrackStatus::Unavailable { reason }, metrics, d);
    }
    let picks = pick(&arc, most);
    let fold_t: Vec<f32> = picks.iter().map(|&i| fold_t[i]).collect();
    let arc: Vec<f64> = picks.iter().map(|&i| arc[i]).collect();
    let mut all: Vec<Option<(At, Pose)>> = frames.into_iter().map(Some).collect();
    let frames: Vec<(At, Pose)> =
        picks.iter().map(|&i| all[i].take().expect("no se repiten")).collect();
    drop(all);
    metrics.frames = frames.len() as u32;

    let skin = Skin::new(mesh, panels);
    // la raíz no se mueve: el giro del plano que la lleva de su sitio en el papel al de la figura
    let (turn, shift) = root_to_figure(mesh, panels);
    let side: Vec<f64> = figure.face_flipped.iter().map(|&f| if f { -1.0 } else { 1.0 }).collect();
    let mut vertex_faces = vec![Vec::new(); cp.vertices.len()];
    for (f, vs) in panels.faces.iter().enumerate() {
        for &v in vs {
            vertex_faces[v].push(f);
        }
    }
    let mut vertex_folds = vec![Vec::new(); cp.vertices.len()];
    for (i, f) in panels.folds.iter().enumerate().filter(|(_, f)| f.sign != 0.0) {
        vertex_folds[f.a].push(i);
        vertex_folds[f.b].push(i);
    }
    // El grosor: la figura separa sus capas `z`; por el camino cada nodo se aparta hacia el lado de
    // su cara, tanto más cuanto más plegado está lo que lo rodea.
    let dress = |(at, pose): &(At, Pose)| -> Vec<f32> {
        let mut out = Vec::with_capacity(3 * mesh.paper.len());
        if *at == At::Figure {
            for p in &mesh.fig {
                out.extend([(p.x * d) as f32, (p.y * d) as f32, (p.z * d) as f32]);
            }
            return out;
        }
        let lift: Vec<V3> = (0..cp.vertices.len())
            .map(|v| {
                let folded = if vertex_folds[v].is_empty() {
                    0.0
                } else {
                    vertex_folds[v]
                        .iter()
                        .map(|&e| 0.5 * (1.0 - panels.folds[e].angle(*at, k[e]).0))
                        .sum::<f64>()
                        / vertex_folds[v].len() as f64
                };
                let n =
                    vertex_faces[v].iter().fold(V3::zeros(), |s, &f| s + pose.r[f][2] * side[f]);
                n * (folded / vertex_faces[v].len().max(1) as f64)
            })
            .collect();
        for i in 0..mesh.paper.len() {
            let z = mesh.fig[i].z - shift.z;
            let p = turn * skin.at(i, |v| pose.x[v] + lift[v] * z) + shift;
            out.extend([(p.x * d) as f32, (p.y * d) as f32, (p.z * d) as f32]);
        }
        out
    };
    let dressed = spread(&frames, threads, dress);
    let total = arc.last().copied().unwrap_or(0.0).max(f64::MIN_POSITIVE);
    let (pen_offsets, pen_tris) =
        penetration(mesh, panels, &frames, threads, &fold_t, &mut metrics);
    FoldTrack {
        status: TrackStatus::Complete,
        metrics,
        diagonal: d,
        paper: mesh.paper.iter().map(|p| [(p.x * d) as f32, (p.y * d) as f32]).collect(),
        triangles: mesh.tris.iter().map(|t| t.map(|v| v as u32)).collect(),
        tri_face: mesh.tri_face.iter().map(|&f| f as u32).collect(),
        frames: dressed.concat(),
        fold_t,
        arc: arc.iter().map(|a| (a / total) as f32).collect(),
        pen_offsets,
        pen_tris,
    }
}

/// Qué caras se atraviesan a fondo, en un subconjunto de fotogramas (los demás repiten el del más
/// cercano medido antes). Devuelve `pen_offsets` y `pen_tris` de la malla fina.
fn penetration(
    mesh: &SimMesh,
    panels: &Panels,
    frames: &[(At, Pose)],
    threads: usize,
    fold_t: &[f32],
    metrics: &mut TrackMetrics,
) -> (Vec<u32>, Vec<u32>) {
    let mut tris: Vec<[usize; 3]> = Vec::new();
    let mut owner: Vec<usize> = Vec::new();
    for (f, vs) in panels.faces.iter().enumerate() {
        for i in 1..vs.len() - 1 {
            let t = [vs[0], vs[i], vs[i + 1]];
            let area = (panels.p[t[1]] - panels.p[t[0]]).perp(&(panels.p[t[2]] - panels.p[t[0]]));
            if area > 1e-12 {
                tris.push(t);
                owner.push(f);
            }
        }
    }
    let mut fine: Vec<Vec<u32>> = vec![Vec::new(); panels.faces.len()];
    for (t, &f) in mesh.tri_face.iter().enumerate() {
        fine[f].push(t as u32);
    }
    let last = frames.len() - 1;
    let stride = last.div_ceil(PEN_SAMPLES).max(1);
    // los extremos no se miden: el papel es plano y la figura la certifica su propio cálculo
    let picks: Vec<usize> = (1..last).step_by(stride).collect();
    let found = spread(&picks, threads, |&i| {
        let x = &frames[i].1.x;
        let mut faces: Vec<usize> = measure::penetrating_pairs(&tris, x)
            .into_iter()
            .filter(|&(a, b)| deep(tris[a], tris[b], x))
            .flat_map(|(a, b)| [owner[a], owner[b]])
            .collect();
        faces.sort_unstable();
        faces.dedup();
        let mut out: Vec<u32> = faces.into_iter().flat_map(|f| fine[f].iter().copied()).collect();
        out.sort_unstable();
        out
    });
    metrics.pen_measured = true;
    let (mut offsets, mut list) = (vec![0u32], Vec::new());
    for (i, &t) in fold_t.iter().enumerate() {
        if i > 0 && i < last {
            let marked = &found[((i - 1) / stride).min(found.len() - 1)];
            list.extend_from_slice(marked);
            if !marked.is_empty() {
                metrics.pen_frames += 1;
            }
            if marked.len() as u32 > metrics.pen_peak {
                metrics.pen_peak = marked.len() as u32;
                metrics.pen_peak_t = t;
            }
        }
        offsets.push(list.len() as u32);
    }
    (offsets, list)
}

/// El movimiento del plano que lleva la cara raíz del papel a la figura (giro y traslación; la `z`
/// es la altura de su capa).
fn root_to_figure(mesh: &SimMesh, panels: &Panels) -> (Matrix3<f64>, V3) {
    let mut nodes: Vec<usize> = mesh
        .tris
        .iter()
        .zip(&mesh.tri_face)
        .filter(|(_, &f)| f == panels.root)
        .flat_map(|(t, _)| *t)
        .collect();
    nodes.sort_unstable();
    nodes.dedup();
    let n = nodes.len().max(1) as f64;
    let a = nodes.iter().fold(Vector2::zeros(), |s, &i| s + mesh.paper[i].coords) / n;
    let b = nodes.iter().fold(V3::zeros(), |s, &i| s + mesh.fig[i]) / n;
    let (mut c, mut s) = (0.0, 0.0);
    for &i in &nodes {
        let (p, q) = (mesh.paper[i].coords - a, mesh.fig[i].xy() - b.xy());
        c += p.dot(&q);
        s += p.perp(&q);
    }
    let l = c.hypot(s);
    let (c, s) = if l > 0.0 { (c / l, s / l) } else { (1.0, 0.0) };
    let turn = Matrix3::new(c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0);
    (turn, b - turn * V3::new(a.x, a.y, 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flat_figure::{FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus};
    use crate::planar::{planarize, Segment};

    /// GARANTIZA (Ryujin 3.5X entero, 12.056 caras): guardar pocos fotogramas, porque la malla es
    /// enorme, no convierte un movimiento continuo en un salto. Se mide lo calculado y se guarda lo
    /// que cabe, con los dos extremos.
    #[test]
    fn guardar_pocos_fotogramas_no_es_un_salto() {
        let line = |x: f64, up: bool| {
            let (a, b) = ((x, 0.0), (x, 8.0));
            if up {
                Segment::mountain(a, b)
            } else {
                Segment::valley(a, b)
            }
        };
        let lines: Vec<Segment> = (1..8).map(|i| line(f64::from(i), i % 2 == 0)).collect();
        let cp = planarize(8.0, &lines).unwrap();
        let mut job = FinalFigureJob::new(&cp, FinalFigureParams::default());
        while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
        let convex = job.convex_input().unwrap().clone();
        let Some(FinalFigureOutcome::Figure(figure)) = job.into_outcome() else {
            panic!("el acordeón pliega")
        };
        let keep = |most| track_keeping(&convex, &figure, 2, &|| true, |_| most).unwrap();
        let (all, few) = (keep(usize::MAX), keep(6));
        assert!(all.frame_count() > 40, "{}", all.frame_count());
        assert_eq!(few.status, TrackStatus::Complete);
        assert!(few.metrics.disp_max <= CONTINUITY_MAX);
        assert_eq!(few.metrics.disp_max, all.metrics.disp_max);
        assert_eq!(few.metrics.strain_motion_p99_max, all.metrics.strain_motion_p99_max);
        assert_eq!((few.frame_count(), few.metrics.frames), (6, 6));
        let ends = |t: &FoldTrack| {
            let n = t.frame_count() - 1;
            (t.frame(0).to_vec(), t.frame(n).to_vec(), t.fold_t[0], t.fold_t[n], t.arc[n])
        };
        assert_eq!(ends(&few), ends(&all));
        // repartidos: ningún paso se come el recorrido de los demás
        assert!(few.arc.windows(2).all(|w| w[1] > w[0] && w[1] - w[0] < 0.3), "{:?}", few.arc);
        assert_eq!(few.pen_offsets.len(), 7);
    }

    /// GARANTIZA: las coordenadas de valor medio reproducen el punto dentro, en una arista y en un
    /// vértice (si no, la malla fina se separaría de las placas).
    #[test]
    fn las_coordenadas_de_valor_medio_reproducen_el_punto() {
        let q = |x: f64, y: f64| Point2::new(x, y);
        // con un vértice alineado en medio de una arista, como los que deja un cruce de pliegues
        let poly = [q(0.0, 0.0), q(1.0, 0.0), q(2.0, 0.0), q(2.0, 1.0), q(0.0, 1.5)];
        for p in [q(0.7, 0.6), q(1.99, 0.01), q(1.5, 0.0), q(1.0, 0.0), q(0.0, 0.75)] {
            let w = mean_value(&poly, p);
            let r = w.iter().zip(&poly).fold(Vector2::zeros(), |s, (w, v)| s + v.coords * *w);
            assert!((r - p.coords).norm() < 1e-12, "{p:?} -> {r:?} con {w:?}");
        }
    }

    /// GARANTIZA: `hinge_rotation` es un giro y un valle levanta la cara derecha hacia +z.
    #[test]
    fn un_valle_levanta_la_cara_derecha() {
        let f = Fold {
            left: 0,
            right: 1,
            a: 0,
            b: 1,
            dir: Vector2::new(1.0, 0.0),
            len: 1.0,
            sign: 1.0,
        };
        let (c, s) = f.angle(At::U(0.0), 0.0);
        assert!(c.abs() < 1e-15 && (s - 1.0).abs() < 1e-15, "tan(θ/2) = 1 es un ángulo recto");
        let q = hinge_rotation(&f, c, s);
        // la cara derecha del eje +x está en y < 0
        let p = mul(&q, V3::new(0.0, -1.0, 0.0));
        assert!((p - V3::new(0.0, 0.0, 1.0)).norm() < 1e-15, "{p:?}");
        let i = compose(&q, &transpose(&q));
        for (c, e) in i.iter().zip(&IDENTITY) {
            assert!((c - e).norm() < 1e-15);
        }
    }
}
