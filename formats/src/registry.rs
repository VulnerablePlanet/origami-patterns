//! REGISTRO de importadores: el punto único por el que entra un archivo.
//!
//! Antes, añadir un formato SOPORTADO obligaba a tocar seis sitios en dos crates (el
//! enum y la regla de `detect`, el módulo del importador, dos `match` del cliente, el
//! mapeo de notas a texto, las extensiones de los selectores y la documentación). Ahora
//! el cliente hace UNA llamada, [`Registry::import`], y cada formato es un
//! [`Importer`] que sabe qué detecta, qué extensiones ofrece, cómo importa y cómo dice
//! sus avisos en texto para el usuario.
//!
//! # Cómo añadir un formato
//!
//! 1. Un módulo con el parser (como [`crate::svg_import`]) y un `struct` que
//!    implemente [`Importer`] en [`crate::importers`], con su mapeo de notas a texto.
//! 2. Una entrada en [`IMPORTERS`].
//!
//! Si el formato tiene una forma que `detect` no conoce, el importador la declara con
//! [`Importer::claims`] (su propia regla de contenido) y no hace falta tocar `detect`;
//! si `detect` ya lo reconoce como un [`FormatKind`], basta con listarlo en
//! [`Importer::kinds`]. Los selectores de archivo (nativo, lista y navegador) leen las
//! extensiones de aquí: no hay nada que tocar en el cliente.
//!
//! # Orden de decisión
//!
//! 1. [`crate::detect::detect`] clasifica por el CONTENIDO. Un [`FormatKind`] soportado
//!    va a su importador.
//! 2. Si `detect` no lo soporta, el primer importador que lo [`Importer::claims`]
//!    lo recibe (así un formato nuevo no depende de `detect`).
//! 3. Si nadie lo atiende, la respuesta de `detect` es el error: un tipo no soportado o
//!    no reconocido, con su motivo y qué hacer.
//!
//! Puro, sin E/S y compatible con `wasm32-unknown-unknown`.

use crate::detect::{detect, Detected, FormatKind, Unknown, Unsupported, DETECTABLE_EXTENSIONS};
use crate::project::ProjectFile;
use engine::cp::CreasePattern;

/// Qué pide quien importa: un patrón (FOLD, `.cp`, SVG, PDF, PNG) o un proyecto
/// (`.origami`). «Importar patrón» NO abre un proyecto: lo avisa (`detect` lo clasifica
/// como [`UnsupportedKind::OrigamiProject`]) y «Abrir proyecto» solo acepta proyectos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Pattern,
    Project,
}

/// Lo que recibe un importador: los bytes, su texto UTF-8 sin BOM (si lo es) y el nombre
/// del archivo cuando se tiene (solo refina a `detect`).
#[derive(Debug, Clone, Copy)]
pub struct ImportInput<'a> {
    pub bytes: &'a [u8],
    pub text: Option<&'a str>,
    pub name: Option<&'a str>,
}

impl<'a> ImportInput<'a> {
    pub fn new(bytes: &'a [u8], name: Option<&'a str>) -> Self {
        ImportInput { bytes, text: crate::detect::text_payload(bytes), name }
    }
}

/// Un patrón importado: el `CreasePattern` crudo y sus avisos YA en texto para el
/// usuario (la barra de estado y los avisos de la lista los muestran tal cual).
#[derive(Debug, Clone)]
pub struct PatternImport {
    pub cp: CreasePattern,
    pub warnings: Vec<String>,
    /// Hay que buscar, en el patrón ya planarizado, los vértices que bloquean el
    /// plegado y localizarlos en el lienzo (hoy solo el PNG: sus pliegues salen de
    /// píxeles y es donde falta alguno). La medida la hace quien tiene el documento.
    pub locate_blocking: bool,
    /// El ROL de cada pliegue, en paralelo a `cp.creases` (uno por pliegue): qué es en el dibujo
    /// del autor (monte/valle real, contorno, cresta, bisagra, referencia, borde). `None` = sin
    /// información (quien construye un `PatternImport` a mano): se trata como todo `MvReal`.
    /// Es información AÑADIDA: clasificar no toca la asignación ni la geometría.
    pub roles: Option<Vec<engine::assignment::role::CreaseRole>>,
}

