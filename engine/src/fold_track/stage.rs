//! Un TRAMO de la pista por etapas: la malla entre dos hitos, la guía del pliegue simple y el
//! remuestreo a la malla común de la pista.
//!
//! Medido en el spike `plegado-por-etapas` (ver `RESULTADO.md` y el módulo `flat_milestones`):
//!
//! * La malla del tramo es la del hito MÁS plegado, con las posiciones del hito menos plegado
//!   INTERPOLADAS sobre ella. Superponer las dos triangulaciones crea astillas (aristas de
//!   1e-9·D) que revientan el gradiente (|g| 1e7–1e11).
//! * Las bisagras cuya ala es una aguja (altura < [`NEEDLE_HEIGHT`]·D) se apagan.
//! * Un pliegue simple (el ala) cae en un mínimo local con el cuasiestático puro: se usa, en cada
//!   fotograma, el GIRO RÍGIDO ABSOLUTO del grupo alrededor de su recta como punto de partida y
//!   se relaja con pocas iteraciones ([`GUIDE_ITERS`]).

use super::math::{dihedral, V3};
use super::mesh::{build_mesh_with, HKind, MeshProblem, SimMesh};
use crate::cp::CreaseAssignment;
use crate::flat_figure::PaperRef;
use crate::flat_milestones::{cp_with, Aff, Ctx, Milestone, Operation};
use nalgebra::{Point2, Vector3};
use std::collections::BTreeSet;

/// Altura (fracción de D) de un ala por debajo de la cual la bisagra se apaga.
pub(crate) const NEEDLE_HEIGHT: f64 = 1e-4;
/// Iteraciones de Gauss-Newton por fotograma con la guía rígida.
pub(crate) const GUIDE_ITERS: usize = 8;

fn cross2(a: Point2<f64>, b: Point2<f64>, c: Point2<f64>) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

fn bary(t: &[Point2<f64>; 3], p: Point2<f64>) -> [f64; 3] {
    let d = cross2(t[0], t[1], t[2]);
    let l0 = cross2(p, t[1], t[2]) / d;
    let l1 = cross2(t[0], p, t[2]) / d;
    [l0, l1, 1.0 - l0 - l1]
}

/// Triángulos de una figura realizada, por cara, en coordenadas de PAPEL, con la posición 3D de
/// sus esquinas.
type FaceTris = Vec<([Point2<f64>; 3], [V3; 3])>;

fn paper_tris(ctx: &Ctx, m: &Milestone) -> Vec<FaceTris> {
    let fig = &m.figure;
    let inv: Vec<Aff> = m.state.maps.iter().map(Aff::inverse).collect();
    let pos3 = fig.positions_3d();
    let mut by_face: Vec<FaceTris> = vec![Vec::new(); ctx.cp.faces.len()];
    for t in &fig.triangles {
        let f = t.face as usize;
        let mut pp = [Point2::origin(); 3];
        let mut p3 = [V3::zeros(); 3];
        for i in 0..3 {
            let n = t.nodes[i] as usize;
            let q = fig.points[fig.nodes[n].point as usize];
            let raw = inv[f].apply(Point2::new(q[0], q[1]));
            pp[i] = match fig.nodes[n].paper {
                PaperRef::Vertex(v) => ctx.cp.vertices[v].position,
                PaperRef::Crease { crease } => {
                    let c = &ctx.cp.creases[crease];
                    let (a, b) = (ctx.cp.vertices[c.v0].position, ctx.cp.vertices[c.v1].position);
                    let s = ((raw - a).dot(&(b - a)) / (b - a).norm_squared()).clamp(0.0, 1.0);
                    a + (b - a) * s
                }
                PaperRef::Interior { .. } => raw,
            };
            p3[i] = pos3[n].coords;
        }
        by_face[f].push((pp, p3));
    }
    by_face
}

/// Caras de cada nodo de la malla.
fn node_faces(mesh: &SimMesh) -> Vec<BTreeSet<usize>> {
    let mut faces: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); mesh.paper.len()];
    for (t, tri) in mesh.tris.iter().enumerate() {
        for &v in tri {
            faces[v].insert(mesh.tri_face[t]);
        }
    }
    faces
}

/// Ángulo de la bisagra con el convenio de signo de la asignación (valle negativo): un pliegue
/// plegado que sale con el signo cambiado (a ±π por un pellizco) se desenrolla.
fn hinge_angle(
    x: &[V3],
    a: usize,
    b: usize,
    c: usize,
    d: usize,
    asg: Option<CreaseAssignment>,
) -> f64 {
    let Some((mut th, _)) = dihedral(&x[c], &x[d], &x[a], &x[b]) else { return 0.0 };
    if let Some(asg) = asg {
        let s = match asg {
            CreaseAssignment::Valley => -1.0,
            CreaseAssignment::Mountain => 1.0,
            _ => 0.0,
        };
        if s * th < 0.0 && th.abs() > std::f64::consts::FRAC_PI_2 {
            th += s * std::f64::consts::TAU;
        }
    }
    th
}

