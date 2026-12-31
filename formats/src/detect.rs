//! Detección de formato por CONTENIDO (puro: sin Bevy, sin E/S, sin hilos; compila
//! en `wasm32-unknown-unknown`, es determinista y NUNCA entra en pánico).
//!
//! # Orden de decisión de [`detect`]
//!
//! 0. Vacío o solo blancos (tolera BOM UTF-8) → `Unknown(Empty)`.
//! 1. Firmas binarias, la primera que coincide gana: PDF y PNG (soportados),
//!    JPEG, GIF, WebP, BMP (con cabecera DIB válida), TIFF, HEIF/AVIF, EPS
//!    binario, ZIP (refinado OOXML por la primera entrada), gzip, UTF-16.
//! 2. UTF-8 (BOM tolerado, ver [`text_payload`]); si no lo es →
//!    `Unknown(Binary)` con los 4 primeros bytes, refinado por extensión.
//! 3. Texto, sobre el contenido sin blancos iniciales: `%!PS` → PostScript;
//!    `<` → raíz XML (escáner propio de ≤ 64 KiB: svg → SVG; `java` → `.opx` o
//!    XML de serialización Java; html; otra → XML no SVG); `{`/`[` → JSON
//!    (clave FOLD de primer nivel → FOLD; `version` + `document` → proyecto
//!    `.origami`; otro → JSON no FOLD; roto → JSON inválido con línea y
//!    columna); DXF (`0`/`SECTION`, ANTES que `.cp`); regla `.cp` (≥ [`R_CP`]
//!    de las primeras 1000 líneas no vacías son 5 números con el primero 0..=9);
//!    el resto → `Unknown(Text)`.
//!
//! # La extensión
//!
//! El CONTENIDO manda (I2): la extensión solo REFINA resultados genéricos
//! (contenedor, binario desconocido, XML/JSON sin forma, texto desconocido):
//! delata un nativo sin especificación pública (`.opx`, `.ori`, `.orh`, `.bps`,
//! `.tmd5`) o denuncia «se llama .cp pero su contenido no lo es». Nunca
//! contradice una firma o una forma positiva.
//!
//! # `.opx` y la licencia
//!
//! ORIPA es GPL-3.0: aquí no hay código ni estructuras suyas. El `.opx` se
//! reconoce por rasgos GENÉRICOS (raíz `<java>` de la serialización del JDK y
//! la extensión) y no se parsea su contenido.

/// Los cinco formatos que el editor sabe importar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FormatKind {
    Fold,
    Cp,
    Svg,
    Png,
    Pdf,
}

/// Tipos reconocidos que NO se importan (y vetos de contenido de un formato soportado).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UnsupportedKind {
    OripaOpx,
    OrieditaOri,
    OrihimeOrh,
    BoxPleatingBps,
    TreeMaker,
    Jpeg,
    Gif,
    Webp,
    Bmp,
    Tiff,
    HeifAvif,
    PostScript,
    Dxf,
    OfficeDocument,
    Html,
    Zip,
    Gzip,
    Utf16Text,
    XmlOther,
    JsonNotFold,
    JsonInvalid,
    OrigamiProject,
    FoldedForm,
    Folded3d,
    SvgImageOnly,
    /// SVG que es una imagen VECTORIZADA (potrace, «calcar mapa de bits»): rellenos con
    /// curvas, sin las rectas de los pliegues.
    SvgTracedImage,
    PdfWithoutVectors,
    PngWithoutGrid,
    /// Malla 3D en OBJ (texto con líneas `v`/`f`).
    ObjModel,
    /// Malla 3D en STL, ASCII o binario.
    StlModel,
    /// Malla 3D en PLY.
    PlyModel,
    /// Escena 3D glTF (JSON) o GLB (binario).
    GltfModel,
    /// Diagrama de PASOS de plegado (viñetas), no un patrón de pliegues. Sin regla
    /// de detección propia: la heurística depende de PDFs reales (F4); hoy solo se
    /// alcanza por [`unsupported_from_steps`].
    StepsDiagram,
}

/// Entradas que no se reconocen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UnknownKind {
    Text,
    Binary,
    Empty,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Unsupported {
    pub kind: UnsupportedKind,
    pub reason: String,
    pub suggestion: String,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Unknown {
    pub kind: UnknownKind,
    pub reason: String,
    pub suggestion: String,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Detected {
    Supported(FormatKind),
    Unsupported(Unsupported),
    Unknown(Unknown),
}

/// Lista de los tipos no soportados (un test comprueba que cubre el enum).
const UNSUPPORTED_ALL: &[UnsupportedKind] = &[
    UnsupportedKind::OripaOpx,
    UnsupportedKind::OrieditaOri,
    UnsupportedKind::OrihimeOrh,
    UnsupportedKind::BoxPleatingBps,
    UnsupportedKind::TreeMaker,
    UnsupportedKind::Jpeg,
    UnsupportedKind::Gif,
    UnsupportedKind::Webp,
    UnsupportedKind::Bmp,
    UnsupportedKind::Tiff,
    UnsupportedKind::HeifAvif,
    UnsupportedKind::PostScript,
    UnsupportedKind::Dxf,
    UnsupportedKind::OfficeDocument,
    UnsupportedKind::Html,
    UnsupportedKind::Zip,
    UnsupportedKind::Gzip,
    UnsupportedKind::Utf16Text,
    UnsupportedKind::XmlOther,
    UnsupportedKind::JsonNotFold,
    UnsupportedKind::JsonInvalid,
    UnsupportedKind::OrigamiProject,
    UnsupportedKind::FoldedForm,
    UnsupportedKind::Folded3d,
    UnsupportedKind::SvgImageOnly,
    UnsupportedKind::PdfWithoutVectors,
    UnsupportedKind::PngWithoutGrid,
    UnsupportedKind::ObjModel,
    UnsupportedKind::StlModel,
    UnsupportedKind::PlyModel,
    UnsupportedKind::GltfModel,
    UnsupportedKind::StepsDiagram,
    UnsupportedKind::SvgTracedImage,
];

impl UnsupportedKind {
    pub const ALL: &'static [UnsupportedKind] = UNSUPPORTED_ALL;

    /// Etiqueta humana, única por tipo (aparece en el modal del cliente).
    pub fn label(self) -> &'static str {
        use UnsupportedKind::*;
        match self {
            OripaOpx => "Proyecto de ORIPA (.opx)",
            OrieditaOri => "Proyecto de Oriedita (.ori)",
            OrihimeOrh => "Proyecto de Orihime (.orh)",
            BoxPleatingBps => "Proyecto de Box Pleating Studio (.bps)",
            TreeMaker => "Diseño de TreeMaker (.tmd5)",
            Jpeg => "Imagen JPG",
            Gif => "Imagen GIF",
            Webp => "Imagen WebP",
            Bmp => "Imagen BMP",
            Tiff => "Imagen TIFF",
            HeifAvif => "Imagen HEIC/AVIF",
            PostScript => "PostScript / EPS",
            Dxf => "Dibujo DXF (CAD)",
            OfficeDocument => "Documento de Office",
            Html => "Página web (HTML)",
            Zip => "Archivo ZIP",
            Gzip => "Archivo comprimido gzip",
            Utf16Text => "Texto UTF-16",
            XmlOther => "XML que no es SVG",
            JsonNotFold => "JSON que no es FOLD",
            JsonInvalid => "JSON mal formado",
            OrigamiProject => "Proyecto de este editor (.origami)",
            FoldedForm => "Modelo plegado (FOLD foldedForm)",
            Folded3d => "Modelo plegado en 3D (FOLD)",
            SvgImageOnly => "SVG que solo contiene una imagen",
            SvgTracedImage => "SVG vectorizado de una imagen",
            PdfWithoutVectors => "PDF sin dibujo vectorial",
            PngWithoutGrid => "PNG sin rejilla",
            ObjModel => "Modelo 3D (OBJ)",
            StlModel => "Modelo 3D (STL)",
            PlyModel => "Modelo 3D (PLY)",
            GltfModel => "Modelo 3D (glTF)",
            StepsDiagram => "Diagrama de pasos",
        }
    }
}

impl UnknownKind {
    pub const ALL: &'static [UnknownKind] =
        &[UnknownKind::Text, UnknownKind::Binary, UnknownKind::Empty];

    pub fn label(self) -> &'static str {
        match self {
            UnknownKind::Text => "Texto no reconocido",
            UnknownKind::Binary => "Binario no reconocido",
            UnknownKind::Empty => "Archivo vacío",
        }
    }
}

