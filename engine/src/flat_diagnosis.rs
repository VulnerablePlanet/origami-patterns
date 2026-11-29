//! Diagnóstico GLOBAL y LOCALIZADO del estado plano (cambio `estado-plano-con-capas`, F0-D).
//!
//! `fold_state::reflected_fold_frame` dice «no cierra» y se detiene en la primera
//! crease. Este módulo da el informe COMPLETO: qué vértices, qué creases y por qué,
//! y, cuando el desarrollo cierra, el [`FlatFrame`] que necesita la fase siguiente.
//!
//! # El teorema que lo sostiene
//!
//! En un papel simplemente conexo el espacio de ciclos del grafo dual lo generan los
//! lazos alrededor de los vértices interiores. Si el desarrollo (composición de las
//! reflexiones de las creases M/V) cierra alrededor de CADA vértice interior, está
//! bien definido en todo el papel; y el desajuste en cualquier crease es, como mucho,
//! la suma de los desplazamientos `θ_v·D` (D = diámetro del papel). De ahí:
//!
//! * holonomía trivial en todos los vértices ⇒ `reflected_fold_frame` cierra con la
//!   tolerancia [`FlatDiagnosis::frame_tolerance`];
//! * `reflected_fold_frame` falla con `FoldMismatch` ⇒ existe un vértice con `θ_v > 0`.
//!
//! La holonomía de un vértice es la composición de las reflexiones de sus creases
//! M/V en ORDEN ANGULAR. Es el Kawasaki geométrico, pero medido como una distancia (el
//! desplazamiento de un punto situado a distancia D del vértice) y, sobre todo,
//! calculado sin funciones trascendentes: el orden angular sale de un semiplano más un
//! producto cruzado, y el desplazamiento de una cuerda con una raíz cuadrada.
//!
//! # Portabilidad (invariante I7)
//!
//! Este archivo solo usa `+ − × ÷ √` y comparaciones; no itera ningún `HashMap` y no
//! ordena con comparadores que puedan ser incoherentes (la ordenación angular es una
//! inserción propia, que nunca entra en pánico). Hay un test-guardia que escanea el
//! fuente. La ÚNICA llamada transitiva a libm es `flat_fold::local_flat_foldability_check`
//! (LocalFlatFold), que no cambia por contrato y no afecta al frame.
//!
//! # Tolerancia del frame
//!
//! La tolerancia por vértice ([`HOLONOMY_REL_TOLERANCE`]·D) decide qué se REPORTA. La
//! del frame debe cubrir la suma `Σ θ_v·D` de los vértices NO reportados (ruido por
//! debajo del umbral): `frame_tolerance = rel·D + Σ_(no reportados) θ_v·D`. Se informa
//! la que se usó.

use crate::cp::{CreaseAssignment, CreaseId, CreasePattern, FaceId, VertexId};
use crate::flat_fold::{local_flat_foldability_check, FlatFoldViolationKind};
use nalgebra::Point2;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// Tolerancia relativa de holonomía por vértice (× diámetro del papel). FIJADA en la
/// línea base F0-B (`sdd/estado-plano-con-capas/thresholds`): media geométrica del
/// hueco global de 1.69 décadas entre el ruido numérico y los defectos medidos.
pub const HOLONOMY_REL_TOLERANCE: f64 = 1.94e-7;

/// Tolerancia angular (rad) de la comprobación local de plano-plegabilidad.
pub const LOCAL_ANGLE_TOLERANCE: f64 = 1e-6;

/// Seno mínimo (relativo a las longitudes) para llamar «cóncava» a una esquina.
const REFLEX_SINE: f64 = 1e-9;

// ====================================================================== tipos

/// Isometría plana `q = m·p + t` (desarrollo por reflexiones).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Iso2 {
    m: [[f64; 2]; 2],
    t: (f64, f64),
}

impl Iso2 {
    const IDENTITY: Iso2 = Iso2 { m: [[1.0, 0.0], [0.0, 1.0]], t: (0.0, 0.0) };

    fn apply(&self, p: (f64, f64)) -> (f64, f64) {
        (
            self.m[0][0] * p.0 + self.m[0][1] * p.1 + self.t.0,
            self.m[1][0] * p.0 + self.m[1][1] * p.1 + self.t.1,
        )
    }

    /// Reflexión respecto de la recta por `a` con dirección UNITARIA `d`.
    fn reflection(a: (f64, f64), d: (f64, f64)) -> Iso2 {
        let m =
            [[d.0 * d.0 - d.1 * d.1, 2.0 * d.0 * d.1], [2.0 * d.0 * d.1, d.1 * d.1 - d.0 * d.0]];
        let t = (a.0 - (m[0][0] * a.0 + m[0][1] * a.1), a.1 - (m[1][0] * a.0 + m[1][1] * a.1));
        Iso2 { m, t }
    }

