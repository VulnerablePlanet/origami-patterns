//! El TRAMO APROXIMADO: un movimiento GEOMÉTRICO entre dos hitos planos certificados, barato y
//! siempre disponible, para el tramo que el resolvedor físico no consigue (cambio
//! `estado-plano-con-capas`, lote «tramo aproximado»).
//!
//! Los dos extremos son estados planos con orden de capas certificado (hitos): lo único que no se
//! sabe es el CAMINO entre ellos. Aquí no se resuelve ninguna energía; se inventa un camino con
//! medida (estirado propio y salto máximo entre fotogramas) y se marca como aproximado, porque el
//! papel puede atravesarse y estirarse por el camino. Dos variantes baratas, y se queda la mejor
//! de cada tramo (la de menor estirado p99):
//!
//! * [`Variant::FaceRigid`]: cada cara lleva su transformación RÍGIDA de `lo` a `hi` (rotación por
//!   slerp alrededor de su eje + traslación del centroide); una cara que se voltea elige el sentido
//!   del giro que mantiene juntos los nodos que comparte con las caras ya decididas (el lado
//!   coherente con sus pliegues, sin leer la asignación). Cada nodo toma la media de las posiciones
//!   que le dan sus caras.
//! * [`Variant::Linear`]: interpolación lineal de nodos.
//!
//! En ambas, unas pocas iteraciones (número fijo, [`PBD_ITERS`]) de proyección de longitudes de
//! arista al largo de reposo interpolado (tipo PBD) reparten el estirado. El primer y el último
//! fotograma son EXACTAMENTE los hitos (el menos plegado, llevado al marco del más plegado por un
//! movimiento rígido global, que no cambia nada: la pista coloca cada tramo por Kabsch).

use super::math::V3;
use super::measure;
use super::mesh::SimMesh;
use super::model::Params;
use super::stage::strain_motion_p99;
use super::Frame;
use nalgebra::{Unit, UnitQuaternion};

/// Iteraciones (fijas) de la proyección de longitudes por fotograma.
pub(super) const PBD_ITERS: usize = 4;
/// Paso objetivo entre fotogramas, como fracción de `dmax` (el tope admitido es 0,9·`dmax`).
const STEP_TARGET: f64 = 0.7;
/// Tope de fotogramas de un tramo aproximado.
const MAX_STEPS: usize = 4096;
/// Un giro de más de esta fracción de π puede darse por los dos lados.
const FLIP_MIN: f64 = 0.5;
/// Nodos más aristas por unidad de trabajo al generar un fotograma aproximado (como
/// `GEN_ITEMS_PER_UNIT` del pliegue simple generado).
const ITEMS_PER_UNIT: u64 = 25_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Variant {
    FaceRigid,
    Linear,
}

/// Un tramo aproximado generado: fotogramas de `s = 1` (hito más plegado) a `s = 0`.
pub(super) struct Approximation {
    pub frames: Vec<Frame>,
    pub variant: Variant,
    /// Percentil 99 del estirado propio, el mayor de los fotogramas intermedios.
    pub strain: f64,
    /// Mayor desplazamiento de un nodo entre dos fotogramas consecutivos (fracción de D).
    pub disp_max: f64,
    /// Trabajo, en unidades.
    pub units: u64,
}

struct FaceMotion {
    nodes: Vec<usize>,
    c_lo: V3,
    c_hi: V3,
    axis: Unit<V3>,
    /// Ángulo total con signo (el sentido del giro).
    angle: f64,
    /// Ángulo alternativo por el otro lado (solo en giros grandes).
    alt: Option<f64>,
}

impl FaceMotion {
    fn at(&self, p: &V3, u: f64, angle: f64) -> V3 {
        let c = self.c_lo * (1.0 - u) + self.c_hi * u;
        let q = UnitQuaternion::from_axis_angle(&self.axis, angle * u);
        c + q * (p - self.c_lo)
    }
}

