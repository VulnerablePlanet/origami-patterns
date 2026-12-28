//! Qué falla en un punto del patrón, con los DATOS para corregirlo: no solo «aquí no pliega», sino
//! qué líneas llegan, con qué ángulos y hacia dónde tendría que ir alguna.

use editor_core::assign_apply::crease_elements;
use editor_core::document::{EditorDocument, ElementId};
use engine::cp::{CreaseAssignment, CreaseId, CreasePattern, VertexId};
use engine::flat_fold::{FlatFoldViolation, FlatFoldViolationKind};
use figure_protocol::{Culprit, CulpritCause, CulpritGeom};
use serde::Serialize;

use crate::edit::{LineKind, Pt};

/// Un problema del patrón, con su sitio en el papel cuando lo tiene.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    pub rule: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<Pt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vertex: Option<VertexDetail>,
}

/// Lo que rodea a un vértice. Todos los ángulos, en grados.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VertexDetail {
    /// En sentido antihorario.
    pub lines: Vec<LineAt>,
    /// El ángulo de cada línea a la siguiente.
    pub sectors: Vec<f64>,
    pub mountains: usize,
    pub valleys: usize,
    /// Lo que les falta a los sectores alternos para sumar lo mismo. Ausente si ya lo suman.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle_error: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LineAt {
    /// Ausente si es el corte de un papel recortado.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<ElementId>,
    pub kind: LineKind,
    /// 0 = derecha, 90 = arriba.
    pub direction: f64,
    /// Hacia dónde tendría que ir ESTA línea, sin mover las demás, para que cuadren los ángulos.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub needed_direction: Option<f64>,
}

/// Una diferencia menor es ruido del cálculo.
const SAME_ANGLE: f64 = 1e-6;

fn tidy(degrees: f64) -> f64 {
    (degrees * 1e4).round() / 1e4 + 0.0
}

/// Una dirección de 0 a 360.
fn turn(degrees: f64) -> f64 {
    tidy(tidy(degrees).rem_euclid(360.0))
}

impl Problem {
    pub(crate) fn new(rule: &'static str, at: Option<Pt>, detail: Option<String>) -> Problem {
        Problem { rule, at, detail, vertex: None }
    }
}

/// Traduce los fallos del motor a las líneas del documento.
pub(crate) struct Explainer<'a> {
    cp: &'a CreasePattern,
    owners: Vec<Option<ElementId>>,
}

