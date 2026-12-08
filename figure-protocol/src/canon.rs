//! Numeración CANÓNICA geométrica del patrón: el resultado no depende de cómo venga numerado.
//!
//! El resolvedor de capas elige, entre los órdenes de capas válidos, uno que depende de la
//! numeración (la raíz del desarrollo plano es la cara 0 y la búsqueda sigue el índice de los
//! pares): la MISMA grulla renumerada daba 12–36 pares de 838 distintos, otra cadena de hitos y
//! otra pista. Por eso [`crate::run_job`] y [`crate::run_job_and_track_staged`] hacen todo el
//! trabajo sobre [`Canonical::cp`], el patrón de entrada renumerado por GEOMETRÍA, y traducen de
//! vuelta los índices que salen hacia el cliente (que los resuelve sobre SU patrón).
//!
//! # La numeración
//!
//! * Vértices: por `x` y luego `y`, comparadas en las celdas de una rejilla fina (potencia de 2,
//!   ~4,7e-10·D, ver [`GRID_BITS`]) para que un ULP de diferencia no cambie el orden (el
//!   documento del editor deja 10 vértices de la grulla a un ulp de los del FOLD); desempate por
//!   los bits de `(x, y)` y por `is_boundary`. Las coordenadas NO se tocan: medido, ajustarlas a
//!   esa rejilla (moverlas <= 2,4e-10·D) deja la cadena de hitos de la grulla en [0, 102], un
//!   solo colapso que no se despliega. Así, documento y FOLD dan la MISMA numeración, pero sus
//!   cálculos pueden diferir en el redondeo de esos ulps.
//! * Pliegues: por sus extremos canónicos `(menor, mayor)` (y se ORIENTAN así), la asignación y el
//!   ángulo objetivo.
//! * Caras: el ciclo empieza en su vértice canónico menor (sin cambiar el sentido) y se ordenan
//!   lexicográficamente por ese ciclo.
//!
//! Dos elementos solo empatan si son el MISMO registro (dos pliegues iguales, los labios de un
//! corte) o dos vértices en el mismo punto con la misma marca de borde: ahí manda el orden de
//! entrada. El patrón canónico de dos registros iguales es el mismo en cualquier orden; el de dos
//! vértices duplicados, no (límite conocido: solo aparece con cortes que dupliquen vértices).
//!
//! # A qué numeración se traduce
//!
//! A la que el protocolo ya prometía: la del patrón CONVEXIFICADO de la entrada. Los vértices y los
//! pliegues del documento conservan su índice y las diagonales de la convexificación van al final;
//! las caras son las del documento, cada una en su sitio y, si se partió, sustituida por sus piezas
//! seguidas ([`Canonical::convex`] es ese patrón). Las piezas de una cara no convexa salen de partir
//! la cara CANÓNICA: pueden no ser las de `convexify` sobre la entrada tal cual (que dependen de
//! dónde empiece el ciclo), y por eso los culpables se resuelven contra [`Canonical::convex`].

use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face};
use engine::flat_diagnosis::{convexify_with_parents, FlatDiagnosis, FlatIssue, MalformedKind};
use engine::flat_figure::{FinalFigureFailure, FinalFigureOutcome, ZNote};
use engine::flat_fold::FlatFoldViolationKind;
use engine::flat_layers::job::{LayerError, Unsatisfiability};
use engine::fold_track::{FoldTrack, TrackLimit, TrackStatus};

/// Bits de la rejilla de comparación: su paso es la potencia de 2 `2^(e - GRID_BITS)`, con `2^e`
/// la menor que cubre la diagonal D del papel (paso <= D·2^-31, ~4,7e-10·D: dos vértices más
/// cerca ya son degenerados para la tolerancia plana, 1,94e-7·D). Que sea potencia de 2 hace
/// EXACTO el escalado; que no dependa del origen evita que un ulp en el mínimo de la caja mueva
/// todas las celdas.
const GRID_BITS: i32 = 32;