    /// `self ∘ other`: primero `other`, después `self`.
    fn compose(&self, other: &Iso2) -> Iso2 {
        let m = [
            [
                self.m[0][0] * other.m[0][0] + self.m[0][1] * other.m[1][0],
                self.m[0][0] * other.m[0][1] + self.m[0][1] * other.m[1][1],
            ],
            [
                self.m[1][0] * other.m[0][0] + self.m[1][1] * other.m[1][0],
                self.m[1][0] * other.m[0][1] + self.m[1][1] * other.m[1][1],
            ],
        ];
        Iso2 { m, t: self.apply(other.t) }
    }

    fn det(&self) -> f64 {
        self.m[0][0] * self.m[1][1] - self.m[0][1] * self.m[1][0]
    }
}

/// Estado plano desarrollado: posición plegada de cada vértice y volteo de cada cara.
#[derive(Debug, Clone)]
pub struct FlatFrame {
    /// Posición de cada vértice en el estado plano (mismo orden que `cp.vertices`). Un
    /// vértice que no pertenece a ninguna cara conserva su posición del papel sin plegar.
    pub positions: Vec<Point2<f64>>,
    /// `face_flipped[f]` = det(mapa de la cara f) < 0: la cara quedó boca abajo.
    pub face_flipped: Vec<bool>,
    maps: Vec<Iso2>,
}

impl FlatFrame {
    /// Imagen en el estado plano del punto `p` (en coordenadas del papel sin plegar)
    /// visto desde la cara `face`.
    pub fn map_point(&self, face: FaceId, p: Point2<f64>) -> Point2<f64> {
        let (x, y) = self.maps[face].apply((p.x, p.y));
        Point2::new(x, y)
    }
}

/// Configuración del diagnóstico.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiagnoseConfig {
    /// Tolerancia relativa (× diámetro del papel) de holonomía y de crease degenerada.
    pub rel_tolerance: f64,
    /// Tolerancia angular (rad) de la comprobación local.
    pub angle_tolerance: f64,
}

impl Default for DiagnoseConfig {
    fn default() -> Self {
        DiagnoseConfig {
            rel_tolerance: HOLONOMY_REL_TOLERANCE,
            angle_tolerance: LOCAL_ANGLE_TOLERANCE,
        }
    }
}

/// Qué clase de holonomía no trivial tiene un vértice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HolonomyKind {
    /// Número par de pliegues: rotación alrededor del vértice (seno con signo).
    Rotation { sin_theta: f64 },
    /// Número impar de pliegues: reflexión, nunca la identidad.
    OddReflection { folds: usize },
}

/// Causa de que un CP esté mal formado.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MalformedKind {
    VertexOutOfRange { vertex: VertexId },
    NonFinitePosition { vertex: VertexId },
    FaceEdgeWithoutCrease { face: FaceId, v0: VertexId, v1: VertexId },
}

/// Un hallazgo localizado.
#[derive(Debug, Clone, PartialEq)]
pub enum FlatIssue {
    /// CP mal formado (índices fuera de rango, posiciones no finitas, arista sin crease).
    MalformedCp(MalformedKind),
    /// Crease de longitud ~0.
    DegenerateCrease { crease: CreaseId, length: f64 },
    /// El papel no es conexo por caras (`components` = 0: el CP no tiene caras).
    DisconnectedPaper { components: usize },
    /// El desarrollo no cierra alrededor de un vértice interior.
    VertexHolonomy { vertex: VertexId, displacement: f64, kind: HolonomyKind },
    /// El vértice no es plano-plegable por sí solo (Maekawa / BLB / Kawasaki / crimp).
    LocalFlatFold { vertex: VertexId, kind: FlatFoldViolationKind },
    /// Lazo NO generado por vértices (cortes, agujeros) que no cierra.
    CycleMismatch { crease: CreaseId, distance: f64 },
    /// Un vértice cae en dos sitios distintos según la cara desde la que se desarrolle
    /// (el papel toca consigo mismo en un vértice sin crease que lo una).
    NotIsometric { vertex: VertexId, distance: f64 },
    /// Cara no convexa que [`convexify`] no puede partir.
    NonConvexFace { face: FaceId },
}

/// Por qué el veredicto no aplica.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotApplicableReason {
    Cuts,
}

/// Veredicto derivado de los hallazgos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlatVerdict {
    Flat,
    NotFlat,
    NotApplicable(NotApplicableReason),
}

