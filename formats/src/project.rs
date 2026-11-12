//! Archivo de proyecto `.origami` (Fase 6.5): el documento COMPLETO del
//! editor (capas/grupos/guías/referencias/rejilla/papel) + metadatos +
//! preferencias de vista, como JSON versionado.
//!
//! Decisión (registrada en el plan y el ADR de persistencia): archivos, no
//! SQLite — `rusqlite` no compila a wasm32 y el flujo diario del proyecto
//! es el navegador. Este módulo es PURO (string ↔ tipos); dónde vive el
//! string (archivo con `rfd`, localStorage, descarga) es del adaptador.
//!
//! La CARGA re-valida SIEMPRE (`EditorDocument::check_integrity`): serde no
//! garantiza invariantes y un archivo editado a mano no debe colar
//! geometría rota (mismo principio que la puerta de validación del 3D).

use editor_core::document::EditorDocument;
use serde::{Deserialize, Serialize};

/// Versión del formato de proyecto. Se incrementa solo con cambios
/// incompatibles; la carga rechaza versiones mayores con error explicable.
pub const PROJECT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq)]
pub enum ProjectError {
    Json(String),
    UnsupportedVersion { found: u32, supported: u32 },
    CorruptDocument(String),
}

impl std::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProjectError::Json(e) => write!(f, "proyecto ilegible: {e}"),
            ProjectError::UnsupportedVersion { found, supported } => write!(
                f,
                "versión de proyecto {found} no soportada (esta build lee hasta la {supported})"
            ),
            ProjectError::CorruptDocument(reason) => {
                write!(f, "documento corrupto en el proyecto: {reason}")
            }
        }
    }
}

/// Preferencias de vista que viajan con el proyecto (6.4): rectángulo de
/// zoom/paneo del editor. Opcionales: un proyecto sin vista abre encuadrado.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ViewPrefs {
    pub center: (f64, f64),
    pub half_extent: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectFile {
    pub version: u32,
    /// Nombre humano del proyecto (el adaptador suele usar el del archivo).
    #[serde(default)]
    pub name: String,
    pub document: EditorDocument,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<ViewPrefs>,
}

/// Serializa un proyecto (JSON con indentación, apto para diff/git).
pub fn save_project(name: &str, document: &EditorDocument, view: Option<ViewPrefs>) -> String {
    let file = ProjectFile {
        version: PROJECT_VERSION,
        name: name.to_string(),
        document: document.clone(),
        view,
    };
    serde_json::to_string_pretty(&file).expect("estructura serializable por construcción")
}

/// Carga un proyecto: versión soportada + integridad del documento
/// OBLIGATORIA. La vista se sanea aparte (una vista rara no corrompe nada:
/// se descarta y se abre encuadrado).
pub fn load_project(json: &str) -> Result<ProjectFile, ProjectError> {
    // Lector EXACTO, no `serde_json::from_str`: el por defecto relee mal ~9 % de
    // los `f64` (ver `exact_json`). Solo cambia la LECTURA; el formato v1 no.
    let value = crate::exact_json::parse(json).map_err(|e| ProjectError::Json(e.to_string()))?;
    let mut file: ProjectFile =
        serde_json::from_value(value).map_err(|e| ProjectError::Json(e.to_string()))?;
    if file.version > PROJECT_VERSION {
        return Err(ProjectError::UnsupportedVersion {
            found: file.version,
            supported: PROJECT_VERSION,
        });
    }
    file.document.check_integrity().map_err(ProjectError::CorruptDocument)?;
    // Restricciones (6.7) que referencian geometría inexistente (archivo
    // editado a mano) se descartan en silencio — igual criterio que la vista.
    file.document.prune_constraints();
    if let Some(v) = file.view {
        let ok = v.center.0.is_finite()
            && v.center.1.is_finite()
            && v.half_extent.is_finite()
            && v.half_extent > 0.0;
        if !ok {
            file.view = None;
        }
    }
    Ok(file)
}

