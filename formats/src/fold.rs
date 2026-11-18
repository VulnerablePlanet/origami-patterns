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

mod plane;

use editor_core::import::ImportNote;
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq)]
pub enum FoldError {
    Json(String),
    MissingField(&'static str),
    BadVertex {
        edge: usize,
        vertex: usize,
    },
    BadCoordinate {
        vertex: usize,
    },
    UnknownAssignment {
        edge: usize,
        value: String,
    },
    /// El frame elegido es un modelo PLEGADO (`foldedForm`) y el archivo no
    /// trae ningún `creasePattern`. `frame` usa la numeración GLOBAL de FOLD
    /// (la raíz es el frame 0, `file_frames[i]` es el frame `i+1`).
    FoldedFormOnly {
        frame: usize,
    },
    /// Los vértices se alejan de su plano ajustado más que un grosor de papel
    /// (`Z_FLAT_RATIO`): parece un modelo plegado en 3D, no un patrón.
    /// `spread` es la distancia máxima al plano; `relative` la misma relativa
    /// a la diagonal del papel.
    NonPlanar {
        spread: f64,
        relative: f64,
    },
}

/// Umbral de «papel plano»: distancia máxima de los vértices a su plano
/// ajustado, relativa a la diagonal. Es el grosor del papel del motor
/// (`engine::physics::contact_thickness_for(1.0)`, con un test que lo
/// vigila): por debajo, la altura es indistinguible de una hoja plana; un
/// modelo plegado queda a 0.1–1 de la diagonal, dos décadas por encima.
pub const Z_FLAT_RATIO: f64 = 1e-3;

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
            FoldError::FoldedFormOnly { frame } => write!(
                f,
                "el frame {frame} es un modelo PLEGADO (foldedForm), no un patrón de pliegues,                  y el archivo no trae ningún creasePattern"
            ),
            FoldError::NonPlanar { spread, relative } => write!(
                f,
                "los vértices se alejan hasta {spread:.4} de su plano ({:.1} % del tamaño del                  papel): parece un modelo plegado en 3D, no un patrón de pliegues",
                relative * 100.0
            ),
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
    /// Unidad física declarada del frame raíz (FOLD 1.2 `frame_unit`: "mm",
    /// "unit", ...). Se REPORTA (`ImportNote::DeclaredUnit`), nunca se usa
    /// para reescalar — ver el doc-comment del módulo y `from_fold`.
    #[serde(skip_serializing_if = "Option::is_none")]
    frame_unit: Option<String>,
    /// Clases del ARCHIVO (FOLD 1.2 `file_classes`: `singleModel`,
    /// `multiModel`, `animation`, `diagrams`). Solo se LEE: `to_fold` nunca
    /// lo emite (salida byte-idéntica a la de antes de existir el campo).
    #[serde(skip_serializing_if = "Option::is_none")]
    file_classes: Option<Vec<String>>,
    vertices_coords: Option<Vec<Vec<f64>>>,
    edges_vertices: Option<Vec<[usize; 2]>>,
    edges_assignment: Option<Vec<String>>,
    #[serde(rename = "edges_foldAngle", skip_serializing_if = "Option::is_none")]
    edges_fold_angle: Option<Vec<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    faces_vertices: Option<Vec<Vec<usize>>>,
    /// Frames adicionales (FOLD 1.2 `file_frames`). Solo se LEEN — nunca se
    /// escriben: `to_fold` siempre exporta un documento de un único frame
    /// (la raíz). Límite declarado.
    #[serde(skip_serializing_if = "Option::is_none")]
    file_frames: Option<Vec<Frame>>,
}

/// Un frame declarado en `file_frames`. Mismos campos de contenido que la
/// raíz de [`FoldFile`], más `frame_inherit`/`frame_parent` (cómo se
/// combina con su padre) — solo lectura, `to_fold` nunca los emite.
#[derive(Debug, Serialize, Deserialize)]
struct Frame {
    #[serde(default)]
    frame_classes: Option<Vec<String>>,
    /// Si falta, FOLD 1.2 lo trata como `false`: el frame NO hereda nada de
    /// ningún padre, aunque declare `frame_parent`.
    frame_inherit: Option<bool>,
    /// ID del frame padre en la numeración GLOBAL de la especificación
    /// FOLD, que es la única que existe: la raíz (el «key frame») es el
    /// frame 0 y `file_frames[i]` es el frame `i+1`. Por eso
    /// `frame_parent: 0` significa LA RAÍZ y `frame_parent: n` (n≥1) es
    /// `file_frames[n-1]`. Ausente → sin padre declarado, se toma la raíz.
    ///
    /// Leerlo como índice directo en `file_frames` es el error natural, y
    /// rompe justo el caso MÁS común de los archivos reales: un frame que
    /// hereda del key frame se escribe `frame_parent: 0`, y esa lectura lo
    /// haría heredar de sí mismo (lo salvaría el corte por ciclo, heredando
    /// nada, en silencio). La conversión vive en `resolve_frame`.
    frame_parent: Option<usize>,
    frame_unit: Option<String>,
    vertices_coords: Option<Vec<Vec<f64>>>,
    edges_vertices: Option<Vec<[usize; 2]>>,
    edges_assignment: Option<Vec<String>>,
    faces_vertices: Option<Vec<Vec<usize>>>,
}

/// Los campos de contenido de un frame YA resueltos (tras heredar lo que le
/// faltaba de su cadena de padres). Forma común entre la raíz y un
/// `file_frames[i]` — la resolución no distingue "raíz" de "frame
/// declarado", solo "campo presente" de "campo ausente".
#[derive(Debug, Clone, Default)]
struct FrameFields {
    frame_inherit: bool,
    frame_parent: Option<usize>,
    frame_unit: Option<String>,
    vertices_coords: Option<Vec<Vec<f64>>>,
    edges_vertices: Option<Vec<[usize; 2]>>,
    edges_assignment: Option<Vec<String>>,
    faces_vertices: Option<Vec<Vec<usize>>>,
}

