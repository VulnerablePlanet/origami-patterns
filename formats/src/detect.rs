//! Detección de formato por CONTENIDO (puro: sin Bevy, sin E/S, sin hilos).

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
    PdfWithoutVectors,
    PngWithoutGrid,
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
            PdfWithoutVectors => "PDF sin dibujo vectorial",
            PngWithoutGrid => "PNG sin rejilla",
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
            "la compresión con pérdida mezcla los colores de montaña y valle en los bordes; leerla es una fase posterior",
            "exporta el patrón como PNG (sin pérdida) o, mejor, como FOLD, .cp, SVG o PDF",
        ),
        Gif | Webp | Bmp | Tiff | HeifAvif => (
            "de las imágenes solo se lee el PNG en rejilla",
            "si es un patrón en rejilla, conviértelo a PNG; una foto de un patrón no se puede importar",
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
        PdfWithoutVectors => (
            "el PDF no contiene dibujo vectorial (es una imagen escaneada o incrustada)",
            "busca el PDF vectorial del autor o un PNG en rejilla",
        ),
        PngWithoutGrid => (
            "no se detectó una rejilla regular de pliegues en la imagen",
            "usa FOLD, .cp, SVG o PDF vectorial: un patrón a 22,5° o de árbol no se lee de una imagen",
        ),
    }
}

fn unknown_texts(kind: UnknownKind) -> (&'static str, &'static str) {
    match kind {
        UnknownKind::Text => (
            "no es FOLD, ni SVG, ni .cp (ninguna mayoría de líneas con 5 números)",
            "si sabes que es un .cp, pulsa «Abrir igualmente como .cp»; si no, exporta desde el programa de origen",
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
    "bmp", "tif", "tiff", "heic", "avif", "zip", "gz", "json", "xml", "html", "htm", "txt",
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
    None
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

/// Clasificación del texto (paso 3). Se completa en las tareas F1.5–F1.7.
fn classify_text(_text: &str, ext: Option<&str>) -> Detected {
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
            PdfWithoutVectors => 25,
            PngWithoutGrid => 26,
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

    #[test]
    fn all_cubre_el_enum() {
        assert_eq!(UnsupportedKind::ALL.len(), 27);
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
}