/// El mismo proyecto con otro nombre INTERNO, sin re-serializar nada más: solo se
/// reescribe la línea `  "name": …` del nivel superior (la que escribe `save_project`),
/// así el resto de bytes —documento y vista— sale tal cual. Se verifica leyendo el
/// resultado: si el texto no tiene esa forma (a mano, compacto) o el resultado no es el
/// mismo proyecto con el nombre pedido, devuelve `None` y quien llama conserva los
/// bytes originales.
pub fn with_name(json: &str, name: &str) -> Option<String> {
    let before = load_project(json).ok()?;
    let mut out = String::with_capacity(json.len() + name.len());
    let mut patched = false;
    for line in json.split_inclusive('\n') {
        match line.strip_prefix("  \"name\":") {
            Some(rest) if !patched => {
                let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
                let comma = rest.trim_end_matches(['\r', '\n']).ends_with(',');
                out.push_str("  \"name\": ");
                out.push_str(&serde_json::to_string(name).ok()?);
                if comma {
                    out.push(',');
                }
                out.push_str(ending);
                patched = true;
            }
            _ => out.push_str(line),
        }
    }
    let after = load_project(&out).ok()?;
    (patched
        && after.name == name
        && after.version == before.version
        && after.document == before.document
        && after.view == before.view)
        .then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::document::{EditorDocument, GridFamilies, GridSpec, GuideAxis};
    use engine::planar::SegmentAssignment;

    fn rich_document() -> EditorDocument {
        let mut d = EditorDocument::new(2.0, 16).unwrap();
        let a = d.add_crease((0.7, 0.0), (0.7, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let b = d.add_crease((0.0, 0.7), (2.0, 0.7), SegmentAssignment::Valley).unwrap().unwrap();
        d.add_reference((0.0, 0.0), (2.0, 2.0)).unwrap().unwrap();
        d.group(&[a, b]).unwrap();
        let extra = d.add_layer("Detalle");
        d.set_layer_locked(extra, true).unwrap();
        d.add_guide(GuideAxis::Vertical, 0.7).unwrap();
        d
    }

    /// M1: `with_name` cambia SOLO el nombre; el resto de bytes sale idéntico.
    #[test]
    fn with_name_solo_cambia_el_nombre_interno() {
        let doc = rich_document();
        let json = save_project("Original", &doc, None);
        let nuevo = with_name(&json, "Grulla «2» \"x\"").expect("forma conocida");
        let file = load_project(&nuevo).unwrap();
        assert_eq!(file.name, "Grulla «2» \"x\"");
        assert_eq!(file.document, doc);
        // Todo lo demás, byte a byte: igual salvo la línea del nombre.
        let resto = |s: &str| {
            s.lines().filter(|l| !l.starts_with("  \"name\":")).collect::<Vec<_>>().join("\n")
        };
        assert_eq!(resto(&nuevo), resto(&json));
    }

    #[test]
    fn with_name_no_inventa_si_el_texto_no_tiene_la_forma() {
        let doc = rich_document();
        // Compacto (a mano): no hay línea de nombre que reescribir.
        let compacto = serde_json::to_string(
            &serde_json::from_str::<serde_json::Value>(&save_project("A", &doc, None)).unwrap(),
        )
        .unwrap();
        assert_eq!(with_name(&compacto, "B"), None);
        // Ni un archivo que no es un proyecto.
        assert_eq!(with_name("{ no es un proyecto", "B"), None);
    }

    /// GARANTIZA el round-trip del proyecto: save → load devuelve un
    /// documento IGUAL (capas, grupos, guías, rejilla, IDs y contador
    /// incluidos — el undo posterior a una carga sigue emitiendo IDs
    /// frescos) y la vista viaja intacta.
    #[test]
    fn project_roundtrip_is_identity() {
        let d = rich_document();
        let view = Some(ViewPrefs { center: (0.7, 0.7), half_extent: 0.4 });
        let json = save_project("cruz-descentrada", &d, view);
        let loaded = load_project(&json).expect("carga");
        assert_eq!(loaded.version, PROJECT_VERSION);
        assert_eq!(loaded.name, "cruz-descentrada");
        assert_eq!(loaded.document, d, "documento bit a bit igual");
        assert_eq!(loaded.view, view);
    }

    /// GARANTIZA: versión futura → error tipado; JSON roto → error tipado;
    /// documento con invariantes rotos (editado a mano) → CorruptDocument,
    /// jamás un documento inválido en memoria.
    #[test]
    fn load_rejects_bad_projects_with_typed_errors() {
        assert!(matches!(load_project("no json"), Err(ProjectError::Json(_))));

        let d = rich_document();
        let mut json = save_project("x", &d, None);
        json = json.replacen("\"version\": 1", "\"version\": 99", 1);
        assert!(matches!(
            load_project(&json),
            Err(ProjectError::UnsupportedVersion { found: 99, .. })
        ));

        // Rejilla 0 colada a mano: la integridad la caza.
        let broken = save_project("x", &d, None).replacen(
            "\"grid_divisions\": 16",
            "\"grid_divisions\": 0",
            1,
        );
        assert!(matches!(load_project(&broken), Err(ProjectError::CorruptDocument(_))));
    }

    /// GARANTIZA: una vista no finita se DESCARTA (se abre encuadrado) sin
    /// tumbar la carga del documento.
    #[test]
    fn bad_view_is_dropped_not_fatal() {
        let d = rich_document();
        let json = save_project("x", &d, Some(ViewPrefs { center: (0.0, 0.0), half_extent: 1.0 }))
            .replacen("\"half_extent\": 1.0", "\"half_extent\": -5.0", 1);
        let loaded = load_project(&json).expect("el documento carga igual");
        assert_eq!(loaded.view, None);
    }

    /// GARANTIZA: el documento cargado sigue siendo OPERATIVO — reconstruye
    /// su CP exactamente igual que el original (la persistencia no toca la
    /// semántica de build).
    #[test]
    fn loaded_document_builds_the_same_cp() {
        let d = rich_document();
        let loaded = load_project(&save_project("x", &d, None)).unwrap().document;
        let a = d.to_crease_pattern().expect("original planariza");
        let b = loaded.to_crease_pattern().expect("cargado planariza");
        assert_eq!(a.vertices.len(), b.vertices.len());
        assert_eq!(a.creases.len(), b.creases.len());
        assert_eq!(a.faces.len(), b.faces.len());
    }

    /// GARANTIZA la compatibilidad hacia atrás que la spec `grid-inference`
    /// llama «no negociable», por el camino REAL: JSON → `load_project`. Todo
    /// proyecto guardado desde 7.1 lleva `"grid":{0,0,0}` en disco —el
    /// documento no usa `skip_serializing_if`— queriendo decir «heredar», y
    /// ninguno lleva `grid_off`, que es posterior. Si alguien le quita el
    /// `#[serde(default)]` a `grid_off`, o reinterpreta la clave `grid`, esos
    /// archivos dejan de abrir o abren con otra rejilla: este test lo caza.
    #[test]
    fn un_origami_anterior_a_grid_off_abre_heredando_la_rejilla() {
        let d = EditorDocument::new(2.0, 16).unwrap();
        let mut v: serde_json::Value =
            serde_json::from_str(&save_project("viejo", &d, None)).unwrap();
        let doc = v["document"].as_object_mut().expect("el documento es un objeto JSON");
        assert!(
            doc.remove("grid_off").is_some(),
            "el fixture parte de un archivo que SÍ la llevaba"
        );
        assert_eq!(
            doc["grid"],
            serde_json::json!({ "vertical": 0, "horizontal": 0, "diag45": 0 }),
            "así es como viaja en disco la rejilla «sin especificar» desde 7.1"
        );

        let viejo = load_project(&serde_json::to_string(&v).unwrap())
            .expect("un proyecto anterior a `grid_off` abre, y pasa `check_integrity`");
        assert_eq!(viejo.document.grid_spec(), GridSpec::Inherit, "sin `grid_off`, HEREDA");
        assert_eq!(viejo.document.grid_families(), GridFamilies::uniform(16));
    }

    /// GARANTIZA que la rejilla APAGADA sobrevive a guardar y cargar. Sin él,
    /// un `grid_off` que dejara de serializarse pasaría desapercibido: el
    /// documento volvería como `Inherit` y nadie lo notaría hasta ver una
    /// rejilla que se había quitado a propósito.
    #[test]
    fn apagada_se_guarda_y_vuelve_apagada() {
        let mut d = EditorDocument::new(2.0, 16).unwrap();
        d.set_grid_spec(GridSpec::Off);
        let loaded = load_project(&save_project("apagada", &d, None)).expect("carga");
        assert_eq!(loaded.document.grid_spec(), GridSpec::Off);
    }
}
