//! FOLD 1.2 ↔ `CreasePattern`.
//!
//! Mapeo de asignaciones: M↔Mountain, V↔Valley, B↔Border, F↔Flat, C↔Cut,
//! y en IMPORT además "U" (unassigned) → Flat (línea auxiliar: no pliega).
//! `edges_foldAngle` se exporta en GRADOS (convención FOLD); en import se
//! descarta — la reconstrucción re-deriva los objetivos de la asignación y
//! la puerta de validación re-certifica (mismo límite documentado que el
//! importador de `editor-core`). Import tolerante: coordenadas 2D o 3D (se
//! toma x,y), asignaciones en cualquier caja, `faces_vertices` opcional
//! (muchos CP reales no lo traen; el editor re-deriva caras con planarize).

use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq)]
pub enum FoldError {
    Json(String),
    MissingField(&'static str),
    BadVertex { edge: usize, vertex: usize },
    BadCoordinate { vertex: usize },
    UnknownAssignment { edge: usize, value: String },
}

impl std::fmt::Display for FoldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FoldError::Json(e) => write!(f, "JSON FOLD inválido: {e}"),
            FoldError::MissingField(name) => write!(f, "falta el campo FOLD `{name}`"),
            FoldError::BadVertex { edge, vertex } => {
                write!(f, "la arista {edge} referencia el vértice inexistente {vertex}")
            }
            FoldError::BadCoordinate { vertex } => {
                write!(f, "el vértice {vertex} tiene coordenadas no finitas o de dimensión <2")
            }
            FoldError::UnknownAssignment { edge, value } => {
                write!(f, "asignación FOLD desconocida en la arista {edge}: {value:?}")
            }
        }
    }
}

/// Subconjunto FOLD que este proyecto lee/escribe (los campos ajenos se
/// ignoran al leer y no se emiten al escribir).
#[derive(Debug, Serialize, Deserialize)]
struct FoldFile {
    #[serde(skip_serializing_if = "Option::is_none")]
    file_spec: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_creator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    frame_classes: Option<Vec<String>>,
    vertices_coords: Option<Vec<Vec<f64>>>,
    edges_vertices: Option<Vec<[usize; 2]>>,
    edges_assignment: Option<Vec<String>>,
    #[serde(rename = "edges_foldAngle", skip_serializing_if = "Option::is_none")]
    edges_fold_angle: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    faces_vertices: Option<Vec<Vec<usize>>>,
}

/// Exporta un `CreasePattern` como FOLD 1.2 (JSON con indentación).
pub fn to_fold(cp: &CreasePattern) -> String {
    let file = FoldFile {
        file_spec: Some(serde_json::json!(1.2)),
        file_creator: Some("origami-patterns".to_string()),
        frame_classes: Some(vec!["creasePattern".to_string()]),
        vertices_coords: Some(cp.vertices.iter().map(|v| vec![v.position.x, v.position.y]).collect()),
        edges_vertices: Some(cp.creases.iter().map(|c| [c.v0, c.v1]).collect()),
        edges_assignment: Some(
            cp.creases
                .iter()
                .map(|c| {
                    match c.assignment {
                        CreaseAssignment::Mountain => "M",
                        CreaseAssignment::Valley => "V",
                        CreaseAssignment::Border => "B",
                        CreaseAssignment::Flat => "F",
                        CreaseAssignment::Cut => "C",
                    }
                    .to_string()
                })
                .collect(),
        ),
        edges_fold_angle: Some(
            cp.creases.iter().map(|c| c.target_fold_angle.to_degrees()).collect(),
        ),
        faces_vertices: Some(cp.faces.iter().map(|f| f.vertices.clone()).collect()),
    };
    serde_json::to_string_pretty(&file).expect("estructura serializable por construcción")
}

