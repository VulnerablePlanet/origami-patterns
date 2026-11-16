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
use crate::flat_milestones::{cp_with, face_area, Aff, Ctx, Milestone, Operation};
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
            .map(|(i, q)| if self.xnode[i] { self.turn(q, c, s) } else { *q })
            .collect()
    }

    /// El punto `q` girado alrededor del eje un ángulo de coseno `c` y seno `s`.
    fn turn(&self, q: &V3, c: f64, s: f64) -> V3 {
        self.p + self.spin(&(q - self.p), c, s)
    }

    /// El vector `v` girado alrededor de la dirección del eje (coseno `c`, seno `s`).
    fn spin(&self, v: &V3, c: f64, s: f64) -> V3 {
        v * c + self.u.cross(v) * s + self.u * (self.u.dot(v) * (1.0 - c))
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

/// Rigidez del resorte que ata cada nodo QUIETO de un pliegue simple a su trayectoria entre los
/// dos hitos (por encima de las barras, `kb/L` ≤ 1e3: lo quieto sigue la trayectoria).
pub(crate) const PIN_K: f64 = 1e6;
/// Rigidez del resorte BLANDO de los nodos de la BISAGRA (caras quietas y móviles a la vez).
/// MEDIDO en el ala de la grulla (sonda de la etapa sola: fotogramas marcados y percentil 99 del
/// estirado propio): suelta 98,4 % y 2,4e-3; 1 → 96,2 % y 2,7e-3; 10 → 89,8 % y 4,3e-3; 1e2 →
/// 66,7 % pero 8,9e-3 (2,8e-2 con la numeración del documento), más de lo que admite un
/// movimiento (ver `staged::overstretched`). Con 10 los estrechados quedan a 0 marcados.
pub(crate) const PIN_HINGE_K: f64 = 10.0;

/// Lo QUIETO de un tramo atado a su trayectoria: cada nodo con rigidez `k[i] > 0` sigue
/// `lo + s⁴·(hi − lo)` (el mismo calendario que los largos de reposo).
#[derive(Clone, Debug)]
pub(crate) struct Pin {
    pub k: Vec<f64>,
    pub lo: Vec<V3>,
    pub hi: Vec<V3>,
}

impl Pin {
    /// Posición prescrita del nodo `i` con peso `w = s⁴`.
    pub fn target(&self, i: usize, w: f64) -> V3 {
        self.lo[i] + (self.hi[i] - self.lo[i]) * w
    }
}

/// Lo QUIETO del tramo entre `hi` y `lo` sobre su malla, atado a la interpolación de posiciones
/// entre los dos hitos (cambio `estado-plano-con-capas`, spike `traspaso-por-etapas`).
///
/// MEDIDO: interpolar linealmente las posiciones entre dos hitos no cruza capas que no se mueven
/// (dos apilados planos con el mismo orden), pero el solver, libre, se desvía de esa
/// interpolación 42–620 grosores y las cruza: el traspaso era un artefacto del solver.
///
/// * Las caras se agrupan por su movimiento RELATIVO `C_f = lo_f ∘ hi_f⁻¹`; el grupo de más área
///   es lo quieto (no basta «el mismo mapa»: el marco plano de `lo` puede anclar una cara que se
///   mueve, y entonces lo quieto sale movido en ese marco).
/// * Las posiciones de `lo` se re-expresan en el marco de lo quieto: `C⁻¹` en el plano y, si `C`
///   invierte, `z → c − z` (un giro de π alrededor de una recta: movimiento propio).
/// * Nodos con todas sus caras quietas: [`PIN_K`]; nodos de la bisagra: [`PIN_HINGE_K`].
///
/// `None` si no hay nada quieto.
pub(crate) fn quiet_pin(ctx: &Ctx, hi: &Milestone, lo: &Milestone, mesh: &SimMesh) -> Option<Pin> {
    mesh.lo.as_ref()?;
    let (rel, keys) = relative_moves(hi, lo, mesh.d)?;
    let mut groups: std::collections::BTreeMap<[i64; 6], f64> = Default::default();
    for (f, k) in keys.iter().enumerate() {
        *groups.entry(*k).or_insert(0.0) += face_area(&ctx.cp, f);
    }
    let quiet_key = *groups.iter().max_by(|a, b| a.1.total_cmp(b.1))?.0;
    let quiet: Vec<bool> = keys.iter().map(|k| *k == quiet_key).collect();
    let faces = node_faces(mesh);
    let nn = mesh.paper.len();
    let k: Vec<f64> = faces
        .iter()
        .map(|fs| {
            let (q, m) = (fs.iter().any(|&f| quiet[f]), fs.iter().any(|&f| !quiet[f]));
            match (q, m) {
                (true, false) => PIN_K,
                (true, true) => PIN_HINGE_K,
                _ => 0.0,
            }
        })
        .collect();
    let still: Vec<usize> = (0..nn).filter(|&i| k[i] == PIN_K).collect();
    if still.is_empty() {
        return None;
    }
    let c = rel[quiet.iter().position(|&b| b)?];
    let lo_q = lo_in_frame(mesh, &c, &still)?;
    Some(Pin { k, lo: lo_q, hi: mesh.fig.clone() })
}

/// Movimiento relativo de cada cara entre los dos hitos, `C_f = lo_f ∘ hi_f⁻¹`, y su clave
/// (cuantizada a 1e-6, con la traslación en unidades de D).
fn relative_moves(hi: &Milestone, lo: &Milestone, d: f64) -> Option<(Vec<Aff>, Vec<[i64; 6]>)> {
    let nf = hi.state.maps.len();
    if lo.state.maps.len() != nf {
        return None;
    }
    let rel: Vec<Aff> =
        (0..nf).map(|f| lo.state.maps[f].compose(&hi.state.maps[f].inverse())).collect();
    let q = |v: f64| (v * 1e6).round() as i64;
    let keys = rel
        .iter()
        .map(|a| [q(a.m[0][0]), q(a.m[0][1]), q(a.m[1][0]), q(a.m[1][1]), q(a.t[0] / d), q(a.t[1] / d)])
        .collect();
    Some((rel, keys))
}

/// Las posiciones del hito menos plegado (`mesh.lo`) re-expresadas en el marco de las caras cuyo
/// movimiento relativo es `c`: `C⁻¹` en el plano y, si `C` invierte, `z → c − z` (un giro de π
/// alrededor de una recta: movimiento propio). `still` son nodos de esas caras: no se mueven en
/// planta; si no coinciden (a 1e-6·D), los marcos no son los de los mapas y no hay marco común.
fn lo_in_frame(mesh: &SimMesh, c: &Aff, still: &[usize]) -> Option<Vec<V3>> {
    let x_lo = mesh.lo.as_ref()?;
    if still.is_empty() {
        return None;
    }
    let d = mesh.d;
    let q = |v: f64| (v * 1e6).round() as i64;
    let ident = [c.m[0][0], c.m[0][1], c.m[1][0], c.m[1][1], c.t[0] / d, c.t[1] / d]
        .iter()
        .zip([1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
        .all(|(a, b)| q(*a) == q(b));
    let lo_q: Vec<V3> = if ident {
        x_lo.clone()
    } else {
        let ci = c.inverse();
        let flip = c.det() < 0.0;
        let cz = still.iter().map(|&i| mesh.fig[i].z + x_lo[i].z).sum::<f64>() / still.len() as f64;
        x_lo.iter()
            .map(|p| {
                let pp = ci.apply(Point2::new(p.x * d, p.y * d));
                V3::new(pp.x / d, pp.y / d, if flip { cz - p.z } else { p.z })
            })
            .collect()
    };
    let off = still
        .iter()
        .map(|&i| (lo_q[i].x - mesh.fig[i].x).hypot(lo_q[i].y - mesh.fig[i].y))
        .fold(0.0, f64::max);
    (off <= 1e-6).then_some(lo_q)
}

/// Un pliegue SIMPLE GENERADO, no resuelto (investigación «plegado complejo», línea L1): el grupo
/// `X` gira RÍGIDO alrededor de su recta, lo demás sigue la interpolación de posiciones entre los
/// dos hitos y la forma de `X` se interpola igual, pero en el marco que gira con él.
///
/// * En el marco que gira, `X` va de su forma en `hi` a la de `lo` girada de vuelta (`−π`): dos
///   apilados con el MISMO orden de capas (girar π invierte el orden y girar de vuelta lo
///   restituye), y la interpolación de dos apilados con el mismo orden no cruza capas (medido en
///   el spike `traspaso-por-etapas`: 0 pares profundos entre capas quietas).
/// * Los extremos son EXACTOS: `s = 1` es `hi` y `s = 0` es `lo` (en el marco de lo quieto).
/// * Solo la franja de la bisagra (nodos de caras de `X` y del resto a la vez, y sus vecinos)
///   recoge la diferencia entre el eje común y la altura de cada capa: ahí se relaja en local.
#[derive(Clone, Debug)]
pub(crate) struct Kinematic {
    guide: Guide,
    /// `hi` (la malla del tramo), `lo` en el marco de lo quieto y, en los nodos de `X`, `lo`
    /// girado de vuelta al marco de `hi`.
    hi: Vec<V3>,
    lo: Vec<V3>,
    back: Vec<V3>,
    power: f64,
    xface: Vec<bool>,
    /// Nodos de la bisagra (de caras de `X` y del resto a la vez).
    band: Vec<bool>,
    /// El eje en `lo` (el de `hi` es `guide.p`): a la altura media de la bisagra en cada hito.
    axis_lo: V3,
}

impl Kinematic {
    /// Posiciones generadas con el parámetro del tramo `s` (1 = `hi`, 0 = `lo`).
    pub fn at(&self, s: f64) -> Vec<V3> {
        let s = s.clamp(0.0, 1.0);
        let w = s.powf(self.power);
        let phi = self.guide.sign * std::f64::consts::PI * (1.0 - s);
        let (c, sn) = (phi.cos(), phi.sin());
        let k: i32 = std::env::var("SPIKE_AXIS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        let beta = if k > 0 { (1.0 - phi.sin().abs()).powi(k) } else { 1.0 };
        (0..self.hi.len())
            .map(|i| {
                if self.guide.xnode[i] {
                    // en el marco que gira con X, relativo al eje que se mueve con la bisagra
                    let a = self.axis_lo + (self.guide.p - self.axis_lo) * w;
                    let y = (self.back[i] - self.axis_lo)
                        + ((self.hi[i] - self.guide.p) - (self.back[i] - self.axis_lo)) * w;
                    a + self.guide.spin(&y, c, sn)
                } else {
                    let b = self.lo[i] + (self.hi[i] - self.lo[i]) * w;
                    if k > 0 && self.band[i] {
                        // la bisagra se acerca al eje mientras el grupo gira
                        let v = b - self.guide.p;
                        let on = self.guide.p + self.guide.u * self.guide.u.dot(&v);
                        on + (b - on) * beta
                    } else {
                        b
                    }
                }
            })
            .collect()
    }

    /// SPIKE (temporal): aristas estiradas > 5e-3 por clase de nodos (X, resto, bisagra).
    pub fn debug_strain(&self, mesh: &SimMesh, x: &[V3], s: f64) -> String {
        let faces = node_faces(mesh);
        let n = mesh.paper.len();
        let cls: Vec<u8> = (0..n)
            .map(|i| {
                if self.guide.xnode[i] {
                    0
                } else if faces[i].iter().all(|&f| !self.is_x_face(mesh, f)) {
                    1
                } else {
                    2
                }
            })
            .collect();
        let w = s.clamp(0.0, 1.0).powf(self.power);
        let mut cnt = std::collections::BTreeMap::<(u8, u8), (usize, usize, f64)>::new();
        for e in &mesh.edges {
            if e.lp < 1e-3 {
                continue;
            }
            let st = (((x[e.a] - x[e.b]).norm() - (e.ll + w * (e.lf - e.ll))) / e.lp).abs();
            let k = (cls[e.a].min(cls[e.b]), cls[e.a].max(cls[e.b]));
            let c = cnt.entry(k).or_insert((0, 0, 0.0));
            c.0 += 1;
            if st > 5e-3 {
                c.1 += 1;
            }
            c.2 = c.2.max(st);
        }
        format!("{cnt:?}")
    }

    /// SPIKE (temporal): pares que se cortan más de `cut` por clase de triángulo (X, resto,
    /// toca la bisagra) y anillo mínimo.
    pub fn debug_pen(&self, mesh: &SimMesh, x: &[V3], cut: f64, ring: &[usize]) -> String {
        let faces = node_faces(mesh);
        let cls: Vec<u8> = (0..mesh.paper.len())
            .map(|i| {
                if self.guide.xnode[i] {
                    0
                } else if faces[i].iter().all(|&f| !self.xface[f]) {
                    1
                } else {
                    2
                }
            })
            .collect();
        let tcls = |t: usize| {
            let c: Vec<u8> = mesh.tris[t].iter().map(|&v| cls[v]).collect();
            if c.contains(&2) {
                2
            } else if c.iter().all(|&k| k == 0) {
                0
            } else if c.iter().all(|&k| k == 1) {
                1
            } else {
                3
            }
        };
        let tring = |t: usize| mesh.tris[t].iter().map(|&v| ring[v]).min().unwrap_or(99);
        let mut cnt = std::collections::BTreeMap::<(u8, u8), usize>::new();
        let mut rings = std::collections::BTreeMap::<(usize, usize), usize>::new();
        for (a, b) in super::measure::penetrating_pairs(&mesh.tris, x) {
            if super::measure::cut_length(mesh.tris[a], mesh.tris[b], x) <= cut {
                continue;
            }
            let (ca, cb) = (tcls(a), tcls(b));
            *cnt.entry((ca.min(cb), ca.max(cb))).or_insert(0) += 1;
            let (ra, rb) = (tring(a), tring(b));
            *rings.entry((ra.min(rb), ra.max(rb))).or_insert(0) += 1;
        }
        format!("clases {cnt:?} anillos {rings:?}")
    }

    /// SPIKE (temporal): geometría de la bisagra.
    pub fn debug_geom(&self, mesh: &SimMesh, tau: f64) -> String {
        let faces = node_faces(mesh);
        let n = mesh.paper.len();
        let band: Vec<usize> = (0..n)
            .filter(|&i| {
                faces[i].iter().any(|&f| self.xface[f]) && faces[i].iter().any(|&f| !self.xface[f])
            })
            .collect();
        let mut dz: Vec<i64> =
            band.iter().map(|&i| ((self.hi[i].z - self.guide.p.z) / tau).round() as i64).collect();
        dz.sort_unstable();
        // distancia en planta de la bisagra a la recta
        let dl = band
            .iter()
            .map(|&i| {
                let v = self.hi[i] - self.guide.p;
                let w = v - self.guide.u * self.guide.u.dot(&v);
                (w.x.powi(2) + w.y.powi(2)).sqrt()
            })
            .fold(0.0, f64::max);
        let back_xy = (0..n)
            .filter(|&i| self.guide.xnode[i])
            .map(|i| (self.back[i].x - self.hi[i].x).hypot(self.back[i].y - self.hi[i].y))
            .fold(0.0, f64::max);
        let back_z = (0..n)
            .filter(|&i| self.guide.xnode[i])
            .map(|i| ((self.back[i].z - self.hi[i].z) / tau).abs())
            .fold(0.0, f64::max);
        let lo_z = (0..n)
            .filter(|&i| !self.guide.xnode[i])
            .map(|i| ((self.lo[i].z - self.hi[i].z) / tau).abs())
            .fold(0.0, f64::max);
        let mut el: Vec<f64> = mesh
            .edges
            .iter()
            .filter(|e| {
                (self.guide.xnode[e.a] && band.contains(&e.b))
                    || (self.guide.xnode[e.b] && band.contains(&e.a))
            })
            .map(|e| e.lp / tau)
            .collect();
        el.sort_by(|a, b| a.total_cmp(b));
        // componentes de X (por aristas entre nodos que no son del resto)
        let notr: Vec<bool> = (0..n).map(|i| faces[i].iter().any(|&f| self.xface[f])).collect();
        let mut comp: Vec<usize> = (0..n).collect();
        fn root(c: &mut [usize], i: usize) -> usize {
            let mut r = i;
            while c[r] != r {
                r = c[r];
            }
            c[i] = r;
            r
        }
        for e in &mesh.edges {
            if self.guide.xnode[e.a] && self.guide.xnode[e.b] {
                let (a, b) = (root(&mut comp, e.a), root(&mut comp, e.b));
                comp[a] = b;
            }
        }
        let mut groups: std::collections::BTreeMap<usize, (usize, Vec<i64>)> = Default::default();
        for i in 0..n {
            if self.guide.xnode[i] {
                let r = root(&mut comp, i);
                groups.entry(r).or_default().0 += 1;
            }
        }
        for e in &mesh.edges {
            for (a, b) in [(e.a, e.b), (e.b, e.a)] {
                if self.guide.xnode[a] && notr[b] && !self.guide.xnode[b] {
                    let r = root(&mut comp, a);
                    let z = ((self.hi[b].z - self.guide.p.z) / tau).round() as i64;
                    let g = groups.entry(r).or_default();
                    if !g.1.contains(&z) {
                        g.1.push(z);
                    }
                }
            }
        }
        let comps: Vec<(usize, Vec<i64>)> = groups.into_values().collect();
        format!(
            "componentes de X (nodos, dz/tau de su bisagra) {comps:?}; "
        ) + &format!(
            "tau/D {tau:.2e}; bisagra {} nodos, dz/tau {dz:?}; a la recta en planta {dl:.2e}; \
             back xy {back_xy:.2e} z/tau {back_z:.1}; resto lo z/tau {lo_z:.1}; aristas X-bisagra/tau \
             min {:.1} med {:.1}",
            band.len(),
            el.first().copied().unwrap_or(0.0),
            el.get(el.len() / 2).copied().unwrap_or(0.0)
        )
    }

    /// SPIKE (temporal): anillo de cada nodo desde la bisagra (99 si lejos).
    pub fn debug_rings(&self, mesh: &SimMesh) -> Vec<usize> {
        let faces = node_faces(mesh);
        let n = mesh.paper.len();
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
        for e in &mesh.edges {
            adj[e.a].push(e.b);
            adj[e.b].push(e.a);
        }
        let mut ring: Vec<usize> = (0..n)
            .map(|i| {
                let x = faces[i].iter().any(|&f| self.xface[f]);
                let r = faces[i].iter().any(|&f| !self.xface[f]);
                if x && r { 0 } else { 99 }
            })
            .collect();
        let mut front: Vec<usize> = (0..n).filter(|&i| ring[i] == 0).collect();
        for k in 1..10 {
            let mut next = Vec::new();
            for &i in &front {
                for &j in &adj[i] {
                    if ring[j] == 99 {
                        ring[j] = k;
                        next.push(j);
                    }
                }
            }
            front = next;
        }
        ring
    }

    fn is_x_face(&self, _mesh: &SimMesh, f: usize) -> bool {
        self.xface[f]
    }

    /// Distancia máxima de un nodo de `X` al eje (unidades de D): fija el paso del giro.
    pub fn reach(&self) -> f64 {
        (0..self.hi.len())
            .filter(|&i| self.guide.xnode[i])
            .map(|i| {
                let v = self.hi[i] - self.guide.p;
                (v - self.guide.u * self.guide.u.dot(&v)).norm()
            })
            .fold(0.0, f64::max)
    }
}

/// Anillos de nodos (por aristas de la malla) alrededor de la bisagra que se relajan en local.
pub(crate) const BAND_RINGS: usize = 2;
/// Iteraciones de Gauss-Newton por fotograma en la franja de la bisagra.
pub(crate) const BAND_ITERS: usize = 3;

/// La FRANJA de la bisagra de un pliegue simple generado: un subproblema pequeño con los nodos a
/// [`BAND_RINGS`] aristas o menos de la bisagra LIBRES y sus vecinos FIJOS (atados con [`PIN_K`] a
/// la posición generada), relajado con el mismo modelo de energía que la marcha.
pub(crate) struct Band {
    model: super::model::Model,
    sky: super::math::Skyline,
    /// Nodo de la malla del tramo de cada nodo local, y si es libre.
    global: Vec<usize>,
    free: Vec<bool>,
    /// Lo que la relajación movió los nodos libres en el fotograma anterior (se arrastra al
    /// siguiente como punto de partida).
    offset: Vec<V3>,
    /// Clase de cada nodo local: 0 de `X`, 1 del resto, 2 de la bisagra.
    class: Vec<u8>,
    /// Eje del giro (dirección) y sentido.
    u: V3,
    sign: f64,
    /// SPIKE: tope del desplazamiento de un nodo libre (0 = sin tope) y el mayor visto.
    pub clamp: f64,
    pub omax: f64,
    /// Coste de un paso de Gauss-Newton (unidades).
    pub step_flops: u64,
}

impl Band {
    /// La franja de `kin` sobre `mesh`, o `None` si no hay bisagra.
    pub fn new(kin: &Kinematic, mesh: &SimMesh, params: super::model::Params) -> Option<Band> {
        let n = mesh.paper.len();
        let faces = node_faces(mesh);
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
        for e in &mesh.edges {
            adj[e.a].push(e.b);
            adj[e.b].push(e.a);
        }
        // anillo 0: nodos de caras de X y del resto a la vez
        let mut ring: Vec<Option<usize>> = (0..n)
            .map(|i| {
                let x = faces[i].iter().any(|&f| kin.xface[f]);
                let r = faces[i].iter().any(|&f| !kin.xface[f]);
                (x && r).then_some(0)
            })
            .collect();
        let mut front: Vec<usize> = (0..n).filter(|&i| ring[i].is_some()).collect();
        if front.is_empty() {
            return None;
        }
        let rings = std::env::var("SPIKE_RINGS").ok().and_then(|v| v.parse().ok()).unwrap_or(BAND_RINGS);
        for k in 1..=rings {
            let mut next = Vec::new();
            for &i in &front {
                for &j in &adj[i] {
                    if ring[j].is_none() {
                        ring[j] = Some(k);
                        next.push(j);
                    }
                }
            }
            front = next;
        }
        let free_g: Vec<bool> = ring.iter().map(Option::is_some).collect();
        // los elementos que tocan un nodo libre, y todos sus nodos
        let mut used = free_g.clone();
        let touching: Vec<&super::mesh::Edge> =
            mesh.edges.iter().filter(|e| free_g[e.a] || free_g[e.b]).collect();
        let tris: Vec<usize> =
            (0..mesh.tris.len()).filter(|&t| mesh.tris[t].iter().any(|&v| free_g[v])).collect();
        let hinges: Vec<&super::mesh::Hinge> = mesh
            .hinges
            .iter()
            .filter(|h| [h.a, h.b, h.c, h.d].iter().any(|&v| free_g[v]))
            .collect();
        for e in &touching {
            used[e.a] = true;
            used[e.b] = true;
        }
        for &t in &tris {
            for &v in &mesh.tris[t] {
                used[v] = true;
            }
        }
        for h in &hinges {
            for v in [h.a, h.b, h.c, h.d] {
                used[v] = true;
            }
        }
        // todas las aristas entre nodos del subproblema: el perfil del Hessiano (las de dos nodos
        // fijos no cambian la solución)
        let edges: Vec<&super::mesh::Edge> =
            mesh.edges.iter().filter(|e| used[e.a] && used[e.b]).collect();
        let global: Vec<usize> = (0..n).filter(|&i| used[i]).collect();
        let mut local = vec![usize::MAX; n];
        for (l, &g) in global.iter().enumerate() {
            local[g] = l;
        }
        let lo = mesh.lo.as_ref()?;
        let sub = SimMesh {
            d: mesh.d,
            paper: global.iter().map(|&g| mesh.paper[g]).collect(),
            tris: tris.iter().map(|&t| mesh.tris[t].map(|v| local[v])).collect(),
            tri_face: tris.iter().map(|&t| mesh.tri_face[t]).collect(),
            edges: edges
                .iter()
                .map(|e| super::mesh::Edge { a: local[e.a], b: local[e.b], ..**e })
                .collect(),
            hinges: hinges
                .iter()
                .map(|h| super::mesh::Hinge {
                    a: local[h.a],
                    b: local[h.b],
                    c: local[h.c],
                    d: local[h.d],
                    ..(*h).clone()
                })
                .collect(),
            fig: global.iter().map(|&g| mesh.fig[g]).collect(),
            lo: Some(global.iter().map(|&g| lo[g]).collect()),
            nonmanifold_edges: 0,
        };
        let class: Vec<u8> = global
            .iter()
            .map(|&g| match (ring[g], kin.guide.xnode[g]) {
                (Some(0), _) => 2,
                (_, true) => 0,
                _ => 1,
            })
            .collect();
        let band_fixed = std::env::var("SPIKE_BAND").map(|v| v == "fixed").unwrap_or(false);
        let free: Vec<bool> = global
            .iter()
            .zip(&class)
            .map(|(&g, &c)| free_g[g] && !(band_fixed && c == 2))
            .collect();
        let m = global.len();
        let mut model = super::model::Model::new(std::sync::Arc::new(sub), params);
        model.pin = Some(Pin {
            k: free.iter().map(|&f| if f { 0.0 } else { PIN_K }).collect(),
            lo: vec![V3::zeros(); m],
            hi: vec![V3::zeros(); m],
        });
        let sky = super::math::Skyline::new(m, &model.adjacency());
        let step_flops = sky.flops();
        Some(Band {
            model,
            sky,
            global,
            free,
            offset: vec![V3::zeros(); m],
            class,
            u: kin.guide.u,
            sign: kin.guide.sign,
            clamp: 0.0,
            omax: 0.0,
            step_flops,
        })
    }

    /// Nodos del subproblema (libres y fijos).
    pub fn global_len(&self) -> usize {
        self.global.len()
    }

    /// Relaja la franja en `x` (posiciones generadas con el parámetro `s`, que se corrigen en los
    /// nodos libres). Devuelve los pasos de Gauss-Newton dados.
    pub fn relax(&mut self, x: &mut [V3], s: f64) -> u64 {
        let gen: Vec<V3> = self.global.iter().map(|&g| x[g]).collect();
        if let Some(pin) = self.model.pin.as_mut() {
            pin.lo.clone_from(&gen);
            pin.hi.clone_from(&gen);
        }
        if std::env::var_os("SPIKE_TANGENT").is_some() {
            // cada nodo libre desliza en el plano de su capa: el resto es horizontal y `X` gira
            let phi = self.sign * std::f64::consts::PI * (1.0 - s.clamp(0.0, 1.0));
            let (c, sn) = (phi.cos(), phi.sin());
            let z = V3::new(0.0, 0.0, 1.0);
            let nx = z * c + self.u.cross(&z) * sn + self.u * (self.u.dot(&z) * (1.0 - c));
            let plane = gen
                .iter()
                .zip(&self.class)
                .zip(&self.free)
                .map(|((p, &cl), &f)| match (f, cl) {
                    (true, 0) => (*p, nx),
                    (true, 1) => (*p, z),
                    (true, 2) if (nx + z).norm() > 1e-9 => (*p, (nx + z).normalize()),
                    _ => (*p, V3::zeros()),
                })
                .collect();
            self.model.plane = Some((plane, PIN_K));
        }
        let guess: Vec<V3> = gen
            .iter()
            .zip(&self.offset)
            .zip(&self.free)
            .map(|((p, o), &f)| if f { p + o } else { *p })
            .collect();
        let cur: Vec<f64> = self
            .model
            .mesh
            .hinges
            .iter()
            .map(|h| {
                let target = self.model.target(h, s);
                match super::math::dihedral(&guess[h.c], &guess[h.d], &guess[h.a], &guess[h.b]) {
                    Some((t, _)) => super::math::unwrap(t, target),
                    None => target,
                }
            })
            .collect();
        let mut r = super::model::Relax::start(&self.model, guess, cur, s);
        let mut steps = 0;
        while !r.finished(&self.model) {
            r.step(&self.model, &mut self.sky);
            steps += 1;
        }
        let mut omax = 0.0f64;
        for (l, &g) in self.global.iter().enumerate() {
            if self.free[l] {
                let mut o = r.x[l] - gen[l];
                if self.clamp > 0.0 && o.norm() > self.clamp {
                    o *= self.clamp / o.norm();
                }
                omax = omax.max(o.norm());
                self.offset[l] = o;
                x[g] = gen[l] + o;
            }
        }
        self.omax = self.omax.max(omax);
        steps
    }
}

/// El pliegue simple `op` (de `hi` a `lo`) generado sobre la malla del tramo, o `None` si no es
/// un giro de un grupo alrededor de una recta en estos marcos (entonces se resuelve como antes).
pub(crate) fn kinematic_simple(
    hi: &Milestone,
    lo: &Milestone,
    op: &Operation,
    mesh: &SimMesh,
    power: f64,
) -> Option<Kinematic> {
    if op.kind != crate::flat_milestones::OperationKind::Simple {
        return None;
    }
    let guide = make_guide(hi, op, mesh)?;
    let (rel, keys) = relative_moves(hi, lo, mesh.d)?;
    let nf = rel.len();
    let mut x = vec![false; nf];
    for &f in &op.faces {
        *x.get_mut(f)? = true;
    }
    // el resto se mueve con UN solo movimiento relativo, y X con otro
    let rest = (0..nf).find(|&f| !x[f])?;
    let xf = (0..nf).find(|&f| x[f])?;
    if (0..nf).any(|f| keys[f] != if x[f] { keys[xf] } else { keys[rest] }) {
        return None;
    }
    let faces = node_faces(mesh);
    let still: Vec<usize> = (0..mesh.paper.len())
        .filter(|&i| !faces[i].is_empty() && faces[i].iter().all(|&f| !x[f]))
        .collect();
    let lo_q = lo_in_frame(mesh, &rel[rest], &still)?;
    let band: Vec<bool> = faces
        .iter()
        .map(|fs| fs.iter().any(|&f| x[f]) && fs.iter().any(|&f| !x[f]))
        .collect();
    let nb = band.iter().filter(|b| **b).count().max(1) as f64;
    let mut axis_lo = guide.p;
    if std::env::var_os("SPIKE_FIXED_AXIS").is_none() {
        axis_lo.z = (0..lo_q.len()).filter(|&i| band[i]).map(|i| lo_q[i].z).sum::<f64>() / nb;
    }
    let (c, s) = ((-guide.sign * std::f64::consts::PI).cos(), (-guide.sign * std::f64::consts::PI).sin());
    let back: Vec<V3> = lo_q
        .iter()
        .enumerate()
        .map(|(i, q)| if guide.xnode[i] { axis_lo + guide.spin(&(q - axis_lo), c, s) } else { *q })
        .collect();
    Some(Kinematic { guide, hi: mesh.fig.clone(), lo: lo_q, back, power, xface: x, band, axis_lo })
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