/// La malla del tramo entre `hi` (más plegado, `t = 1`) y `lo` (menos plegado, `t = 0`).
pub(crate) fn build_stage_mesh(
    ctx: &Ctx,
    hi: &Milestone,
    lo: &Milestone,
) -> Result<SimMesh, MeshProblem> {
    let cp_hi = cp_with(&ctx.cp, &hi.assignment);
    let is_fold = |c: usize| hi.assignment[c].is_fold() || lo.assignment[c].is_fold();
    let mut mesh = build_mesh_with(&cp_hi, &hi.figure, ctx.rel_tolerance, &is_fold)?;
    let d = mesh.d;

    // Posiciones del hito menos plegado sobre los nodos de la malla (en unidades de D).
    let lo_tris = paper_tris(ctx, lo);
    let faces = node_faces(&mesh);
    let mut x_lo: Vec<V3> = Vec::with_capacity(mesh.paper.len());
    for (node, node_faces) in faces.iter().enumerate() {
        let p = Point2::new(mesh.paper[node].x * d, mesh.paper[node].y * d);
        let mut best: Option<(f64, V3)> = None;
        for &f in node_faces {
            for (pp, p3) in &lo_tris[f] {
                let l = bary(pp, p);
                let worst = l[0].min(l[1]).min(l[2]);
                if best.as_ref().is_none_or(|b| worst > b.0) {
                    best = Some((worst, p3[0] * l[0] + p3[1] * l[1] + p3[2] * l[2]));
                }
            }
        }
        let Some((_, q)) = best else { return Err(MeshProblem::Empty) };
        x_lo.push(q / d);
    }

    for e in mesh.edges.iter_mut() {
        e.ll = (x_lo[e.a] - x_lo[e.b]).norm();
    }
    // altura mínima de cada ala (2A / arista mayor): una aguja no tiene diedro fiable
    let min_height = |a: usize, b: usize, c: usize| {
        let (pa, pb, pc) = (mesh.paper[a], mesh.paper[b], mesh.paper[c]);
        let a2 = cross2(pa, pb, pc).abs();
        let mx = (pa - pb).norm().max((pb - pc).norm()).max((pc - pa).norm());
        a2 / mx.max(1e-300)
    };
    let mut hinges = std::mem::take(&mut mesh.hinges);
    for h in hinges.iter_mut() {
        let wh = min_height(h.a, h.b, h.c).min(min_height(h.a, h.b, h.d));
        h.wgt = if wh < NEEDLE_HEIGHT { 0.0 } else { 1.0 };
        let asg_lo = match h.kind {
            HKind::Crease(c) => Some(lo.assignment[c]).filter(|a| a.is_fold()),
            HKind::Flat => None,
        };
        // cada extremo con el signo de SU asignación: un pliegue que pasa de M a V (pliegue
        // invertido) se interpola de +π a −π pasando por 0
        h.theta_lo = hinge_angle(&x_lo, h.a, h.b, h.c, h.d, asg_lo);
    }
    mesh.hinges = hinges;
    mesh.lo = Some(x_lo);
    Ok(mesh)
}

/// Guía de un pliegue SIMPLE: los nodos del grupo `X` giran rígidamente alrededor del eje (punto
/// `p`, dirección `u`).
#[derive(Clone, Debug)]
pub(crate) struct Guide {
    pub xnode: Vec<bool>,
    pub p: V3,
    pub u: V3,
    pub sign: f64,
}

impl Guide {
    /// `x` con los nodos del grupo girados `phi` radianes alrededor del eje.
    pub fn rotate(&self, x: &[V3], phi: f64) -> Vec<V3> {
        let (c, s) = (phi.cos(), phi.sin());
        x.iter()
            .enumerate()
            .map(|(i, q)| {
                if !self.xnode[i] {
                    return *q;
                }
                let v = q - self.p;
                let r = v * c + self.u.cross(&v) * s + self.u * (self.u.dot(&v) * (1.0 - c));
                self.p + r
            })
            .collect()
    }

    /// La misma guía vista tras un movimiento rígido `x' = r·x + t`.
    pub fn moved(&self, r: &nalgebra::Matrix3<f64>, t: &V3) -> Guide {
        Guide { xnode: self.xnode.clone(), p: r * self.p + t, u: r * self.u, sign: self.sign }
    }
}