/// El paso de la rejilla de `cp` (1 si el papel es un punto).
fn grid_step(cp: &CreasePattern) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for v in &cp.vertices {
        let p = [v.position.x, v.position.y];
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let diag = (hi[0] - lo[0]).hypot(hi[1] - lo[1]);
    if !(diag.is_finite() && diag > 0.0) {
        return 1.0;
    }
    2f64.powi(diag.log2().ceil() as i32 - GRID_BITS)
}

/// El patrón de entrada con numeración canónica y la traducción de vuelta.
#[derive(Debug, Clone)]
pub(crate) struct Canonical {
    /// El patrón de entrada renumerado (sin convexificar): lo que se le da al trabajo.
    pub cp: CreasePattern,
    /// Vértice canónico -> vértice de entrada.
    vertex: Vec<usize>,
    /// Pliegue del patrón canónico CONVEXIFICADO -> pliegue del convexificado de entrada.
    crease: Vec<usize>,
    /// Cara del patrón canónico CONVEXIFICADO -> cara del convexificado de entrada.
    face: Vec<usize>,
    /// El convexificado de entrada (`None` si no se pudo convexificar).
    convex: Option<CreasePattern>,
}

fn rank(a: CreaseAssignment) -> u8 {
    match a {
        CreaseAssignment::Mountain => 0,
        CreaseAssignment::Valley => 1,
        CreaseAssignment::Border => 2,
        CreaseAssignment::Flat => 3,
        CreaseAssignment::Cut => 4,
    }
}

/// `perm[nuevo] = viejo` -> `inv[viejo] = nuevo`.
fn inverse(perm: &[usize]) -> Vec<usize> {
    let mut inv = vec![0; perm.len()];
    for (new, &old) in perm.iter().enumerate() {
        inv[old] = new;
    }
    inv
}