impl<'a> Explainer<'a> {
    pub fn new(doc: &EditorDocument, cp: &'a CreasePattern) -> Explainer<'a> {
        Explainer { cp, owners: crease_elements(doc, cp) }
    }

    pub fn vertex(&self, rule: &'static str, v: VertexId) -> Problem {
        let p = self.cp.vertices[v].position;
        let vertex = Some(self.around(v));
        Problem { vertex, ..Problem::new(rule, Some(Pt { x: p.x, y: p.y }), None) }
    }

    /// Un vértice que cumple Kawasaki y Maekawa y aun así no pliega.
    pub fn local(&self, v: &FlatFoldViolation) -> Problem {
        let lines = |creases: &[CreaseId]| {
            let ids: Vec<String> = creases
                .iter()
                .filter_map(|&c| self.owners.get(c).copied().flatten())
                .map(|id| id.to_string())
                .collect();
            ids.join(", ")
        };
        let detail = match &v.kind {
            FlatFoldViolationKind::BigLittleBig { creases: (a, b), little, .. } => format!(
                "el sector de {}° es más estrecho que sus vecinos: las líneas {} que lo limitan \
                 deben ser una monte y la otra valle",
                tidy(little.to_degrees()),
                lines(&[*a, *b])
            ),
            FlatFoldViolationKind::GeneralizedBigLittleBig {
                creases, mountains, valleys, ..
            } => format!(
                "las líneas {} limitan sectores iguales y más estrechos que los de fuera: entre \
                 ellas hay {mountains} montes y {valleys} valles, y deben diferir en 1 como mucho",
                lines(creases)
            ),
            _ => "ningún orden de las capas vale con estos montes y valles".to_string(),
        };
        Problem { detail: Some(detail), ..self.vertex("local_flat_foldability", v.vertex) }
    }

    /// Un culpable del cálculo de montes y valles.
    pub fn culprit(&self, c: &Culprit) -> Problem {
        let rule = match c.cause {
            CulpritCause::Kawasaki => "kawasaki",
            CulpritCause::Maekawa => "maekawa",
            CulpritCause::OddDegree => "odd_degree",
            CulpritCause::BorderFan | CulpritCause::BorderStrip => "border",
            CulpritCause::UnsatisfiableFace | CulpritCause::PinchFace => "layers",
            _ => "geometry",
        };
        let point = |[x, y]: [f64; 2]| Pt { x, y };
        let (at, vertex) = match &c.geom {
            CulpritGeom::Point(p) => (Some(point(*p)), self.find(*p).map(|v| self.around(v))),
            CulpritGeom::Segment([a, b]) => {
                (Some(point([0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])])), None)
            }
            CulpritGeom::Polygon(ps) if !ps.is_empty() => {
                let n = ps.len() as f64;
                let sum = ps.iter().fold([0.0; 2], |s, p| [s[0] + p[0], s[1] + p[1]]);
                (Some(point([sum[0] / n, sum[1] / n])), None)
            }
            _ => (None, None),
        };
        Problem { vertex, ..Problem::new(rule, at, Some(c.text.clone())) }
    }

    fn find(&self, p: [f64; 2]) -> Option<VertexId> {
        self.cp.vertices.iter().position(|v| v.position.x == p[0] && v.position.y == p[1])
    }

    fn around(&self, v: VertexId) -> VertexDetail {
        let here = self.cp.vertices[v].position;
        // Lo que está marcado «sin plegar» no separa sectores.
        let star: Vec<(CreaseId, f64)> = self
            .cp
            .vertex_star(v)
            .into_iter()
            .filter(|&c| self.cp.creases[c].assignment != CreaseAssignment::Flat)
            .map(|c| {
                let crease = &self.cp.creases[c];
                let other = if crease.v0 == v { crease.v1 } else { crease.v0 };
                let d = self.cp.vertices[other].position - here;
                (c, d.y.atan2(d.x).to_degrees())
            })
            .collect();
        let n = star.len();
        let sectors: Vec<f64> =
            (0..n)
                .map(|i| {
                    if i + 1 < n {
                        star[i + 1].1 - star[i].1
                    } else {
                        star[0].1 + 360.0 - star[i].1
                    }
                })
                .collect();
        let sign = |i: usize| if i.is_multiple_of(2) { 1.0 } else { -1.0 };
        let error: f64 = sectors.iter().enumerate().map(|(i, s)| sign(i) * s).sum();
        let wrong = error.abs() > SAME_ANGLE && !self.cp.vertices[v].is_boundary;
        let lines = star
            .iter()
            .enumerate()
            .map(|(i, &(c, direction))| {
                // Girar la línea `i` pasa ángulo de un sector al otro: cambia la suma el doble.
                let by = 0.5 * sign(i) * error;
                let fits = by < sectors[i] && -by < sectors[(i + n - 1) % n];
                LineAt {
                    id: self.owners[c],
                    kind: match self.cp.creases[c].assignment {
                        CreaseAssignment::Mountain => LineKind::Mountain,
                        CreaseAssignment::Valley => LineKind::Valley,
                        _ => LineKind::Cut,
                    },
                    direction: turn(direction),
                    needed_direction: (wrong && n.is_multiple_of(2) && fits)
                        .then(|| turn(direction + by)),
                }
            })
            .collect::<Vec<_>>();
        let count = |kind| lines.iter().filter(|l| l.kind == kind).count();
        VertexDetail {
            mountains: count(LineKind::Mountain),
            valleys: count(LineKind::Valley),
            sectors: sectors.into_iter().map(tidy).collect(),
            angle_error: wrong.then(|| tidy(error.abs())),
            lines,
        }
    }
}