/// Informe completo.
#[derive(Debug, Clone)]
pub struct FlatDiagnosis {
    /// Diámetro del papel (diagonal de la caja de los vértices).
    pub scale: f64,
    /// Tolerancia absoluta con la que se decidió el cierre del desarrollo.
    pub frame_tolerance: f64,
    pub verdict: FlatVerdict,
    /// Hallazgos en orden determinista: por clase y, dentro de cada clase, por índice.
    pub issues: Vec<FlatIssue>,
    /// `Some` ⇔ no hay hallazgos de papel mal formado, crease degenerada, papel no
    /// conexo, holonomía, ciclo ni no-isometría. `LocalFlatFold` NO lo impide: lo
    /// decide la fase de capas (que lo reportará como insatisfacible).
    pub frame: Option<FlatFrame>,
}

// ============================================================== geometría base

type P2 = (f64, f64);

fn pos(cp: &CreasePattern, v: VertexId) -> P2 {
    let p = cp.vertices[v].position;
    (p.x, p.y)
}

fn sub(a: P2, b: P2) -> P2 {
    (a.0 - b.0, a.1 - b.1)
}

fn cross(a: P2, b: P2) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn norm(a: P2) -> f64 {
    (a.0 * a.0 + a.1 * a.1).sqrt()
}

fn distance(a: P2, b: P2) -> f64 {
    norm(sub(a, b))
}