fn face_motions(mesh: &SimMesh, lo: &[V3], hi: &[V3]) -> Vec<FaceMotion> {
    let nf = mesh.tri_face.iter().copied().max().map_or(0, |m| m + 1);
    let mut nodes: Vec<Vec<usize>> = vec![Vec::new(); nf];
    for (t, tri) in mesh.tris.iter().enumerate() {
        nodes[mesh.tri_face[t]].extend_from_slice(tri);
    }
    let mut out = Vec::new();
    for mut ns in nodes {
        ns.sort_unstable();
        ns.dedup();
        if ns.is_empty() {
            continue;
        }
        let a: Vec<V3> = ns.iter().map(|&n| lo[n]).collect();
        let b: Vec<V3> = ns.iter().map(|&n| hi[n]).collect();
        let n = ns.len() as f64;
        let c_lo = a.iter().fold(V3::zeros(), |s, p| s + p) / n;
        let c_hi = b.iter().fold(V3::zeros(), |s, p| s + p) / n;
        let (axis, angle, alt) = match measure::kabsch(&a, &b) {
            Some((r, _)) => {
                let mut q = UnitQuaternion::from_matrix(&r);
                if q.w < 0.0 {
                    q = UnitQuaternion::new_unchecked(-q.into_inner());
                }
                match q.axis_angle() {
                    Some((ax, ang)) => {
                        let alt = (ang > FLIP_MIN * std::f64::consts::PI)
                            .then_some(ang - std::f64::consts::TAU);
                        (ax, ang, alt)
                    }
                    None => (Unit::new_normalize(V3::z()), 0.0, None),
                }
            }
            None => (Unit::new_normalize(V3::z()), 0.0, None),
        };
        out.push(FaceMotion { nodes: ns, c_lo, c_hi, axis, angle, alt });
    }
    out
}

/// Elige el sentido del giro de las caras que se voltean: recorre las caras por vecindad (nodos
/// compartidos) y, para cada una con dos lados posibles, se queda con el que menos separa en el
/// medio del movimiento los nodos que comparte con las ya decididas.
fn choose_senses(motions: &mut [FaceMotion], lo: &[V3], n_nodes: usize) {
    let mut by_node: Vec<Vec<usize>> = vec![Vec::new(); n_nodes];
    for (f, m) in motions.iter().enumerate() {
        for &n in &m.nodes {
            by_node[n].push(f);
        }
    }
    let mut decided = vec![false; motions.len()];
    let mut queue = std::collections::VecDeque::new();
    for root in 0..motions.len() {
        if decided[root] {
            continue;
        }
        decided[root] = true;
        queue.push_back(root);
        while let Some(f) = queue.pop_front() {
            // neighbours first discover, then decide `f` against the already decided ones
            let mut seen = std::collections::BTreeSet::new();
            for &n in &motions[f].nodes {
                for &g in &by_node[n] {
                    if g != f {
                        seen.insert(g);
                    }
                }
            }
            for g in seen {
                if decided[g] {
                    continue;
                }
                // decidir `g` contra TODAS sus vecinas ya decididas
                if let Some(alt) = motions[g].alt {
                    let mut cost = [0.0f64; 2];
                    for &n in &motions[g].nodes {
                        for &h in &by_node[n] {
                            if h == g || !decided[h] {
                                continue;
                            }
                            let hh = &motions[h];
                            let hh_angle = hh.angle;
                            for u in [0.25, 0.5, 0.75] {
                                let ph = hh.at(&lo[n], u, hh_angle);
                                cost[0] += (motions[g].at(&lo[n], u, motions[g].angle) - ph).norm();
                                cost[1] += (motions[g].at(&lo[n], u, alt) - ph).norm();
                            }
                        }
                    }
                    if cost[1] < cost[0] {
                        motions[g].angle = alt;
                    }
                }
                decided[g] = true;
                queue.push_back(g);
            }
        }
    }
}

/// Generador de posiciones por `u` (0 = hito menos plegado, 1 = el más plegado).
struct Mover<'a> {
    mesh: &'a SimMesh,
    lo: Vec<V3>,
    hi: &'a [V3],
    variant: Variant,
    motions: Vec<FaceMotion>,
    /// Caras (índices en `motions`) de cada nodo.
    node_faces: Vec<Vec<usize>>,
    /// Corrección al final del movimiento rígido (para que `u = 1` sea EXACTAMENTE el hito).
    delta_hi: Vec<V3>,
    power: f64,
}