/// El resultado de importar.
#[derive(Debug, Clone)]
pub enum ImportOutcome {
    Pattern(PatternImport),
    /// Un proyecto `.origami`: documento completo y preferencias de vista.
    Project(Box<ProjectFile>),
}

/// Por qué no se importó. Los dos primeros son ALERTAS (tipo no soportado o no
/// reconocido, con su motivo y qué hacer); el tercero, una malformación dentro de un
/// formato que sí se importa.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportError {
    Unsupported(Unsupported),
    Unknown(Unknown),
    Malformed(String),
}

impl ImportError {
    /// Un error de un importador: si es un veto de CONTENIDO (modelo plegado, SVG solo
    /// imagen, PDF sin vectores, PNG sin rejilla) sale como alerta tipada; una
    /// malformación sigue siendo su error de siempre.
    pub fn from_parser<E: std::fmt::Display>(
        e: &E,
        veto: impl Fn(&E) -> Option<Unsupported>,
    ) -> Self {
        match veto(e) {
            Some(u) => ImportError::Unsupported(u),
            None => ImportError::Malformed(e.to_string()),
        }
    }
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportError::Unsupported(u) => {
                write!(f, "«{}» no está soportado: {}. {}", u.kind.label(), u.reason, u.suggestion)
            }
            ImportError::Unknown(u) => {
                write!(f, "{}: {}. {}", u.kind.label(), u.reason, u.suggestion)
            }
            ImportError::Malformed(e) => f.write_str(e),
        }
    }
}

/// Un formato que el editor sabe importar.
pub trait Importer: Sync {
    /// Nombre humano (tabla de la documentación).
    fn name(&self) -> &'static str;

    /// Patrón o proyecto.
    fn scope(&self) -> Scope {
        Scope::Pattern
    }

    /// Los tipos de [`detect`] que atiende.
    fn kinds(&self) -> &'static [FormatKind];

    /// Las extensiones que ofrecen los selectores de archivo (sin el punto).
    fn extensions(&self) -> &'static [&'static str];

    /// Regla de contenido PROPIA, para un formato que `detect` no conoce. Solo se
    /// consulta si `detect` no dio un tipo soportado. Por defecto, ninguna.
    fn claims(&self, _input: &ImportInput<'_>) -> bool {
        false
    }

    fn import(&self, input: &ImportInput<'_>) -> Result<ImportOutcome, ImportError>;
}

/// Los importadores de producción, en el orden en que `claims` los consulta.
pub static IMPORTERS: &[&dyn Importer] = &[
    &crate::importers::FoldImporter,
    &crate::importers::CpImporter,
    &crate::importers::SvgImporter,
    &crate::importers::PdfImporter,
    &crate::importers::PngImporter,
    &crate::importers::OrigamiImporter,
];

/// El registro de producción.
pub static REGISTRY: Registry = Registry::new(IMPORTERS);

/// Una fila de la tabla de formatos soportados (la documentación la compara con esto).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatRow {
    pub name: &'static str,
    pub scope: Scope,
    pub extensions: &'static [&'static str],
}

/// Una lista de importadores. `Copy`-barato: solo guarda la referencia.
#[derive(Clone, Copy)]
pub struct Registry {
    importers: &'static [&'static dyn Importer],
}