/// Por qué no se importa y qué hacer, por tipo. El `match` es EXHAUSTIVO a
/// propósito: añadir un tipo obliga a escribir su texto (I5, por compilación).
fn texts(kind: UnsupportedKind) -> (&'static str, &'static str) {
    use UnsupportedKind::*;
    match kind {
        OripaOpx => (
            "formato interno de ORIPA, sin especificación pública; leerlo exigiría ingeniería inversa de un programa GPL",
            "en ORIPA, guarda o exporta el patrón como FOLD (.fold) o CP (.cp) y abre ese archivo",
        ),
        OrieditaOri => (
            "formato interno de Oriedita, sin especificación pública",
            "en Oriedita, exporta el patrón como .cp o .fold y abre ese archivo",
        ),
        OrihimeOrh => (
            "formato interno de Orihime, sin especificación pública",
            "en Orihime, exporta el patrón como .cp o .fold y abre ese archivo",
        ),
        BoxPleatingBps => (
            "formato de proyecto de Box Pleating Studio, sin especificación pública",
            "Box Pleating Studio exporta FOLD, CP y SVG: usa cualquiera de ellos",
        ),
        TreeMaker => (
            "guarda el ÁRBOL del diseño, no un patrón de pliegues legible",
            "imprime o exporta el patrón de pliegues como PDF vectorial y abre ese PDF",
        ),
        Jpeg => (
            "la compresión con pérdida mezcla los colores de montaña y valle en los bordes y no se puede leer con exactitud",
            "exporta el patrón como PNG (sin pérdida) o, mejor, como FOLD, .cp, SVG o PDF",
        ),
        Webp => (
            "de las imágenes solo se lee con exactitud el PNG en rejilla",
            "exporta el patrón como PNG (sin pérdida) o, mejor, como FOLD, .cp, SVG o PDF",
        ),
        Gif | Bmp | Tiff | HeifAvif => (
            "de las imágenes solo se lee con exactitud el PNG en rejilla",
            "conviértela a PNG, JPG o WebP para poder reconstruir el patrón; una foto hecha en perspectiva no se puede importar",
        ),
        PostScript => (
            "no se interpreta PostScript",
            "desde Illustrator o Inkscape, guárdalo como SVG o PDF",
        ),
        Dxf => (
            "no se lee el formato DXF de los programas CAD",
            "exporta el dibujo a SVG desde tu programa CAD",
        ),
        OfficeDocument => (
            "es un documento de Word, Excel o PowerPoint, no un patrón",
            "exporta el patrón como PDF o SVG y abre ese archivo",
        ),
        Html => (
            "es una página web, no el archivo del patrón",
            "descarga el archivo del patrón (FOLD, .cp, SVG o PDF) y ábrelo",
        ),
        Zip | Gzip => (
            "es un archivo comprimido, no un patrón",
            "descomprímelo y abre el patrón que contiene",
        ),
        Utf16Text => (
            "solo se lee texto UTF-8",
            "guárdalo como UTF-8 (en el Bloc de notas: Guardar como, codificación UTF-8)",
        ),
        XmlOther => (
            "es XML, pero su raíz no es <svg>",
            "si viene de un programa de origami, expórtalo como FOLD, .cp o SVG",
        ),
        JsonNotFold => (
            "es JSON, pero no trae ninguna clave FOLD (vertices_coords, edges_vertices…)",
            "exporta como FOLD desde el programa de origen",
        ),
        JsonInvalid => (
            "el JSON está mal formado",
            "el archivo está truncado o editado a mano: vuelve a exportarlo",
        ),
        OrigamiProject => (
            "es un proyecto de este editor, no un patrón para importar",
            "ábrelo con Archivo, Abrir proyecto",
        ),
        FoldedForm => (
            "solo trae el modelo PLEGADO (foldedForm), no el patrón de pliegues",
            "vuelve a exportar desde el programa de origen eligiendo el patrón de pliegues (crease pattern)",
        ),
        Folded3d => (
            "los vértices se alejan de su plano: parece un modelo plegado en 3D, no un patrón",
            "exporta el patrón PLANO (crease pattern), no la forma plegada",
        ),
        SvgImageOnly => (
            "no hay trazos que leer, solo píxeles incrustados",
            "si es un patrón en rejilla, expórtalo como PNG; si no, vectorízalo (Inkscape: Trazar mapa de bits) y revisa los colores",
        ),
        SvgTracedImage => (
            "es una imagen vectorizada (rellenos con curvas, como los de potrace): sus pliegues son huecos entre rellenos y no líneas",
            "importa la imagen original (PNG) o, mejor, un FOLD o .cp del patrón",
        ),
        PdfWithoutVectors => (
            "el PDF no contiene dibujo vectorial (es una imagen escaneada o incrustada)",
            "busca el PDF vectorial del autor o un PNG en rejilla",
        ),
        PngWithoutGrid => (
            "no se detectó una rejilla regular de pliegues en la imagen",
            "usa FOLD, .cp, SVG o PDF vectorial: un patrón a 22,5° o de árbol no se lee de una imagen",
        ),
        ObjModel | StlModel | PlyModel | GltfModel => (
            "es un modelo 3D (una malla de triángulos), no un patrón de pliegues",
            "es un modelo 3D, no un patrón de pliegues: importa el patrón en FOLD, .cp, SVG o PDF",
        ),
        StepsDiagram => (
            "parece un diagrama de pasos (viñetas de plegado), no un patrón de pliegues",
            "busca el patrón de pliegues (crease pattern) del mismo diseño y ábrelo en FOLD, .cp, SVG o PDF",
        ),
    }
}

fn unknown_texts(kind: UnknownKind) -> (&'static str, &'static str) {
    match kind {
        UnknownKind::Text => (
            "no es FOLD, ni SVG, ni .cp (ninguna mayoría de líneas con 5 números)",
            "si sabes que es un .cp, ábrelo con Archivo, Importar patrón y pulsa «Abrir igualmente como .cp» en el aviso; si no, exporta desde el programa de origen",
        ),
        UnknownKind::Binary => (
            "no coincide con ninguna firma conocida",
            "exporta el patrón como FOLD, .cp, SVG, PNG o PDF",
        ),
        UnknownKind::Empty => (
            "el archivo no tiene contenido útil",
            "comprueba que la descarga o el guardado terminó",
        ),
    }
}

impl Unsupported {
    pub(crate) fn new(kind: UnsupportedKind, detail: Option<String>) -> Self {
        let (reason, suggestion) = texts(kind);
        let reason = match detail {
            Some(d) => format!("{reason} ({d})"),
            None => reason.to_string(),
        };
        Unsupported { kind, reason, suggestion: suggestion.to_string() }
    }
}

impl Unknown {
    pub(crate) fn new(kind: UnknownKind, detail: Option<String>) -> Self {
        let (reason, suggestion) = unknown_texts(kind);
        let reason = match detail {
            Some(d) => format!("{reason} ({d})"),
            None => reason.to_string(),
        };
        Unknown { kind, reason, suggestion: suggestion.to_string() }
    }
}

/// Extensiones de los cinco formatos que se importan (filtro «Patrones»).
pub const PATTERN_EXTENSIONS: [&str; 5] = ["fold", "cp", "svg", "png", "pdf"];

/// Extensiones que `detect` sabe reconocer además de las anteriores (para el
/// atributo `accept` del navegador y el filtro «Todos los archivos»).
pub const DETECTABLE_EXTENSIONS: &[&str] = &[
    "opx", "ori", "orh", "bps", "tmd5", "tmd", "eps", "ps", "dxf", "jpg", "jpeg", "gif", "webp",
    "bmp", "tif", "tiff", "heic", "avif", "zip", "gz", "json", "xml", "html", "htm", "txt", "obj",
    "stl", "ply", "gltf", "glb",
];

/// Extensión en minúsculas tras el último punto del NOMBRE (se admiten rutas
/// con `/` o `\`; un punto en un directorio no cuenta).
pub(crate) fn ext_of(name: &str) -> Option<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let (_, ext) = base.rsplit_once('.')?;
    if ext.is_empty() {
        None
    } else {
        Some(ext.to_lowercase())
    }
}

const BOM_UTF8: [u8; 3] = [0xEF, 0xBB, 0xBF];

/// El texto UTF-8 SIN BOM que los parsers recibirán; `None` si no es UTF-8.
pub fn text_payload(bytes: &[u8]) -> Option<&str> {
    let sin_bom = bytes.strip_prefix(&BOM_UTF8[..]).unwrap_or(bytes);
    std::str::from_utf8(sin_bom).ok()
}

/// ¿`pat` está en `bytes` a partir de `off`? (sin indexar: nunca entra en pánico)
fn at(bytes: &[u8], off: usize, pat: &[u8]) -> bool {
    off.checked_add(pat.len()).and_then(|end| bytes.get(off..end)).is_some_and(|s| s == pat)
}

fn is_blank(bytes: &[u8]) -> bool {
    let sin_bom = bytes.strip_prefix(&BOM_UTF8[..]).unwrap_or(bytes);
    sin_bom.iter().all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 0x0B | 0x0C))
}

/// Tipo nativo (sin especificación pública) que una extensión delata.
fn native_by_ext(ext: &str) -> Option<UnsupportedKind> {
    Some(match ext {
        "opx" => UnsupportedKind::OripaOpx,
        "ori" => UnsupportedKind::OrieditaOri,
        "orh" => UnsupportedKind::OrihimeOrh,
        "bps" => UnsupportedKind::BoxPleatingBps,
        "tmd5" | "tmd" => UnsupportedKind::TreeMaker,
        "eps" | "ps" => UnsupportedKind::PostScript,
        "dxf" => UnsupportedKind::Dxf,
        _ => None?,
    })
}

fn join(partes: Vec<String>) -> Option<String> {
    if partes.is_empty() {
        None
    } else {
        Some(partes.join("; "))
    }
}

/// Resultado GENÉRICO (contenedor, binario, XML/JSON/texto sin forma): aquí y
/// SOLO aquí la extensión refina (I2). Un nativo la delata; una extensión de
/// formato soportado se denuncia («se llama .cp pero…»).
fn refine_generic(base: UnsupportedKind, ext: Option<&str>, mut detalles: Vec<String>) -> Detected {
    if let Some(e) = ext {
        if let Some(native) = native_by_ext(e) {
            detalles.push(format!("por la extensión .{e}"));
            return Detected::Unsupported(Unsupported::new(native, join(detalles)));
        }
        if PATTERN_EXTENSIONS.contains(&e) {
            detalles.push(format!("se llama .{e} pero su contenido no lo es"));
        }
    }
    Detected::Unsupported(Unsupported::new(base, join(detalles)))
}

fn hex4(bytes: &[u8]) -> String {
    bytes.iter().take(4).map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}

fn unsupported(kind: UnsupportedKind) -> Option<Detected> {
    Some(Detected::Unsupported(Unsupported::new(kind, None)))
}

/// Paso 1: firmas binarias. La primera que coincide gana.
fn by_signature(bytes: &[u8], ext: Option<&str>) -> Option<Detected> {
    use UnsupportedKind::*;
    if at(bytes, 0, b"%PDF") {
        return Some(Detected::Supported(FormatKind::Pdf));
    }
    if at(bytes, 0, &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some(Detected::Supported(FormatKind::Png));
    }
    if at(bytes, 0, &[0xFF, 0xD8, 0xFF]) {
        return unsupported(Jpeg);
    }
    if at(bytes, 0, b"GIF87a") || at(bytes, 0, b"GIF89a") {
        return unsupported(Gif);
    }
    if at(bytes, 0, b"RIFF") && at(bytes, 8, b"WEBP") {
        return unsupported(Webp);
    }
    if at(bytes, 0, b"BM") {
        // La cabecera DIB evita confundir con texto que empiece por «BM».
        let dib =
            bytes.get(14..18).and_then(|s| <[u8; 4]>::try_from(s).ok()).map(u32::from_le_bytes);
        if matches!(dib, Some(12 | 40 | 52 | 56 | 64 | 108 | 124)) {
            return unsupported(Bmp);
        }
    }
    if at(bytes, 0, &[0x49, 0x49, 0x2A, 0x00]) || at(bytes, 0, &[0x4D, 0x4D, 0x00, 0x2A]) {
        return unsupported(Tiff);
    }
    if at(bytes, 4, b"ftyp") {
        let marca = bytes.get(8..12);
        let es_heif = [b"heic", b"heix", b"hevc", b"mif1", b"msf1", b"avif"]
            .iter()
            .any(|m| marca == Some(&m[..]));
        if es_heif {
            return unsupported(HeifAvif);
        }
    }
    if at(bytes, 0, &[0xC5, 0xD0, 0xD3, 0xC6]) {
        return unsupported(PostScript);
    }
    if at(bytes, 0, &[0x50, 0x4B, 0x03, 0x04]) || at(bytes, 0, &[0x50, 0x4B, 0x05, 0x06]) {
        return Some(zip_kind(bytes, ext));
    }
    if at(bytes, 0, &[0x1F, 0x8B]) {
        return Some(refine_generic(Gzip, ext, Vec::new()));
    }
    if at(bytes, 0, &[0xFF, 0xFE]) || at(bytes, 0, &[0xFE, 0xFF]) {
        return unsupported(Utf16Text);
    }
    // Modelos 3D con firma: PLY (`ply` + salto + `format `), GLB (`glTF`) y STL
    // binario (80 bytes de cabecera + nº de triángulos coherente con el tamaño).
    let ply_en = if at(bytes, 0, b"ply\r\n") {
        Some(5)
    } else if at(bytes, 0, b"ply\n") {
        Some(4)
    } else {
        None
    };
    if ply_en.is_some_and(|off| at(bytes, off, b"format ")) {
        return unsupported(PlyModel);
    }
    if at(bytes, 0, b"glTF") {
        return unsupported(GltfModel);
    }
    if is_binary_stl(bytes) {
        return unsupported(StlModel);
    }
    None
}