impl<'a> Mover<'a> {
    fn new(mesh: &'a SimMesh, variant: Variant) -> Option<Mover<'a>> {
        let lo0 = mesh.lo.as_ref()?;
        let hi = &mesh.fig;
        // el hito menos plegado, llevado al marco del más plegado
        let (r, t) = measure::kabsch(lo0, hi)?;
        let lo: Vec<V3> = lo0.iter().map(|p| r * p + t).collect();
        let n = lo.len();
        let mut mv = Mover {
            mesh,
            lo,
            hi,
            variant,
            motions: Vec::new(),
            node_faces: Vec::new(),
            delta_hi: Vec::new(),
            power: Params::staged().power,
        };
        if variant == Variant::FaceRigid {
            let mut motions = face_motions(mesh, &mv.lo, hi);
            choose_senses(&mut motions, &mv.lo, n);
            let mut node_faces: Vec<Vec<usize>> = vec![Vec::new(); n];
            for (f, m) in motions.iter().enumerate() {
                for &nd in &m.nodes {
                    node_faces[nd].push(f);
                }
            }
            mv.motions = motions;
            mv.node_faces = node_faces;
            let at_one = mv.rigid(1.0);
            mv.delta_hi = hi.iter().zip(&at_one).map(|(h, a)| h - a).collect();
        }
        Some(mv)
    }

    /// Posiciones de la media de los movimientos rígidos de las caras.
    fn rigid(&self, u: f64) -> Vec<V3> {
        let per_face: Vec<Vec<V3>> = self
            .motions
            .iter()
            .map(|m| m.nodes.iter().map(|&n| m.at(&self.lo[n], u, m.angle)).collect())
            .collect();
        (0..self.lo.len())
            .map(|n| {
                let fs = &self.node_faces[n];
                if fs.is_empty() {
                    return self.lo[n] * (1.0 - u) + self.hi[n] * u;
                }
                let mut s = V3::zeros();
                for &f in fs {
                    let k = self.motions[f].nodes.binary_search(&n).expect("nodo de la cara");
                    s += per_face[f][k];
                }
                s / fs.len() as f64
            })
            .collect()
    }

    /// El movimiento SIN proyectar en `u` (con `u = 1` EXACTAMENTE el hito más plegado).
    fn base(&self, u: f64) -> Vec<V3> {
        match self.variant {
            Variant::FaceRigid => {
                let mut x = self.rigid(u);
                for (p, d) in x.iter_mut().zip(&self.delta_hi) {
                    *p += d * u;
                }
                x
            }
            Variant::Linear => {
                self.lo.iter().zip(self.hi).map(|(l, h)| l * (1.0 - u) + h * u).collect()
            }
        }
    }

    /// Proyecta los largos de arista al largo de reposo de `u` (iteraciones fijas).
    fn project(&self, x: &mut [V3], u: f64) {
        // largo de reposo como en `strain_motion_p99`: `s = u` (1 = el hito más plegado)
        let w = u.powf(self.power);
        for _ in 0..PBD_ITERS {
            for e in &self.mesh.edges {
                if e.lp < 1e-6 {
                    continue;
                }
                let target = e.ll + w * (e.lf - e.ll);
                let d = x[e.b] - x[e.a];
                let len = d.norm();
                if len < 1e-12 {
                    continue;
                }
                let corr = d * (0.5 * (len - target) / len);
                x[e.a] += corr;
                x[e.b] -= corr;
            }
        }
    }

    fn endpoints(&self) -> (Vec<V3>, Vec<V3>) {
        (self.lo.clone(), self.hi.to_vec())
    }
}

fn frames_with(mv: &Mover, n: usize) -> Vec<Frame> {
    let (lo, hi) = mv.endpoints();
    let mut out = Vec::with_capacity(n + 1);
    // del hito más plegado al menos plegado; cada fotograma parte del anterior (con coherencia
    // temporal: una arista que pasa por largo cero en el movimiento sin proyectar no cambia de
    // sentido de golpe) y la deriva de la proyección se apaga hacia los dos extremos, que son
    // exactos
    let mut x = hi.clone();
    let mut prev = mv.base(1.0);
    out.push(Frame { t: 1.0, x: hi, snap: false });
    for k in (1..n).rev() {
        let u = k as f64 / n as f64;
        let base = mv.base(u);
        for ((p, b), q) in x.iter_mut().zip(&base).zip(&prev) {
            *p += b - q;
        }
        mv.project(&mut x, u);
        let c = (4.0 * u * (1.0 - u)).min(1.0);
        for (p, b) in x.iter_mut().zip(&base) {
            *p = b + (*p - b) * c;
        }
        out.push(Frame { t: u, x: x.clone(), snap: false });
        prev = base;
    }
    out.push(Frame { t: 0.0, x: lo, snap: false });
    out
}

fn generate_variant(mesh: &SimMesh, variant: Variant) -> Option<Approximation> {
    let mv = Mover::new(mesh, variant)?;
    let dmax = Params::staged().dmax;
    let n_nodes = mesh.paper.len() as u64;
    let n_edges = mesh.edges.len() as u64;
    // número de pasos: el desplazamiento por paso (medido) no pasa de 0,9·dmax
    let mut n = 24usize;
    let mut frames = frames_with(&mv, n);
    let mut passes = 1u64;
    let disp = |fs: &[Frame]| {
        (1..fs.len())
            .map(|k| measure::max_displacement(&fs[k].x, &fs[k - 1].x))
            .fold(0.0f64, f64::max)
    };
    let mut d = disp(&frames);
    while d > 0.9 * dmax && n < MAX_STEPS {
        let next = ((n as f64 * d / (STEP_TARGET * dmax)).ceil() as usize).clamp(n + 1, MAX_STEPS);
        n = next;
        frames = frames_with(&mv, n);
        passes += 1;
        d = disp(&frames);
    }
    let power = Params::staged().power;
    let strain = frames
        .iter()
        .filter(|f| f.t > 0.0 && f.t < 1.0)
        .map(|f| strain_motion_p99(mesh, &f.x, f.t, power, 1e-3))
        .fold(0.0f64, f64::max);
    let per_pass = 1
        + (n_nodes * (2 + PBD_ITERS as u64) + n_edges * PBD_ITERS as u64) / ITEMS_PER_UNIT
            * (n as u64 + 1);
    let units = passes * per_pass + (n as u64 + 1) * (1 + n_edges / ITEMS_PER_UNIT);
    Some(Approximation { frames, variant, strain, disp_max: d, units })
}

/// El tramo aproximado de `mesh` (sus dos hitos: `fig` y `lo`): las dos variantes, y la de menor
/// estirado (o solo `only`, para medirlas por separado). `None` si la malla no trae el hito menos
/// plegado.
pub(super) fn generate(mesh: &SimMesh, only: Option<Variant>) -> Option<Approximation> {
    let a = (only != Some(Variant::Linear))
        .then(|| generate_variant(mesh, Variant::FaceRigid))
        .flatten();
    let b = (only != Some(Variant::FaceRigid))
        .then(|| generate_variant(mesh, Variant::Linear))
        .flatten();
    match (a, b) {
        (Some(a), Some(b)) => {
            let units = a.units + b.units;
            // la que salta menos de lo admitido y estira menos; si ninguna es continua, la que
            // salta menos
            let ok = |x: &Approximation| x.disp_max <= 0.9 * Params::staged().dmax * 1.0001;
            let b_wins = match (ok(&a), ok(&b)) {
                (true, true) => b.strain < a.strain,
                (false, true) => true,
                (true, false) => false,
                (false, false) => b.disp_max < a.disp_max,
            };
            let mut best = if b_wins { b } else { a };
            best.units = units;
            Some(best)
        }
        (a, b) => a.or(b),
    }
}
