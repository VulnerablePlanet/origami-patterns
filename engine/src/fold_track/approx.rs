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
//! * [`Variant::FaceRigid`]: cada PANEL (caras unidas por aristas que el tramo no pliega, ver
//!   [`panels`]) lleva su transformación RÍGIDA de `lo` a `hi` (rotación por slerp alrededor de su
//!   eje + traslación del centroide); un panel que se voltea elige el sentido del giro que mantiene
//!   juntos los nodos que comparte con los ya decididos (el lado coherente con sus pliegues, sin
//!   leer la asignación). Cada nodo toma la media de las posiciones que le dan sus paneles.
//! * [`Variant::Linear`]: interpolación lineal de nodos.
//!
//! En ambas, unas pocas iteraciones (número fijo, [`PBD_ITERS`]) de proyección de longitudes de
//! arista al largo de reposo interpolado (tipo PBD) reparten el estirado, y al final cada panel
//! vuelve a ser una placa plana ([`rigidify`]): sin eso el papel se dobla por aristas de la malla
//! que no son pliegue («pliegues fantasma»; MEDIDO, aristas que no son pliegue por encima de 5° de
//! media en los fotogramas aproximados: Bookman, 6 de 6 tramos aproximados, del 53 % al 6 %;
//! GenericMan16 del 59 % al 5 %). Si el reajuste entero estira demasiado se gradúa
//! ([`RIGID_LEVELS`]). El primer y el último
//! fotograma son EXACTAMENTE los hitos (el menos plegado, llevado al marco del más plegado por un
//! movimiento rígido global, que no cambia nada: la pista coloca cada tramo por Kabsch).

use super::math::V3;
use super::measure;
use super::mesh::{HKind, SimMesh};
use super::model::Params;
use super::stage::strain_motion_p99;
use super::Frame;
use nalgebra::{Matrix3, Unit, UnitQuaternion};

/// Iteraciones (fijas) de la proyección de longitudes por fotograma.
pub(super) const PBD_ITERS: usize = 4;
/// Pasadas (fijas) de rigidez por panel por fotograma ([`rigidify`]): en cada una los paneles se
/// reajustan a los nodos compartidos ya colocados, así que el desacuerdo se reparte. MEDIDO en
/// GenericMan16 (reajuste entero, tirón 1): 3 pasadas estiran 0,70; 20, 0,44 con un 4,8 % de
/// aristas que no son pliegue por encima de 5° de media; 30, 0,36 pero la variante lineal gasta
/// 21.000 unidades.
const RIGID_ITERS: usize = 20;
/// Peso de la media frente a los planos de los paneles al colocar un nodo compartido. MEDIDO: con
/// 0,05 o menos, dos planos casi paralelos mandan el nodo lejos (Bookman `Discontinuous`); con 20
/// pasadas, 1 estira menos que 0,3 (GenericMan16: 0,44 frente a 0,48 por caras).
const SHARED_PULL: f64 = 1.0;
/// Estirado p99 hasta el que se prefiere la variante por caras aunque la lineal estire algo menos.
/// MEDIDO en la grulla con tope corto: con el reajuste rígido las caras estiran 0,42 donde la
/// lineal estira 0,36 pero necesita 1.680 fotogramas (y el doble de unidades de la pista); por
/// encima (0,58 en la etapa invertida 4) se queda la lineal.
const FACE_STRAIN_OK: f64 = 0.45;
/// Niveles del reajuste rígido, de más a menos: un tramo se queda con el primero cuya variante
/// elegida estira menos de [`FACE_STRAIN_OK`]. MEDIDO: donde no hay camino rígido (GenericMan16,
/// 568 pliegues a la vez; el invertido difícil de Bookman) el reajuste entero estira 0,6-0,7,
/// porque el desacuerdo entre paneles se queda en las costuras; con 0 es el movimiento de antes.
const RIGID_LEVELS: &[f64] = &[1.0, 0.5, 0.0];
/// Pendiente de la rampa de la forma en reposo de los paneles: plano con `u·(1 − u) ≥ 1/8`.
const RIGID_FADE: f64 = 8.0;
/// Paso objetivo entre fotogramas, como fracción de `dmax` (el tope admitido es 0,9·`dmax`).
const STEP_TARGET: f64 = 0.7;
/// Pasos de la primera pasada de un tramo, la que mide cuántos hacen falta.
const FIRST_STEPS: usize = 24;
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