impl Canonical {
    /// La numeración canónica de `cp`. `None` si el patrón está mal formado (posiciones no
    /// finitas o índices fuera de rango): entonces el trabajo va sobre la entrada tal cual y su
    /// resultado es el diagnóstico de ese mal formado.
    pub fn of(cp: &CreasePattern, rel_tolerance: f64) -> Option<Canonical> {
        let nv = cp.vertices.len();
        let finite =
            cp.vertices.iter().all(|v| v.position.x.is_finite() && v.position.y.is_finite());
        let in_range = cp.creases.iter().all(|c| c.v0 < nv && c.v1 < nv)
            && cp.faces.iter().all(|f| f.vertices.iter().all(|&v| v < nv));
        if !finite || !in_range {
            return None;
        }
        // Vértices: por su celda de la rejilla, (x, y); desempate por los bits y por el borde.
        let cells: Vec<(i64, i64)> = {
            let q = grid_step(cp);
            let cell = |x: f64| (x / q).round() as i64;
            cp.vertices.iter().map(|v| (cell(v.position.x), cell(v.position.y))).collect()
        };
        let mut vin: Vec<usize> = (0..nv).collect();
        vin.sort_by(|&a, &b| {
            let (p, r) = (cp.vertices[a].position, cp.vertices[b].position);
            cells[a]
                .cmp(&cells[b])
                .then(p.x.total_cmp(&r.x))
                .then(p.y.total_cmp(&r.y))
                .then(cp.vertices[a].is_boundary.cmp(&cp.vertices[b].is_boundary))
        });
        let vcanon = inverse(&vin);
        // Pliegues: por extremos canónicos, asignación y ángulo.
        let ends = |c: &Crease| {
            let (a, b) = (vcanon[c.v0], vcanon[c.v1]);
            (a.min(b), a.max(b))
        };
        let mut cin: Vec<usize> = (0..cp.creases.len()).collect();
        cin.sort_by(|&a, &b| {
            let (x, y) = (&cp.creases[a], &cp.creases[b]);
            ends(x)
                .cmp(&ends(y))
                .then(rank(x.assignment).cmp(&rank(y.assignment)))
                .then(x.target_fold_angle.total_cmp(&y.target_fold_angle))
        });
        // Caras: el ciclo desde su vértice menor, en orden lexicográfico.
        let cycles: Vec<Vec<usize>> = cp
            .faces
            .iter()
            .map(|f| {
                let mut vs: Vec<usize> = f.vertices.iter().map(|&v| vcanon[v]).collect();
                if let Some(k) = (0..vs.len()).min_by_key(|&k| vs[k]) {
                    vs.rotate_left(k);
                }
                vs
            })
            .collect();
        let mut fin: Vec<usize> = (0..cp.faces.len()).collect();
        fin.sort_by(|&a, &b| cycles[a].cmp(&cycles[b]));
        let canon = CreasePattern {
            vertices: vin.iter().map(|&i| cp.vertices[i].clone()).collect(),
            creases: cin
                .iter()
                .map(|&i| {
                    let (v0, v1) = ends(&cp.creases[i]);
                    Crease { v0, v1, ..cp.creases[i].clone() }
                })
                .collect(),
            faces: fin.iter().map(|&i| Face { vertices: cycles[i].clone() }).collect(),
        };
        let (crease, face, convex) = match convexify_with_parents(&canon, rel_tolerance) {
            Ok((conv, parents)) => {
                let nf = cp.faces.len();
                // piezas de cada cara de entrada y dónde empiezan en el convexificado de entrada
                let mut pieces = vec![0usize; nf];
                for &p in &parents {
                    pieces[fin[p]] += 1;
                }
                let mut start = Vec::with_capacity(nf);
                let mut acc = 0;
                for &n in &pieces {
                    start.push(acc);
                    acc += n;
                }
                let mut seen = vec![0usize; nf];
                let face: Vec<usize> = parents
                    .iter()
                    .map(|&p| {
                        let i = fin[p];
                        seen[i] += 1;
                        start[i] + seen[i] - 1
                    })
                    .collect();
                // los pliegues del documento a su índice; las diagonales, al final y en orden
                let crease: Vec<usize> =
                    (0..conv.creases.len()).map(|k| cin.get(k).copied().unwrap_or(k)).collect();
                let mut out = cp.clone();
                out.creases.extend(conv.creases[cp.creases.len()..].iter().map(|c| Crease {
                    v0: vin[c.v0],
                    v1: vin[c.v1],
                    ..c.clone()
                }));
                let mut faces = vec![Face { vertices: Vec::new() }; conv.faces.len()];
                for (j, f) in conv.faces.iter().enumerate() {
                    let i = fin[parents[j]];
                    faces[face[j]] = if pieces[i] == 1 {
                        cp.faces[i].clone()
                    } else {
                        Face { vertices: f.vertices.iter().map(|&v| vin[v]).collect() }
                    };
                }
                out.faces = faces;
                (crease, face, Some(out))
            }
            // Sin convexificar, los índices que salgan son del patrón canónico tal cual.
            Err(_) => (cin, fin, None),
        };
        Some(Canonical { cp: canon, vertex: vin, crease, face, convex })
    }

    /// El patrón convexificado en la numeración de ENTRADA (contra el que se resuelven los
    /// culpables), si se pudo convexificar.
    pub fn convex(&self) -> Option<&CreasePattern> {
        self.convex.as_ref()
    }

    pub(crate) fn v(&self, i: usize) -> usize {
        self.vertex.get(i).copied().unwrap_or(i)
    }

    /// Pliegue del convexificado canónico -> pliegue del convexificado de entrada (los primeros,
    /// los del documento, van a su índice de entrada).
    pub(crate) fn c(&self, i: usize) -> usize {
        self.crease.get(i).copied().unwrap_or(i)
    }

    /// Cara del convexificado canónico -> cara del convexificado de entrada.
    pub(crate) fn f(&self, i: usize) -> usize {
        self.face.get(i).copied().unwrap_or(i)
    }