impl From<&Frame> for FrameFields {
    fn from(f: &Frame) -> Self {
        FrameFields {
            frame_inherit: f.frame_inherit.unwrap_or(false),
            frame_parent: f.frame_parent,
            frame_unit: f.frame_unit.clone(),
            vertices_coords: f.vertices_coords.clone(),
            edges_vertices: f.edges_vertices.clone(),
            edges_assignment: f.edges_assignment.clone(),
            faces_vertices: f.faces_vertices.clone(),
        }
    }
}

/// ¿Esta lista de clases (las PROPIAS de un frame: no se heredan) contiene
/// `class`?
fn has_class(classes: Option<&[String]>, class: &str) -> bool {
    classes.unwrap_or(&[]).iter().any(|c| c == class)
}

/// Índice (en `frames`) del frame elegido para importar, o `None` para usar
/// la raíz directamente. Orden (Requirement "resolución de frames FOLD"):
/// 1) el primer frame cuyo `frame_classes` contenga `"creasePattern"`;
/// 2) si ninguno y la RAÍZ declara `creasePattern`, la raíz;
/// 3) si hay frames y `frames[0]` es un `foldedForm` sin `creasePattern`, y la
///    raíz NO es un `foldedForm` y trae `vertices_coords`, la raíz (antes se
///    importaba el modelo plegado como si fuera el patrón);
/// 4) si hay frames, el frame 0 (`frames[0]`);
/// 5) si no hay `file_frames`, la raíz.
fn select_frame(
    frames: &[Frame],
    root_classes: Option<&[String]>,
    root_has_coords: bool,
) -> Option<usize> {
    if let Some(i) =
        frames.iter().position(|f| has_class(f.frame_classes.as_deref(), "creasePattern"))
    {
        return Some(i);
    }
    if has_class(root_classes, "creasePattern") {
        return None;
    }
    let first = frames.first()?;
    let first_is_folded = has_class(first.frame_classes.as_deref(), "foldedForm");
    if first_is_folded && !has_class(root_classes, "foldedForm") && root_has_coords {
        return None;
    }
    Some(0)
}

/// Resuelve el frame elegido (`start`) CAMPO A CAMPO contra su cadena de
/// padres: un campo ausente en el frame elegido se toma del primer
/// ancestro que sí lo tenga, siguiendo `frame_parent` mientras
/// `frame_inherit` sea `true`. Un padre ausente es la raíz (`root`).
///
/// Un CICLO en `frame_parent` (dos o más frames apuntándose entre sí) se
/// detecta con un conjunto de índices VISITADOS: al repetir un índice, la
/// escalada se corta ahí — nunca se sigue el ciclo una segunda vuelta.
/// Límite declarado: un documento con un ciclo de herencia puede terminar
/// con menos campos heredados de los que un autor bien intencionado
/// esperaba (todo lo que aporta la primera vuelta del ciclo SÍ se
/// recibe), pero el import jamás cuelga.
fn resolve_frame(frames: &[Frame], root: &FrameFields, start: Option<usize>) -> FrameFields {
    let mut chain: Vec<FrameFields> = Vec::new();
    let mut visited: std::collections::HashSet<usize> = std::collections::HashSet::new();
    let mut current = start;
    loop {
        match current {
            None => {
                chain.push(root.clone());
                break;
            }
            Some(i) => {
                if i >= frames.len() || !visited.insert(i) {
                    // Índice fuera de rango, o ya visitado (ciclo): se corta
                    // la escalada aquí, sin heredar más.
                    break;
                }
                let ff = FrameFields::from(&frames[i]);
                let (inherits, parent) = (ff.frame_inherit, ff.frame_parent);
                chain.push(ff);
                if inherits {
                    // `frame_parent` viene en la numeración GLOBAL de FOLD
                    // (0 = raíz, i+1 = `file_frames[i]`); aquí se indexa
                    // `frames`, así que se resta 1 y el 0 cae a la raíz.
                    current = match parent {
                        None | Some(0) => None,
                        Some(global) => Some(global - 1),
                    };
                } else {
                    break;
                }
            }
        }
    }
    let mut out = FrameFields::default();
    for f in &chain {
        if out.frame_unit.is_none() {
            out.frame_unit = f.frame_unit.clone();
        }
        if out.vertices_coords.is_none() {
            out.vertices_coords = f.vertices_coords.clone();
        }
        if out.edges_vertices.is_none() {
            out.edges_vertices = f.edges_vertices.clone();
        }
        if out.edges_assignment.is_none() {
            out.edges_assignment = f.edges_assignment.clone();
        }
        if out.faces_vertices.is_none() {
            out.faces_vertices = f.faces_vertices.clone();
        }
    }
    out
}

/// Exporta un `CreasePattern` como FOLD 1.2 (JSON con indentación).
pub fn to_fold(cp: &CreasePattern) -> String {
    let file = FoldFile {
        file_spec: Some(serde_json::json!(1.2)),
        file_creator: Some("origami-patterns".to_string()),
        frame_classes: Some(vec!["creasePattern".to_string()]),
        // Exportamos siempre un único frame (la raíz): sin unidad declarada
        // ni `file_frames` — ver el doc-comment de ambos campos en `FoldFile`.
        frame_unit: None,
        file_classes: None,
        vertices_coords: Some(
            cp.vertices.iter().map(|v| vec![v.position.x, v.position.y]).collect(),
        ),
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
        file_frames: None,
    };
    serde_json::to_string_pretty(&file).expect("estructura serializable por construcción")
}

/// Resultado de [`from_fold`]: el `CreasePattern` importado junto con los
/// avisos que la UI DEBE mostrar (nunca silenciar) — mismo patrón que
/// `editor_core::import::ImportOutcome`.
#[derive(Debug)]
pub struct FoldOutcome {
    pub cp: CreasePattern,
    pub notes: Vec<ImportNote>,
    /// Avisos propios de FOLD (campo aparte de `notes` a propósito: el
    /// cliente empareja `ImportNote` y las notas nuevas no deben tocarlo).
    pub fold_notes: Vec<FoldNote>,
}