impl Registry {
    pub const fn new(importers: &'static [&'static dyn Importer]) -> Self {
        Registry { importers }
    }

    pub fn importers(&self) -> &'static [&'static dyn Importer] {
        self.importers
    }

    /// Las extensiones de lo que se importa con este alcance, sin repetidos y en el orden
    /// del registro.
    pub fn extensions(&self, scope: Scope) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for imp in self.importers.iter().filter(|i| i.scope() == scope) {
            for e in imp.extensions() {
                if !out.contains(e) {
                    out.push(e);
                }
            }
        }
        out
    }

    /// Lo que ofrece un selector de PATRÓN: lo que se importa más lo que `detect` sabe
    /// avisar como no soportado (sin ello el usuario no podría elegir un `.opx` ni un
    /// `.jpg` y nunca vería la alerta).
    pub fn picker_extensions(&self) -> Vec<&'static str> {
        let mut out = self.extensions(Scope::Pattern);
        for e in DETECTABLE_EXTENSIONS {
            if !out.contains(e) {
                out.push(e);
            }
        }
        out
    }

    /// Lo que ofrece un selector que acepta TODO (la lista de proyectos y el
    /// navegador): proyectos, patrones y lo reconocible.
    pub fn all_picker_extensions(&self) -> Vec<&'static str> {
        let mut out = self.extensions(Scope::Project);
        for e in self.picker_extensions() {
            if !out.contains(&e) {
                out.push(e);
            }
        }
        out
    }

    /// Las filas de la tabla de formatos soportados.
    pub fn rows(&self) -> Vec<FormatRow> {
        self.importers
            .iter()
            .map(|i| FormatRow { name: i.name(), scope: i.scope(), extensions: i.extensions() })
            .collect()
    }

    fn by_kind(&self, kind: FormatKind, scope: Scope) -> Option<&'static dyn Importer> {
        self.importers.iter().copied().find(|i| i.scope() == scope && i.kinds().contains(&kind))
    }

    /// Importa unos bytes: UNA llamada para todos los caminos (diálogo, selector del
    /// navegador, pegado, lista, arrastre).
    ///
    /// Con [`Scope::Pattern`] decide `detect` por el CONTENIDO (el nombre solo refina);
    /// con [`Scope::Project`] no hay detección: el proyecto se lee tal cual y sus errores
    /// (versión, JSON roto) llegan con su propio texto.
    pub fn import(
        &self,
        bytes: &[u8],
        name: Option<&str>,
        scope: Scope,
    ) -> Result<ImportOutcome, ImportError> {
        let input = ImportInput::new(bytes, name);
        if scope == Scope::Project {
            return match self.importers.iter().find(|i| i.scope() == Scope::Project) {
                Some(imp) => imp.import(&input),
                None => Err(ImportError::Malformed("no hay importador de proyectos".to_string())),
            };
        }
        let detected = detect(bytes, name);
        if let Detected::Supported(kind) = &detected {
            if let Some(imp) = self.by_kind(*kind, scope) {
                return imp.import(&input);
            }
        }
        // Un formato que `detect` no conoce se declara a sí mismo.
        if let Some(imp) = self.importers.iter().find(|i| i.scope() == scope && i.claims(&input)) {
            return imp.import(&input);
        }
        Err(match detected {
            Detected::Supported(kind) => ImportError::Malformed(format!(
                "no hay importador para {kind:?}: es un fallo del registro"
            )),
            Detected::Unsupported(u) => ImportError::Unsupported(u),
            Detected::Unknown(u) => ImportError::Unknown(u),
        })
    }

    /// «Abrir igualmente como .cp»: el usuario sabe que un texto no reconocido ES un
    /// `.cp` y lo abre bajo su criterio.
    pub fn import_as_cp(&self, bytes: &[u8]) -> Result<PatternImport, ImportError> {
        crate::importers::import_cp_forced(&ImportInput::new(bytes, None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::{UnknownKind, UnsupportedKind, PATTERN_EXTENSIONS};

    const FOLD_CUADRADO: &str = r#"{"vertices_coords":[[0,0],[1,0],[1,1],[0,1]],"edges_vertices":[[0,1],[1,2],[2,3],[3,0]],"edges_assignment":["B","B","B","B"],"frame_unit":"mm"}"#;
    const CP_CUADRADO: &str = "1 0 0 1 0\n1 1 0 1 1\n1 1 1 0 1\n1 0 1 0 0\n2 0 0 1 1\n";
    const JPEG: [u8; 12] = [0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F', 0, 1];

    fn importar(bytes: &[u8]) -> Result<ImportOutcome, ImportError> {
        REGISTRY.import(bytes, None, Scope::Pattern)
    }

    /// Todo formato que `detect` da por soportado tiene su importador: si se añade un
    /// `FormatKind` y se olvida el importador, esto lo dice.
    #[test]
    fn cada_formato_soportado_tiene_importador() {
        for kind in
            [FormatKind::Fold, FormatKind::Cp, FormatKind::Svg, FormatKind::Png, FormatKind::Pdf]
        {
            assert!(
                REGISTRY.by_kind(kind, Scope::Pattern).is_some(),
                "sin importador para {kind:?}"
            );
        }
    }

    /// Las extensiones del registro y las que `detect` usa para refinar son las mismas.
    #[test]
    fn las_extensiones_del_registro_coinciden_con_las_de_detect() {
        let mut registro = REGISTRY.extensions(Scope::Pattern);
        registro.sort_unstable();
        let mut detect_ext = PATTERN_EXTENSIONS.to_vec();
        detect_ext.sort_unstable();
        assert_eq!(registro, detect_ext);
        assert_eq!(REGISTRY.extensions(Scope::Project), ["origami"]);
    }

    #[test]
    fn los_selectores_ofrecen_lo_importable_y_lo_detectable() {
        let patron = REGISTRY.picker_extensions();
        for e in PATTERN_EXTENSIONS.iter().chain(DETECTABLE_EXTENSIONS) {
            assert!(patron.contains(e), "falta .{e}");
        }
        assert!(!patron.contains(&"origami"), "un patrón no ofrece el proyecto");
        assert!(REGISTRY.all_picker_extensions().contains(&"origami"));
    }

    #[test]
    fn fold_y_cp_importan_con_sus_avisos_ya_en_texto() {
        let Ok(ImportOutcome::Pattern(p)) = importar(FOLD_CUADRADO.as_bytes()) else {
            panic!("FOLD importa");
        };
        assert!(p.warnings.iter().any(|w| w.contains("unidad declarada «mm»")), "{:?}", p.warnings);
        assert!(!p.locate_blocking);
        let Ok(ImportOutcome::Pattern(p)) = importar(CP_CUADRADO.as_bytes()) else {
            panic!(".cp importa");
        };
        assert!(p.warnings.is_empty());
        assert_eq!(p.cp.creases.len(), 5);
    }

    #[test]
    fn lo_no_soportado_y_lo_desconocido_son_alertas_tipadas() {
        let Err(ImportError::Unsupported(u)) = importar(&JPEG) else { panic!("JPEG") };
        assert_eq!(u.kind, UnsupportedKind::Jpeg);
        let Err(ImportError::Unknown(u)) = importar(b"hola mundo, esto no es un patron") else {
            panic!("texto")
        };
        assert_eq!(u.kind, UnknownKind::Text);
    }

    #[test]
    fn un_veto_de_contenido_es_alerta_y_una_malformacion_es_error() {
        let plegado = br#"{"frame_classes":["foldedForm"],"vertices_coords":[[0,0],[1,0],[1,1]],"edges_vertices":[[0,1],[1,2],[2,0]],"edges_assignment":["B","B","B"]}"#;
        let Err(ImportError::Unsupported(u)) = importar(plegado) else { panic!("veto") };
        assert_eq!(u.kind, UnsupportedKind::FoldedForm);
        let malo = br#"{"vertices_coords":[[0,0],[1,0]],"edges_vertices":[[0,5]]}"#;
        assert!(matches!(importar(malo), Err(ImportError::Malformed(_))));
    }

    #[test]
    fn el_alcance_separa_patrones_de_proyectos() {
        let doc = editor_core::document::EditorDocument::default();
        let proyecto = crate::project::save_project("p", &doc, None);
        // Como PATRÓN, un proyecto se avisa (no se abre).
        let Err(ImportError::Unsupported(u)) = importar(proyecto.as_bytes()) else {
            panic!("proyecto como patrón")
        };
        assert_eq!(u.kind, UnsupportedKind::OrigamiProject);
        // Como PROYECTO, se abre.
        let Ok(ImportOutcome::Project(_)) =
            REGISTRY.import(proyecto.as_bytes(), None, Scope::Project)
        else {
            panic!("proyecto")
        };
        // Y un patrón no es un proyecto: error con texto.
        assert!(matches!(
            REGISTRY.import(FOLD_CUADRADO.as_bytes(), None, Scope::Project),
            Err(ImportError::Malformed(_))
        ));
    }

    #[test]
    fn abrir_igualmente_como_cp_avisa_y_sin_pliegues_no_abre() {
        let mezcla =
            "1 0 0 1 0\n1 1 0 1 1\n1 1 1 0 1\n1 0 1 0 0\n2 0 0 1 1\nn 1\nn 2\nn 3\nn 4\nn 5\nn 6\n";
        assert!(matches!(importar(mezcla.as_bytes()), Err(ImportError::Unknown(_))));
        let p = REGISTRY.import_as_cp(mezcla.as_bytes()).expect("a la fuerza");
        assert!(p.warnings[0].contains("revisa el resultado"));
        assert!(matches!(
            REGISTRY.import_as_cp(b"hola mundo"),
            Err(ImportError::Malformed(m)) if m.contains("no es un .cp")
        ));
    }

    // ---- Escalabilidad: un formato nuevo sin tocar el cliente ni `detect` ----

    /// Un formato de juguete: empieza por `FAKE1`.
    struct Falso;
    impl Importer for Falso {
        fn name(&self) -> &'static str {
            "Falso de prueba"
        }
        fn kinds(&self) -> &'static [FormatKind] {
            &[]
        }
        fn extensions(&self) -> &'static [&'static str] {
            &["fk1"]
        }
        fn claims(&self, input: &ImportInput<'_>) -> bool {
            input.bytes.starts_with(b"FAKE1")
        }
        fn import(&self, _input: &ImportInput<'_>) -> Result<ImportOutcome, ImportError> {
            Ok(ImportOutcome::Pattern(PatternImport {
                cp: crate::cp::parse(CP_CUADRADO).cp,
                warnings: vec!["formato falso importado".to_string()],
                locate_blocking: false,
                roles: None,
            }))
        }
    }

    static CON_FALSO: &[&dyn Importer] = &[
        &Falso,
        &crate::importers::FoldImporter,
        &crate::importers::CpImporter,
        &crate::importers::OrigamiImporter,
    ];

    #[test]
    fn un_importador_nuevo_se_importa_y_ofrece_su_extension_sin_tocar_nada_mas() {
        let reg = Registry::new(CON_FALSO);
        let Ok(ImportOutcome::Pattern(p)) = reg.import(b"FAKE1 hola", None, Scope::Pattern) else {
            panic!("el formato falso importa");
        };
        assert_eq!(p.warnings, ["formato falso importado"]);
        assert!(reg.picker_extensions().contains(&"fk1"));
        assert!(reg.rows().iter().any(|r| r.name == "Falso de prueba"));
        // Los de siempre siguen funcionando, y el de producción no lo conoce.
        assert!(reg.import(FOLD_CUADRADO.as_bytes(), None, Scope::Pattern).is_ok());
        assert!(matches!(importar(b"FAKE1 hola"), Err(ImportError::Unknown(_))));
    }

    // ---- Guardia I6 ----

    /// `cp::parse` solo se llama en los dos puntos previstos de `importers.rs` (el `.cp`
    /// detectado y «Abrir igualmente»): cualquier otra llamada se salta la detección.
    #[test]
    fn cp_parse_solo_se_llama_en_los_dos_puntos_previstos() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut sitios = Vec::new();
        for entrada in std::fs::read_dir(&dir).expect("src") {
            let ruta = entrada.expect("entrada").path();
            if ruta.extension().is_none_or(|e| e != "rs")
                || ruta.file_name().is_some_and(|n| n == "cp.rs")
            {
                continue;
            }
            let texto = std::fs::read_to_string(&ruta).expect("lee");
            let produccion = texto.split("mod tests {").next().unwrap_or("");
            let n = produccion
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .filter(|l| l.contains("cp::parse("))
                .count();
            if n > 0 {
                sitios.push((ruta.file_name().unwrap().to_string_lossy().into_owned(), n));
            }
        }
        assert_eq!(sitios, [("importers.rs".to_string(), 2)], "{sitios:?}");
    }

    // ---- La documentación no se desincroniza (F5) ----

    const DOC: &str = include_str!("../../docs/import-formats.md");

    /// Cada tipo que `detect` sabe avisar aparece en «Lo que se detecta y no se importa»,
    /// con su etiqueta literal: añadir un tipo y olvidar la doc rompe este test.
    #[test]
    fn la_doc_nombra_cada_tipo_no_soportado_y_cada_desconocido() {
        for k in UnsupportedKind::ALL {
            assert!(DOC.contains(k.label()), "la doc no nombra «{}»", k.label());
        }
        for k in UnknownKind::ALL {
            assert!(DOC.contains(k.label()), "la doc no nombra «{}»", k.label());
        }
    }

    /// La tabla de formatos importables de la doc sale del registro: cada importador con
    /// su nombre y sus extensiones.
    #[test]
    fn la_doc_tiene_la_tabla_de_formatos_del_registro() {
        for fila in REGISTRY.rows() {
            assert!(DOC.contains(fila.name), "la doc no nombra el importador «{}»", fila.name);
            for e in fila.extensions {
                assert!(DOC.contains(&format!("`.{e}`")), "la doc no lista la extensión .{e}");
            }
        }
        assert!(DOC.contains("## Cómo añadir un formato"));
        assert!(DOC.contains("## Lo que se detecta y no se importa"));
    }

    /// Regenera las tablas de la doc: `cargo test -p formats imprime_las_tablas -- --ignored
    /// --nocapture` y se pega la salida en «Lo que se detecta y no se importa».
    #[test]
    #[ignore = "genera texto para la documentación"]
    fn imprime_las_tablas_de_la_doc() {
        println!(
            "| Tipo detectado | Por qué no se importa | Qué hacer |
| --- | --- | --- |"
        );
        for k in UnsupportedKind::ALL {
            let u = Unsupported::new(*k, None);
            println!("| {} | {} | {} |", k.label(), u.reason, u.suggestion);
        }
        for k in UnknownKind::ALL {
            let u = Unknown::new(*k, None);
            println!("| {} | {} | {} |", k.label(), u.reason, u.suggestion);
        }
        println!(
            "
| Importador | Alcance | Extensiones |
| --- | --- | --- |"
        );
        for f in REGISTRY.rows() {
            let ext: Vec<String> = f.extensions.iter().map(|e| format!("`.{e}`")).collect();
            println!("| {} | {:?} | {} |", f.name, f.scope, ext.join(", "));
        }
    }

    /// El PNG sale de píxeles: es el único que pide localizar los vértices que bloquean el
    /// plegado (los demás formatos traen su geometría exacta).
    #[test]
    fn el_png_pide_localizar_los_vertices_que_bloquean_y_los_demas_no() {
        let lado = 100usize;
        let mut rgba = vec![255u8; lado * lado * 4];
        let mut set = |x: usize, y: usize, c: [u8; 3]| {
            let i = (y * lado + x) * 4;
            rgba[i..i + 3].copy_from_slice(&c);
        };
        for t in 10..=90 {
            for (x, y) in [(t, 10), (t, 90), (10, t), (90, t)] {
                set(x, y, [20, 20, 20]);
            }
        }
        for x in [30usize, 50, 70] {
            for y in 10..=90 {
                set(x, y, [217, 64, 51]);
            }
        }
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, lado as u32, lado as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().expect("cabecera").write_image_data(&rgba).expect("datos");
        }
        let Ok(ImportOutcome::Pattern(p)) = importar(&png_bytes) else { panic!("el PNG importa") };
        assert!(p.locate_blocking);
        let Ok(ImportOutcome::Pattern(p)) = importar(CP_CUADRADO.as_bytes()) else {
            panic!(".cp importa")
        };
        assert!(!p.locate_blocking);
    }
}