    fn c32(&self, i: u32) -> u32 {
        self.c(i as usize) as u32
    }

    fn f32(&self, i: u32) -> u32 {
        self.f(i as usize) as u32
    }

    fn creases32(&self, xs: &mut [u32]) {
        xs.iter_mut().for_each(|x| *x = self.c32(*x));
    }

    fn faces32(&self, xs: &mut [u32]) {
        xs.iter_mut().for_each(|x| *x = self.f32(*x));
    }

    fn faces(&self, xs: &mut [usize]) {
        xs.iter_mut().for_each(|x| *x = self.f(*x));
    }

    /// El resultado de la figura con sus índices de cara, pliegue y vértice en la numeración de
    /// entrada, para el INFORME. La figura certificada que sigue hacia la pista NO se traduce (la
    /// pista se calcula en canónico y se traduce con [`Canonical::track`]); y la de aquí conserva
    /// el `vertex_node` canónico, así que su estirado de barra se mide contra [`Canonical::cp`].
    pub fn outcome(&self, o: &FinalFigureOutcome) -> FinalFigureOutcome {
        match o {
            FinalFigureOutcome::Figure(f) => {
                let mut f = f.clone();
                for t in &mut f.figure.triangles {
                    t.face = self.f32(t.face);
                }
                let mut flipped = vec![false; f.face_flipped.len()];
                for (j, &b) in f.face_flipped.iter().enumerate() {
                    if let Some(slot) = flipped.get_mut(self.f(j)) {
                        *slot = b;
                    }
                }
                f.face_flipped = flipped;
                for n in &mut f.figure.notes {
                    let ZNote::InteriorContact { faces, .. } = n;
                    self.faces(faces);
                }
                FinalFigureOutcome::Figure(f)
            }
            FinalFigureOutcome::NotFlat(d) => {
                FinalFigureOutcome::NotFlat(Box::new(self.diagnosis(d)))
            }
            FinalFigureOutcome::Unsatisfiable(u) => {
                let mut u = u.clone();
                match &mut u {
                    Unsatisfiability::Constraint(c) => {
                        self.faces32(&mut c.faces);
                        self.faces32(&mut c.conflict_faces);
                    }
                    Unsatisfiability::Component { faces, .. } => self.faces32(faces),
                }
                FinalFigureOutcome::Unsatisfiable(u)
            }
            FinalFigureOutcome::Pinch { point, faces } => {
                let mut faces = faces.clone();
                self.faces(&mut faces);
                FinalFigureOutcome::Pinch { point: *point, faces }
            }
            FinalFigureOutcome::Failed(FinalFigureFailure::Layers(e)) => {
                FinalFigureOutcome::Failed(FinalFigureFailure::Layers(self.layer_error(e)))
            }
            other => other.clone(),
        }
    }

    fn layer_error(&self, e: &LayerError) -> LayerError {
        match e {
            LayerError::NotFlat(d) => LayerError::NotFlat(Box::new(self.diagnosis(d))),
            LayerError::NotIsometric { vertex, distance } => {
                LayerError::NotIsometric { vertex: self.v(*vertex), distance: *distance }
            }
            LayerError::NonConvexFace { face } => LayerError::NonConvexFace { face: self.f(*face) },
            other => other.clone(),
        }
    }

    /// El diagnóstico con los hallazgos traducidos. El desarrollo (`frame`) se descarta: va por
    /// vértice y cara canónicos y el informe no lo usa.
    fn diagnosis(&self, d: &FlatDiagnosis) -> FlatDiagnosis {
        FlatDiagnosis {
            issues: d.issues.iter().map(|i| self.issue(i)).collect(),
            frame: None,
            ..d.clone()
        }
    }

    /// Hallazgos sueltos (calculados sobre el patrón canónico) en la numeración de entrada.
    pub fn issues(&self, issues: &[FlatIssue]) -> Vec<FlatIssue> {
        issues.iter().map(|i| self.issue(i)).collect()
    }