/// Diámetro del papel: diagonal de la caja envolvente de los vértices.
fn paper_diameter(cp: &CreasePattern) -> f64 {
    if cp.vertices.is_empty() {
        return 0.0;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for v in &cp.vertices {
        x0 = x0.min(v.position.x);
        y0 = y0.min(v.position.y);
        x1 = x1.max(v.position.x);
        y1 = y1.max(v.position.y);
    }
    let (w, h) = (x1 - x0, y1 - y0);
    (w * w + h * h).sqrt()
}

/// Par ordenado de extremos (clave de arista no dirigida).
fn key(a: VertexId, b: VertexId) -> (VertexId, VertexId) {
    (a.min(b), a.max(b))
}

// ================================================================== holonomía

/// Orden angular SIN trigonometría: semiplano (`y > 0`, o `y = 0` con `x > 0`, primero)
/// y, dentro del semiplano, el signo del producto cruzado. Empates por índice de crease.
/// Es una inserción propia: con direcciones casi paralelas el predicado puede no ser un
/// orden total y `sort_by` podría entrar en pánico; esto nunca.
fn angular_order(dirs: &mut [(P2, CreaseId)]) {
    fn half(d: P2) -> u8 {
        if d.1 > 0.0 || (d.1 == 0.0 && d.0 > 0.0) {
            0
        } else {
            1
        }
    }
    fn before(a: &(P2, CreaseId), b: &(P2, CreaseId)) -> bool {
        let (ha, hb) = (half(a.0), half(b.0));
        if ha != hb {
            return ha < hb;
        }
        let c = cross(a.0, b.0);
        if c != 0.0 {
            return c > 0.0;
        }
        a.1 < b.1
    }
    for i in 1..dirs.len() {
        let mut j = i;
        while j > 0 && before(&dirs[j], &dirs[j - 1]) {
            dirs.swap(j, j - 1);
            j -= 1;
        }
    }
}

/// Holonomía del vértice `v`: composición, en orden angular, de las reflexiones de sus
/// creases M/V. Devuelve `(desplazamiento, clase)` o `None` si no tiene pliegues.
///
/// El desplazamiento es lineal: lo que se mueve un punto a distancia `diameter` del
/// vértice (la cuerda `D·√((1−cos θ)² + sin²θ)`, igual a `θ·D` para θ pequeño). Una
/// reflexión (número impar de pliegues) se mide como `2·D`.
fn vertex_holonomy(
    cp: &CreasePattern,
    v: VertexId,
    incident: &[CreaseId],
    diameter: f64,
) -> Option<(f64, HolonomyKind)> {
    let origin = pos(cp, v);
    let mut dirs: Vec<(P2, CreaseId)> = Vec::new();
    for &ci in incident {
        let c = &cp.creases[ci];
        if !c.assignment.is_fold() {
            continue;
        }
        let other = if c.v0 == v { c.v1 } else { c.v0 };
        let d = sub(pos(cp, other), origin);
        let len = norm(d);
        if len > 0.0 && len.is_finite() {
            dirs.push(((d.0 / len, d.1 / len), ci));
        }
    }
    if dirs.is_empty() {
        return None;
    }
    angular_order(&mut dirs);
    let mut m = [[1.0_f64, 0.0], [0.0, 1.0]];
    for &((dx, dy), _) in &dirs {
        let r = [[dx * dx - dy * dy, 2.0 * dx * dy], [2.0 * dx * dy, dy * dy - dx * dx]];
        m = [
            [m[0][0] * r[0][0] + m[0][1] * r[1][0], m[0][0] * r[0][1] + m[0][1] * r[1][1]],
            [m[1][0] * r[0][0] + m[1][1] * r[1][0], m[1][0] * r[0][1] + m[1][1] * r[1][1]],
        ];
    }
    if dirs.len() % 2 == 1 {
        return Some((2.0 * diameter, HolonomyKind::OddReflection { folds: dirs.len() }));
    }
    let c = (m[0][0] + m[1][1]) / 2.0;
    let s = (m[1][0] - m[0][1]) / 2.0;
    let displacement = diameter * ((1.0 - c) * (1.0 - c) + s * s).sqrt();
    Some((displacement, HolonomyKind::Rotation { sin_theta: s }))
}

// ================================================================== desarrollo

/// Estructura del papel por caras: aristas de cara resueltas a creases y adyacencia.
struct Topology {
    /// Caras que comparten cada crease (sin repetir).
    faces_of_crease: Vec<Vec<FaceId>>,
    /// Por cara: `(crease, cara vecina)` por creases que NO son borde ni corte.
    adjacency: Vec<Vec<(CreaseId, FaceId)>>,
}

/// Valida la estructura y construye la topología, o devuelve los hallazgos de CP mal
/// formado (todos, no solo el primero).
fn build_topology(cp: &CreasePattern) -> Result<Topology, Vec<FlatIssue>> {
    let nv = cp.vertices.len();
    let mut bad = Vec::new();
    for (v, vertex) in cp.vertices.iter().enumerate() {
        if !vertex.position.x.is_finite() || !vertex.position.y.is_finite() {
            bad.push(FlatIssue::MalformedCp(MalformedKind::NonFinitePosition { vertex: v }));
        }
    }
    for c in &cp.creases {
        for v in [c.v0, c.v1] {
            if v >= nv {
                bad.push(FlatIssue::MalformedCp(MalformedKind::VertexOutOfRange { vertex: v }));
            }
        }
    }
    for f in &cp.faces {
        for &v in &f.vertices {
            if v >= nv {
                bad.push(FlatIssue::MalformedCp(MalformedKind::VertexOutOfRange { vertex: v }));
            }
        }
    }
    if !bad.is_empty() {
        return Err(bad);
    }
    // Crease por extremos: Vec ordenado + búsqueda binaria (sin HashMap).
    let mut by_key: Vec<((VertexId, VertexId), CreaseId)> =
        cp.creases.iter().enumerate().map(|(i, c)| (key(c.v0, c.v1), i)).collect();
    by_key.sort();
    let lookup = |a: VertexId, b: VertexId| -> Option<CreaseId> {
        let k = key(a, b);
        let i = by_key.partition_point(|e| e.0 < k);
        by_key.get(i).filter(|e| e.0 == k).map(|e| e.1)
    };
    let mut faces_of_crease: Vec<Vec<FaceId>> = vec![Vec::new(); cp.creases.len()];
    for (fi, f) in cp.faces.iter().enumerate() {
        let vs = &f.vertices;
        for k in 0..vs.len() {
            let (a, b) = (vs[k], vs[(k + 1) % vs.len()]);
            match lookup(a, b) {
                Some(ci) => {
                    if !faces_of_crease[ci].contains(&fi) {
                        faces_of_crease[ci].push(fi);
                    }
                }
                None => bad.push(FlatIssue::MalformedCp(MalformedKind::FaceEdgeWithoutCrease {
                    face: fi,
                    v0: a,
                    v1: b,
                })),
            }
        }
    }
    if !bad.is_empty() {
        return Err(bad);
    }
    let mut adjacency: Vec<Vec<(CreaseId, FaceId)>> = vec![Vec::new(); cp.faces.len()];
    for (ci, c) in cp.creases.iter().enumerate() {
        if matches!(c.assignment, CreaseAssignment::Border | CreaseAssignment::Cut) {
            continue;
        }
        let shared = &faces_of_crease[ci];
        for k in 1..shared.len() {
            adjacency[shared[0]].push((ci, shared[k]));
            adjacency[shared[k]].push((ci, shared[0]));
        }
    }
    Ok(Topology { faces_of_crease, adjacency })
}

/// Desarrollo por árbol de expansión de Prim (como `V_FV_EV_EA_2_Vf_Ff` de Flat-Folder):
/// prioridad por longitud de crease DESCENDENTE (minimiza el error acumulado), empate
/// por índice ASCENDENTE. Cada componente arranca con la identidad en su cara de menor
/// índice. Devuelve los mapas por cara y el número de componentes.
fn develop(cp: &CreasePattern, topo: &Topology, crease_iso: &[Iso2]) -> (Vec<Iso2>, usize) {
    let n = cp.faces.len();
    let mut maps: Vec<Option<Iso2>> = vec![None; n];
    let mut components = 0;
    let lengths: Vec<u64> =
        cp.creases.iter().map(|c| distance(pos(cp, c.v0), pos(cp, c.v1)).to_bits()).collect();
    for start in 0..n {
        if maps[start].is_some() {
            continue;
        }
        components += 1;
        maps[start] = Some(Iso2::IDENTITY);
        let mut heap: BinaryHeap<(u64, Reverse<CreaseId>, FaceId, FaceId)> = BinaryHeap::new();
        let push_edges = |heap: &mut BinaryHeap<_>, f: FaceId, maps: &[Option<Iso2>]| {
            for &(ci, to) in &topo.adjacency[f] {
                if maps[to].is_none() {
                    heap.push((lengths[ci], Reverse(ci), f, to));
                }
            }
        };
        push_edges(&mut heap, start, &maps);
        while let Some((_, Reverse(ci), from, to)) = heap.pop() {
            if maps[to].is_some() {
                continue;
            }
            let base = maps[from].expect("la cara de origen ya tiene mapa");
            maps[to] = Some(base.compose(&crease_iso[ci]));
            push_edges(&mut heap, to, &maps);
        }
    }
    (maps.into_iter().map(|m| m.unwrap_or(Iso2::IDENTITY)).collect(), components)
}

// ============================================================== convexificación

/// ¿Es `r` una esquina cóncava del polígono en `p → q → r` (CCW)?
fn is_reflex(p: P2, q: P2, r: P2) -> bool {
    let (a, b) = (sub(q, p), sub(r, q));
    cross(a, b) < -REFLEX_SINE * norm(a) * norm(b)
}

fn first_reflex(cp: &CreasePattern, poly: &[VertexId]) -> Option<usize> {
    let n = poly.len();
    (0..n).find(|&i| {
        is_reflex(pos(cp, poly[(i + n - 1) % n]), pos(cp, poly[i]), pos(cp, poly[(i + 1) % n]))
    })
}

/// ¿Se cruzan (o se tocan) los segmentos cerrados `ab` y `cd`?
fn segments_touch(a: P2, b: P2, c: P2, d: P2) -> bool {
    let o1 = cross(sub(b, a), sub(c, a));
    let o2 = cross(sub(b, a), sub(d, a));
    let o3 = cross(sub(d, c), sub(a, c));
    let o4 = cross(sub(d, c), sub(b, c));
    if ((o1 > 0.0 && o2 < 0.0) || (o1 < 0.0 && o2 > 0.0))
        && ((o3 > 0.0 && o4 < 0.0) || (o3 < 0.0 && o4 > 0.0))
    {
        return true;
    }
    let on = |o: f64, p: P2, q: P2, r: P2| {
        o == 0.0
            && r.0 >= p.0.min(q.0)
            && r.0 <= p.0.max(q.0)
            && r.1 >= p.1.min(q.1)
            && r.1 <= p.1.max(q.1)
    };
    on(o1, a, b, c) || on(o2, a, b, d) || on(o3, c, d, a) || on(o4, c, d, b)
}

/// Polígono simple: ningún par de aristas no adyacentes se cruza ni se toca.
fn is_simple(cp: &CreasePattern, poly: &[VertexId]) -> bool {
    let n = poly.len();
    for i in 0..n {
        for j in i + 1..n {
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            let (a, b) = (pos(cp, poly[i]), pos(cp, poly[(i + 1) % n]));
            let (c, d) = (pos(cp, poly[j]), pos(cp, poly[(j + 1) % n]));
            if segments_touch(a, b, c, d) {
                return false;
            }
        }
    }
    true
}

/// ¿Cae la dirección `d` (desde el vértice `r`) ESTRICTAMENTE dentro del ángulo
/// interior del polígono CCW en `r`, con vecinos `p` (anterior) y `q` (siguiente)?
/// El interior es el barrido antihorario desde `q − r` hasta `p − r`.
fn in_cone(r: P2, p: P2, q: P2, d: P2) -> bool {
    let (e1, e0) = (sub(q, r), sub(p, r));
    let turn = cross(e1, e0);
    if turn > 0.0 {
        cross(e1, d) > 0.0 && cross(d, e0) > 0.0
    } else if turn < 0.0 {
        !(cross(e0, d) >= 0.0 && cross(d, e1) >= 0.0)
    } else {
        // Recta (e1 y e0 opuestos) o espiga: solo el lado izquierdo de e1 es interior.
        cross(e1, d) > 0.0
    }
}

/// ¿Es `poly[r]–poly[w]` una diagonal interior válida del polígono?
fn valid_diagonal(cp: &CreasePattern, poly: &[VertexId], r: usize, w: usize) -> bool {
    let n = poly.len();
    let (pr, pw) = (pos(cp, poly[r]), pos(cp, poly[w]));
    let d = sub(pw, pr);
    let prev = |i: usize| pos(cp, poly[(i + n - 1) % n]);
    let next = |i: usize| pos(cp, poly[(i + 1) % n]);
    if !in_cone(pr, prev(r), next(r), d) || !in_cone(pw, prev(w), next(w), sub(pr, pw)) {
        return false;
    }
    for i in 0..n {
        let j = (i + 1) % n;
        if i == r || i == w || j == r || j == w {
            continue;
        }
        if segments_touch(pr, pw, pos(cp, poly[i]), pos(cp, poly[j])) {
            return false;
        }
    }
    true
}

/// Piezas convexas de un polígono partido y las diagonales que lo partieron.
type Split = (Vec<Vec<VertexId>>, Vec<(VertexId, VertexId)>);

/// Parte el polígono CCW en piezas convexas con diagonales interiores. Determinista:
/// toma la PRIMERA esquina cóncava y, entre las diagonales válidas que dejan ambos
/// ángulos de esa esquina ≤ π, la más corta (empate: la de menor desplazamiento); si
/// ninguna lo logra, la primera válida. `None` si el polígono no es simple o no hay
/// diagonal.
fn split_polygon(cp: &CreasePattern, poly: &[VertexId]) -> Option<Split> {
    let Some(r) = first_reflex(cp, poly) else {
        return Some((vec![poly.to_vec()], Vec::new()));
    };
    if !is_simple(cp, poly) {
        return None;
    }
    let n = poly.len();
    let pr = pos(cp, poly[r]);
    let (e1, e0) = (sub(pos(cp, poly[(r + 1) % n]), pr), sub(pos(cp, poly[(r + n - 1) % n]), pr));
    let mut best: Option<(f64, usize)> = None; // diagonal que resuelve la esquina
    let mut any: Option<usize> = None;
    for k in 2..n - 1 {
        let w = (r + k) % n;
        if !valid_diagonal(cp, poly, r, w) {
            continue;
        }
        if any.is_none() {
            any = Some(w);
        }
        let d = sub(pos(cp, poly[w]), pr);
        if cross(e1, d) >= 0.0 && cross(d, e0) >= 0.0 {
            let len2 = d.0 * d.0 + d.1 * d.1;
            if best.is_none_or(|(l, _)| len2 < l) {
                best = Some((len2, w));
            }
        }
    }
    let w = best.map(|(_, w)| w).or(any)?;
    let take = |from: usize, to: usize| -> Vec<VertexId> {
        let mut out = vec![poly[from]];
        let mut i = from;
        while i != to {
            i = (i + 1) % n;
            out.push(poly[i]);
        }
        out
    };
    let (a, b) = (take(r, w), take(w, r));
    let mut pieces = Vec::new();
    let mut diagonals = vec![(poly[r], poly[w])];
    for part in [a, b] {
        let (p, d) = split_polygon(cp, &part)?;
        pieces.extend(p);
        diagonals.extend(d);
    }
    Some((pieces, diagonals))
}

/// Parte cada cara no convexa con diagonales `Flat` (determinista). Una cara ya convexa
/// no cambia. Las caras nuevas ocupan, en orden, el sitio de la cara partida; las
/// diagonales se añaden al FINAL de `creases`. `Err(NonConvexFace)` solo si una cara no
/// se puede partir (no es un polígono simple); `Err(MalformedCp)` si el CP no es usable.
pub fn convexify(cp: &CreasePattern, rel_tolerance: f64) -> Result<CreasePattern, FlatIssue> {
    convexify_with_parents(cp, rel_tolerance).map(|(out, _)| out)
}

/// [`convexify`] y, por cada cara del resultado, la cara de `cp` de la que sale (las piezas de
/// una cara partida van seguidas y en orden, así que la lista es no decreciente).
pub fn convexify_with_parents(
    cp: &CreasePattern,
    rel_tolerance: f64,
) -> Result<(CreasePattern, Vec<FaceId>), FlatIssue> {
    let _ = rel_tolerance; // la concavidad se decide por el seno de la esquina (REFLEX_SINE)
    if let Err(mut bad) = build_topology(cp) {
        return Err(bad.swap_remove(0));
    }
    let mut out = cp.clone();
    out.faces.clear();
    let mut parents = Vec::with_capacity(cp.faces.len());
    for (fi, face) in cp.faces.iter().enumerate() {
        if face.vertices.len() < 4 || first_reflex(cp, &face.vertices).is_none() {
            out.faces.push(face.clone());
            parents.push(fi);
            continue;
        }
        let (pieces, diagonals) =
            split_polygon(cp, &face.vertices).ok_or(FlatIssue::NonConvexFace { face: fi })?;
        for piece in pieces {
            out.faces.push(crate::cp::Face { vertices: piece });
            parents.push(fi);
        }
        for (a, b) in diagonals {
            out.creases.push(crate::cp::Crease {
                v0: a,
                v1: b,
                assignment: CreaseAssignment::Flat,
                target_fold_angle: 0.0,
            });
        }
    }
    Ok((out, parents))
}

// ================================================================== diagnóstico

fn empty_diagnosis(scale: f64, issues: Vec<FlatIssue>) -> FlatDiagnosis {
    FlatDiagnosis {
        scale,
        frame_tolerance: 0.0,
        verdict: FlatVerdict::NotFlat,
        issues,
        frame: None,
    }
}

/// Diagnóstico completo (todos los hallazgos, nunca solo el primero). Nunca entra en
/// pánico: un CP inusable sale como [`FlatIssue::MalformedCp`].
pub fn diagnose_flat(cp: &CreasePattern, cfg: &DiagnoseConfig) -> FlatDiagnosis {
    let topo = match build_topology(cp) {
        Ok(t) => t,
        Err(bad) => {
            let finite =
                cp.vertices.iter().all(|v| v.position.x.is_finite() && v.position.y.is_finite());
            let scale = if finite { paper_diameter(cp) } else { 0.0 };
            return empty_diagnosis(scale, bad);
        }
    };
    let scale = paper_diameter(cp);
    let tol_len = cfg.rel_tolerance * scale;
    let mut issues: Vec<FlatIssue> = Vec::new();

    // Creases degeneradas (cualquier asignación).
    let lengths: Vec<f64> =
        cp.creases.iter().map(|c| distance(pos(cp, c.v0), pos(cp, c.v1))).collect();
    let mut degenerate = false;
    for (ci, &length) in lengths.iter().enumerate() {
        if length <= tol_len {
            degenerate = true;
            issues.push(FlatIssue::DegenerateCrease { crease: ci, length });
        }
    }

    // Desarrollo por Prim y conexión del papel.
    let crease_iso: Vec<Iso2> = cp
        .creases
        .iter()
        .enumerate()
        .map(|(ci, c)| {
            if !c.assignment.is_fold() || lengths[ci] <= 0.0 {
                return Iso2::IDENTITY;
            }
            let (a, b) = (pos(cp, c.v0), pos(cp, c.v1));
            let d = sub(b, a);
            Iso2::reflection(a, (d.0 / lengths[ci], d.1 / lengths[ci]))
        })
        .collect();
    let (maps, components) = develop(cp, &topo, &crease_iso);
    if components != 1 {
        issues.push(FlatIssue::DisconnectedPaper { components });
    }

    // Holonomía por vértice interior.
    let mut incident: Vec<Vec<CreaseId>> = vec![Vec::new(); cp.vertices.len()];
    for (ci, c) in cp.creases.iter().enumerate() {
        incident[c.v0].push(ci);
        if c.v1 != c.v0 {
            incident[c.v1].push(ci);
        }
    }
    let mut noise_sum = 0.0;
    let mut holonomy_flagged = false;
    for v in cp.interior_vertices() {
        let Some((displacement, kind)) = vertex_holonomy(cp, v, &incident[v], scale) else {
            continue;
        };
        if displacement > tol_len {
            holonomy_flagged = true;
            issues.push(FlatIssue::VertexHolonomy { vertex: v, displacement, kind });
        } else {
            noise_sum += displacement;
        }
    }
    let frame_tolerance = tol_len + noise_sum;

    // Plano-plegabilidad local (informativo para el frame).
    if let Err(violations) = local_flat_foldability_check(cp, cfg.angle_tolerance) {
        for viol in violations {
            issues.push(FlatIssue::LocalFlatFold { vertex: viol.vertex, kind: viol.kind });
        }
    }

    // Cierre de lazos no generados por vértices e imágenes de cada vértice. Solo si nada
    // más lo explica: con holonomía o creases degeneradas el desajuste ya está localizado.
    let mut cycle_found = false;
    if !holonomy_flagged && !degenerate {
        for (ci, c) in cp.creases.iter().enumerate() {
            if matches!(c.assignment, CreaseAssignment::Border | CreaseAssignment::Cut) {
                continue;
            }
            let shared = &topo.faces_of_crease[ci];
            if shared.len() < 2 {
                continue;
            }
            let expected = maps[shared[0]].compose(&crease_iso[ci]);
            let mut worst = 0.0_f64;
            for &gi in &shared[1..] {
                for &v in &cp.faces[gi].vertices {
                    let p = pos(cp, v);
                    worst = worst.max(distance(expected.apply(p), maps[gi].apply(p)));
                }
            }
            if worst > frame_tolerance {
                cycle_found = true;
                issues.push(FlatIssue::CycleMismatch { crease: ci, distance: worst });
            }
        }
    }
    let mut positions: Vec<Option<P2>> = vec![None; cp.vertices.len()];
    let mut disagreement = vec![0.0_f64; cp.vertices.len()];
    for (fi, face) in cp.faces.iter().enumerate() {
        for &v in &face.vertices {
            let image = maps[fi].apply(pos(cp, v));
            match positions[v] {
                None => positions[v] = Some(image),
                Some(q) => disagreement[v] = disagreement[v].max(distance(q, image)),
            }
        }
    }
    if !holonomy_flagged && !degenerate && !cycle_found && components == 1 {
        for (v, &d) in disagreement.iter().enumerate() {
            if d > frame_tolerance {
                issues.push(FlatIssue::NotIsometric { vertex: v, distance: d });
            }
        }
    }

    // Caras no convexas que no se pueden partir.
    for (fi, face) in cp.faces.iter().enumerate() {
        if face.vertices.len() >= 4
            && first_reflex(cp, &face.vertices).is_some()
            && split_polygon(cp, &face.vertices).is_none()
        {
            issues.push(FlatIssue::NonConvexFace { face: fi });
        }
    }

    // Veredicto y frame.
    let blocks_frame = |i: &FlatIssue| {
        matches!(
            i,
            FlatIssue::MalformedCp(_)
                | FlatIssue::DegenerateCrease { .. }
                | FlatIssue::DisconnectedPaper { .. }
                | FlatIssue::VertexHolonomy { .. }
                | FlatIssue::CycleMismatch { .. }
                | FlatIssue::NotIsometric { .. }
        )
    };
    let frame = if issues.iter().any(blocks_frame) {
        None
    } else {
        let positions = positions
            .iter()
            .enumerate()
            .map(|(v, p)| {
                let (x, y) = p.unwrap_or_else(|| pos(cp, v));
                Point2::new(x, y)
            })
            .collect();
        let face_flipped = maps.iter().map(|m| m.det() < 0.0).collect();
        Some(FlatFrame { positions, face_flipped, maps })
    };
    let has_cuts = cp.creases.iter().any(|c| c.assignment == CreaseAssignment::Cut);
    let hard = issues.iter().any(|i| {
        matches!(
            i,
            FlatIssue::MalformedCp(_)
                | FlatIssue::DegenerateCrease { .. }
                | FlatIssue::DisconnectedPaper { .. }
                | FlatIssue::VertexHolonomy { .. }
                | FlatIssue::LocalFlatFold { .. }
                | FlatIssue::NonConvexFace { .. }
        )
    });
    let verdict = if hard {
        FlatVerdict::NotFlat
    } else if has_cuts {
        FlatVerdict::NotApplicable(NotApplicableReason::Cuts)
    } else if issues.is_empty() {
        FlatVerdict::Flat
    } else {
        FlatVerdict::NotFlat
    };
    // Orden determinista por clase; dentro de cada clase, el de generación (por índice).
    fn class(i: &FlatIssue) -> u8 {
        match i {
            FlatIssue::MalformedCp(_) => 0,
            FlatIssue::DegenerateCrease { .. } => 1,
            FlatIssue::DisconnectedPaper { .. } => 2,
            FlatIssue::VertexHolonomy { .. } => 3,
            FlatIssue::LocalFlatFold { .. } => 4,
            FlatIssue::CycleMismatch { .. } => 5,
            FlatIssue::NotIsometric { .. } => 6,
            FlatIssue::NonConvexFace { .. } => 7,
        }
    }
    issues.sort_by_key(class); // estable: conserva el orden por índice de cada clase
    FlatDiagnosis { scale, frame_tolerance, verdict, issues, frame }
}

/// Desarrollo plano o el diagnóstico que lo impide. `rel_tolerance` es relativa al
/// diámetro del papel.
pub fn flat_frame(cp: &CreasePattern, rel_tolerance: f64) -> Result<FlatFrame, FlatDiagnosis> {
    let cfg = DiagnoseConfig { rel_tolerance, ..DiagnoseConfig::default() };
    let mut d = diagnose_flat(cp, &cfg);
    match d.frame.take() {
        Some(f) => Ok(f),
        None => Err(d),
    }
}