/// Importa un FOLD como `CreasePattern`. Ver la tolerancia documentada en el
/// módulo. Las caras ausentes quedan vacías: el camino del editor re-deriva
/// caras con `planarize` de todos modos (vía `editor_core::import`).
pub fn from_fold(json: &str) -> Result<CreasePattern, FoldError> {
    let file: FoldFile = serde_json::from_str(json).map_err(|e| FoldError::Json(e.to_string()))?;
    let coords = file.vertices_coords.ok_or(FoldError::MissingField("vertices_coords"))?;
    let edges = file.edges_vertices.ok_or(FoldError::MissingField("edges_vertices"))?;
    let assignments =
        file.edges_assignment.ok_or(FoldError::MissingField("edges_assignment"))?;

    let mut vertices = Vec::with_capacity(coords.len());
    for (i, c) in coords.iter().enumerate() {
        if c.len() < 2 || !c[0].is_finite() || !c[1].is_finite() {
            return Err(FoldError::BadCoordinate { vertex: i });
        }
        vertices.push(Vertex {
            position: nalgebra::Point2::new(c[0], c[1]),
            // Provisional: se recalcula abajo con las aristas B/C.
            is_boundary: false,
        });
    }

    let mut creases = Vec::with_capacity(edges.len());
    for (i, e) in edges.iter().enumerate() {
        for &v in e {
            if v >= vertices.len() {
                return Err(FoldError::BadVertex { edge: i, vertex: v });
            }
        }
        let raw = assignments.get(i).map(String::as_str).unwrap_or("U");
        let assignment = match raw.trim().to_ascii_uppercase().as_str() {
            "M" => CreaseAssignment::Mountain,
            "V" => CreaseAssignment::Valley,
            "B" => CreaseAssignment::Border,
            "F" | "U" => CreaseAssignment::Flat,
            "C" => CreaseAssignment::Cut,
            other => {
                return Err(FoldError::UnknownAssignment { edge: i, value: other.to_string() })
            }
        };
        creases.push(Crease { v0: e[0], v1: e[1], assignment, target_fold_angle: 0.0 });
    }

    // Vértices de frontera: los tocados por aristas Border o Cut (mismo
    // criterio que planarize).
    for c in &creases {
        if matches!(c.assignment, CreaseAssignment::Border | CreaseAssignment::Cut) {
            vertices[c.v0].is_boundary = true;
            vertices[c.v1].is_boundary = true;
        }
    }

    let faces = file
        .faces_vertices
        .unwrap_or_default()
        .into_iter()
        .map(|vs| Face { vertices: vs })
        .collect();

    Ok(CreasePattern { vertices, creases, faces })
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::planar::{planarize, Segment, SegmentAssignment};

    /// Un punto cuantizado a la rejilla de comparacion.
    type Q = (i64, i64);
    /// Una crease canonica: sus dos extremos cuantizados y su asignacion.
    type QCrease = (Q, Q, u8);

    fn canonical(cp: &CreasePattern) -> (Vec<QCrease>, usize) {
        let q = |v: f64| (v / 1e-9).round() as i64;
        let mut cs: Vec<_> = cp
            .creases
            .iter()
            .map(|c| {
                let a = cp.vertices[c.v0].position;
                let b = cp.vertices[c.v1].position;
                let (mut pa, mut pb) = ((q(a.x), q(a.y)), (q(b.x), q(b.y)));
                if pb < pa {
                    std::mem::swap(&mut pa, &mut pb);
                }
                let tag = match c.assignment {
                    CreaseAssignment::Mountain => 0u8,
                    CreaseAssignment::Valley => 1,
                    CreaseAssignment::Border => 2,
                    CreaseAssignment::Flat => 3,
                    CreaseAssignment::Cut => 4,
                };
                (pa, pb, tag)
            })
            .collect();
        cs.sort_unstable();
        (cs, cp.vertices.len())
    }

    /// GARANTIZA el round-trip FOLD: un CP real (cruz con corte incluido)
    /// exporta y re-importa en el MISMO CP canónico — incluida la
    /// asignación "C" de los labios de corte.
    #[test]
    fn fold_roundtrip_preserves_geometry_and_assignments() {
        let segments = [
            Segment::mountain((1.0, 0.0), (1.0, 2.0)),
            Segment { p1: (0.0, 1.0), p2: (1.0, 1.0), assignment: SegmentAssignment::Cut },
        ];
        let cp = planarize(2.0, &segments).expect("planariza");
        let fold = to_fold(&cp);
        assert!(fold.contains("\"file_creator\""));
        assert!(fold.contains("\"C\""), "el corte viaja como C");
        let back = from_fold(&fold).expect("re-importa");
        assert_eq!(canonical(&cp), canonical(&back));
        // La frontera se reconstruye del B/C: mismos vértices boundary.
        for (a, b) in cp.vertices.iter().zip(&back.vertices) {
            assert_eq!(a.is_boundary, b.is_boundary);
        }
    }

    /// GARANTIZA la tolerancia con FOLD laxo real (estilo ORIPA/RabbitEar):
    /// coordenadas 3D, asignaciones en minúscula, "U" no-asignada y SIN
    /// `faces_vertices` — importa igualmente y "U" queda como Flat.
    #[test]
    fn tolerant_import_of_lax_fold_files() {
        let lax = r#"{
            "file_spec": "1.1",
            "vertices_coords": [[0,0,0],[2,0,0],[2,2,0],[0,2,0]],
            "edges_vertices": [[0,1],[1,2],[2,3],[3,0],[0,2]],
            "edges_assignment": ["b","b","B","B","u"]
        }"#;
        let cp = from_fold(lax).expect("el FOLD laxo importa");
        assert_eq!(cp.vertices.len(), 4);
        assert_eq!(cp.faces.len(), 0, "sin caras: el editor las re-deriva");
        assert_eq!(cp.creases[4].assignment, CreaseAssignment::Flat, "U -> Flat");
        assert!(cp.vertices.iter().all(|v| v.is_boundary), "borde reconstruido de las B");
    }

    /// GARANTIZA: errores tipados — campo ausente, vértice fuera de rango,
    /// asignación desconocida y coordenada corta.
    #[test]
    fn typed_errors_for_broken_fold() {
        assert!(matches!(from_fold("{}"), Err(FoldError::MissingField("vertices_coords"))));
        let bad_vertex = r#"{"vertices_coords":[[0,0]],"edges_vertices":[[0,7]],"edges_assignment":["M"]}"#;
        assert!(matches!(from_fold(bad_vertex), Err(FoldError::BadVertex { vertex: 7, .. })));
        let bad_assign = r#"{"vertices_coords":[[0,0],[1,0]],"edges_vertices":[[0,1]],"edges_assignment":["Q"]}"#;
        assert!(matches!(from_fold(bad_assign), Err(FoldError::UnknownAssignment { .. })));
        let bad_coord = r#"{"vertices_coords":[[0]],"edges_vertices":[],"edges_assignment":[]}"#;
        assert!(matches!(from_fold(bad_coord), Err(FoldError::BadCoordinate { vertex: 0 })));
        assert!(matches!(from_fold("no json"), Err(FoldError::Json(_))));
    }
}