    fn issue(&self, i: &FlatIssue) -> FlatIssue {
        match i {
            FlatIssue::MalformedCp(k) => FlatIssue::MalformedCp(match *k {
                MalformedKind::VertexOutOfRange { vertex } => {
                    MalformedKind::VertexOutOfRange { vertex: self.v(vertex) }
                }
                MalformedKind::NonFinitePosition { vertex } => {
                    MalformedKind::NonFinitePosition { vertex: self.v(vertex) }
                }
                MalformedKind::FaceEdgeWithoutCrease { face, v0, v1 } => {
                    MalformedKind::FaceEdgeWithoutCrease {
                        face: self.f(face),
                        v0: self.v(v0),
                        v1: self.v(v1),
                    }
                }
            }),
            FlatIssue::DegenerateCrease { crease, length } => {
                FlatIssue::DegenerateCrease { crease: self.c(*crease), length: *length }
            }
            FlatIssue::VertexHolonomy { vertex, displacement, kind } => FlatIssue::VertexHolonomy {
                vertex: self.v(*vertex),
                displacement: *displacement,
                kind: *kind,
            },
            FlatIssue::LocalFlatFold { vertex, kind } => {
                FlatIssue::LocalFlatFold { vertex: self.v(*vertex), kind: self.fold_kind(kind) }
            }
            FlatIssue::CycleMismatch { crease, distance } => {
                FlatIssue::CycleMismatch { crease: self.c(*crease), distance: *distance }
            }
            FlatIssue::NotIsometric { vertex, distance } => {
                FlatIssue::NotIsometric { vertex: self.v(*vertex), distance: *distance }
            }
            FlatIssue::NonConvexFace { face } => FlatIssue::NonConvexFace { face: self.f(*face) },
            other => other.clone(),
        }
    }

    fn fold_kind(&self, k: &FlatFoldViolationKind) -> FlatFoldViolationKind {
        let mut k = k.clone();
        match &mut k {
            FlatFoldViolationKind::DegenerateGeometry { crease }
            | FlatFoldViolationKind::BorderCreaseAtInteriorVertex { crease } => {
                *crease = self.c(*crease);
            }
            FlatFoldViolationKind::BigLittleBig { creases, .. } => {
                *creases = (self.c(creases.0), self.c(creases.1));
            }
            FlatFoldViolationKind::GeneralizedBigLittleBig { creases, .. }
            | FlatFoldViolationKind::CrimpStuck { creases, .. } => {
                creases.iter_mut().for_each(|c| *c = self.c(*c));
            }
            _ => {}
        }
        k
    }