/// Los PANELES del tramo: caras de la malla unidas por aristas que no se pliegan en ninguno de los
/// dos hitos (bisagras `Flat` entre caras distintas: las del patrón convexificado y los pliegues
/// que el tramo no usa). Un panel es plano y rígido en los dos hitos, así que debe moverse como UNA
/// pieza: con un movimiento por cara, dos caras coplanares siguen caminos distintos y el papel se
/// dobla por una línea que no está en el patrón («pliegue fantasma»). Devuelve los nodos de cada
/// panel (ordenados).
fn panels(mesh: &SimMesh) -> Vec<Vec<usize>> {
    let nf = mesh.tri_face.iter().copied().max().map_or(0, |m| m + 1);
    let mut parent: Vec<usize> = (0..nf).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let creases: std::collections::BTreeSet<(usize, usize)> = mesh
        .hinges
        .iter()
        .filter(|h| matches!(h.kind, HKind::Crease(_)))
        .map(|h| (h.a.min(h.b), h.a.max(h.b)))
        .collect();
    let mut by_edge: std::collections::BTreeMap<(usize, usize), Vec<usize>> = Default::default();
    for (t, tri) in mesh.tris.iter().enumerate() {
        for e in 0..3 {
            let (a, b) = (tri[e], tri[(e + 1) % 3]);
            by_edge.entry((a.min(b), a.max(b))).or_default().push(t);
        }
    }
    for (e, ts) in &by_edge {
        if ts.len() != 2 || creases.contains(e) {
            continue;
        }
        let (f, g) =
            (root(&mut parent, mesh.tri_face[ts[0]]), root(&mut parent, mesh.tri_face[ts[1]]));
        if f != g {
            parent[f.max(g)] = f.min(g);
        }
    }
    let mut nodes: Vec<Vec<usize>> = vec![Vec::new(); nf];
    for (t, tri) in mesh.tris.iter().enumerate() {
        let r = root(&mut parent, mesh.tri_face[t]);
        nodes[r].extend_from_slice(tri);
    }
    nodes
        .into_iter()
        .filter_map(|mut ns| {
            ns.sort_unstable();
            ns.dedup();
            (!ns.is_empty()).then_some(ns)
        })
        .collect()
}

/// La forma en reposo de cada panel en los dos hitos, en coordenadas LOCALES del panel (alineadas
/// por Kabsch al papel plano, z = 0): el papel plano más el escalonado de capas que trae cada hito.
/// El reajuste rígido va de una a otra con `u`, así que en los extremos reproduce el hito EXACTO
/// (sin salto en la unión) y en medio el panel es casi plano.
struct PanelRest {
    flat: Vec<Vec<V3>>,
    lo: Vec<Vec<V3>>,
    hi: Vec<Vec<V3>>,
}

impl PanelRest {
    fn new(panels: &[Vec<usize>], flat: &[V3], lo: &[V3], hi: &[V3]) -> PanelRest {
        let local = |x: &[V3]| -> Vec<Vec<V3>> {
            panels
                .iter()
                .map(|ns| {
                    let a: Vec<V3> = ns.iter().map(|&i| flat[i]).collect();
                    let b: Vec<V3> = ns.iter().map(|&i| x[i]).collect();
                    match measure::kabsch(&a, &b) {
                        Some((r, t)) if ns.len() >= 3 => {
                            b.iter().map(|q| r.transpose() * (q - t)).collect()
                        }
                        _ => a,
                    }
                })
                .collect()
        };
        let flat_of = panels.iter().map(|ns| ns.iter().map(|&i| flat[i]).collect()).collect();
        PanelRest { flat: flat_of, lo: local(lo), hi: local(hi) }
    }