/// STL binario: 80 bytes de cabecera, un u32 LE con el nº de triángulos `n ≥ 1` y
/// exactamente `50·n` bytes de triángulos. La igualdad EXACTA de longitud hace
/// despreciable el falso positivo: un texto imprimible daría un `n` de cientos de
/// millones (sus bytes ≥ 0x09), es decir, un tamaño de decenas de GB.
fn is_binary_stl(bytes: &[u8]) -> bool {
    let n = bytes
        .get(80..84)
        .and_then(|s| <[u8; 4]>::try_from(s).ok())
        .map(u32::from_le_bytes)
        .and_then(|n| usize::try_from(n).ok());
    n.filter(|&n| n >= 1)
        .and_then(|n| n.checked_mul(50))
        .and_then(|t| t.checked_add(84))
        .is_some_and(|total| total == bytes.len())
}

/// ZIP: la primera entrada distingue un documento de Office de un zip cualquiera.
fn zip_kind(bytes: &[u8], ext: Option<&str>) -> Detected {
    let nombre = bytes
        .get(26..28)
        .and_then(|s| <[u8; 2]>::try_from(s).ok())
        .map(u16::from_le_bytes)
        .and_then(|len| bytes.get(30..30usize.checked_add(usize::from(len))?))
        .and_then(|n| std::str::from_utf8(n).ok());
    let mut detalles = Vec::new();
    if let Some(n) = nombre {
        let office =
            n == "[Content_Types].xml" || ["word/", "xl/", "ppt/"].iter().any(|p| n.starts_with(p));
        if office {
            return Detected::Unsupported(Unsupported::new(UnsupportedKind::OfficeDocument, None));
        }
        detalles.push(format!("primera entrada: {n}"));
    }
    refine_generic(UnsupportedKind::Zip, ext, detalles)
}

/// Ventana en la que se busca la raíz XML (los prólogos reales caben de sobra).
const XML_WINDOW: usize = 64 * 1024;
/// Líneas no vacías que se examinan para la regla `.cp` (coste acotado).
const CP_MAX_LINES: usize = 1000;
/// Fracción mínima de líneas válidas para decidir que es `.cp`. Medida en F1.9.
pub(crate) const R_CP: f64 = 0.5;

fn find(b: &[u8], from: usize, pat: &[u8]) -> Option<usize> {
    b.get(from..)?.windows(pat.len()).position(|w| w == pat).map(|p| p + from)
}

/// Salta una declaración `<!…>` (DOCTYPE) respetando comillas y el subconjunto
/// interno entre corchetes. Devuelve el índice posterior al `>` de cierre.
fn skip_decl(b: &[u8], mut i: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut comilla: Option<u8> = None;
    loop {
        let c = *b.get(i)?;
        i += 1;
        if let Some(q) = comilla {
            if c == q {
                comilla = None;
            }
            continue;
        }
        match c {
            b'"' | b'\'' => comilla = Some(c),
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            b'>' if depth == 0 => return Some(i),
            _ => {}
        }
    }
}

/// Nombre local (sin prefijo `ns:`, en minúsculas) de la primera etiqueta de
/// apertura, saltando prólogo, comentarios y DOCTYPE. `None` si no hay raíz en
/// los primeros 64 KiB.
fn xml_root(text: &str) -> Option<String> {
    let b = text.as_bytes();
    let b = b.get(..b.len().min(XML_WINDOW))?;
    let mut i = 0usize;
    loop {
        while b.get(i).is_some_and(u8::is_ascii_whitespace) {
            i += 1;
        }
        if *b.get(i)? != b'<' {
            return None;
        }
        if at(b, i, b"<?") {
            i = find(b, i + 2, b"?>")? + 2;
        } else if at(b, i, b"<!--") {
            i = find(b, i + 4, b"-->")? + 3;
        } else if at(b, i, b"<!") {
            i = skip_decl(b, i + 2)?;
        } else {
            let start = i + 1;
            let mut j = start;
            while b.get(j).is_some_and(|c| !c.is_ascii_whitespace() && !matches!(c, b'>' | b'/')) {
                j += 1;
            }
            let name = std::str::from_utf8(b.get(start..j)?).ok()?;
            let local = name.rsplit(':').next().unwrap_or(name);
            if local.is_empty() {
                return None;
            }
            return Some(local.to_lowercase());
        }
    }
}

fn classify_xml(text: &str, ext: Option<&str>) -> Detected {
    match xml_root(text).as_deref() {
        None => unknown_text(ext),
        Some("svg") => Detected::Supported(FormatKind::Svg),
        Some("html") => Detected::Unsupported(Unsupported::new(UnsupportedKind::Html, None)),
        Some("java") => {
            // Rasgos GENÉRICOS (raíz de la serialización del JDK + extensión):
            // no se lee ni se reproduce nada de ORIPA (GPL).
            let cabecera = text.as_bytes();
            let cabecera = cabecera.get(..cabecera.len().min(4096)).unwrap_or(cabecera);
            let rastro = String::from_utf8_lossy(cabecera).to_lowercase().contains("oripa");
            if rastro && ext != Some("opx") {
                return Detected::Unsupported(Unsupported::new(
                    UnsupportedKind::OripaOpx,
                    Some("la palabra «oripa» aparece en el prólogo".to_string()),
                ));
            }
            refine_generic(
                UnsupportedKind::XmlOther,
                ext,
                vec!["raíz <java>: serialización Java (XMLEncoder) del JDK".to_string()],
            )
        }
        Some(otra) => {
            refine_generic(UnsupportedKind::XmlOther, ext, vec![format!("raíz <{otra}>")])
        }
    }
}

/// Claves de primer nivel de un FOLD (prefijos de la especificación 1.2).
fn is_fold_key(k: &str) -> bool {
    ["file_", "frame_", "vertices_", "edges_", "faces_"].iter().any(|p| k.starts_with(p))
        || k == "faceOrders"
        || k == "edgeOrders"
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(u8::is_ascii_whitespace) {
        i += 1;
    }
    i
}