/// Guía del pliegue simple `op` del hito `hi` (el más plegado) sobre la malla del tramo, en el
/// marco propio de `hi`: el grupo `X` gira por ENCIMA del resto si está encima donde se solapan.
pub(crate) fn make_guide(hi: &Milestone, op: &Operation, mesh: &SimMesh) -> Option<Guide> {
    if op.faces.is_empty() || !op.flipped.is_empty() {
        return None;
    }
    let nf = hi.state.maps.len();
    let mut x = vec![false; nf];
    for &f in &op.faces {
        x[f] = true;
    }
    let faces = node_faces(mesh);
    let nn = mesh.paper.len();
    let xnode: Vec<bool> =
        faces.iter().map(|fs| !fs.is_empty() && fs.iter().all(|&f| x[f])).collect();
    let hinge: Vec<usize> = (0..nn)
        .filter(|&i| faces[i].iter().any(|&f| x[f]) && faces[i].iter().any(|&f| !x[f]))
        .collect();
    if hinge.is_empty() || !xnode.iter().any(|b| *b) {
        return None;
    }
    let za = hinge.iter().map(|&i| mesh.fig[i].z).sum::<f64>() / hinge.len() as f64;
    let n = Vector3::new(op.n[0], op.n[1], 0.0);
    let p = n * (op.o / mesh.d) + Vector3::new(0.0, 0.0, za);
    let u = Vector3::new(-op.n[1], op.n[0], 0.0);
    // ¿X encima del resto donde se solapan?
    let (mut up, mut down) = (0, 0);
    for (k, &lo_above) in &hi.state.order {
        let (a, b) = crate::flat_layers::math::unpair_key(*k);
        let (a, b) = (a as usize, b as usize);
        if x[a] != x[b] {
            if x[a] == lo_above {
                up += 1;
            } else {
                down += 1;
            }
        }
    }
    let mut g = Guide { xnode, p, u, sign: 1.0 };
    let r = g.rotate(&mesh.fig, std::f64::consts::FRAC_PI_2);
    let zs: Vec<f64> = (0..nn).filter(|&i| g.xnode[i]).map(|i| r[i].z).collect();
    let zc = zs.iter().sum::<f64>() / zs.len().max(1) as f64;
    if (zc > za) != (up >= down) {
        g.sign = -1.0;
    }
    Some(g)
}

/// Interpolación de las posiciones de una malla de tramo en los nodos de la malla COMÚN de la
/// pista: cada nodo común cae dentro de un triángulo (de su misma cara) del tramo.
pub(crate) struct Resampler {
    tri: Vec<u32>,
    bary: Vec<[f64; 3]>,
    tris: Vec<[usize; 3]>,
}

impl Resampler {
    pub fn new(common: &SimMesh, mesh: &SimMesh) -> Resampler {
        let cfaces = node_faces(common);
        let mut by_face: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
        for (t, &f) in mesh.tri_face.iter().enumerate() {
            by_face.entry(f).or_default().push(t);
        }
        let mut tri = Vec::with_capacity(common.paper.len());
        let mut bar = Vec::with_capacity(common.paper.len());
        for (node, node_faces) in cfaces.iter().enumerate() {
            let p = common.paper[node];
            let mut best: Option<(f64, usize, [f64; 3])> = None;
            for f in node_faces {
                for &t in by_face.get(f).map(Vec::as_slice).unwrap_or(&[]) {
                    let tr = mesh.tris[t];
                    let corners = [mesh.paper[tr[0]], mesh.paper[tr[1]], mesh.paper[tr[2]]];
                    let l = bary(&corners, p);
                    let worst = l[0].min(l[1]).min(l[2]);
                    if best.as_ref().is_none_or(|b| worst > b.0) {
                        best = Some((worst, t, l));
                    }
                }
            }
            // un nodo sin triángulo (no debería ocurrir): el nodo 0 del tramo, sin peso
            let (_, t, l) = best.unwrap_or((0.0, 0, [1.0, 0.0, 0.0]));
            tri.push(t as u32);
            bar.push(l);
        }
        Resampler { tri, bary: bar, tris: mesh.tris.clone() }
    }

    pub fn apply(&self, x: &[V3]) -> Vec<V3> {
        self.tri
            .iter()
            .zip(&self.bary)
            .map(|(&t, l)| {
                let tr = self.tris[t as usize];
                x[tr[0]] * l[0] + x[tr[1]] * l[1] + x[tr[2]] * l[2]
            })
            .collect()
    }
}

/// Percentil 99 del estirado PROPIO del movimiento: `|l − L(s)| / L_papel` con `L(s)` el largo de
/// reposo interpolado entre los dos hitos (sin el estirado que la figura de cada hito ya trae por
/// los escalones de grosor). Aristas de papel ≥ `min_len`.
pub(crate) fn strain_motion_p99(mesh: &SimMesh, x: &[V3], s: f64, power: f64, min_len: f64) -> f64 {
    let w = s.clamp(0.0, 1.0).powf(power);
    let mut v: Vec<f64> = mesh
        .edges
        .iter()
        .filter(|e| e.lp >= min_len)
        .map(|e| (((x[e.a] - x[e.b]).norm() - (e.ll + w * (e.lf - e.ll))) / e.lp).abs())
        .collect();
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() as f64 * 0.99) as usize).min(v.len() - 1)]
}