    /// La forma en reposo del panel `k` en `u`: la de los hitos (interpolada) cerca de los
    /// extremos y el papel plano en el centro, con la rampa `w = 1 − min(1, RIGID_FADE·u·(1 − u))`.
    /// Continua en `u`: el paso entre fotogramas encoge al afinar el paso.
    fn at(&self, k: usize, u: f64) -> Vec<V3> {
        let w = 1.0 - (RIGID_FADE * u * (1.0 - u)).min(1.0);
        self.flat[k]
            .iter()
            .zip(&self.lo[k])
            .zip(&self.hi[k])
            .map(|((f, l), h)| f * (1.0 - w) + (l * (1.0 - u) + h * u) * w)
            .collect()
    }
}

/// Rigidez por panel: cada panel se ajusta (Kabsch) desde su forma en reposo en `u` (ver
/// [`PanelRest`]) a `x`; un nodo de un solo panel queda EXACTAMENTE en ese ajuste (el interior del
/// panel, rígido) y uno compartido por varios (sobre un pliegue) va al punto más cercano a los
/// planos de sus paneles, con un tirón ([`SHARED_PULL`]) hacia la media de sus ajustes.
/// [`RIGID_ITERS`] pasadas. El reposo está en el marco del papel plano, así que la normal de un
/// panel ajustado con rotación `r` es `r·ẑ`.
fn rigidify(panels: &[Vec<usize>], rest: &PanelRest, u: f64, x: &mut [V3]) {
    let n = x.len();
    for _ in 0..RIGID_ITERS {
        // por nodo: suma de posiciones ajustadas, cuántas, y Σ n·nᵀ y Σ n·nᵀ·q de los planos
        let mut acc = vec![V3::zeros(); n];
        let mut cnt = vec![0u32; n];
        let mut nn = vec![Matrix3::zeros(); n];
        let mut nq = vec![V3::zeros(); n];
        for (k, ns) in panels.iter().enumerate() {
            if ns.len() < 3 {
                continue;
            }
            let a = rest.at(k, u);
            let b: Vec<V3> = ns.iter().map(|&i| x[i]).collect();
            let Some((r, t)) = measure::kabsch(&a, &b) else { continue };
            // el reposo está en el marco del papel (z = 0): la normal del panel ajustado es r·ẑ
            let normal = r * V3::z();
            let m = normal * normal.transpose();
            for (&i, p) in ns.iter().zip(&a) {
                let q = r * p + t;
                acc[i] += q;
                cnt[i] += 1;
                nn[i] += m;
                nq[i] += m * q;
            }
        }
        for i in 0..n {
            let c = cnt[i];
            if c == 0 {
                continue;
            }
            let mean = acc[i] / f64::from(c);
            if c == 1 {
                x[i] = mean;
                continue;
            }
            // un nodo compartido (sobre un pliegue) va al punto más cercano a TODOS los planos de
            // sus paneles (y, en lo que estos no fijan, a la media): así cada triángulo sigue en el
            // plano de su panel y el desacuerdo entre paneles se queda como estirado en el plano,
            // no como una doblez por una arista que no es pliegue
            let a = nn[i] + Matrix3::identity() * SHARED_PULL;
            let b = nq[i] + mean * SHARED_PULL;
            x[i] = a.lu().solve(&b).unwrap_or(mean);
        }
    }
}