    /// Traduce a la numeración de entrada los índices de pliegue y de cara de la pista: las caras
    /// de sus triángulos, los pliegues y el grupo de cada hito, los de la etapa que falló y los
    /// pliegues atascados del veredicto. Lo demás (nodos, triángulos, fotogramas) es de la malla
    /// de la pista, no del patrón, y no cambia.
    pub fn track(&self, t: &mut FoldTrack) {
        self.faces32(&mut t.tri_face);
        for m in &mut t.metrics.milestones {
            self.creases32(&mut m.creases);
            self.faces32(&mut m.faces);
        }
        if let Some(f) = &mut t.metrics.failure {
            self.creases32(&mut f.creases);
            self.faces32(&mut f.faces);
        }
        for a in &mut t.metrics.approximate {
            self.creases32(&mut a.creases);
            self.faces32(&mut a.faces);
            if let TrackLimit::Blocked { stuck_creases, .. } = &mut a.limit {
                self.creases32(stuck_creases);
            }
        }
        if let TrackStatus::Partial { reason } | TrackStatus::Unavailable { reason } = &mut t.status
        {
            if let TrackLimit::Blocked { stuck_creases, .. } = reason {
                self.creases32(stuck_creases);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::cp::Vertex;
    use engine::flat_diagnosis::convexify;
    use nalgebra::Point2;

    fn vertex(x: f64, y: f64) -> Vertex {
        Vertex { position: Point2::new(x, y), is_boundary: true }
    }

    fn crease(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
        Crease { v0, v1, assignment, target_fold_angle: 0.0 }
    }

    /// Un cuadrado (cara 0) pegado a una L cóncava (cara 1), numerado a propósito sin orden.
    fn square_and_l() -> CreasePattern {
        let pts = [
            (1.0, 1.0),
            (0.0, 0.0),
            (3.0, 1.0),
            (2.0, 0.0),
            (1.0, 2.0),
            (2.0, 1.0),
            (0.0, 2.0),
            (3.0, 0.0),
        ];
        let vertices = pts.iter().map(|&(x, y)| vertex(x, y)).collect();
        use CreaseAssignment::{Border, Valley};
        let creases = vec![
            crease(3, 7, Border),
            crease(1, 3, Border),
            crease(5, 3, Valley),
            crease(0, 5, Border),
            crease(7, 2, Border),
            crease(4, 0, Border),
            crease(6, 4, Border),
            crease(1, 6, Border),
            crease(2, 5, Border),
        ];
        let faces =
            vec![Face { vertices: vec![3, 7, 2, 5] }, Face { vertices: vec![0, 4, 6, 1, 3, 5] }];
        CreasePattern { vertices, creases, faces }
    }

    fn cycle_eq(a: &[usize], b: &[usize]) -> bool {
        a.len() == b.len() && (0..a.len()).any(|r| a.iter().cycle().skip(r).take(a.len()).eq(b))
    }

    /// GARANTIZA: la numeración canónica de un patrón y la de cualquier renumeración suya son el
    /// MISMO patrón bit a bit (vértices, pliegues orientados, ciclos de cara).
    #[test]
    fn la_numeracion_canonica_no_depende_de_la_de_entrada() {
        let cp = square_and_l();
        let a = Canonical::of(&cp, 1e-7).unwrap();
        // otra numeración: vértices al revés, pliegues girados y volteados, caras al revés y rotadas
        let n = cp.vertices.len();
        let mut other = cp.clone();
        other.vertices.reverse();
        let flip = |v: usize| n - 1 - v;
        other.creases = cp
            .creases
            .iter()
            .rev()
            .map(|c| Crease { v0: flip(c.v1), v1: flip(c.v0), ..c.clone() })
            .collect();
        other.faces = cp
            .faces
            .iter()
            .rev()
            .map(|f| {
                let mut vs: Vec<usize> = f.vertices.iter().map(|&v| flip(v)).collect();
                vs.rotate_left(1);
                Face { vertices: vs }
            })
            .collect();
        let b = Canonical::of(&other, 1e-7).unwrap();
        assert_eq!(format!("{:?}", a.cp), format!("{:?}", b.cp));
        // los vértices van por x y luego y
        let xs: Vec<(f64, f64)> =
            a.cp.vertices.iter().map(|v| (v.position.x, v.position.y)).collect();
        assert!(xs.windows(2).all(|w| w[0] < w[1]), "{xs:?}");
        assert!(a.cp.creases.iter().all(|c| c.v0 < c.v1));
    }

    /// GARANTIZA (ida y vuelta): traducir el convexificado canónico da el convexificado de
    /// ENTRADA: cada vértice, pliegue y cara canónicos caen en el índice de entrada con la misma
    /// geometría; los pliegues del documento conservan su índice y las piezas de la L ocupan su
    /// sitio (tras el cuadrado), como en `convexify`.
    #[test]
    fn la_traduccion_lleva_cada_indice_canonico_a_su_elemento_de_entrada() {
        let cp = square_and_l();
        let canon = Canonical::of(&cp, 1e-7).unwrap();
        let conv = convexify(&canon.cp, 1e-7).unwrap();
        let out = canon.convex().expect("se convexifica");
        assert_eq!(out.vertices.len(), cp.vertices.len());
        assert_eq!(out.creases.len(), conv.creases.len());
        assert_eq!(out.faces.len(), conv.faces.len());
        assert_eq!(out.faces.len(), convexify(&cp, 1e-7).unwrap().faces.len());
        for (i, v) in canon.cp.vertices.iter().enumerate() {
            assert_eq!(v.position, cp.vertices[canon.v(i)].position);
        }
        for (k, c) in conv.creases.iter().enumerate() {
            let d = &out.creases[canon.c(k)];
            let same = |x: usize, y: usize| canon.v(x) == y;
            assert!(
                (same(c.v0, d.v0) && same(c.v1, d.v1)) || (same(c.v0, d.v1) && same(c.v1, d.v0)),
                "pliegue {k}"
            );
            assert_eq!(c.assignment, d.assignment);
            if k < cp.creases.len() {
                assert!(
                    canon.c(k) < cp.creases.len(),
                    "un pliegue del documento no se mueve al final"
                );
            }
        }
        for (j, f) in conv.faces.iter().enumerate() {
            let back: Vec<usize> = f.vertices.iter().map(|&v| canon.v(v)).collect();
            assert!(cycle_eq(&back, &out.faces[canon.f(j)].vertices), "cara {j}");
        }
        assert_eq!(out.faces[0].vertices, cp.faces[0].vertices, "el cuadrado se queda en su sitio");
        // y las traducciones son biyectivas
        let mut fs: Vec<usize> = (0..conv.faces.len()).map(|j| canon.f(j)).collect();
        fs.sort_unstable();
        assert!(fs.iter().copied().eq(0..conv.faces.len()));
        let mut cs: Vec<usize> = (0..conv.creases.len()).map(|k| canon.c(k)).collect();
        cs.sort_unstable();
        assert!(cs.iter().copied().eq(0..conv.creases.len()));
    }

    /// GARANTIZA: dos entradas que difieren en el ÚLTIMO BIT de unas coordenadas (lo que hace el
    /// documento del editor con 10 vértices de la grulla, p. ej. 0.094824061023 frente a
    /// 0.09482406102299999) dan la MISMA numeración canónica, aunque el ulp cruce el valor de
    /// otro vértice: (1, 2) con x un ulp por debajo de 1 sigue detrás de (1, 1).
    #[test]
    fn un_ulp_de_diferencia_no_cambia_la_numeracion_canonica() {
        let cp = square_and_l();
        let mut nudged = cp.clone();
        for i in [4, 2] {
            let p = &mut nudged.vertices[i].position;
            p.x = f64::from_bits(p.x.to_bits() - 1);
        }
        let (a, b) = (Canonical::of(&cp, 1e-7).unwrap(), Canonical::of(&nudged, 1e-7).unwrap());
        assert_eq!(a.vertex, b.vertex);
        assert_eq!(a.crease, b.crease);
        assert_eq!(a.face, b.face);
        assert_eq!(format!("{:?}", a.cp.creases), format!("{:?}", b.cp.creases));
        assert_eq!(format!("{:?}", a.cp.faces), format!("{:?}", b.cp.faces));
        // las coordenadas no se tocan
        assert_eq!(b.cp.vertices[b.vertex.iter().position(|&v| v == 4).unwrap()].position.x, {
            f64::from_bits(1f64.to_bits() - 1)
        });
    }

    /// Un patrón mal formado no se renumera (el trabajo va sobre la entrada tal cual).
    #[test]
    fn un_patron_mal_formado_no_se_renumera() {
        let mut cp = square_and_l();
        cp.creases[0].v1 = 99;
        assert!(Canonical::of(&cp, 1e-7).is_none());
        let mut cp = square_and_l();
        cp.vertices[0].position.x = f64::NAN;
        assert!(Canonical::of(&cp, 1e-7).is_none());
    }
}