/// `b[i]` es la comilla de apertura; devuelve el índice posterior a la de cierre.
fn skip_string(b: &[u8], mut i: usize) -> Option<usize> {
    i += 1;
    loop {
        match *b.get(i)? {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
}

/// Salta un valor JSON (sin validarlo del todo) y devuelve el índice posterior.
fn skip_value(b: &[u8], mut i: usize) -> Option<usize> {
    match *b.get(i)? {
        b'"' => skip_string(b, i),
        b'{' | b'[' => {
            let mut depth = 0usize;
            loop {
                match *b.get(i)? {
                    b'"' => i = skip_string(b, i)?,
                    b'{' | b'[' => {
                        depth += 1;
                        i += 1;
                    }
                    b'}' | b']' => {
                        depth -= 1;
                        i += 1;
                        if depth == 0 {
                            return Some(i);
                        }
                    }
                    _ => i += 1,
                }
            }
        }
        _ => {
            while b
                .get(i)
                .is_some_and(|c| !matches!(c, b',' | b'}' | b']') && !c.is_ascii_whitespace())
            {
                i += 1;
            }
            Some(i)
        }
    }
}

/// Camino RÁPIDO (F1-9): recorre las claves de primer nivel a mano y sale en
/// cuanto una es clave FOLD y su valor está completo. Un FOLD empieza por
/// `file_spec`/`file_creator`, así que casi siempre es O(1). Cualquier
/// irregularidad (valor truncado, JSON roto) devuelve `false` y decide después
/// el camino completo, que sí informa de línea y columna.
fn has_fold_key_fast(text: &str) -> bool {
    let b = text.as_bytes();
    let scan = || -> Option<bool> {
        let mut i = skip_ws(b, 0);
        if *b.get(i)? != b'{' {
            return None;
        }
        i += 1;
        loop {
            i = skip_ws(b, i);
            match *b.get(i)? {
                b'}' => return Some(false),
                b'"' => {}
                _ => return None,
            }
            let fin = skip_string(b, i)?;
            let clave = std::str::from_utf8(b.get(i + 1..fin - 1)?).ok()?;
            i = skip_ws(b, fin);
            if *b.get(i)? != b':' {
                return None;
            }
            i = skip_value(b, skip_ws(b, i + 1))?;
            if is_fold_key(clave) {
                return Some(true);
            }
            i = skip_ws(b, i);
            match *b.get(i)? {
                b',' => i += 1,
                b'}' => return Some(false),
                _ => return None,
            }
        }
    };
    scan().unwrap_or(false)
}

fn classify_json(text: &str, ext: Option<&str>) -> Detected {
    use serde::de::IgnoredAny;
    use std::collections::BTreeMap;
    if has_fold_key_fast(text) {
        return Detected::Supported(FormatKind::Fold);
    }
    // Una pasada que solo asigna las CLAVES de primer nivel (sin árbol).
    match serde_json::from_str::<BTreeMap<String, IgnoredAny>>(text) {
        Ok(claves) => {
            if claves.keys().any(|k| is_fold_key(k)) {
                Detected::Supported(FormatKind::Fold)
            } else if claves.contains_key("asset")
                && ["scenes", "nodes", "meshes", "buffers", "accessors"]
                    .iter()
                    .any(|k| claves.contains_key(*k))
            {
                Detected::Unsupported(Unsupported::new(UnsupportedKind::GltfModel, None))
            } else if claves.contains_key("version") && claves.contains_key("document") {
                Detected::Unsupported(Unsupported::new(UnsupportedKind::OrigamiProject, None))
            } else {
                refine_generic(UnsupportedKind::JsonNotFold, ext, Vec::new())
            }
        }
        Err(e) => {
            if text.starts_with('[') && serde_json::from_str::<IgnoredAny>(text).is_ok() {
                return refine_generic(UnsupportedKind::JsonNotFold, ext, Vec::new());
            }
            refine_generic(
                UnsupportedKind::JsonInvalid,
                ext,
                vec![format!("línea {}, columna {}", e.line(), e.column())],
            )
        }
    }
}

fn is_dxf(text: &str) -> bool {
    let mut lineas = text.lines().map(str::trim).filter(|l| !l.is_empty());
    lineas.next() == Some("0") && lineas.next().is_some_and(|l| l.eq_ignore_ascii_case("SECTION"))
}

fn is_comment(l: &str) -> bool {
    l.starts_with('#') || l.starts_with("//") || l.starts_with(';')
}

/// Línea `.cp` válida: exactamente 5 números finitos, el primero un entero 0..=9.
fn is_cp_line(l: &str) -> bool {
    let mut n = 0usize;
    for (i, tok) in l.split_whitespace().enumerate() {
        match tok.parse::<f64>() {
            Ok(v) if v.is_finite() => {
                if i == 0 && !(v.fract() == 0.0 && (0.0..=9.0).contains(&v)) {
                    return false;
                }
            }
            _ => return false,
        }
        n = i + 1;
    }
    n == 5
}

/// Cuenta (válidas V, totales T) sobre las primeras `CP_MAX_LINES` líneas no
/// vacías, sin contar los comentarios en T.
pub(crate) fn cp_lines(text: &str) -> (usize, usize) {
    let (mut v, mut t) = (0usize, 0usize);
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty()).take(CP_MAX_LINES) {
        if is_comment(l) {
            continue;
        }
        t += 1;
        if is_cp_line(l) {
            v += 1;
        }
    }
    (v, t)
}

fn is_cp(text: &str) -> bool {
    let (v, t) = cp_lines(text);
    v >= 1 && (v as f64) / (t as f64) >= R_CP
}

/// Líneas que se examinan para reconocer un OBJ (coste acotado).
const OBJ_MAX_LINES: usize = 200;

fn is_number(tok: &str) -> bool {
    tok.parse::<f64>().is_ok_and(f64::is_finite)
}

/// Índice de cara de OBJ: `7`, `7/1`, `7//2`, `7/1/2` o negativo.
fn is_face_index(tok: &str) -> bool {
    let primero = tok.split('/').next().unwrap_or("");
    let digitos = primero.strip_prefix('-').unwrap_or(primero);
    !digitos.is_empty() && digitos.bytes().all(|b| b.is_ascii_digit())
}

/// ¿Es el texto de un OBJ? Hacen falta ≥ 3 vértices (`v x y z`) y ≥ 1 cara
/// (`f a b c`), y que ≤ 20 % de las líneas examinadas no sean directivas de OBJ: así ni
/// una prosa con «v» y «f» ni un `.cp` (primer token numérico) lo parecen.
fn is_obj(text: &str) -> bool {
    let (mut v, mut f, mut otras, mut total) = (0usize, 0usize, 0usize, 0usize);
    for l in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .take(OBJ_MAX_LINES)
    {
        total += 1;
        let mut toks = l.split_whitespace();
        let clave = toks.next().unwrap_or("");
        let resto: Vec<&str> = toks.collect();
        match clave {
            "v" if resto.len() >= 3 && resto.iter().take(3).all(|t| is_number(t)) => v += 1,
            "f" if resto.len() >= 3 && resto.iter().all(|t| is_face_index(t)) => f += 1,
            "vn" | "vt" | "vp" | "o" | "g" | "s" | "l" | "p" | "usemtl" | "mtllib" => otras += 1,
            _ => {}
        }
    }
    let conocidas = v + f + otras;
    v >= 3 && f >= 1 && (total - conocidas) * 5 <= total
}

/// STL ASCII: `solid` y, en la cabecera, `facet` (o un `endsolid`).
fn is_ascii_stl(text: &str) -> bool {
    if !text.starts_with("solid") {
        return false;
    }
    let b = text.as_bytes();
    let cabeza = b.get(..b.len().min(4096)).unwrap_or(b);
    find(cabeza, 0, b"facet").is_some() || find(cabeza, 0, b"endsolid").is_some()
}

/// Los modelos 3D en TEXTO (OBJ y STL ASCII). PLY y glTF/GLB, que tienen firma, van en
/// los pasos anteriores.
fn model_text_kind(t: &str) -> Option<UnsupportedKind> {
    if is_ascii_stl(t) {
        Some(UnsupportedKind::StlModel)
    } else if is_obj(t) {
        Some(UnsupportedKind::ObjModel)
    } else {
        None
    }
}

/// Paso 3: forma del texto. Orden fijo: PostScript, XML, JSON, DXF, `.cp`.
fn classify_text(text: &str, ext: Option<&str>) -> Detected {
    let t = text.trim_start();
    if t.starts_with("%!PS") {
        let epsf = t.lines().next().is_some_and(|l| l.contains("EPSF"));
        let detalle = epsf.then(|| "EPS".to_string());
        return Detected::Unsupported(Unsupported::new(UnsupportedKind::PostScript, detalle));
    }
    if t.starts_with('<') {
        return classify_xml(t, ext);
    }
    if t.starts_with('{') || t.starts_with('[') {
        return classify_json(t, ext);
    }
    if is_dxf(t) {
        return Detected::Unsupported(Unsupported::new(UnsupportedKind::Dxf, None));
    }
    if is_cp(t) {
        return Detected::Supported(FormatKind::Cp);
    }
    if let Some(kind) = model_text_kind(t) {
        return Detected::Unsupported(Unsupported::new(kind, None));
    }
    unknown_text(ext)
}

/// `Unknown(Text)` refinado por extensión (nativos, o «se llama .cp pero…»).
fn unknown_text(ext: Option<&str>) -> Detected {
    if let Some(e) = ext {
        if let Some(native) = native_by_ext(e) {
            return Detected::Unsupported(Unsupported::new(
                native,
                Some(format!("por la extensión .{e}")),
            ));
        }
        if PATTERN_EXTENSIONS.contains(&e) {
            return Detected::Unknown(Unknown::new(
                UnknownKind::Text,
                Some(format!("se llama .{e} pero su contenido no lo es")),
            ));
        }
    }
    Detected::Unknown(Unknown::new(UnknownKind::Text, None))
}

/// Clasifica `bytes` por su CONTENIDO. `name_hint` es el nombre del archivo
/// (o `None` si se pegó texto): la extensión solo refina resultados genéricos.
pub fn detect(bytes: &[u8], name_hint: Option<&str>) -> Detected {
    let ext = name_hint.and_then(ext_of);
    let ext = ext.as_deref();
    if is_blank(bytes) {
        return Detected::Unknown(Unknown::new(UnknownKind::Empty, None));
    }
    if let Some(d) = by_signature(bytes, ext) {
        return d;
    }
    match text_payload(bytes) {
        Some(text) => classify_text(text, ext),
        None => {
            let hex = format!("primeros bytes: {}", hex4(bytes));
            if let Some(native) = ext.and_then(native_by_ext) {
                let detalles = vec![hex, format!("por la extensión .{}", ext.unwrap_or(""))];
                return Detected::Unsupported(Unsupported::new(native, join(detalles)));
            }
            let mut detalles = vec![hex];
            if let Some(e) = ext.filter(|e| PATTERN_EXTENSIONS.contains(e)) {
                detalles.push(format!("se llama .{e} pero su contenido no lo es"));
            }
            Detected::Unknown(Unknown::new(UnknownKind::Binary, join(detalles)))
        }
    }
}

/// Veto de CONTENIDO de un FOLD como alerta tipada: `FoldedFormOnly` →
/// [`UnsupportedKind::FoldedForm`], `NonPlanar` → [`UnsupportedKind::Folded3d`]
/// (con el % del papel en el `reason`). `None` para las malformaciones (JSON
/// roto, campo ausente...): siguen siendo errores de la barra de estado.
///
/// Emparejamiento NO exhaustivo (`if let`): una variante nueva de
/// `FoldError` cae en `None` en vez de romper la compilación.
pub fn unsupported_from_fold(e: &crate::fold::FoldError) -> Option<Unsupported> {
    use crate::fold::FoldError;
    if matches!(e, FoldError::FoldedFormOnly { .. }) {
        return Some(Unsupported::new(UnsupportedKind::FoldedForm, None));
    }
    if let FoldError::NonPlanar { spread, relative } = e {
        let detalle = format!(
            "los vértices se alejan hasta {spread:.4} de su plano, el {:.1} % del tamaño del papel",
            relative * 100.0
        );
        return Some(Unsupported::new(UnsupportedKind::Folded3d, Some(detalle)));
    }
    None
}

/// Veto de contenido de un SVG: solo trae una imagen incrustada.
pub fn unsupported_from_svg(e: &crate::svg_import::SvgError) -> Option<Unsupported> {
    use crate::svg_import::SvgError;
    if let SvgError::EmbeddedImageOnly { count } = e {
        let detalle = format!("{count} imagen(es) incrustada(s)");
        return Some(Unsupported::new(UnsupportedKind::SvgImageOnly, Some(detalle)));
    }
    if matches!(e, SvgError::TracedImage) {
        return Some(Unsupported::new(UnsupportedKind::SvgTracedImage, None));
    }
    None
}

/// Veto de contenido de un PDF: sin dibujo vectorial.
pub fn unsupported_from_pdf(e: &crate::pdf_import::PdfError) -> Option<Unsupported> {
    use crate::pdf_import::PdfError;
    matches!(e, PdfError::NoVectorContent)
        .then(|| Unsupported::new(UnsupportedKind::PdfWithoutVectors, None))
}

/// Veto de contenido de un PNG: sin rejilla regular de pliegues.
pub fn unsupported_from_raster(e: &crate::raster_import::RasterError) -> Option<Unsupported> {
    use crate::raster_import::RasterError;
    matches!(e, RasterError::NoLattice)
        .then(|| Unsupported::new(UnsupportedKind::PngWithoutGrid, None))
}

/// COSTURA para el diagrama de pasos (F4): la heurística que decide «esto son
/// viñetas, no un patrón» depende de PDFs reales de pasos y NO está inventada aquí.
/// Cuando exista, el importador de PDF llamará a esta función con la evidencia medida
/// (p. ej. «6 paneles disjuntos») y la alerta saldrá por el camino de siempre. Hoy
/// nada la llama: `detect` no tiene ninguna regla segura para este tipo.
pub fn unsupported_from_steps(evidence: &str) -> Unsupported {
    Unsupported::new(UnsupportedKind::StepsDiagram, Some(evidence.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROHIBIDOS: [&str; 3] = [
        "formato no soportado",
        "archivo no reconocible",
        "el archivo no es texto ni un png reconocible",
    ];

    fn comprobar(label: &str, reason: &str, suggestion: &str, vistos: &mut Vec<String>) {
        assert!(!label.trim().is_empty(), "label vacío");
        assert!(!reason.trim().is_empty(), "reason vacío en {label}");
        assert!(!suggestion.trim().is_empty(), "suggestion vacío en {label}");
        for p in PROHIBIDOS {
            for t in [reason, suggestion, label] {
                assert_ne!(
                    t.trim().to_lowercase().trim_end_matches('.'),
                    p,
                    "texto prohibido en {label}"
                );
            }
        }
        assert!(!vistos.iter().any(|v| v == label), "label repetido: {label}");
        vistos.push(label.to_string());
    }

    /// Índice por `match` exhaustivo: si se añade una variante, no compila hasta incluirla.
    fn indice(k: UnsupportedKind) -> usize {
        use UnsupportedKind::*;
        match k {
            OripaOpx => 0,
            OrieditaOri => 1,
            OrihimeOrh => 2,
            BoxPleatingBps => 3,
            TreeMaker => 4,
            Jpeg => 5,
            Gif => 6,
            Webp => 7,
            Bmp => 8,
            Tiff => 9,
            HeifAvif => 10,
            PostScript => 11,
            Dxf => 12,
            OfficeDocument => 13,
            Html => 14,
            Zip => 15,
            Gzip => 16,
            Utf16Text => 17,
            XmlOther => 18,
            JsonNotFold => 19,
            JsonInvalid => 20,
            OrigamiProject => 21,
            FoldedForm => 22,
            Folded3d => 23,
            SvgImageOnly => 24,
            SvgTracedImage => 32,
            PdfWithoutVectors => 25,
            PngWithoutGrid => 26,
            ObjModel => 27,
            StlModel => 28,
            PlyModel => 29,
            GltfModel => 30,
            StepsDiagram => 31,
        }
    }

    // ---- infraestructura de la matriz de firmas ----

    #[derive(Debug, PartialEq)]
    enum Clase {
        S(FormatKind),
        U(UnsupportedKind),
        K(UnknownKind),
    }

    fn clase(d: &Detected) -> Clase {
        match d {
            Detected::Supported(f) => Clase::S(*f),
            Detected::Unsupported(u) => Clase::U(u.kind),
            Detected::Unknown(k) => Clase::K(k.kind),
        }
    }

    /// Una fila de la matriz = un `#[test]`, para que el fallo nombre el tipo.
    macro_rules! fila {
        ($nombre:ident, $bytes:expr, $hint:expr, $esperado:expr) => {
            #[test]
            fn $nombre() {
                let b: Vec<u8> = $bytes;
                assert_eq!(clase(&detect(&b, $hint)), $esperado);
            }
        };
    }

    fn con_relleno(firma: &[u8]) -> Vec<u8> {
        let mut v = firma.to_vec();
        v.extend_from_slice(&[0u8; 32]);
        v
    }

    fn bmp() -> Vec<u8> {
        let mut v = vec![0u8; 54];
        v[0] = b'B';
        v[1] = b'M';
        v[14] = 40; // tamaño de cabecera DIB (u32 LE)
        v
    }

    fn heif(marca: &[u8; 4]) -> Vec<u8> {
        let mut v = vec![0, 0, 0, 0x18];
        v.extend_from_slice(b"ftyp");
        v.extend_from_slice(marca);
        v.extend_from_slice(&[0u8; 16]);
        v
    }

    /// Cabecera local de ZIP (30 bytes) + nombre de la primera entrada.
    fn zip(primera: &str) -> Vec<u8> {
        let mut v = vec![0x50, 0x4B, 0x03, 0x04];
        v.extend_from_slice(&[0u8; 22]);
        v.extend_from_slice(&(primera.len() as u16).to_le_bytes());
        v.extend_from_slice(&[0, 0]);
        v.extend_from_slice(primera.as_bytes());
        v.extend_from_slice(&[0u8; 8]);
        v
    }

    // ---- F1.2: vacío, extensión y BOM ----

    fila!(vacio_es_empty, Vec::new(), None, Clase::K(UnknownKind::Empty));
    fila!(blancos_es_empty, b"   \n\t".to_vec(), None, Clase::K(UnknownKind::Empty));
    fila!(solo_bom_es_empty, vec![0xEF, 0xBB, 0xBF], None, Clase::K(UnknownKind::Empty));

    #[test]
    fn ext_of_extrae_en_minusculas_tras_el_ultimo_punto() {
        assert_eq!(ext_of("C:\\x\\a.CP"), Some("cp".to_string()));
        assert_eq!(ext_of("/tmp/x/a.fold"), Some("fold".to_string()));
        assert_eq!(ext_of("a"), None);
        assert_eq!(ext_of("a.tar.gz"), Some("gz".to_string()));
        assert_eq!(ext_of("dir.con.punto/archivo"), None);
        assert_eq!(ext_of("termina."), None);
    }

    #[test]
    fn text_payload_quita_bom_y_rechaza_no_utf8() {
        assert_eq!(text_payload(b"\xEF\xBB\xBF{\"a\":1}"), Some("{\"a\":1}"));
        assert_eq!(text_payload(b"hola"), Some("hola"));
        assert_eq!(text_payload(&[0xFF, 0xFE, 0x00]), None);
    }

    // ---- F1.3: firmas de imagen y soportadas binarias ----

    fila!(pdf_es_soportado, b"%PDF-1.7\n%\xE2\xE3".to_vec(), None, Clase::S(FormatKind::Pdf));
    fila!(
        png_es_soportado,
        con_relleno(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]),
        None,
        Clase::S(FormatKind::Png)
    );
    fila!(jpeg, con_relleno(&[0xFF, 0xD8, 0xFF, 0xE0]), None, Clase::U(UnsupportedKind::Jpeg));
    fila!(gif87, con_relleno(b"GIF87a"), None, Clase::U(UnsupportedKind::Gif));
    fila!(gif89, con_relleno(b"GIF89a"), None, Clase::U(UnsupportedKind::Gif));
    fila!(
        webp,
        {
            let mut v = b"RIFF".to_vec();
            v.extend_from_slice(&[0x24, 0, 0, 0]);
            v.extend_from_slice(b"WEBPVP8 ");
            v
        },
        None,
        Clase::U(UnsupportedKind::Webp)
    );
    fila!(bmp_con_dib, bmp(), None, Clase::U(UnsupportedKind::Bmp));
    fila!(bm_de_texto_no_es_bmp, b"BMW is a car".to_vec(), None, Clase::K(UnknownKind::Text));
    fila!(tiff_ii, con_relleno(&[0x49, 0x49, 0x2A, 0x00]), None, Clase::U(UnsupportedKind::Tiff));
    fila!(tiff_mm, con_relleno(&[0x4D, 0x4D, 0x00, 0x2A]), None, Clase::U(UnsupportedKind::Tiff));
    fila!(heic, heif(b"heic"), None, Clase::U(UnsupportedKind::HeifAvif));
    fila!(avif, heif(b"avif"), None, Clase::U(UnsupportedKind::HeifAvif));
    fila!(
        eps_binario,
        con_relleno(&[0xC5, 0xD0, 0xD3, 0xC6]),
        None,
        Clase::U(UnsupportedKind::PostScript)
    );
    fila!(
        jpeg_llamado_png_es_jpeg,
        con_relleno(&[0xFF, 0xD8, 0xFF, 0xE0]),
        Some("x.png"),
        Clase::U(UnsupportedKind::Jpeg)
    );
    fila!(
        png_llamado_jpg_es_png,
        con_relleno(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]),
        Some("x.jpg"),
        Clase::S(FormatKind::Png)
    );

    // ---- F1.4: contenedores y UTF-16 ----

    fila!(zip_con_cp, zip("x.cp"), None, Clase::U(UnsupportedKind::Zip));
    fila!(zip_ooxml, zip("[Content_Types].xml"), None, Clase::U(UnsupportedKind::OfficeDocument));
    fila!(zip_word, zip("word/document.xml"), None, Clase::U(UnsupportedKind::OfficeDocument));
    fila!(
        zip_truncado_no_entra_en_panico,
        vec![0x50, 0x4B, 0x03, 0x04, 0x00],
        None,
        Clase::U(UnsupportedKind::Zip)
    );
    fila!(gzip, con_relleno(&[0x1F, 0x8B, 0x08]), None, Clase::U(UnsupportedKind::Gzip));
    fila!(utf16_le, vec![0xFF, 0xFE, b'a', 0], None, Clase::U(UnsupportedKind::Utf16Text));
    fila!(utf16_be, vec![0xFE, 0xFF, 0, b'a'], None, Clase::U(UnsupportedKind::Utf16Text));
    fila!(
        binario_desconocido,
        vec![0x00, 0x13, 0x37, 0x42, 0x99, 0x80],
        None,
        Clase::K(UnknownKind::Binary)
    );
    fila!(
        binario_orh,
        vec![0x00, 0x13, 0x37, 0x42, 0x99, 0x80],
        Some("modelo.orh"),
        Clase::U(UnsupportedKind::OrihimeOrh)
    );

    #[test]
    fn binario_desconocido_nombra_los_cuatro_primeros_bytes() {
        match detect(&[0x00, 0x13, 0x37, 0x42, 0x99, 0x80], None) {
            Detected::Unknown(u) => assert!(u.reason.contains("00 13 37 42"), "{}", u.reason),
            otro => panic!("{otro:?}"),
        }
    }

    // ---- F1.5: PostScript y XML ----

    const SVG_HUTAO: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- Generator: algo -->\n<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n<svg xmlns=\"http://www.w3.org/2000/svg\"><line x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\"/></svg>";
    const OPX: &str = "<?xml version=\"1.0\"?><java version=\"1.8\" class=\"java.beans.XMLDecoder\"><object class=\"ejemplo.Sintetico\"/></java>";

    fn t(s: &str) -> Vec<u8> {
        s.as_bytes().to_vec()
    }

    fila!(svg_con_prologo, t(SVG_HUTAO), None, Clase::S(FormatKind::Svg));
    fila!(
        svg_con_prefijo,
        t("<svg:svg xmlns:svg=\"http://www.w3.org/2000/svg\"/>"),
        None,
        Clase::S(FormatKind::Svg)
    );
    fila!(
        svg_con_doctype_y_subconjunto_interno,
        t("<!DOCTYPE svg [ <!ENTITY a \"<b>\"> <!ENTITY c \"d\"> ]>\n<svg/>"),
        None,
        Clase::S(FormatKind::Svg)
    );
    fila!(opx_con_extension, t(OPX), Some("x.opx"), Clase::U(UnsupportedKind::OripaOpx));
    fila!(opx_sin_extension_es_xml_java, t(OPX), None, Clase::U(UnsupportedKind::XmlOther));
    fila!(
        opx_sin_extension_con_rastro_oripa,
        t("<?xml version=\"1.0\"?><java class=\"java.beans.XMLDecoder\"><object class=\"oripa.Doc\"/></java>"),
        None,
        Clase::U(UnsupportedKind::OripaOpx)
    );
    fila!(kml, t("<kml><Placemark/></kml>"), None, Clase::U(UnsupportedKind::XmlOther));
    fila!(
        html_con_doctype,
        t("<!DOCTYPE html><html><body/></html>"),
        None,
        Clase::U(UnsupportedKind::Html)
    );
    fila!(html_sin_doctype, t("<HTML><body/></HTML>"), None, Clase::U(UnsupportedKind::Html));
    fila!(menor_sin_raiz, t("<"), None, Clase::K(UnknownKind::Text));
    fila!(
        comentario_sin_cierre,
        t("<!-- nunca se cierra <svg>"),
        None,
        Clase::K(UnknownKind::Text)
    );
    fila!(
        eps_de_texto,
        t("%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 1 1\n"),
        None,
        Clase::U(UnsupportedKind::PostScript)
    );
    fila!(
        prologo_enorme_no_cuelga,
        {
            let mut v = t("<?xml version=\"1.0\"?><!-- ");
            v.resize(v.len() + 200 * 1024, b'x');
            v.extend_from_slice(b" --><svg/>");
            v
        },
        None,
        Clase::K(UnknownKind::Text)
    );

    fn razon(d: &Detected) -> String {
        match d {
            Detected::Unsupported(u) => u.reason.clone(),
            Detected::Unknown(u) => u.reason.clone(),
            Detected::Supported(_) => String::new(),
        }
    }

    #[test]
    fn razones_con_dato_concreto_en_xml() {
        assert!(razon(&detect(b"<kml><a/></kml>", None)).contains("kml"));
        assert!(razon(&detect(OPX.as_bytes(), None)).contains("serialización Java (XMLEncoder)"));
    }

    // ---- F1.6: JSON ----

    const FOLD_MIN: &str = "{\"vertices_coords\":[[0,0],[1,0]],\"edges_vertices\":[[0,1]]}";

    fila!(fold_minimo, t(FOLD_MIN), None, Clase::S(FormatKind::Fold));
    fila!(
        fold_con_bom,
        {
            let mut v = vec![0xEF, 0xBB, 0xBF];
            v.extend_from_slice(FOLD_MIN.as_bytes());
            v
        },
        None,
        Clase::S(FormatKind::Fold)
    );
    fila!(
        fold_solo_con_file_spec,
        t("{\"file_spec\":1.2,\"file_creator\":\"x\"}"),
        None,
        Clase::S(FormatKind::Fold)
    );
    fila!(json_ajeno, t("{\"a\":1}"), None, Clase::U(UnsupportedKind::JsonNotFold));
    fila!(json_ajeno_bps, t("{\"a\":1}"), Some("x.bps"), Clase::U(UnsupportedKind::BoxPleatingBps));
    fila!(array_json, t("[1,2,3]"), None, Clase::U(UnsupportedKind::JsonNotFold));
    fila!(
        proyecto_origami,
        t("{\"version\":1,\"name\":\"x\",\"document\":{}}"),
        None,
        Clase::U(UnsupportedKind::OrigamiProject)
    );
    fila!(
        json_truncado,
        t("{\"vertices_coords\": ["),
        None,
        Clase::U(UnsupportedKind::JsonInvalid)
    );
    fila!(fold_llamado_cp_sigue_siendo_fold, t(FOLD_MIN), Some("x.cp"), Clase::S(FormatKind::Fold));

    fila!(
        fold_tras_clave_con_cadena_traicionera,
        t("{\"a\":\"}{[\\\"\",\"b\":{\"x\":[1,{\"y\":2}]},\"vertices_coords\":[]}"),
        None,
        Clase::S(FormatKind::Fold)
    );
    fila!(
        clave_fold_anidada_no_cuenta,
        t("{\"x\":{\"vertices_coords\":1},\"y\":[\"edges_vertices\"]}"),
        None,
        Clase::U(UnsupportedKind::JsonNotFold)
    );
    // Decisión de coste (F1-9): una clave FOLD con su valor completo basta. Si
    // el resto está roto, `from_fold` lo dirá con línea y columna (error tipado).
    fila!(
        fold_con_basura_al_final_lo_decide_from_fold,
        t("{\"vertices_coords\":[[0,0]], oops"),
        None,
        Clase::S(FormatKind::Fold)
    );
    fila!(
        valor_fold_truncado_es_json_invalido,
        t("{\"a\":1,\"vertices_coords\":[[0,0],"),
        None,
        Clase::U(UnsupportedKind::JsonInvalid)
    );

    #[test]
    fn json_truncado_da_linea_y_columna() {
        let r = razon(&detect(b"{\"vertices_coords\": [", None));
        assert!(r.contains("línea") && r.contains("columna"), "{r}");
    }

    // ---- F1.7: DXF, regla .cp, desconocido y refinado ----

    fila!(cp_minimo, t("2 0 0 1 1\n3 0 0 1 0\n"), None, Clase::S(FormatKind::Cp));
    fila!(
        dxf_no_es_cp,
        t("  0\nSECTION\n  2\nHEADER\n  0\nENDSEC\n"),
        None,
        Clase::U(UnsupportedKind::Dxf)
    );
    fila!(
        cp_con_una_linea_de_seis_tokens,
        t("1 0 0 1 1\n2 0 0 1 0 9\n3 1 1 0 1\n"),
        None,
        Clase::S(FormatKind::Cp)
    );
    fila!(
        cp_con_comentarios,
        t("# cabecera\n// otra\n; y otra\n1 0 0 1 1\n"),
        None,
        Clase::S(FormatKind::Cp)
    );
    fila!(texto_libre, t("hola mundo\nesto no es un patrón\n"), None, Clase::K(UnknownKind::Text));
    fila!(
        texto_libre_llamado_cp,
        t("hola mundo\nesto no es un patrón\n"),
        Some("x.cp"),
        Clase::K(UnknownKind::Text)
    );
    fila!(texto_ori, t("hola mundo\n"), Some("a.ori"), Clase::U(UnsupportedKind::OrieditaOri));
    fila!(texto_orh, t("hola mundo\n"), Some("a.orh"), Clase::U(UnsupportedKind::OrihimeOrh));
    fila!(texto_tmd5, t("hola mundo\n"), Some("a.tmd5"), Clase::U(UnsupportedKind::TreeMaker));

    #[test]
    fn texto_llamado_cp_lo_dice() {
        let r = razon(&detect(b"hola mundo\n", Some("x.cp")));
        assert!(r.contains("se llama .cp"), "{r}");
    }

    // ---- F1.8: propiedades (I2, I3) ----

    const PNG_SIG: [u8; 8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];

    /// Una muestra de cada tipo soportado, con su extensión natural.
    fn soportados() -> Vec<(Vec<u8>, FormatKind, &'static str)> {
        vec![
            (t(FOLD_MIN), FormatKind::Fold, "fold"),
            (t("2 0 0 1 1\n3 0 0 1 0\n"), FormatKind::Cp, "cp"),
            (t(SVG_HUTAO), FormatKind::Svg, "svg"),
            (con_relleno(&PNG_SIG), FormatKind::Png, "png"),
            (b"%PDF-1.7\n".to_vec(), FormatKind::Pdf, "pdf"),
        ]
    }

    /// Una muestra de cada tipo conocido cuyo resultado NO depende de la extensión.
    fn conocidos_independientes() -> Vec<(Vec<u8>, UnsupportedKind)> {
        vec![
            (con_relleno(&[0xFF, 0xD8, 0xFF, 0xE0]), UnsupportedKind::Jpeg),
            (con_relleno(b"GIF89a"), UnsupportedKind::Gif),
            (bmp(), UnsupportedKind::Bmp),
            (con_relleno(&[0x49, 0x49, 0x2A, 0x00]), UnsupportedKind::Tiff),
            (heif(b"avif"), UnsupportedKind::HeifAvif),
            (con_relleno(&[0xC5, 0xD0, 0xD3, 0xC6]), UnsupportedKind::PostScript),
            (zip("[Content_Types].xml"), UnsupportedKind::OfficeDocument),
            (vec![0xFF, 0xFE, b'a', 0], UnsupportedKind::Utf16Text),
            (t("<!DOCTYPE html><html/>"), UnsupportedKind::Html),
            (t("{\"a\":1}"), UnsupportedKind::JsonNotFold),
            (t("{\"vertices_coords\": ["), UnsupportedKind::JsonInvalid),
            (t("{\"version\":1,\"name\":\"x\",\"document\":{}}"), UnsupportedKind::OrigamiProject),
            (t("  0\nSECTION\n  2\nHEADER\n"), UnsupportedKind::Dxf),
        ]
    }

    #[test]
    fn el_contenido_manda_sobre_la_extension() {
        let exts: Vec<&str> = PATTERN_EXTENSIONS
            .iter()
            .copied()
            .chain(DETECTABLE_EXTENSIONS.iter().copied())
            .collect();
        for (bytes, kind, _) in soportados() {
            for e in &exts {
                let nombre = format!("muestra.{e}");
                assert_eq!(
                    detect(&bytes, Some(&nombre)),
                    Detected::Supported(kind),
                    "{kind:?} con extensión .{e}"
                );
            }
        }
    }

    #[test]
    fn la_pista_no_cambia_las_filas_independientes_de_la_extension() {
        for (bytes, kind, ext) in soportados() {
            let natural = format!("m.{ext}");
            assert_eq!(detect(&bytes, None), detect(&bytes, Some(&natural)), "{kind:?}");
            assert_eq!(detect(&bytes, None), detect(&bytes, Some("m.dat")), "{kind:?}");
        }
        for (bytes, kind) in conocidos_independientes() {
            assert_eq!(detect(&bytes, None), detect(&bytes, Some("m.dat")), "{kind:?}");
            assert_eq!(clase(&detect(&bytes, None)), Clase::U(kind));
        }
    }

    #[test]
    fn ninguna_fila_de_tipo_conocido_cae_en_unknown() {
        for (bytes, _, _) in soportados() {
            assert!(!matches!(detect(&bytes, None), Detected::Unknown(_)));
        }
        for (bytes, _) in conocidos_independientes() {
            assert!(!matches!(detect(&bytes, None), Detected::Unknown(_)));
        }
    }

    /// LCG propio (sin dependencias): semilla fija, resultados reproducibles.
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            self.0 >> 33
        }
    }

    #[test]
    fn diez_mil_entradas_aleatorias_sin_panico_y_deterministas() {
        const PREFIJOS: [&[u8]; 14] = [
            b"<",
            b"<?xml ",
            b"<!DOCTYPE ",
            b"{",
            b"[",
            b"PK\x03\x04",
            b"BM",
            b"RIFF",
            b"%!PS",
            b"%PDF",
            b"  0\nSECTION\n",
            b"\xEF\xBB\xBF",
            b"\x89PNG",
            b"",
        ];
        const NOMBRES: [Option<&str>; 5] =
            [None, Some("a.cp"), Some("a.opx"), Some("a"), Some("C:\\x.y\\z.FOLD")];
        const ALFABETO: &[u8] = b"<>{}[]\"'-! \n0123456789.";
        let mut g = Lcg(0xC0FFEE);
        for _ in 0..10_000 {
            let largo = (g.next() % 300) as usize;
            let mut b = PREFIJOS[(g.next() % PREFIJOS.len() as u64) as usize].to_vec();
            while b.len() < largo {
                // Mezcla de bytes cualesquiera y de texto imprimible/delimitadores.
                let r = g.next();
                b.push(if r.is_multiple_of(3) {
                    ALFABETO[(r >> 2) as usize % ALFABETO.len()]
                } else {
                    (r >> 4) as u8
                });
            }
            let nombre = NOMBRES[(g.next() % 5) as usize];
            assert_eq!(detect(&b, nombre), detect(&b, nombre), "no determinista");
        }
    }

    // ---- F1.9: medición de R_CP ----

    /// TODOS los textos `.cp` inline del repo (cp.rs ×5, pattern_import_test ×1,
    /// cliente ×4, copiados como literales: formats no depende de client).
    fn cp_del_repo() -> Vec<(&'static str, String)> {
        let t22 = (22.5_f64).to_radians().tan();
        vec![
            ("cp.rs cut_de_oripa", "1 0.0 0.0 1.0 0.0\n".to_string()),
            ("cp.rs codigo_desconocido", "7 0.0 0.0 1.0 0.0\n".to_string()),
            (
                "cp.rs seis_tokens",
                "2 0.0 0.0 1.0 1.0\n3 0.0 0.0 1.0 1.0 9.9\n2 1.0 1.0 0.0 0.0\n".to_string(),
            ),
            (
                "cp.rs token_no_numerico",
                "2 0.0 0.0 1.0 1.0\n2 x 0.0 1.0 1.0\n3 1.0 1.0 0.0 0.0\n".to_string(),
            ),
            ("cp.rs codigo_9", "9 0.0 0.0 1.0 0.0\n".to_string()),
            (
                "pattern_import_test",
                "2 0.5 0.5 0.0 0.0\n3 0.5 0.5 1.0 0.0\n2 0.5 0.5 1.0 1.0\n3 0.5 0.5 0.0 1.0\n"
                    .to_string(),
            ),
            (
                "client sniff",
                "2 0.0 0.0 1.0 1.0\n3 0.0 0.0 1.0 1.0\n".to_string(),
            ),
            (
                "client contorno",
                "1 0.0 0.0 1.0 0.0\n1 1.0 0.0 1.0 1.0\n1 1.0 1.0 0.0 1.0\n1 0.0 1.0 0.0 0.0\n"
                    .to_string(),
            ),
            (
                "client cp con 22.5",
                format!("1 0 0 1 0\n1 1 0 1 1\n1 1 1 0 1\n1 0 1 0 0\n2 0 0 1\n9 0 0 1 1\n2 0 0 1 {t22}\n"),
            ),
            (
                "client dos lineas",
                "2 0.5 0.5 0.0 0.0\n3 0.5 0.5 1.0 1.0\n".to_string(),
            ),
        ]
    }

    /// Texto que NO es un `.cp`, de los que alguien pegaría o abriría por error.
    fn corpus_negativo() -> Vec<(&'static str, &'static str)> {
        vec![
            (
                "markdown",
                "# Título\n\nUn párrafo con **negrita** y una lista:\n\n- uno\n- dos\n\n```\ncargo test\n```\n",
            ),
            ("csv con espacios", "a b c\n1 2 3\n4 5 6\n7 8 9\n"),
            (
                "codigo rust",
                "fn main() {\n    let x = 1;\n    println!(\"{x}\");\n}\n",
            ),
            (
                "texto libre",
                "hola mundo\nesto no es un patrón de pliegues\nsino una nota cualquiera\n",
            ),
            ("dxf", "  0\nSECTION\n  2\nHEADER\n  0\nENDSEC\n  0\nEOF\n"),
            (
                "ls -l",
                "total 8\n-rw-r--r-- 1 u g 1024 Oct  4 10:00 a.txt\ndrwxr-xr-x 2 u g 4096 Oct  4 10:00 dir\n",
            ),
            ("tabla de 4 numeros", "1 2 3 4\n5 6 7 8\n9 8 7 6\n"),
            (
                "log con una linea numerica",
                "inicio de la simulación\n3 0.1 0.2 0.3 0.4\nfin sin errores\n",
            ),
            ("tabla de 6 columnas", "1 2 3 4 5 6\n2 3 4 5 6 7\n"),
        ]
    }

    #[test]
    fn cp_fixtures_del_repo_son_cp() {
        let mut min_real = f64::MAX;
        for (nombre, texto) in cp_del_repo() {
            let (v, t) = cp_lines(&texto);
            let r = v as f64 / t as f64;
            println!("real {nombre}: V={v} T={t} V/T={r:.3}");
            min_real = min_real.min(r);
            assert_eq!(
                detect(texto.as_bytes(), None),
                Detected::Supported(FormatKind::Cp),
                "{nombre}"
            );
        }
        assert!(min_real >= 2.0 / 3.0 - 1e-12, "mínimo medido {min_real}");
    }

    #[test]
    fn corpus_negativo_queda_por_debajo_de_r_cp() {
        let mut max_neg = 0.0_f64;
        for (nombre, texto) in corpus_negativo() {
            let (v, t) = cp_lines(texto);
            let r = if t == 0 { 0.0 } else { v as f64 / t as f64 };
            println!("negativo {nombre}: V={v} T={t} V/T={r:.3}");
            max_neg = max_neg.max(r);
            assert!(
                !matches!(detect(texto.as_bytes(), None), Detected::Supported(FormatKind::Cp)),
                "{nombre} no debe ser .cp"
            );
        }
        println!("máximo negativo = {max_neg:.3}, R_CP = {R_CP}");
        assert!(max_neg < R_CP);
    }

    /// Límite declarado: una tabla de 5 columnas cuyo primer valor es un entero
    /// 0..=9 ES indistinguible de un `.cp` por la forma. El modal ofrece la
    /// salida inversa («Abrir igualmente»), pero aquí el coste es abrir basura.
    #[test]
    fn limite_declarado_tabla_de_cinco_columnas_parece_cp() {
        assert_eq!(detect(b"1 2.5 3 4 5\n2 3 4 5 6\n", None), Detected::Supported(FormatKind::Cp));
    }

    /// Tabla de umbrales sobre `.cp` reales de la comunidad (fuera del repo).
    /// `ORIGAMI_CP_DIR=<dir> cargo test -p formats -- --ignored --nocapture cp_threshold_table`
    #[test]
    #[ignore = "necesita ORIGAMI_CP_DIR con .cp reales"]
    fn cp_threshold_table() {
        let Some(dir) = std::env::var_os("ORIGAMI_CP_DIR") else {
            println!("SALTADO: ORIGAMI_CP_DIR no definida");
            return;
        };
        let Ok(entradas) = std::fs::read_dir(&dir) else {
            println!("SALTADO: no se puede leer {dir:?}");
            return;
        };
        let mut n = 0;
        for e in entradas.flatten() {
            let ruta = e.path();
            if ruta.extension().and_then(|x| x.to_str()) != Some("cp") {
                continue;
            }
            let Ok(bytes) = std::fs::read(&ruta) else { continue };
            let Some(texto) = text_payload(&bytes) else {
                println!("{:?}: no es UTF-8", ruta.file_name());
                continue;
            };
            let (v, t) = cp_lines(texto);
            let codigos: Vec<i64> = texto
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !is_comment(l) && is_cp_line(l))
                .filter_map(|l| l.split_whitespace().next()?.parse::<f64>().ok())
                .map(|c| c as i64)
                .collect();
            println!(
                "{:?}: T={t} V={v} V/T={:.3} codigo min={:?} max={:?} -> {:?}",
                ruta.file_name(),
                if t == 0 { 0.0 } else { v as f64 / t as f64 },
                codigos.iter().min(),
                codigos.iter().max(),
                clase(&detect(&bytes, ruta.file_name().and_then(|f| f.to_str()))),
            );
            n += 1;
        }
        println!("{n} archivos .cp medidos");
    }

    // ---- F1.10: corpus local y coste (se saltan si faltan las variables) ----

    fn archivos(var: &str) -> Option<Vec<std::path::PathBuf>> {
        let Some(dir) = std::env::var_os(var) else {
            println!("SALTADO: {var} no definida");
            return None;
        };
        let Ok(rd) = std::fs::read_dir(&dir) else {
            println!("SALTADO: no se puede leer {dir:?}");
            return None;
        };
        let mut v: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
        v.sort();
        Some(v)
    }

    fn ext_ruta(p: &std::path::Path) -> String {
        p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase()
    }

    /// `ORIGAMI_CORPUS_DIR`: svg → Svg, pdf → Pdf, png → Png (con y sin nombre).
    #[test]
    #[ignore = "necesita ORIGAMI_CORPUS_DIR"]
    fn corpus_local_se_clasifica() {
        let Some(lista) = archivos("ORIGAMI_CORPUS_DIR") else { return };
        let mut vistos = 0;
        for p in lista {
            let esperado = match ext_ruta(&p).as_str() {
                "svg" => FormatKind::Svg,
                "pdf" => FormatKind::Pdf,
                "png" => FormatKind::Png,
                _ => continue,
            };
            let bytes = std::fs::read(&p).expect("leer");
            let nombre = p.file_name().and_then(|f| f.to_str());
            assert_eq!(detect(&bytes, nombre), Detected::Supported(esperado), "{p:?}");
            assert_eq!(detect(&bytes, None), Detected::Supported(esperado), "{p:?} sin nombre");
            println!("OK {nombre:?} -> {esperado:?}");
            vistos += 1;
        }
        println!("{vistos} archivos del corpus clasificados");
    }

    /// `ORIGAMI_FOLD_DIR`: todos los `.fold` son Fold y detect cuesta ≤ 10 % de `from_fold`.
    #[test]
    #[ignore = "necesita ORIGAMI_FOLD_DIR"]
    fn fold_local_se_clasifica_y_detect_es_barato() {
        use std::time::Instant;
        let Some(lista) = archivos("ORIGAMI_FOLD_DIR") else { return };
        let mut mayor: Option<(usize, String)> = None;
        for p in lista {
            if ext_ruta(&p) != "fold" {
                continue;
            }
            let texto = std::fs::read_to_string(&p).expect("leer");
            let nombre = p.file_name().and_then(|f| f.to_str());
            assert_eq!(
                detect(texto.as_bytes(), nombre),
                Detected::Supported(FormatKind::Fold),
                "{p:?}"
            );
            println!("OK {nombre:?} ({} bytes) -> Fold", texto.len());
            if mayor.as_ref().is_none_or(|(n, _)| texto.len() > *n) {
                mayor = Some((texto.len(), texto));
            }
        }
        let Some((n, texto)) = mayor else {
            println!("SALTADO: sin .fold");
            return;
        };
        let mejor = |f: &dyn Fn()| {
            (0..30)
                .map(|_| {
                    let t0 = Instant::now();
                    f();
                    t0.elapsed()
                })
                .min()
                .expect("30 medidas")
        };
        let d = mejor(&|| {
            std::hint::black_box(detect(texto.as_bytes(), None));
        });
        let f = mejor(&|| {
            let _ = std::hint::black_box(crate::fold::from_fold(&texto));
        });
        println!(
            "mayor = {n} bytes: detect {d:?}, from_fold {f:?}, razón {:.4}",
            d.as_secs_f64() / f.as_secs_f64()
        );
        assert!(
            d.as_secs_f64() <= 0.10 * f.as_secs_f64(),
            "detect {d:?} > 10 % de from_fold {f:?}"
        );
    }

    #[test]
    fn all_cubre_el_enum() {
        assert_eq!(UnsupportedKind::ALL.len(), 33);
        for (i, &k) in UnsupportedKind::ALL.iter().enumerate() {
            assert_eq!(indice(k), i, "ALL desordenado o con repetidos");
        }
    }

    #[test]
    fn todos_los_tipos_tienen_texto_concreto() {
        let mut vistos = Vec::new();
        assert!(!UnsupportedKind::ALL.is_empty());
        for &k in UnsupportedKind::ALL {
            let u = Unsupported::new(k, None);
            comprobar(k.label(), &u.reason, &u.suggestion, &mut vistos);
        }
        for &k in UnknownKind::ALL {
            let u = Unknown::new(k, None);
            comprobar(k.label(), &u.reason, &u.suggestion, &mut vistos);
        }
        assert_eq!(UnknownKind::ALL.len(), 3);
    }
    // ---- F2.10: convergencia de los vetos de contenido ---------------------

    use crate::fold::FoldError;
    use crate::pdf_import::PdfError;
    use crate::raster_import::RasterError;
    use crate::svg_import::SvgError;

    fn tipo(u: Option<Unsupported>) -> Option<UnsupportedKind> {
        u.map(|u| u.kind)
    }

    #[test]
    fn folded_form_only_converge_a_folded_form() {
        let u = unsupported_from_fold(&FoldError::FoldedFormOnly { frame: 1 }).expect("veto");
        assert_eq!(u.kind, UnsupportedKind::FoldedForm);
        assert!(!u.reason.is_empty() && !u.suggestion.is_empty());
    }

    #[test]
    fn non_planar_converge_a_folded_3d_con_el_porcentaje() {
        let e = FoldError::NonPlanar { spread: 0.3, relative: 0.212 };
        let u = unsupported_from_fold(&e).expect("veto");
        assert_eq!(u.kind, UnsupportedKind::Folded3d);
        assert!(u.reason.contains("21.2 %"), "el % va en el reason: {}", u.reason);
    }

    #[test]
    fn embedded_image_only_converge_a_svg_image_only() {
        let u = unsupported_from_svg(&SvgError::EmbeddedImageOnly { count: 2 });
        assert_eq!(tipo(u), Some(UnsupportedKind::SvgImageOnly));
    }

    /// Un SVG que es una imagen vectorizada (potrace) es un veto de CONTENIDO (alerta
    /// visible), no una malformación que se pierde en la barra de estado.
    #[test]
    fn un_svg_vectorizado_converge_a_svg_traced_image() {
        let u = unsupported_from_svg(&SvgError::TracedImage);
        assert_eq!(tipo(u), Some(UnsupportedKind::SvgTracedImage));
    }

    #[test]
    fn pdf_sin_vectores_converge() {
        let u = unsupported_from_pdf(&PdfError::NoVectorContent);
        assert_eq!(tipo(u), Some(UnsupportedKind::PdfWithoutVectors));
    }

    #[test]
    fn png_sin_rejilla_converge() {
        let u = unsupported_from_raster(&RasterError::NoLattice);
        assert_eq!(tipo(u), Some(UnsupportedKind::PngWithoutGrid));
    }

    /// Las MALFORMACIONES no son vetos de contenido: siguen siendo errores de
    /// la barra de estado (`None`).
    #[test]
    fn las_malformaciones_no_convergen() {
        assert!(unsupported_from_fold(&FoldError::Json("x".into())).is_none());
        assert!(unsupported_from_fold(&FoldError::MissingField("vertices_coords")).is_none());
        assert!(unsupported_from_fold(&FoldError::BadCoordinate { vertex: 0 }).is_none());
        assert!(unsupported_from_svg(&SvgError::NoSegments).is_none());
        assert!(unsupported_from_svg(&SvgError::Xml("x".into())).is_none());
        assert!(unsupported_from_raster(&RasterError::Empty).is_none());
        assert!(unsupported_from_raster(&RasterError::Png("x".into())).is_none());
    }

    /// Cada veto del parser coincide con lo que `UnsupportedKind::label` dice
    /// (la UI muestra el mismo tipo venga de `detect` o de un parser).
    #[test]
    fn los_vetos_usan_etiquetas_unicas_y_conocidas() {
        let kinds = [
            tipo(unsupported_from_fold(&FoldError::FoldedFormOnly { frame: 0 })),
            tipo(unsupported_from_fold(&FoldError::NonPlanar { spread: 1.0, relative: 0.5 })),
            tipo(unsupported_from_svg(&SvgError::EmbeddedImageOnly { count: 1 })),
            tipo(unsupported_from_pdf(&PdfError::NoVectorContent)),
            tipo(unsupported_from_raster(&RasterError::NoLattice)),
        ];
        let etiquetas: Vec<_> = kinds.iter().map(|k| k.expect("veto").label()).collect();
        let mut unicas = etiquetas.clone();
        unicas.sort_unstable();
        unicas.dedup();
        assert_eq!(unicas.len(), etiquetas.len());
    }

    // ---- Lote B: modelos 3D y diagramas de pasos ----

    const OBJ: &str = "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";

    fn stl_binario(triangulos: u32, cabecera: &[u8]) -> Vec<u8> {
        let mut v = cabecera.to_vec();
        v.resize(80, 0);
        v.extend_from_slice(&triangulos.to_le_bytes());
        v.resize(84 + 50 * triangulos as usize, 0x01);
        v
    }

    fila!(obj_minimo, OBJ.as_bytes().to_vec(), None, Clase::U(UnsupportedKind::ObjModel));
    fila!(
        obj_con_comentarios_y_objeto,
        b"# Blender\no Cubo\nv 1.0 -1.0 0.5\nv 1 1 0\nv -1 1 0\nvn 0 0 1\nvt 0 0\nf 1//1 2//1 3//1\n"
            .to_vec(),
        None,
        Clase::U(UnsupportedKind::ObjModel)
    );
    fila!(
        obj_con_indices_completos_y_negativos,
        b"v 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\nf 1/1/1 2/2/1 3/3/1\nf -1 -2 -3\n".to_vec(),
        None,
        Clase::U(UnsupportedKind::ObjModel)
    );
    fila!(
        obj_con_extension_obj,
        OBJ.as_bytes().to_vec(),
        Some("cubo.obj"),
        Clase::U(UnsupportedKind::ObjModel)
    );
    // Fronteras: solo vértices, solo caras, prosa con «v» y «f» NO son un OBJ.
    fila!(
        solo_vertices_no_es_obj,
        b"v 0 0 0\nv 1 0 0\nv 0 1 0\n".to_vec(),
        None,
        Clase::K(UnknownKind::Text)
    );
    fila!(solo_caras_no_es_obj, b"f 1 2 3\nf 1 3 4\n".to_vec(), None, Clase::K(UnknownKind::Text));
    fila!(
        prosa_con_v_y_f_no_es_obj,
        b"v for victory\nf is for fox\nv is a letter\n".to_vec(),
        None,
        Clase::K(UnknownKind::Text)
    );
    // Un .cp (lineas de numeros) sigue siendo .cp y un FOLD sigue siendo FOLD.
    fila!(
        cp_no_se_confunde_con_obj,
        b"1 0 0 1 0\n1 1 0 1 1\n2 0 0 1 1\n".to_vec(),
        None,
        Clase::S(FormatKind::Cp)
    );
    fila!(
        fold_no_se_confunde_con_obj,
        br#"{"vertices_coords":[[0,0],[1,0]],"edges_vertices":[[0,1]]}"#.to_vec(),
        None,
        Clase::S(FormatKind::Fold)
    );

    fila!(
        stl_ascii,
        b"solid cubo\n facet normal 0 0 1\n  outer loop\n   vertex 0 0 0\n   vertex 1 0 0\n   vertex 0 1 0\n  endloop\n endfacet\nendsolid cubo\n"
            .to_vec(),
        None,
        Clase::U(UnsupportedKind::StlModel)
    );
    fila!(
        stl_binario_valido,
        stl_binario(3, b"exportado"),
        None,
        Clase::U(UnsupportedKind::StlModel)
    );
    fila!(
        stl_binario_con_cabecera_solid,
        stl_binario(2, b"solid exportado por un CAD"),
        None,
        Clase::U(UnsupportedKind::StlModel)
    );
    fila!(
        texto_que_empieza_por_solid_no_es_stl,
        b"solid state physics notes\nnothing else here\n".to_vec(),
        None,
        Clase::K(UnknownKind::Text)
    );
    #[test]
    fn un_binario_con_el_tamano_equivocado_no_es_stl() {
        let mut v = stl_binario(3, b"x");
        v.push(0x01); // un byte de más: la longitud ya no cuadra con 84 + 50·n
        assert!(!matches!(
            detect(&v, None),
            Detected::Unsupported(Unsupported { kind: UnsupportedKind::StlModel, .. })
        ));
        let cero = stl_binario(0, b"x");
        assert!(!matches!(
            detect(&cero, None),
            Detected::Unsupported(Unsupported { kind: UnsupportedKind::StlModel, .. })
        ));
    }

    fila!(
        ply_ascii,
        b"ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nend_header\n0 0 0\n".to_vec(),
        None,
        Clase::U(UnsupportedKind::PlyModel)
    );
    fila!(
        ply_binario,
        {
            let mut v = b"ply\r\nformat binary_little_endian 1.0\nend_header\n".to_vec();
            v.extend_from_slice(&[0x80, 0x81, 0xFF, 0x00]);
            v
        },
        None,
        Clase::U(UnsupportedKind::PlyModel)
    );
    fila!(
        la_palabra_ply_sola_no_es_ply,
        b"ply the trade carefully\n".to_vec(),
        None,
        Clase::K(UnknownKind::Text)
    );
    fila!(
        gltf_json,
        br#"{"asset":{"version":"2.0"},"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],"meshes":[]}"#
            .to_vec(),
        None,
        Clase::U(UnsupportedKind::GltfModel)
    );
    fila!(
        glb_binario,
        {
            let mut v = b"glTF".to_vec();
            v.extend_from_slice(&[2, 0, 0, 0, 0x20, 0, 0, 0]);
            v
        },
        None,
        Clase::U(UnsupportedKind::GltfModel)
    );
    fila!(
        json_con_asset_pero_sin_escena_no_es_gltf,
        br#"{"asset":"logo.png","tags":["a"]}"#.to_vec(),
        None,
        Clase::U(UnsupportedKind::JsonNotFold)
    );

    #[test]
    fn los_modelos_3d_dicen_que_no_son_un_patron_y_que_hacer() {
        for k in [
            UnsupportedKind::ObjModel,
            UnsupportedKind::StlModel,
            UnsupportedKind::PlyModel,
            UnsupportedKind::GltfModel,
        ] {
            let u = Unsupported::new(k, None);
            assert!(u.reason.contains("modelo 3D"), "{}", u.reason);
            assert!(u.suggestion.contains("FOLD, .cp, SVG o PDF"), "{}", u.suggestion);
        }
    }

    /// La costura del diagrama de pasos: el tipo existe y se alcanza por la función, no
    /// por `detect` (ninguna regla segura: lo demuestra el corpus de fixtures).
    #[test]
    fn el_diagrama_de_pasos_se_alcanza_por_la_costura_y_no_por_detect() {
        let u = unsupported_from_steps("6 paneles disjuntos");
        assert_eq!(u.kind, UnsupportedKind::StepsDiagram);
        assert!(u.reason.contains("diagrama de pasos") && u.reason.contains("6 paneles"));
        assert!(u.suggestion.contains("patrón de pliegues"));
        // Ninguna de las entradas de prueba del repo lo produce.
        for bytes in [OBJ.as_bytes(), b"%PDF-1.4\n", b"<svg/>", b"hola"] {
            assert!(!matches!(
                detect(bytes, None),
                Detected::Unsupported(Unsupported { kind: UnsupportedKind::StepsDiagram, .. })
            ));
        }
    }

    #[test]
    fn los_selectores_ofrecen_las_extensiones_de_los_modelos_3d() {
        for e in ["obj", "stl", "ply", "gltf", "glb"] {
            assert!(DETECTABLE_EXTENSIONS.contains(&e), "falta .{e}");
        }
    }

    /// F3.6: la sugerencia del texto no reconocido nombra el botón REAL y dónde
    /// está (no promete un botón que el usuario no ve).
    #[test]
    fn la_sugerencia_del_texto_desconocido_nombra_el_boton_y_donde_esta() {
        let Detected::Unknown(u) = detect(b"hola mundo, esto no es un patron", None) else {
            panic!("texto desconocido");
        };
        assert!(u.suggestion.contains("Abrir igualmente como .cp"), "{}", u.suggestion);
        assert!(u.suggestion.contains("Importar patrón"), "{}", u.suggestion);
    }
}