fn face_motions(panels: &[Vec<usize>], lo: &[V3], hi: &[V3]) -> Vec<FaceMotion> {
    let mut out = Vec::new();
    for ns in panels {
        let ns = ns.clone();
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
    /// Nodos de cada panel (ver [`panels`]).
    panels: Vec<Vec<usize>>,
    /// La forma en reposo de cada panel en los dos hitos.
    rest: Option<PanelRest>,
    /// Cuánto se aplica el reajuste rígido (1 = entero, 0 = nada): ver [`RIGID_LEVELS`].
    rigid: f64,
    /// Caras (índices en `motions`) de cada nodo.
    node_faces: Vec<Vec<usize>>,
    /// Corrección al final del movimiento rígido (para que `u = 1` sea EXACTAMENTE el hito).
    delta_hi: Vec<V3>,
    power: f64,
}

impl<'a> Mover<'a> {
    fn new(mesh: &'a SimMesh, variant: Variant, rigid: f64) -> Option<Mover<'a>> {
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
            panels: panels(mesh),
            rest: None,
            rigid,
            node_faces: Vec::new(),
            delta_hi: Vec::new(),
            power: Params::staged().power,
        };
        let flat: Vec<V3> = mesh.paper.iter().map(|p| V3::new(p.x, p.y, 0.0)).collect();
        mv.rest = Some(PanelRest::new(&mv.panels, &flat, &mv.lo, hi));
        if variant == Variant::FaceRigid {
            let mut motions = face_motions(&mv.panels, &mv.lo, hi);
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

/// Los `n + 1` fotogramas del movimiento de `mv`, o `None` si `go` dice que se canceló (se
/// consulta antes de cada fotograma: un tramo puede tener miles y cada uno reajusta los paneles).
fn frames_with(mv: &Mover, n: usize, go: &dyn Fn() -> bool) -> Option<Vec<Frame>> {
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
        if !go() {
            return None;
        }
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
        // lo último: cada panel vuelve a ser una pieza rígida (sin pliegues fantasma), con su
        // forma en reposo en rampa desde el hito (ver `PanelRest::at`): sin la rampa, el primer
        // fotograma aplanaba de golpe el escalonado de capas del hito y el salto no encogía al
        // afinar el paso (MEDIDO en la grulla con tope corto: tramos hasta el tope de pasos)
        if let Some(rest) = mv.rest.as_ref().filter(|_| mv.rigid > 0.0) {
            let before = (mv.rigid < 1.0).then(|| x.clone());
            rigidify(&mv.panels, rest, u, &mut x);
            if let Some(before) = before {
                for (p, b) in x.iter_mut().zip(&before) {
                    *p = b + (*p - b) * mv.rigid;
                }
            }
        }
        out.push(Frame { t: u, x: x.clone(), snap: false });
        prev = base;
    }
    out.push(Frame { t: 0.0, x: lo, snap: false });
    Some(out)
}

/// El mayor estirado propio p99 de los fotogramas intermedios, o `None` si `go` dice que se
/// canceló.
fn worst_strain(mesh: &SimMesh, frames: &[Frame], go: &dyn Fn() -> bool) -> Option<f64> {
    let power = Params::staged().power;
    let mut strain = 0.0f64;
    for f in frames.iter().filter(|f| f.t > 0.0 && f.t < 1.0) {
        if !go() {
            return None;
        }
        strain = f64::max(strain, strain_motion_p99(mesh, &f.x, f.t, power, 1e-3));
    }
    Some(strain)
}

/// Unidades de trabajo de una pasada de `n` pasos.
fn pass_units(mesh: &SimMesh, n: usize) -> u64 {
    let n_nodes = mesh.paper.len() as u64;
    let n_edges = mesh.edges.len() as u64;
    1 + (n_nodes * (2 + PBD_ITERS as u64 + 2 * RIGID_ITERS as u64) + n_edges * PBD_ITERS as u64)
        / ITEMS_PER_UNIT
        * (n as u64 + 1)
}

/// Muestra del tramo aproximado que cuesta una sola pasada: lo que estira la variante por caras
/// (o `only`) con [`FIRST_STEPS`] pasos, y su trabajo. 0 si no hay tramo o se canceló. Sirve para
/// no generarlo entero cuando ya hay un movimiento que estira menos.
pub(super) fn sample_strain(
    mesh: &SimMesh,
    only: Option<Variant>,
    go: &dyn Fn() -> bool,
) -> (f64, u64) {
    let strain = Mover::new(mesh, only.unwrap_or(Variant::FaceRigid), RIGID_LEVELS[0])
        .and_then(|mv| frames_with(&mv, FIRST_STEPS, go))
        .and_then(|frames| worst_strain(mesh, &frames, go));
    (strain.unwrap_or(0.0), pass_units(mesh, FIRST_STEPS))
}

/// Una variante del tramo, o `None` si no hay hito menos plegado o si `go` dice que se canceló.
fn generate_variant(
    mesh: &SimMesh,
    variant: Variant,
    rigid: f64,
    go: &dyn Fn() -> bool,
) -> Option<Approximation> {
    let mv = Mover::new(mesh, variant, rigid)?;
    let dmax = Params::staged().dmax;
    let n_edges = mesh.edges.len() as u64;
    // número de pasos: el desplazamiento por paso (medido) no pasa de 0,9·dmax
    let mut n = FIRST_STEPS;
    let mut frames = frames_with(&mv, n, go)?;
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
        frames = frames_with(&mv, n, go)?;
        passes += 1;
        d = disp(&frames);
    }
    let strain = worst_strain(mesh, &frames, go)?;
    let per_pass = pass_units(mesh, n);
    let units = passes * per_pass + (n as u64 + 1) * (1 + n_edges / ITEMS_PER_UNIT);
    Some(Approximation { frames, variant, strain, disp_max: d, units })
}

/// El tramo aproximado de `mesh` (sus dos hitos: `fig` y `lo`): las dos variantes, y la de menor
/// estirado (o solo `only`, para medirlas por separado). `None` si la malla no trae el hito menos
/// plegado o si `go` dice que se canceló: se consulta antes de cada fotograma de cada pasada (un
/// tramo de 5x5 tardó ~114 s de reloj en un solo paso atómico). Solo se LEE: con `go` siempre
/// cierto el tramo es el mismo bit a bit.
pub(super) fn generate(
    mesh: &SimMesh,
    only: Option<Variant>,
    go: &dyn Fn() -> bool,
) -> Option<Approximation> {
    // de más rígido a menos: el primer nivel cuya elección estira de forma admisible
    let mut units = 0u64;
    let mut best: Option<Approximation> = None;
    for &rigid in RIGID_LEVELS {
        let pick = pick_variant(mesh, only, rigid, go);
        if !go() {
            return None;
        }
        units += pick.as_ref().map_or(0, |a| a.units);
        best = pick.or(best);
        if best.as_ref().is_some_and(|b| b.strain < FACE_STRAIN_OK) {
            break;
        }
    }
    best.map(|mut b| {
        b.units = units;
        b
    })
}

/// Las dos variantes con el reajuste rígido `rigid`, y la elegida (con las unidades de las dos).
fn pick_variant(
    mesh: &SimMesh,
    only: Option<Variant>,
    rigid: f64,
    go: &dyn Fn() -> bool,
) -> Option<Approximation> {
    let a = (only != Some(Variant::Linear))
        .then(|| generate_variant(mesh, Variant::FaceRigid, rigid, go))
        .flatten();
    if !go() {
        return None;
    }
    let ok = |x: &Approximation| x.disp_max <= 0.9 * Params::staged().dmax * 1.0001;
    // la de caras continua y con estirado admisible gana siempre: la lineal ni se genera (en
    // Bookman, 5 de 6 tramos; la lineal con el reajuste es la cara: miles de unidades)
    if only.is_none() && a.as_ref().is_some_and(|a| ok(a) && a.strain < FACE_STRAIN_OK) {
        return a;
    }
    let b = (only != Some(Variant::FaceRigid))
        .then(|| generate_variant(mesh, Variant::Linear, rigid, go))
        .flatten();
    match (a, b) {
        (Some(a), Some(b)) => {
            let units = a.units + b.units;
            // la que salta menos de lo admitido; de las dos continuas, la de CARAS si su estirado
            // es admisible (paneles rígidos y muchos menos fotogramas) y si no, la que estira
            // menos; si ninguna es continua, la que salta menos
            let b_wins = match (ok(&a), ok(&b)) {
                (true, true) => a.strain >= FACE_STRAIN_OK && b.strain < a.strain,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold_track::mesh::{Edge, Hinge};
    use nalgebra::Point2;
    use std::cell::Cell;

    /// Un cuadrado con un pliegue en la diagonal 0-2: la solapa 0-2-3 se dobla encima de la
    /// 0-1-2 (`fig`, con un grosor) desde el papel plano (`lo`).
    fn una_solapa() -> SimMesh {
        let paper = vec![
            Point2::new(0.0, 0.0),
            Point2::new(1.0, 0.0),
            Point2::new(1.0, 1.0),
            Point2::new(0.0, 1.0),
        ];
        let lo: Vec<V3> = paper.iter().map(|p| V3::new(p.x, p.y, 0.0)).collect();
        let mut fig = lo.clone();
        fig[3] = V3::new(1.0, 0.0, 0.01);
        let edges = [(0, 1), (1, 2), (2, 0), (2, 3), (3, 0)]
            .iter()
            .map(|&(a, b)| {
                let l = (paper[a] - paper[b]).norm();
                Edge { a, b, lp: l, lf: l, ll: l }
            })
            .collect();
        let hinge = Hinge {
            a: 0,
            b: 2,
            c: 1,
            d: 3,
            kind: HKind::Crease(0),
            theta_fig: std::f64::consts::PI,
            theta_lo: 0.0,
            le: std::f64::consts::SQRT_2,
            wgt: 1.0,
        };
        SimMesh {
            d: std::f64::consts::SQRT_2,
            paper,
            tris: vec![[0, 1, 2], [0, 2, 3]],
            tri_face: vec![0, 1],
            edges,
            hinges: vec![hinge],
            fig,
            lo: Some(lo),
            nonmanifold_edges: 0,
        }
    }

    /// GARANTIZA: el tramo aproximado (un solo paso atómico de la pista: en un 5x5 de la
    /// comunidad, ~114 s de reloj) consulta la cancelación en CADA fotograma y, en cuanto le dicen
    /// que pare, para sin terminar; sin cancelar, el tramo es el mismo.
    #[test]
    fn el_tramo_aproximado_mira_la_cancelacion_en_cada_fotograma_y_para_en_seguida() {
        let mesh = una_solapa();
        let calls = Cell::new(0usize);
        let siempre = || {
            calls.set(calls.get() + 1);
            true
        };
        let a = generate(&mesh, None, &siempre).expect("hay tramo");
        // los fotogramas intermedios de la variante elegida, al menos (sin contar los extremos)
        let intermedios = a.frames.len() - 2;
        assert!(
            calls.get() >= intermedios,
            "{} consultas para {intermedios} fotogramas intermedios",
            calls.get()
        );
        let b = generate(&mesh, None, &|| true).expect("hay tramo");
        assert_eq!(a.frames.len(), b.frames.len());
        assert!(a.frames.iter().zip(&b.frames).all(|(p, q)| p.t == q.t && p.x == q.x));
        assert_eq!((a.strain, a.disp_max, a.units), (b.strain, b.disp_max, b.units));
        // cancelado a la tercera consulta: no hay tramo y no se calcula nada más (solo se vuelve
        // a preguntar al salir de la variante y del nivel de rigidez)
        let calls = Cell::new(0usize);
        let cancelado = generate(&mesh, None, &|| {
            calls.set(calls.get() + 1);
            calls.get() < 3
        });
        assert!(cancelado.is_none(), "cancelado no da tramo");
        assert!(calls.get() <= 5, "{} consultas: tras el «no» se siguió calculando", calls.get());
    }
}