/// Avisos de calidad del import FOLD que la UI debe mostrar (nunca silenciar).
#[derive(Debug, Clone, PartialEq)]
pub enum FoldNote {
    /// Las coordenadas traían una altura despreciable (por debajo de un
    /// grosor de papel): el patrón se importó proyectado a su plano ajustado.
    /// `spread` es la distancia máxima de los vértices al plano; `relative`
    /// la misma relativa a la diagonal del papel.
    NonPlanarCoords { spread: f64, relative: f64 },
    /// `file_classes` declara `multiModel`: solo se importó UN modelo.
    MultiModel { frame: usize },
    /// `file_classes` declara `diagrams` o `animation`: se importó el frame
    /// elegido como patrón, pero el archivo es otra cosa.
    FileClass { class: String, frame: usize },
}

impl FoldNote {
    /// El aviso en texto para el usuario (barra de estado y avisos de la lista).
    pub fn text(&self) -> String {
        match self {
            FoldNote::NonPlanarCoords { spread, relative } => format!(
                "las coordenadas traían una altura despreciable ({spread:.4}, el {:.3} % del papel): \
                 el patrón se proyectó a su plano",
                relative * 100.0
            ),
            FoldNote::MultiModel { frame } => format!(
                "el archivo declara varios modelos (multiModel): solo se importó uno, el frame {frame}"
            ),
            FoldNote::FileClass { class, frame } => format!(
                "el archivo declara «{class}»: se importó el frame {frame} como patrón de \
                 pliegues, pero el archivo contiene además otra cosa; revisa el resultado"
            ),
        }
    }
}

