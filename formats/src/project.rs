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

use editor_core::document::{EditorDocument, FoldState};
use serde::{Deserialize, Serialize};

/// Versión MÁS ALTA del formato de proyecto que esta build lee y escribe. Se incrementa solo
/// con cambios incompatibles; la carga rechaza versiones mayores con error explicable.
///
/// Qué versión lleva un archivo CONCRETO lo decide [`version_for`]: la 2 existe solo para el
/// estado «sin plegar» y los documentos que no lo usan se siguen escribiendo como versión 1.
pub const PROJECT_VERSION: u32 = 2;

/// La versión de siempre: sin ningún trazo «sin plegar». Los `.origami` anteriores y todo
/// documento que no use ese estado se escriben así, byte a byte como antes.
pub const PROJECT_VERSION_BASE: u32 = 1;

/// Versión con la que se escribe `document`: la 2 SOLO si algún trazo está «sin plegar»
/// (una build antigua lo plegaría en silencio con su último M/V, así que debe negarse a
/// abrirlo: ver [`ProjectError::UnsupportedVersion`]); la 1 en cualquier otro caso. El rol y el
/// «sin asignar» no la suben: el patrón que producen es el de siempre.
pub fn version_for(document: &EditorDocument) -> u32 {
    if document.elements().iter().any(|e| e.info.fold == FoldState::Unfolded) {
        PROJECT_VERSION
    } else {
        PROJECT_VERSION_BASE
    }
}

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
        version: version_for(document),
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
    load_project_up_to(json, PROJECT_VERSION)
}