/// Importa un FOLD como `CreasePattern`. Ver la tolerancia documentada en el
/// módulo.
///
/// # Criterio de plano
///
/// Si algún vértice trae altura (3 componentes), se ajusta un plano por tres
/// vértices deterministas (A lejano del centroide, B lejano de A, C lejano de
/// la recta AB) y se mide la DISTANCIA MÁXIMA de los vértices a él, relativa
/// a la diagonal `L` de la caja envolvente. Hasta `1e-12·L` es un plano
/// exacto (una lámina plana INCLINADA importa sin aviso); hasta
/// [`Z_FLAT_RATIO`]·`L` importa con [`FoldNote::NonPlanarCoords`]; por encima
/// es [`FoldError::NonPlanar`]. Las coordenadas importadas son las del plano
/// ajustado en una base ortonormal diestra (una isometría: conserva
/// longitudes y ángulos); con el plano horizontal son las (x, y) literales. Las caras ausentes quedan vacías: el camino del editor re-deriva
/// caras con `planarize` de todos modos (vía `editor_core::import`).
pub fn from_fold(json: &str) -> Result<FoldOutcome, FoldError> {
    let file: FoldFile = serde_json::from_str(json).map_err(|e| FoldError::Json(e.to_string()))?;

    // Selección + resolución de frame (Requirement "resolución de frames
    // FOLD"): ver `select_frame`/`resolve_frame`. Sin `file_frames`, esto es
    // un paso transparente — `chosen` es `None` y `resolved` es la raíz tal
    // cual, mismo comportamiento que antes de este cambio.
    let chosen = select_frame(
        file.file_frames.as_deref().unwrap_or(&[]),
        file.frame_classes.as_deref(),
        file.vertices_coords.is_some(),
    );
    // Clases PROPIAS del frame elegido (la raíz usa `frame_classes`), y su
    // numeración GLOBAL (raíz = 0, `file_frames[i]` = i+1).
    let chosen_frame_id = chosen.map_or(0, |i| i + 1);
    let file_classes = file.file_classes.clone();
    let chosen_classes: Option<Vec<String>> = match chosen {
        None => file.frame_classes.clone(),
        Some(i) => file.file_frames.as_deref().and_then(|fr| fr.get(i)?.frame_classes.clone()),
    };
    if has_class(chosen_classes.as_deref(), "foldedForm")
        && !has_class(chosen_classes.as_deref(), "creasePattern")
    {
        return Err(FoldError::FoldedFormOnly { frame: chosen_frame_id });
    }
    let root = FrameFields {
        frame_inherit: false, // la raíz no tiene padre del que heredar.
        frame_parent: None,
        frame_unit: file.frame_unit,
        vertices_coords: file.vertices_coords,
        edges_vertices: file.edges_vertices,
        edges_assignment: file.edges_assignment,
        faces_vertices: file.faces_vertices,
    };
    let frames = file.file_frames.unwrap_or_default();
    let resolved = resolve_frame(&frames, &root, chosen);

    let coords = resolved.vertices_coords.ok_or(FoldError::MissingField("vertices_coords"))?;
    let edges = resolved.edges_vertices.ok_or(FoldError::MissingField("edges_vertices"))?;
    // `edges_assignment` es OPCIONAL (FOLD 1.2): ausente o más corto que
    // `edges_vertices` no aborta — cada arista sin entrada cae a "U" en el
    // bucle de abajo (`assignments.get(i).unwrap_or("U")`), que ya trataba
    // el caso PARCIAL antes de este cambio.
    let assignments = resolved.edges_assignment.unwrap_or_default();

    for (i, c) in coords.iter().enumerate() {
        if c.len() < 2 || !c[0].is_finite() || !c[1].is_finite() {
            return Err(FoldError::BadCoordinate { vertex: i });
        }
    }

    // Criterio de plano (ver el doc-comment de la función): sin altura en
    // ningún vértice no hay comprobación y las (x, y) pasan LITERALES.
    let mut fold_notes = Vec::new();
    let positions: Vec<[f64; 2]> = match plane::planarity(&coords) {
        None => coords.iter().map(|c| [c[0], c[1]]).collect(),
        Some(fit) => {
            if fit.spread > Z_FLAT_RATIO * fit.length {
                return Err(FoldError::NonPlanar { spread: fit.spread, relative: fit.relative() });
            }
            if fit.spread > plane::EXACT_RATIO * fit.length {
                fold_notes.push(FoldNote::NonPlanarCoords {
                    spread: fit.spread,
                    relative: fit.relative(),
                });
            }
            plane::project_to_plane(&coords, fit.normal)
        }
    };
    // `file_classes` (FOLD 1.2): lo que el ARCHIVO dice ser. Se avisa, no se
    // veta: el frame elegido sigue siendo un patrón importable.
    for class in file_classes.iter().flatten() {
        match class.as_str() {
            "multiModel" => fold_notes.push(FoldNote::MultiModel { frame: chosen_frame_id }),
            "diagrams" | "animation" => fold_notes
                .push(FoldNote::FileClass { class: class.clone(), frame: chosen_frame_id }),
            _ => {}
        }
    }
    let mut vertices = Vec::with_capacity(coords.len());
    for p in positions {
        vertices.push(Vertex {
            position: nalgebra::Point2::new(p[0], p[1]),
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

    let faces = resolved
        .faces_vertices
        .unwrap_or_default()
        .into_iter()
        .map(|vs| Face { vertices: vs })
        .collect();

    // `frame_unit` se REPORTA, nunca se usa para reescalar (Requirement
    // "frame_unit se reporta, no se finge"): el documento no tiene campo de
    // tamaño físico y el PDF exportado declara el tamaño IMPRESO, no el del
    // fichero — reinterpretar la unidad en silencio mentiría esa escala.
    let mut notes = Vec::new();
    if let Some(unit) = resolved.frame_unit {
        notes.push(ImportNote::DeclaredUnit(unit));
    }

    Ok(FoldOutcome { cp: CreasePattern { vertices, creases, faces }, notes, fold_notes })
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
        let back = from_fold(&fold).expect("re-importa").cp;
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
        let cp = from_fold(lax).expect("el FOLD laxo importa").cp;
        assert_eq!(cp.vertices.len(), 4);
        assert_eq!(cp.faces.len(), 0, "sin caras: el editor las re-deriva");
        assert_eq!(cp.creases[4].assignment, CreaseAssignment::Flat, "U -> Flat");
        assert!(cp.vertices.iter().all(|v| v.is_boundary), "borde reconstruido de las B");
    }

    /// GARANTIZA (FOLD 1.2, `edges_assignment` es OPCIONAL): un FOLD con
    /// `edges_vertices` pero SIN `edges_assignment` abre igual — cada arista
    /// cae a `"U"` (ya soportado en la reconstrucción) → `Flat`.
    #[test]
    fn fold_sin_edges_assignment_abre() {
        let json = r#"{
            "vertices_coords": [[0,0],[1,0],[1,1],[0,1]],
            "edges_vertices": [[0,1],[1,2],[2,3],[3,0]]
        }"#;
        let cp = from_fold(json).expect("FOLD sin edges_assignment abre igualmente").cp;
        assert_eq!(cp.creases.len(), 4);
        assert!(
            cp.creases.iter().all(|c| c.assignment == CreaseAssignment::Flat),
            "sin edges_assignment, toda arista es U -> Flat"
        );
    }

    /// GARANTIZA: un ciclo de `frame_parent` (frame 0 ⇄ frame 1, ambos
    /// `frame_inherit: true`) NO cuelga la resolución — cada frame aporta el
    /// campo que al otro le falta (visitados cortan la escalada al repetir
    /// índice) y el import TERMINA con el CP completo.
    #[test]
    fn frame_inherit_ciclico_no_cuelga() {
        let json = r#"{
            "file_frames": [
                {
                    "frame_classes": ["creasePattern"],
                    "frame_inherit": true,
                    "frame_parent": 2,
                    "vertices_coords": [[0,0],[1,0],[1,1],[0,1]]
                },
                {
                    "frame_inherit": true,
                    "frame_parent": 1,
                    "edges_vertices": [[0,1],[1,2],[2,3],[3,0]],
                    "edges_assignment": ["B","B","B","B"]
                }
            ]
        }"#;
        let cp = from_fold(json).expect("el ciclo se resuelve, no cuelga").cp;
        assert_eq!(cp.vertices.len(), 4, "vertices_coords vino del frame 0 (elegido)");
        assert_eq!(cp.creases.len(), 4, "edges_vertices vino del frame 2, cruzando el ciclo");
    }

    /// GARANTIZA que el frame se elige por su CLASE, no por su posición: si
    /// `file_frames[0]` no es un `creasePattern` y `file_frames[1]` sí, se
    /// importa el segundo. Sin este caso, la regla 1 de `select_frame` («el
    /// primero con creasePattern») es indistinguible de la regla 2 («si no,
    /// el frame 0»), porque todos los demás fixtures lo ponen en el índice 0.
    #[test]
    fn el_frame_se_elige_por_clase_no_por_posicion() {
        let json = r#"{
            "file_frames": [
                {
                    "frame_classes": ["foldedForm"],
                    "vertices_coords": [[0,0],[9,0],[9,9]],
                    "edges_vertices": [[0,1],[1,2],[2,0]],
                    "edges_assignment": ["B","B","B"]
                },
                {
                    "frame_classes": ["creasePattern"],
                    "vertices_coords": [[0,0],[1,0],[1,1],[0,1]],
                    "edges_vertices": [[0,1],[1,2],[2,3],[3,0]],
                    "edges_assignment": ["B","B","B","B"]
                }
            ]
        }"#;
        let cp = from_fold(json).expect("elige el frame creasePattern").cp;
        assert_eq!(cp.vertices.len(), 4, "vino del frame 1 (cuadrado), no del 0 (triangulo)");
        assert_eq!(cp.creases.len(), 4);
        assert!(
            cp.vertices.iter().all(|v| v.position.x <= 1.0 && v.position.y <= 1.0),
            "las coordenadas son las del creasePattern, no las del foldedForm"
        );
    }

    /// GARANTIZA la numeración GLOBAL de frames de la spec FOLD: la raíz es
    /// el frame 0, así que `frame_parent: 0` hereda de la RAÍZ. Leerlo como
    /// índice en `file_frames` haría que el frame heredase de sí mismo y se
    /// quedara sin coordenadas — en silencio, porque lo taparía el corte por
    /// ciclo. Es el caso más común de los archivos reales.
    #[test]
    fn frame_parent_cero_es_la_raiz() {
        // El caso MAS comun de los archivos reales: un frame que hereda del
        // key frame lo declara como `frame_parent: 0`, porque en FOLD la raiz
        // ES el frame 0. Si se leyera como indice en `file_frames`, este
        // frame heredaria de SI MISMO y se quedaria sin coordenadas.
        let json = r#"{
            "vertices_coords": [[0,0],[1,0],[1,1],[0,1]],
            "file_frames": [
                {
                    "frame_classes": ["creasePattern"],
                    "frame_inherit": true,
                    "frame_parent": 0,
                    "edges_vertices": [[0,1],[1,2],[2,3],[3,0]],
                    "edges_assignment": ["B","B","B","B"]
                }
            ]
        }"#;
        let cp = from_fold(json).expect("frame_parent 0 hereda de la raiz").cp;
        assert_eq!(cp.vertices.len(), 4, "las coordenadas vinieron de la RAIZ (frame 0)");
        assert_eq!(cp.creases.len(), 4);
    }

    /// GARANTIZA que un campo ausente se toma del padre cuando no hay
    /// `frame_parent` declarado: el padre por defecto es la raiz.
    #[test]
    fn vertices_coords_ausente_hereda_del_padre() {
        let json = r#"{
            "vertices_coords": [[0,0],[1,0],[1,1],[0,1]],
            "file_frames": [
                {
                    "frame_classes": ["creasePattern"],
                    "frame_inherit": true,
                    "edges_vertices": [[0,1],[1,2],[2,3],[3,0]],
                    "edges_assignment": ["B","B","B","B"]
                }
            ]
        }"#;
        let cp = from_fold(json).expect("hereda vertices_coords de la raíz sin error").cp;
        assert_eq!(cp.vertices.len(), 4, "las coordenadas vinieron de la raíz");
        assert_eq!(cp.creases.len(), 4);
    }

    /// GARANTIZA: `frame_unit` se REPORTA (`ImportNote::DeclaredUnit`), nunca
    /// se usa para reescalar la geometría — la unidad física declarada no
    /// tiene dónde vivir en el documento (ver doc-comment del módulo).
    #[test]
    fn frame_unit_se_reporta_no_se_finge() {
        let json = r#"{
            "frame_unit": "mm",
            "vertices_coords": [[0,0],[10,0],[10,10],[0,10]],
            "edges_vertices": [[0,1],[1,2],[2,3],[3,0]],
            "edges_assignment": ["B","B","B","B"]
        }"#;
        let outcome = from_fold(json).expect("FOLD con frame_unit importa igual");
        assert_eq!(
            outcome.cp.vertices[2].position,
            nalgebra::Point2::new(10.0, 10.0),
            "la geometría se normaliza igual, sin reescalar por la unidad declarada"
        );
        assert!(
            outcome.notes.contains(&ImportNote::DeclaredUnit("mm".to_string())),
            "la unidad declarada se reporta como nota, no se aplica en silencio"
        );
    }

    /// GARANTIZA: sin `frame_unit`, NO se emite `ImportNote::DeclaredUnit`
    /// (triangulación de `frame_unit_se_reporta_no_se_finge`).
    #[test]
    fn fold_sin_frame_unit_no_emite_nota() {
        let json = r#"{
            "vertices_coords": [[0,0],[1,0],[1,1],[0,1]],
            "edges_vertices": [[0,1],[1,2],[2,3],[3,0]],
            "edges_assignment": ["B","B","B","B"]
        }"#;
        let outcome = from_fold(json).expect("FOLD sin frame_unit importa");
        assert!(outcome.notes.is_empty(), "sin frame_unit no hay nada que reportar: notes vacío");
    }

    /// GARANTIZA: errores tipados — campo ausente, vértice fuera de rango,
    /// asignación desconocida y coordenada corta.
    #[test]
    fn typed_errors_for_broken_fold() {
        assert!(matches!(from_fold("{}"), Err(FoldError::MissingField("vertices_coords"))));
        let bad_vertex =
            r#"{"vertices_coords":[[0,0]],"edges_vertices":[[0,7]],"edges_assignment":["M"]}"#;
        assert!(matches!(from_fold(bad_vertex), Err(FoldError::BadVertex { vertex: 7, .. })));
        let bad_assign = r#"{"vertices_coords":[[0,0],[1,0]],"edges_vertices":[[0,1]],"edges_assignment":["Q"]}"#;
        assert!(matches!(from_fold(bad_assign), Err(FoldError::UnknownAssignment { .. })));
        let bad_coord = r#"{"vertices_coords":[[0]],"edges_vertices":[],"edges_assignment":[]}"#;
        assert!(matches!(from_fold(bad_coord), Err(FoldError::BadCoordinate { vertex: 0 })));
        assert!(matches!(from_fold("no json"), Err(FoldError::Json(_))));
    }

    /// GARANTIZA el caso PARCIAL de `edges_assignment`, distinto del ausente
    /// que ya se probaba: la spec lo trata como escenario propio. Un array
    /// MÁS CORTO que `edges_vertices` asigna lo que trae y completa el resto
    /// como "U" → `Flat`, sin rechazar el archivo ni desplazar asignaciones.
    #[test]
    fn edges_assignment_parcial_completa_con_flat() {
        let json = r#"{
            "vertices_coords": [[0,0],[1,0],[1,1],[0,1]],
            "edges_vertices": [[0,1],[1,2],[2,3],[3,0]],
            "edges_assignment": ["M","V"]
        }"#;
        let cp = from_fold(json).expect("un edges_assignment más corto no rechaza el archivo").cp;
        assert_eq!(cp.creases.len(), 4);
        assert_eq!(cp.creases[0].assignment, CreaseAssignment::Mountain);
        assert_eq!(cp.creases[1].assignment, CreaseAssignment::Valley);
        assert_eq!(cp.creases[2].assignment, CreaseAssignment::Flat, "sin asignación: U -> Flat");
        assert_eq!(cp.creases[3].assignment, CreaseAssignment::Flat, "sin asignación: U -> Flat");
    }

    /// GUARDIA de no regresion (F2.1): la salida de `to_fold` es BYTE A BYTE
    /// la de antes de F2. El literal se capturo ANTES de tocar `FoldFile`;
    /// los campos nuevos (`file_classes`) son solo de lectura y no se emiten.
    #[test]
    fn to_fold_literal_no_cambia() {
        let v =
            |x: f64, y: f64| Vertex { position: nalgebra::Point2::new(x, y), is_boundary: true };
        let cp = CreasePattern {
            vertices: vec![v(0.0, 0.0), v(1.0, 0.0), v(0.0, 1.0)],
            creases: vec![
                Crease {
                    v0: 0,
                    v1: 1,
                    assignment: CreaseAssignment::Border,
                    target_fold_angle: 0.0,
                },
                Crease {
                    v0: 1,
                    v1: 2,
                    assignment: CreaseAssignment::Mountain,
                    target_fold_angle: -std::f64::consts::PI,
                },
            ],
            faces: vec![Face { vertices: vec![0, 1, 2] }],
        };
        let esperado = r#"{
  "file_spec": 1.2,
  "file_creator": "origami-patterns",
  "frame_classes": [
    "creasePattern"
  ],
  "vertices_coords": [
    [
      0.0,
      0.0
    ],
    [
      1.0,
      0.0
    ],
    [
      0.0,
      1.0
    ]
  ],
  "edges_vertices": [
    [
      0,
      1
    ],
    [
      1,
      2
    ]
  ],
  "edges_assignment": [
    "B",
    "M"
  ],
  "edges_foldAngle": [
    0.0,
    -180.0
  ],
  "faces_vertices": [
    [
      0,
      1,
      2
    ]
  ]
}"#;
        assert_eq!(to_fold(&cp), esperado);
    }
    // ---- F2.2 / F2.3: seleccion de frame y modelo plegado -------------------

    /// Cuerpo comun de los fixtures: un cuadrado de lado `lado` con borde.
    fn cuadrado(lado: f64) -> String {
        format!(
            r#""vertices_coords": [[0,0],[{l},0],[{l},{l}],[0,{l}]],
            "edges_vertices": [[0,1],[1,2],[2,3],[3,0]],
            "edges_assignment": ["B","B","B","B"]"#,
            l = lado
        )
    }

    /// GARANTIZA la regla 2 de `select_frame`: la RAIZ declara `creasePattern`
    /// y `file_frames[0]` es `foldedForm` -> se importa la RAIZ (antes se
    /// importaba el modelo plegado en silencio).
    #[test]
    fn raiz_crease_pattern_gana_a_un_frame_plegado() {
        let json = format!(
            r#"{{
            "frame_classes": ["creasePattern"],
            {raiz},
            "file_frames": [{{ "frame_classes": ["foldedForm"], {plegado} }}]
        }}"#,
            raiz = cuadrado(1.0),
            plegado = cuadrado(9.0)
        );
        let cp = from_fold(&json).expect("importa la raiz").cp;
        assert!(cp.vertices.iter().all(|v| v.position.x <= 1.0), "lado 1 = raiz, no el 9 plegado");
    }

    /// GARANTIZA la regla 3: raiz SIN clase + `file_frames[0]` `foldedForm`
    /// -> la raiz (tiene coordenadas y no es un plegado).
    #[test]
    fn raiz_sin_clase_gana_a_un_frame_plegado() {
        let json = format!(
            r#"{{ {raiz}, "file_frames": [{{ "frame_classes": ["foldedForm"], {plegado} }}] }}"#,
            raiz = cuadrado(1.0),
            plegado = cuadrado(9.0)
        );
        let cp = from_fold(&json).expect("importa la raiz").cp;
        assert!(cp.vertices.iter().all(|v| v.position.x <= 1.0));
    }

    /// GARANTIZA la regla 3 (negativa): si la raiz no trae `vertices_coords`
    /// no hay raiz que importar -> frame 1 plegado -> `FoldedFormOnly{1}`.
    #[test]
    fn raiz_sin_coordenadas_con_frame_plegado_es_error_del_frame_1() {
        let json = format!(
            r#"{{ "file_frames": [{{ "frame_classes": ["foldedForm"], {plegado} }}] }}"#,
            plegado = cuadrado(9.0)
        );
        assert!(matches!(from_fold(&json), Err(FoldError::FoldedFormOnly { frame: 1 })));
    }

    /// GARANTIZA la regla 5: sin frames, se importa la raiz como siempre.
    #[test]
    fn sin_frames_se_importa_la_raiz() {
        let json = format!("{{ {} }}", cuadrado(2.0));
        assert_eq!(from_fold(&json).expect("raiz").cp.vertices.len(), 4);
    }

    /// GARANTIZA la regla 1: un frame con `creasePattern` se elige aunque la
    /// raiz tambien lo declare (igual que antes de F2).
    #[test]
    fn frame_con_crease_pattern_se_elige_antes_que_la_raiz() {
        let json = format!(
            r#"{{
            "frame_classes": ["creasePattern"], {raiz},
            "file_frames": [{{ "frame_classes": ["creasePattern"], {otro} }}]
        }}"#,
            raiz = cuadrado(1.0),
            otro = cuadrado(5.0)
        );
        let cp = from_fold(&json).expect("importa").cp;
        assert!(cp.vertices.iter().any(|v| v.position.x == 5.0), "el frame, no la raiz");
    }

    /// GARANTIZA F2-3: una raiz `foldedForm` sin frames es un veto con la
    /// numeracion global (raiz = frame 0).
    #[test]
    fn raiz_folded_form_sin_frames_es_folded_form_only_0() {
        let json = format!(r#"{{ "frame_classes": ["foldedForm"], {} }}"#, cuadrado(1.0));
        assert!(matches!(from_fold(&json), Err(FoldError::FoldedFormOnly { frame: 0 })));
    }

    /// GARANTIZA que un frame que declara AMBAS clases NO es un veto.
    #[test]
    fn frame_con_ambas_clases_no_es_veto() {
        let json =
            format!(r#"{{ "frame_classes": ["creasePattern","foldedForm"], {} }}"#, cuadrado(1.0));
        assert!(from_fold(&json).is_ok());
    }

    /// GARANTIZA que el mensaje del veto es concreto (se ve ya en la barra).
    #[test]
    fn folded_form_only_display_es_concreto() {
        let msg = FoldError::FoldedFormOnly { frame: 1 }.to_string();
        assert!(msg.contains("foldedForm") && msg.contains("creasePattern"), "{msg}");
        assert!(msg.contains("frame 1"), "{msg}");
    }
    // ---- F2.6: criterio de plano integrado en from_fold ---------------------

    /// FOLD de un cuadrado con las alturas dadas (z por vertice) y borde.
    fn cuadrado_3d(p: [[f64; 3]; 4]) -> String {
        format!(
            r#"{{
            "vertices_coords": [[{},{},{}],[{},{},{}],[{},{},{}],[{},{},{}]],
            "edges_vertices": [[0,1],[1,2],[2,3],[3,0]],
            "edges_assignment": ["B","B","B","B"]
        }}"#,
            p[0][0],
            p[0][1],
            p[0][2],
            p[1][0],
            p[1][1],
            p[1][2],
            p[2][0],
            p[2][1],
            p[2][2],
            p[3][0],
            p[3][1],
            p[3][2]
        )
    }

    fn lado(cp: &CreasePattern, k: usize) -> f64 {
        let c = &cp.creases[k];
        (cp.vertices[c.v0].position - cp.vertices[c.v1].position).norm()
    }

    /// GARANTIZA (I1): el fixture laxo `[x,y,0]` importa con las x,y de
    /// siempre, BIT A BIT, y sin nota nueva.
    #[test]
    fn plano_horizontal_a_cero_importa_identico_y_sin_nota() {
        let json =
            cuadrado_3d([[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]]);
        let out = from_fold(&json).expect("importa");
        assert!(out.fold_notes.is_empty());
        assert_eq!(out.cp.vertices[2].position, nalgebra::Point2::new(2.0, 2.0));
        assert_eq!(out.cp.vertices[1].position, nalgebra::Point2::new(2.0, 0.0));
    }

    /// GARANTIZA: un plano z = 5 constante importa sin nota (la altura
    /// constante no es «no planar») y con las x,y literales.
    #[test]
    fn plano_horizontal_a_z_5_importa_sin_nota() {
        let json =
            cuadrado_3d([[0.0, 0.0, 5.0], [2.0, 0.0, 5.0], [2.0, 2.0, 5.0], [0.0, 2.0, 5.0]]);
        let out = from_fold(&json).expect("importa");
        assert!(out.fold_notes.is_empty());
        assert_eq!(out.cp.vertices[2].position, nalgebra::Point2::new(2.0, 2.0));
    }

    /// GARANTIZA: una lamina plana INCLINADA exacta (z = x) importa sin nota
    /// y por una ISOMETRIA: el cuadrado de lado 2 sale de lado 2.
    #[test]
    fn lamina_inclinada_exacta_importa_con_isometria() {
        let s = std::f64::consts::SQRT_2;
        let a = 2.0 / s;
        let json = cuadrado_3d([[0.0, 0.0, 0.0], [a, 0.0, a], [a, 2.0, a], [0.0, 2.0, 0.0]]);
        let out = from_fold(&json).expect("la lamina inclinada es un patron valido");
        assert!(out.fold_notes.is_empty(), "plano exacto: sin nota {:?}", out.fold_notes);
        for k in 0..4 {
            assert!((lado(&out.cp, k) - 2.0).abs() < 1e-9, "lado {k}: {}", lado(&out.cp, k));
        }
    }

    /// GARANTIZA: un plano vertical (y = 0) importa sin nota conservando las
    /// longitudes.
    #[test]
    fn plano_vertical_importa_conservando_longitudes() {
        let json =
            cuadrado_3d([[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3.0, 0.0, 4.0], [0.0, 0.0, 4.0]]);
        let out = from_fold(&json).expect("importa");
        assert!(out.fold_notes.is_empty());
        let lados: Vec<f64> = (0..4).map(|k| lado(&out.cp, k)).collect();
        for (l, e) in lados.iter().zip([3.0, 4.0, 3.0, 4.0]) {
            assert!((l - e).abs() < 1e-9, "{lados:?}");
        }
    }

    /// GARANTIZA: altura despreciable (1e-4 de la diagonal, por debajo del
    /// grosor de papel) -> importa Y avisa con `NonPlanarCoords`.
    #[test]
    fn altura_despreciable_importa_con_nota() {
        let h = 1e-4 * 2.0f64.sqrt();
        let json = cuadrado_3d([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, h]]);
        let out = from_fold(&json).expect("importa");
        match out.fold_notes.as_slice() {
            [FoldNote::NonPlanarCoords { spread, relative }] => {
                assert!(*spread > 0.0);
                assert!((1e-4 / 3.0..=1e-4 * 3.0).contains(relative), "relative = {relative}");
            }
            otro => panic!("se esperaba una NonPlanarCoords, salio {otro:?}"),
        }
    }

    /// GARANTIZA (medicion del design): ruido de 0.1·Z_FLAT·L sobre un plano
    /// INCLINADO no se sobre-rechaza: el ajuste por tres vertices importa.
    #[test]
    fn ruido_decimo_de_z_flat_sobre_plano_inclinado_importa() {
        // Rejilla 5x5 sobre z = 0.3x + 0.2y con ruido deterministico ±eps.
        let l_aprox = (16.0f64 + 16.0 + (0.3f64 * 4.0 + 0.2 * 4.0).powi(2)).sqrt();
        let eps = 0.1 * Z_FLAT_RATIO * l_aprox;
        let mut coords = Vec::new();
        let mut aristas = Vec::new();
        for k in 0..25usize {
            let (i, j) = ((k / 5) as f64, (k % 5) as f64);
            let ruido = if k % 3 == 0 {
                eps
            } else if k % 3 == 1 {
                -eps
            } else {
                0.0
            };
            coords.push(format!("[{i},{j},{}]", 0.3 * i + 0.2 * j + ruido));
            if k % 5 != 4 {
                aristas.push(format!("[{k},{}]", k + 1));
            }
        }
        let json = format!(
            r#"{{"vertices_coords": [{}], "edges_vertices": [{}], "edges_assignment": [{}]}}"#,
            coords.join(","),
            aristas.join(","),
            vec![r#""M""#; aristas.len()].join(",")
        );
        assert!(from_fold(&json).is_ok(), "el ruido de 0.1·Z_FLAT no debe rechazarse");
    }

    /// GARANTIZA: un modelo plegado (alturas lejos de un plano) es un veto
    /// con el % en el mensaje.
    #[test]
    fn modelo_plegado_es_error_no_planar() {
        let json =
            cuadrado_3d([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.3], [0.0, 1.0, 0.0]]);
        let err = from_fold(&json).expect_err("no es un patron plano");
        match &err {
            FoldError::NonPlanar { relative, .. } => assert!(*relative > Z_FLAT_RATIO),
            otro => panic!("se esperaba NonPlanar, salio {otro:?}"),
        }
        let msg = err.to_string();
        assert!(msg.contains('%') && msg.contains("plegado"), "{msg}");
    }

    /// GARANTIZA: con TODOS los vertices de 2 componentes no hay comprobacion
    /// ni nota (el camino de siempre).
    #[test]
    fn dos_componentes_no_se_comprueban() {
        let json = format!("{{ {} }}", cuadrado(2.0));
        let out = from_fold(&json).expect("importa");
        assert!(out.fold_notes.is_empty());
        assert_eq!(out.cp.vertices[2].position, nalgebra::Point2::new(2.0, 2.0));
    }

    /// GARANTIZA: Z_FLAT_RATIO coincide con el grosor del papel del motor
    /// (`PAPER_THICKNESS_RATIO` es privado: se lee por `contact_thickness_for`).
    #[test]
    fn z_flat_ratio_es_el_grosor_de_papel_del_motor() {
        assert_eq!(Z_FLAT_RATIO, engine::physics::contact_thickness_for(1.0));
    }
    // ---- F2.7: file_classes -> notas -----------------------------------------

    fn con_file_classes(clases: &str) -> String {
        format!(r#"{{ "file_classes": {clases}, {} }}"#, cuadrado(1.0))
    }

    /// GARANTIZA F2-4: `multiModel` avisa de que solo se importo un modelo.
    #[test]
    fn multi_model_emite_nota() {
        let out = from_fold(&con_file_classes(r#"["multiModel"]"#)).expect("importa");
        assert_eq!(out.fold_notes, vec![FoldNote::MultiModel { frame: 0 }]);
    }

    /// GARANTIZA F2-4: `diagrams` y `animation` avisan con su clase.
    #[test]
    fn diagrams_y_animation_emiten_file_class() {
        for clase in ["diagrams", "animation"] {
            let out = from_fold(&con_file_classes(&format!(r#"["{clase}"]"#))).expect("importa");
            assert_eq!(
                out.fold_notes,
                vec![FoldNote::FileClass { class: clase.to_string(), frame: 0 }]
            );
        }
    }

    /// GARANTIZA: `file_classes` vacio, ausente o `singleModel` -> sin nota.
    #[test]
    fn file_classes_inocuas_no_emiten_nota() {
        for json in [
            con_file_classes("[]"),
            con_file_classes(r#"["singleModel"]"#),
            format!("{{ {} }}", cuadrado(1.0)),
        ] {
            assert!(from_fold(&json).expect("importa").fold_notes.is_empty());
        }
    }

    /// GARANTIZA: el numero de frame de la nota es el del frame ELEGIDO.
    #[test]
    fn la_nota_lleva_el_frame_elegido() {
        let json = format!(
            r#"{{ "file_classes": ["multiModel"],
                 "file_frames": [{{ "frame_classes": ["creasePattern"], {} }}] }}"#,
            cuadrado(1.0)
        );
        let out = from_fold(&json).expect("importa");
        assert_eq!(out.fold_notes, vec![FoldNote::MultiModel { frame: 1 }]);
    }
    /// MEDICION F2.11 (`#[ignore]`, corpus local): los `.fold` exportados que
    /// el usuario tiene en `ORIGAMI_FOLD_DIR` importan igual que antes: sin
    /// nota nueva y con spread de plano 0 (son 2D). Se salta con mensaje si
    /// la variable o el directorio no existen.
    /// Ejecutar: `ORIGAMI_FOLD_DIR=... cargo test -p formats -- --ignored --nocapture`.
    #[test]
    #[ignore = "corpus local: ORIGAMI_FOLD_DIR"]
    fn corpus_fold_local_importa_sin_notas_nuevas() {
        let Some(dir) = std::env::var_os("ORIGAMI_FOLD_DIR") else {
            eprintln!("ORIGAMI_FOLD_DIR no definida: se salta");
            return;
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            eprintln!("{dir:?} no existe: se salta");
            return;
        };
        let mut vistos = 0;
        for e in entries.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("fold") {
                continue;
            }
            let texto = std::fs::read_to_string(&path).expect("legible");
            let out = from_fold(&texto).unwrap_or_else(|e| panic!("{path:?} no importa: {e}"));
            // Spread medido sobre las coordenadas crudas (0 = todas 2D o coplanares).
            let crudo: serde_json::Value = serde_json::from_str(&texto).expect("json");
            let coords: Vec<Vec<f64>> =
                serde_json::from_value(crudo["vertices_coords"].clone()).unwrap_or_default();
            let spread = plane::planarity(&coords).map_or(0.0, |f| f.spread);
            eprintln!(
                "{:?}: {} vertices, {} aristas, spread {spread}, fold_notes {:?}",
                path.file_name().unwrap_or_default(),
                out.cp.vertices.len(),
                out.cp.creases.len(),
                out.fold_notes
            );
            assert!(out.fold_notes.is_empty(), "{path:?}: nota nueva {:?}", out.fold_notes);
            assert_eq!(spread, 0.0, "{path:?}");
            vistos += 1;
        }
        eprintln!("{vistos} archivos .fold");
    }

    // ---- Textos de los avisos (F3.9) ----

    #[test]
    fn los_avisos_de_fold_se_dicen_en_texto() {
        let t = FoldNote::NonPlanarCoords { spread: 0.0001, relative: 0.0001 }.text();
        assert!(t.contains("altura") && t.contains("plano"), "{t}");
        let t = FoldNote::MultiModel { frame: 2 }.text();
        assert!(t.contains("multiModel") && t.contains('2'), "{t}");
        let t = FoldNote::FileClass { class: "diagrams".into(), frame: 1 }.text();
        assert!(t.contains("diagrams") && t.contains('1'), "{t}");
    }
}