/// [`load_project`] con el tope de versión explícito. Existe para fijar en un test lo que hace
/// un lector que NO conoce el «sin plegar» (tope [`PROJECT_VERSION_BASE`]) ante un archivo v2:
/// avisa con [`ProjectError::UnsupportedVersion`] y no entrega ningún documento, en vez de
/// plegar la bisagra en silencio con su último M/V.
pub fn load_project_up_to(json: &str, max_version: u32) -> Result<ProjectFile, ProjectError> {
    // Lector EXACTO, no `serde_json::from_str`: el por defecto relee mal ~9 % de
    // los `f64` (ver `exact_json`). Solo cambia la LECTURA; el formato v1 no.
    let value = crate::exact_json::parse(json).map_err(|e| ProjectError::Json(e.to_string()))?;
    let mut file: ProjectFile =
        serde_json::from_value(value).map_err(|e| ProjectError::Json(e.to_string()))?;
    if file.version > max_version {
        return Err(ProjectError::UnsupportedVersion {
            found: file.version,
            supported: max_version,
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
    use editor_core::document::{
        EditorDocument, FoldState, GridFamilies, GridSpec, GuideAxis, StrokeInfo,
    };
    use engine::assignment::role::CreaseRole;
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
        assert_eq!(loaded.version, version_for(&d));
        assert_eq!(loaded.version, PROJECT_VERSION_BASE, "sin «sin plegar», versión 1");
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

    /// El documento del dorado (6.5): el MISMO con el que se escribió
    /// `tests/fixtures/proyecto_v1_dorado.origami` con el código anterior al «sin plegar».
    fn documento_dorado() -> EditorDocument {
        let mut d = EditorDocument::new(2.0, 16).unwrap();
        let a = d.add_crease((0.7, 0.0), (0.7, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let b = d.add_crease((0.0, 0.7), (2.0, 0.7), SegmentAssignment::Valley).unwrap().unwrap();
        d.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Cut).unwrap().unwrap();
        d.add_crease((0.1234567890123, 0.3), (1.9, 1.71234567), SegmentAssignment::Valley).unwrap();
        d.add_reference((0.0, 0.0), (2.0, 1.0)).unwrap().unwrap();
        d.group(&[a, b]).unwrap();
        let extra = d.add_layer("Detalle");
        d.set_layer_locked(extra, true).unwrap();
        d.add_guide(GuideAxis::Vertical, 0.7).unwrap();
        d.add_guide(GuideAxis::Horizontal, 1.1).unwrap();
        d
    }

    const DORADO_V1: &str = include_str!("../tests/fixtures/proyecto_v1_dorado.origami");

    fn vista_dorada() -> Option<ViewPrefs> {
        Some(ViewPrefs { center: (0.7, 0.7), half_extent: 0.4 })
    }

    /// 6.5: sin ningún trazo «sin plegar» el archivo es versión 1 e IDÉNTICO, byte a byte, al
    /// que escribía el código anterior (el dorado se generó con el commit previo al cambio). Un
    /// rol o un «sin asignar» tampoco suben la versión: el CP es el de siempre.
    #[test]
    fn project_version_1_sin_unfolded() {
        let json = save_project("dorado-v1", &documento_dorado(), vista_dorada());
        assert_eq!(json.as_bytes(), DORADO_V1.as_bytes(), "v1 byte a byte como hoy");
        assert!(json.contains("\"version\": 1"));
        assert!(!json.contains("info"), "sin roles ni «sin plegar» no se escribe `info`");

        // El dorado abre igual con el código nuevo.
        let abierto = load_project(DORADO_V1).expect("el dorado abre");
        assert_eq!(abierto.version, 1);
        assert_eq!(abierto.name, "dorado-v1");
        assert_eq!(abierto.document, documento_dorado());
        assert_eq!(abierto.view, vista_dorada());

        // Roles y «sin asignar» (sin «sin plegar») siguen siendo versión 1.
        let mut d = documento_dorado();
        let ids: Vec<_> = d.elements().iter().map(|e| e.id).collect();
        for id in ids {
            let _ = d.set_stroke_info(
                id,
                StrokeInfo {
                    role: CreaseRole::Contour { parity: 0 },
                    fold: FoldState::Unassigned,
                    computed: true,
                },
            );
        }
        let json = save_project("con-roles", &d, None);
        assert!(json.contains("\"version\": 1"), "sin «sin plegar» sigue siendo v1");
        assert!(json.contains("info"));
    }

    /// 6.5: con algún trazo «sin plegar» se escribe versión 2.
    #[test]
    fn project_version_2_con_unfolded() {
        let mut d = documento_dorado();
        let id = d
            .elements()
            .iter()
            .find(|e| matches!(e.kind, editor_core::document::ElementKind::Crease { .. }))
            .unwrap()
            .id;
        d.set_stroke_info(id, StrokeInfo { fold: FoldState::Unfolded, ..StrokeInfo::default() })
            .unwrap();
        let json = save_project("sin-plegar", &d, None);
        assert!(json.contains("\"version\": 2"), "con «sin plegar» es v2");
        assert!(!json.contains("\"version\": 1"));
        let abierto = load_project(&json).expect("la v2 abre");
        assert_eq!(abierto.version, 2);
        assert_eq!(abierto.document, d);
    }

    fn primer_crease(d: &EditorDocument) -> editor_core::document::ElementId {
        d.elements()
            .iter()
            .find(|e| matches!(e.kind, editor_core::document::ElementKind::Crease { .. }))
            .unwrap()
            .id
    }

    /// 6.6: guardar y reabrir conserva el estado «sin plegar» y el rol de cada trazo, y el
    /// patrón que sale de lo reabierto trae el tramo como `Flat`.
    #[test]
    fn ida_y_vuelta_unfolded_conserva_estado_y_rol() {
        use engine::cp::CreaseAssignment;
        let mut d = documento_dorado();
        let ids: Vec<_> = d
            .elements()
            .iter()
            .filter(|e| matches!(e.kind, editor_core::document::ElementKind::Crease { .. }))
            .map(|e| e.id)
            .collect();
        let infos = [
            StrokeInfo { role: CreaseRole::Hinge, fold: FoldState::Unfolded, computed: true },
            StrokeInfo { role: CreaseRole::Contour { parity: 1 }, ..StrokeInfo::default() },
            StrokeInfo { role: CreaseRole::Ridge, fold: FoldState::Unassigned, computed: false },
            StrokeInfo::default(),
        ];
        for (id, info) in ids.iter().zip(infos) {
            d.set_stroke_info(*id, info).unwrap();
        }
        let json = save_project("ida-y-vuelta", &d, vista_dorada());
        let abierto = load_project(&json).expect("abre");
        assert_eq!(abierto.version, 2);
        assert_eq!(abierto.document, d, "el documento vuelve igual");
        for (id, info) in ids.iter().zip(infos) {
            assert_eq!(abierto.document.element(*id).unwrap().info, info, "id {id}");
        }
        // Guardar lo reabierto reproduce los mismos bytes.
        assert_eq!(save_project("ida-y-vuelta", &abierto.document, vista_dorada()), json);

        // Y el patrón de un documento reabierto trae la bisagra como Flat (el dorado tiene un
        // pliegue colgante a propósito y no planariza: se usa uno limpio).
        let mut limpio = EditorDocument::new(2.0, 8).unwrap();
        limpio.add_crease((1.0, 0.0), (1.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let bisagra =
            limpio.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
        limpio
            .set_stroke_info(
                bisagra,
                StrokeInfo { role: CreaseRole::Hinge, fold: FoldState::Unfolded, computed: true },
            )
            .unwrap();
        let reabierto = load_project(&save_project("limpio", &limpio, None)).unwrap().document;
        let cp = reabierto.to_crease_pattern().expect("planariza");
        let planos = cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Flat).count();
        assert_eq!(planos, 2, "la bisagra (2 tramos) vuelve como Flat");
    }

    /// 6.6: un lector que no conoce la versión AVISA con un error tipado y NO carga el
    /// documento: nunca pliega en silencio un trazo «sin plegar» con su último M/V. Se prueba
    /// la versión futura (3) y el lector ANTERIOR a este cambio (tope 1) ante un archivo v2.
    #[test]
    fn version_futura_avisa_no_pliega_en_silencio() {
        let mut d = documento_dorado();
        let id = primer_crease(&d);
        d.set_stroke_info(id, StrokeInfo { fold: FoldState::Unfolded, ..StrokeInfo::default() })
            .unwrap();
        let v2 = save_project("x", &d, None);
        assert!(v2.contains("\"version\": 2"));

        // Un lector con el tope de ANTES (1) rechaza la v2 con el aviso, sin documento.
        let err = load_project_up_to(&v2, PROJECT_VERSION_BASE).expect_err("la v2 no se lee");
        assert_eq!(err, ProjectError::UnsupportedVersion { found: 2, supported: 1 });
        let aviso = err.to_string();
        assert!(aviso.contains('2') && aviso.contains("no soportada"), "aviso explicable: {aviso}");

        // Esta build lee la 2 pero no la 3.
        let v3 = v2.replacen("\"version\": 2", "\"version\": 3", 1);
        assert_eq!(
            load_project(&v3),
            Err(ProjectError::UnsupportedVersion { found: 3, supported: PROJECT_VERSION })
        );
        // Un v1 sigue abriendo con el tope de siempre.
        assert!(load_project_up_to(DORADO_V1, PROJECT_VERSION_BASE).is_ok());
    }
}
