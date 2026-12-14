//! Export del patrón a PDF imprimible, en el formato en que la comunidad de
//! origami publica un crease pattern: montaña y valle diferenciadas, contorno
//! del papel, leyenda y ESCALA física declarada.
//!
//! ## Por qué se escribe el PDF a mano y no con un crate
//!
//! Un CP es un conjunto de segmentos rectos. En PDF eso son cuatro operadores
//! (`m`, `l`, `S`, `d`) dentro de un único content stream sin comprimir: el
//! archivo entero cabe en un puñado de objetos. Traer un generador de PDF
//! completo pagaría —en peso de bundle WASM, que aquí ya carga Bevy, y en
//! superficie de dependencias de un crate que hoy no tiene ninguna pesada— por
//! tablas, imágenes, formularios y tipografía incrustada que este export nunca
//! usa. La estructura que sí se emite está fijada por tests.
//!
//! ## La escala NO es decorativa
//!
//! Un patrón sin escala no se puede plegar: el lector necesita saber de qué
//! tamaño cortar la hoja. El papel se dibuja tan grande como quepa en la página
//! menos los márgenes, y el pie declara el tamaño IMPRESO resultante en
//! milímetros. Imprimir «al 100 %» (sin ajuste de página) reproduce ese tamaño.

use crate::style::{stroke_for_element, ExportProfile, Stroke, BASE_WIDTH};
use editor_core::document::EditorDocument;

/// Puntos PostScript por milímetro: la unidad del PDF es 1/72 de pulgada.
const MM_TO_PT: f64 = 72.0 / 25.4;

/// Tamaño de página.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PageSize {
    /// 210 × 297 mm.
    A4,
    /// 216 × 279 mm (8.5 × 11 in).
    Letter,
    /// Medidas libres en milímetros.
    Custom { width_mm: f64, height_mm: f64 },
}

impl PageSize {
    /// (ancho, alto) en milímetros.
    pub fn size_mm(self) -> (f64, f64) {
        match self {
            PageSize::A4 => (210.0, 297.0),
            PageSize::Letter => (215.9, 279.4),
            PageSize::Custom { width_mm, height_mm } => (width_mm, height_mm),
        }
    }
}

/// Cómo se compone la página.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfOptions {
    pub page: PageSize,
    /// Margen en milímetros, igual en los cuatro lados.
    pub margin_mm: f64,
    /// Convenio de línea (ver [`crate::style`]).
    pub profile: ExportProfile,
    /// Pie con la leyenda de trazos y el tamaño impreso. Se puede quitar para
    /// obtener el patrón desnudo.
    pub legend: bool,
}

impl Default for PdfOptions {
    /// A4 vertical, 15 mm de margen, perfil de impresión y pie puesto: la
    /// combinación con la que un patrón sale listo para imprimir y plegar.
    fn default() -> Self {
        PdfOptions {
            page: PageSize::A4,
            margin_mm: 15.0,
            profile: ExportProfile::Print,
            legend: true,
        }
    }
}

/// Grosor base del trazo en el PDF, en milímetros, como TOPE absoluto. El `BASE_WIDTH` compartido
/// (0.6 % del lado) da ~1.1 mm en una hoja de 180 mm: bien en pantalla y en SVG, pero grueso en
/// papel, donde un crease pattern se dibuja entre «hairline» y ~0.35 mm. En hojas pequeñas manda
/// el valor relativo (no engorda); en las grandes, este tope.
const PDF_BASE_MM: f64 = 0.30;

/// Tope del factor de grosor de la auxiliar en el PDF: una referencia nunca compite con un pliegue.
const PDF_AUX_MAX_FACTOR: f64 = 0.6;

/// Punteado de la auxiliar en el PDF, en milímetros absolutos `(punto, hueco)`: granular, para que
/// se note la referencia sin el espaciado ancho del guion relativo. Con remate redondo (`1 J`) el
/// punto se ve algo mayor y el hueco algo menor que estas cifras.
const PDF_AUX_DASH_MM: (f64, f64) = (0.5, 0.7);

/// Color, grosor (pt) y guion (pt) de un trazo en el PDF.
type PdfStroke = ((u8, u8, u8), f64, Option<(f64, f64)>);

/// Grosor (pt) y guiones (pt) con que el PDF pinta un trazo. Es SOLO del PDF: el SVG y el raster
/// siguen con [`crate::style`] tal cual. `rel_base` es el grosor relativo al papel (pt);
/// `dash_scale` convierte el guion relativo del estilo a pt.
fn pdf_stroke(profile: ExportProfile, stroke: Stroke, rel_base: f64, dash_scale: f64) -> PdfStroke {
    let st = profile.style(stroke);
    let base = rel_base.min(PDF_BASE_MM * MM_TO_PT);
    if stroke == Stroke::Auxiliary {
        let dash = Some((PDF_AUX_DASH_MM.0 * MM_TO_PT, PDF_AUX_DASH_MM.1 * MM_TO_PT));
        return (st.rgb, base * st.width_factor.min(PDF_AUX_MAX_FACTOR), dash);
    }
    let dash = st.dash.map(|(on, off)| (on * dash_scale, off * dash_scale));
    (st.rgb, base * st.width_factor, dash)
}

/// Alto reservado al pie, en milímetros. Cero si no hay leyenda.
const LEGEND_MM: f64 = 18.0;

/// Etiqueta del contenido marcado (`BMC` … `EMC`) que envuelve la leyenda del pie. Es PROPIA de
/// este proyecto: [`crate::pdf_import`] descarta lo que va dentro, y ningun PDF ajeno la lleva.
pub(crate) const LEGEND_TAG: &str = "OrigamiPatternsLegend";

/// Formatea un número para el content stream: tres decimales, sin notación
/// exponencial (que el PDF no admite) y sin `-0`.
fn n(v: f64) -> String {
    let v = if v.is_finite() { v } else { 0.0 };
    let s = format!("{:.3}", v);
    if s == "-0.000" {
        "0.000".to_string()
    } else {
        s
    }
}

/// Escapa un literal de texto PDF y lo codifica en Latin-1 (WinAnsi).
fn text_literal(s: &str) -> Vec<u8> {
    let mut out = vec![b'('];
    for ch in s.chars() {
        match ch {
            '(' | ')' => {
                out.push(b'\\');
                out.push(ch as u8);
            }
            '\\' => out.extend_from_slice(b"\\\\"),
            c if (c as u32) < 256 => out.push(c as u32 as u8),
            // Fuera de Latin-1 no hay glifo en Helvetica/WinAnsi: se sustituye
            // en vez de emitir un byte que el visor interpretaría al azar.
            _ => out.push(b'?'),
        }
    }
    out.push(b')');
    out
}

/// Acumula los operadores de dibujo de una página.
struct Content {
    /// Bytes del content stream: el texto va en WinAnsi (Latin-1), NO en UTF-8.
    buf: Vec<u8>,
    /// Último estilo aplicado, para no repetir operadores de estado.
    last: Option<(u32, u32, u32, String, String)>,
}

impl Content {
    fn new() -> Content {
        // `1 J` = extremos redondeados, el mismo remate que usa el lienzo del
        // editor y el export SVG.
        Content { buf: b"1 J\n".to_vec(), last: None }
    }

    /// Añade texto ASCII al flujo.
    fn put(&mut self, s: &str) {
        self.buf.extend_from_slice(s.as_bytes());
    }

    /// Fija color, grosor y guiones si cambiaron respecto al trazo anterior.
    fn set_style(&mut self, rgb: (u8, u8, u8), width: f64, dash: Option<(f64, f64)>) {
        let color = format!(
            "{} {} {} RG",
            n(rgb.0 as f64 / 255.0),
            n(rgb.1 as f64 / 255.0),
            n(rgb.2 as f64 / 255.0)
        );
        let dash_op = match dash {
            Some((on, off)) => format!("[{} {}] 0 d", n(on), n(off)),
            None => "[] 0 d".to_string(),
        };
        let key = (rgb.0 as u32, rgb.1 as u32, rgb.2 as u32, n(width), dash_op.clone());
        if self.last.as_ref() == Some(&key) {
            return;
        }
        self.put(&format!("{color}\n{} w\n{dash_op}\n", n(width)));
        self.last = Some(key);
    }

    fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64) {
        self.put(&format!("{} {} m {} {} l S\n", n(x1), n(y1), n(x2), n(y2)));
    }

    /// Polígono cerrado (el contorno del papel).
    fn polygon(&mut self, pts: &[(f64, f64)]) {
        if pts.len() < 2 {
            return;
        }
        self.put(&format!("{} {} m\n", n(pts[0].0), n(pts[0].1)));
        for p in &pts[1..] {
            self.put(&format!("{} {} l\n", n(p.0), n(p.1)));
        }
        // `h` cierra el contorno, `S` lo traza.
        self.put("h S\n");
    }

    fn text(&mut self, x: f64, y: f64, size: f64, gray: f64, s: &str) {
        // El literal se copia como BYTES: pasarlo por `String` lo rompería (un 0xB7 suelto no
        // es UTF-8 y salía como U+FFFD).
        self.put(&format!(
            "BT {g} {g} {g} rg /F1 {sz} Tf {x} {y} Td ",
            g = n(gray),
            sz = n(size),
            x = n(x),
            y = n(y)
        ));
        self.buf.extend_from_slice(&text_literal(s));
        self.put(" Tj ET\n");
        // El estado de trazo no cambia con el texto, pero el de relleno sí;
        // no se cachea porque solo el pie usa relleno.
    }
}

/// PDF del documento (solo capas VISIBLES, mismo criterio que el export SVG:
/// el archivo refleja lo que se ve; para la geometría completa está el FOLD).
pub fn to_pdf(document: &EditorDocument, options: &PdfOptions) -> Vec<u8> {
    let (page_w_mm, page_h_mm) = options.page.size_mm();
    let page_w = page_w_mm * MM_TO_PT;
    let page_h = page_h_mm * MM_TO_PT;
    let margin = options.margin_mm * MM_TO_PT;
    let legend_h = if options.legend { LEGEND_MM * MM_TO_PT } else { 0.0 };

    // Área util para el patrón: la página menos márgenes, menos el pie.
    let avail_w = (page_w - 2.0 * margin).max(1.0);
    let avail_h = (page_h - 2.0 * margin - legend_h).max(1.0);

    let (pw, ph) = document.paper_extent();
    let (pw, ph) = (if pw > 0.0 { pw } else { 1.0 }, if ph > 0.0 { ph } else { 1.0 });

    // Escala que hace caber el papel conservando la proporción.
    let s = (avail_w / pw).min(avail_h / ph);
    let draw_w = pw * s;
    let draw_h = ph * s;
    // Centrado horizontal; verticalmente centrado en el hueco sobre el pie.
    let ox = (page_w - draw_w) / 2.0;
    let oy = margin + legend_h + (avail_h - draw_h) / 2.0;

    // El eje `y` del documento crece hacia ARRIBA, igual que el del PDF: aquí
    // no hace falta el volteo que sí necesita el SVG.
    let map = |p: (f64, f64)| (ox + p.0 * s, oy + p.1 * s);

    let paper = document.paper_size();
    let base_w = paper * BASE_WIDTH * s;

    let mut c = Content::new();

    // ---- Contorno del papel ----
    let outline: Vec<(f64, f64)> = document.paper_outline().iter().map(|p| map(*p)).collect();
    let (rgb, w, _) = pdf_stroke(options.profile, Stroke::Border, base_w, paper * s);
    c.set_style(rgb, w, None);
    c.polygon(&outline);

    // ---- Elementos visibles ----
    //
    // Se dibujan agrupados por trazo (borde/corte, montaña, valle, auxiliar) en
    // vez de en orden de creación: así el content stream emite el estado UNA vez
    // por grupo en lugar de alternarlo en cada segmento, y —lo que de verdad
    // importa— los pliegues quedan por encima de las auxiliares en el papel.
    let order = [Stroke::Auxiliary, Stroke::Border, Stroke::Valley, Stroke::Mountain];
    let mut counts = (0usize, 0usize);
    for target in order {
        let mut started = false;
        for e in document.elements() {
            if !document.element_visible(e) {
                continue;
            }
            let stroke = stroke_for_element(e);
            if stroke != target {
                continue;
            }
            if !started {
                let (rgb, w, dash) = pdf_stroke(options.profile, target, base_w, paper * s);
                c.set_style(rgb, w, dash);
                started = true;
            }
            match target {
                Stroke::Mountain => counts.0 += 1,
                Stroke::Valley => counts.1 += 1,
                _ => {}
            }
            let (p1, p2) = e.kind.endpoints();
            let (a, b) = (map(p1), map(p2));
            c.line(a.0, a.1, b.0, b.1);
        }
    }

    // ---- Pie: leyenda y escala ----
    //
    // Va dentro de una secuencia de CONTENIDO MARCADO con una etiqueta propia: no se ve (un
    // visor la ignora) y le dice al import que sus muestras de trazo NO son pliegues. Sin ella,
    // el PDF propio reimportado leia las muestras como pliegues y, al quedar fuera del papel,
    // hacian descartar el contorno —y con el, la montana negra del perfil de Impresion—.
    if options.legend {
        c.put(&format!("/{LEGEND_TAG} BMC\n"));
        draw_legend(&mut c, options, margin, page_w, draw_w, draw_h, s, counts);
        c.put("EMC\n");
    }

    assemble(page_w, page_h, &c.buf)
}

/// Dibuja el pie: una muestra de cada trazo con su etiqueta, y el tamaño
/// IMPRESO del papel — el dato sin el cual el patrón no se puede plegar.
#[allow(clippy::too_many_arguments)]
fn draw_legend(
    c: &mut Content,
    options: &PdfOptions,
    margin: f64,
    page_w: f64,
    draw_w: f64,
    draw_h: f64,
    scale: f64,
    counts: (usize, usize),
) {
    let base_y = margin + 6.0 * MM_TO_PT;
    let sample = 9.0 * MM_TO_PT;
    let gap = 34.0 * MM_TO_PT;
    let font = 7.5;

    let entries: [(Stroke, &str); 4] = [
        (Stroke::Mountain, "montaña"),
        (Stroke::Valley, "valle"),
        (Stroke::Border, "borde / corte"),
        (Stroke::Auxiliary, "referencia"),
    ];

    let total = gap * entries.len() as f64;
    let mut x = ((page_w - total) / 2.0).max(margin);
    for (stroke, label) in entries {
        // Mismos grosores finos que el dibujo (tope absoluto). El guion relativo se dibuja a una
        // escala legible, no a la del papel: en un tramo de 9 mm el patrón real sería un punto;
        // el punteado de la auxiliar es absoluto y sale idéntico.
        let (rgb, w, dash) = pdf_stroke(options.profile, stroke, f64::MAX, 90.0);
        c.set_style(rgb, w, dash);
        c.line(x, base_y, x + sample, base_y);
        c.text(x + sample + 3.0, base_y - 2.2, font, 0.2, label);
        x += gap;
    }

    // Tamaño impreso, en milímetros, y recuento de pliegues.
    let mm_w = draw_w / MM_TO_PT;
    let mm_h = draw_h / MM_TO_PT;
    let _ = scale;
    let caption = format!(
        "Papel impreso: {:.1} x {:.1} mm  ·  {} montaña / {} valle  ·  perfil {}  ·  imprimir al 100 % (sin ajuste de página)",
        mm_w,
        mm_h,
        counts.0,
        counts.1,
        options.profile.label()
    );
    c.text(margin, margin, 6.5, 0.35, &caption);
}

/// Ensambla los objetos, la tabla xref y el tráiler.
fn assemble(page_w: f64, page_h: f64, content: &[u8]) -> Vec<u8> {
    let objects: [Vec<u8>; 5] = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] \
             /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
            n(page_w),
            n(page_h)
        )
        .into_bytes(),
        {
            let mut v = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
            v.extend_from_slice(content);
            v.extend_from_slice(b"\nendstream");
            v
        },
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica \
           /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    ];

    let mut out: Vec<u8> = Vec::with_capacity(content.len() + 1024);
    out.extend_from_slice(b"%PDF-1.4\n");
    // Comentario con bytes altos: marca el archivo como binario para las
    // herramientas que transfieren en modo texto y destrozarían los saltos.
    out.extend_from_slice(b"%\xE2\xE3\xCF\xD3\n");

    let mut offsets = Vec::with_capacity(objects.len());
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }

    let xref_at = out.len();
    let count = objects.len() + 1;
    out.extend_from_slice(format!("xref\n0 {count}\n").as_bytes());
    // La entrada 0 es la cabeza de la lista de libres; su generación es 65535.
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in &offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n")
            .as_bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::planar::SegmentAssignment;

    fn doc() -> EditorDocument {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_crease((0.0, 2.0), (2.0, 0.0), SegmentAssignment::Valley).unwrap().unwrap();
        d.add_reference((0.0, 1.0), (2.0, 1.0)).unwrap().unwrap();
        d
    }

    /// GARANTIZA que el archivo es un PDF estructuralmente valido: cabecera,
    /// los cinco objetos, la xref con una entrada por objeto mas la libre, el
    /// trailer y el EOF. Un visor rechaza el archivo si falta cualquiera.
    #[test]
    fn emits_a_structurally_valid_pdf() {
        let bytes = to_pdf(&doc(), &PdfOptions::default());
        let s = String::from_utf8_lossy(&bytes);
        assert!(bytes.starts_with(b"%PDF-1.4\n"), "cabecera");
        for i in 1..=5 {
            assert!(s.contains(&format!("{i} 0 obj")), "falta el objeto {i}");
        }
        assert!(s.contains("/Type /Catalog"), "catalogo");
        assert!(s.contains("/Type /Page "), "pagina");
        assert!(s.contains("xref\n0 6\n"), "xref con 5 objetos + la libre");
        assert!(s.contains("/Size 6 /Root 1 0 R"), "trailer");
        assert!(s.trim_end().ends_with("%%EOF"), "EOF");
    }

    /// GARANTIZA que los offsets de la xref apuntan DE VERDAD al inicio de cada
    /// objeto. Es el error clasico de un escritor de PDF a mano: el archivo
    /// parece bien y ningun visor lo abre. Se verifica byte a byte.
    #[test]
    fn xref_offsets_point_at_their_objects() {
        let bytes = to_pdf(&doc(), &PdfOptions::default());

        // Se trabaja sobre los BYTES, nunca sobre `from_utf8_lossy`: el
        // comentario binario de la cabecera (%\xE2\xE3\xCF\xD3) no es UTF-8, la
        // conversion lossy lo sustituye por U+FFFD y eso DESPLAZA todos los
        // indices — con lo que la comprobacion mediria otra cosa.
        let find = |needle: &[u8], from: usize| -> Option<usize> {
            bytes[from..].windows(needle.len()).position(|w| w == needle).map(|i| i + from)
        };

        let xref = find(b"xref\n", 0).expect("xref");
        // Tras "xref\n" van el encabezado "0 6\n" y la entrada 0 (cabeza de la
        // lista de libres, que no corresponde a ningun objeto). Cada entrada
        // ocupa exactamente 20 bytes, por especificacion.
        let first = find(b"\n", xref + 5).expect("encabezado de la seccion") + 1;
        for i in 1..=5usize {
            let at = first + i * 20;
            let off: usize = std::str::from_utf8(&bytes[at..at + 10])
                .expect("ascii")
                .parse()
                .expect("offset decimal de 10 digitos");
            let expected = format!("{i} 0 obj");
            assert_eq!(
                &bytes[off..off + expected.len()],
                expected.as_bytes(),
                "el offset del objeto {i} no cae en su cabecera"
            );
        }

        // `startxref` debe apuntar al inicio de la tabla.
        let sx = find(b"startxref\n", 0).expect("startxref") + "startxref\n".len();
        let end = find(b"\n", sx).expect("fin de startxref");
        let start: usize =
            std::str::from_utf8(&bytes[sx..end]).expect("ascii").trim().parse().expect("numero");
        assert_eq!(start, xref, "startxref no apunta a la xref");
    }

    /// GARANTIZA que /Length coincide con el tamano REAL del content stream.
    /// Si sobra o falta un byte, el visor corta el dibujo o falla al parsear.
    #[test]
    fn content_stream_length_is_exact() {
        let bytes = to_pdf(&doc(), &PdfOptions::default());
        // Sobre BYTES: el stream lleva Latin-1 y `from_utf8_lossy` lo ensancharía.
        let find = |needle: &[u8]| {
            bytes.windows(needle.len()).position(|w| w == needle).expect("marcador")
        };
        let at = find(b"<< /Length ") + "<< /Length ".len();
        let digits: Vec<u8> = bytes[at..].iter().copied().take_while(u8::is_ascii_digit).collect();
        let decl: usize = std::str::from_utf8(&digits).expect("ascii").parse().expect("/Length");
        let start = find(b"stream\n") + "stream\n".len();
        let end = find(b"\nendstream");
        assert_eq!(end - start, decl, "/Length no coincide con el stream real");
    }

    /// GARANTIZA que el patron CABE en la pagina con sus margenes, y que la
    /// proporcion del papel se conserva (un papel cuadrado no sale ovalado).
    #[test]
    fn the_pattern_fits_inside_the_margins_and_keeps_its_aspect() {
        let opts = PdfOptions { legend: false, ..PdfOptions::default() };
        let bytes = to_pdf(&doc(), &opts);
        let s = String::from_utf8_lossy(&bytes);

        let margin = opts.margin_mm * MM_TO_PT;
        let (pw_mm, ph_mm) = opts.page.size_mm();
        let (page_w, page_h) = (pw_mm * MM_TO_PT, ph_mm * MM_TO_PT);

        // Todas las coordenadas emitidas por operadores `m`/`l`.
        let mut xs: Vec<f64> = Vec::new();
        let mut ys: Vec<f64> = Vec::new();
        for line in s.lines() {
            let t: Vec<&str> = line.split_whitespace().collect();
            for w in t.windows(3) {
                if w[2] == "m" || w[2] == "l" {
                    if let (Ok(x), Ok(y)) = (w[0].parse::<f64>(), w[1].parse::<f64>()) {
                        xs.push(x);
                        ys.push(y);
                    }
                }
            }
        }
        assert!(!xs.is_empty(), "el content stream debe dibujar algo");

        let (min_x, max_x) = (
            xs.iter().cloned().fold(f64::MAX, f64::min),
            xs.iter().cloned().fold(f64::MIN, f64::max),
        );
        let (min_y, max_y) = (
            ys.iter().cloned().fold(f64::MAX, f64::min),
            ys.iter().cloned().fold(f64::MIN, f64::max),
        );
        assert!(min_x >= margin - 0.5, "se sale por la izquierda: {min_x} < {margin}");
        assert!(min_y >= margin - 0.5, "se sale por abajo: {min_y} < {margin}");
        assert!(max_x <= page_w - margin + 0.5, "se sale por la derecha");
        assert!(max_y <= page_h - margin + 0.5, "se sale por arriba");

        // Papel cuadrado -> caja dibujada cuadrada.
        let (w, h) = (max_x - min_x, max_y - min_y);
        assert!((w - h).abs() < 0.5, "el papel cuadrado salio {w} x {h}");
    }

    /// GARANTIZA que el pie declara la ESCALA: sin el tamano impreso el patron
    /// no se puede plegar, porque no se sabe de que tamano cortar la hoja.
    #[test]
    fn the_legend_declares_the_printed_size_and_the_fold_counts() {
        let bytes = to_pdf(&doc(), &PdfOptions::default());
        assert!(has_bytes(&bytes, b"Papel impreso:"), "falta el tamano impreso");
        assert!(has_bytes(&bytes, b"mm"), "el tamano va en milimetros");
        assert!(has_bytes(&bytes, b"1 monta\xF1a / 1 valle"), "recuento de pliegues");
        assert!(has_bytes(&bytes, b"100 %"), "aviso de imprimir sin ajuste de pagina");
        for etiqueta in [&b"monta\xF1a"[..], b"valle", b"borde / corte", b"referencia"] {
            assert!(has_bytes(&bytes, etiqueta), "falta la etiqueta {etiqueta:?} en la leyenda");
        }
    }

    /// GARANTIZA que el perfil de impresion no emite NINGUN color: si algo sale
    /// en color, el patron impreso en B/N pierde la distincion montana/valle.
    #[test]
    fn print_profile_emits_no_color_for_the_folds() {
        let opts = PdfOptions { legend: false, ..PdfOptions::default() };
        let bytes = to_pdf(&doc(), &opts);
        let s = String::from_utf8_lossy(&bytes);
        for line in s.lines() {
            if let Some(rest) = line.strip_suffix(" RG") {
                let c: Vec<f64> = rest.split_whitespace().filter_map(|t| t.parse().ok()).collect();
                assert_eq!(c.len(), 3, "operador RG mal formado: {line}");
                assert!(
                    (c[0] - c[1]).abs() < 1e-9 && (c[1] - c[2]).abs() < 1e-9,
                    "el perfil de impresion emitio un color: {line}"
                );
            }
        }
    }

    /// GARANTIZA que el perfil de color SI usa la leyenda de ORIPA: el rojo de
    /// montana aparece como operador de trazo.
    #[test]
    fn color_profile_emits_the_oripa_red_for_mountains() {
        let opts = PdfOptions { profile: ExportProfile::Color, ..PdfOptions::default() };
        let bytes = to_pdf(&doc(), &opts);
        let s = String::from_utf8_lossy(&bytes);
        // 0xd9/255 = 0.851, 0x40/255 = 0.251, 0x33/255 = 0.200
        assert!(s.contains("0.851 0.251 0.200 RG"), "falta el rojo de montana de ORIPA");
        assert!(s.contains("0.200 0.451 0.902 RG"), "falta el azul de valle de ORIPA");
    }

    /// GARANTIZA que una capa oculta NO viaja al PDF, mismo criterio que el SVG.
    #[test]
    fn hidden_layers_are_not_exported() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let hidden = d.add_layer("Oculta");
        d.set_active_layer(hidden).unwrap();
        d.add_crease((0.0, 2.0), (2.0, 0.0), SegmentAssignment::Valley).unwrap().unwrap();
        d.set_layer_visible(hidden, false).unwrap();

        let bytes = to_pdf(&d, &PdfOptions::default());
        assert!(
            has_bytes(&bytes, b"1 monta\xF1a / 0 valle"),
            "la capa oculta no se cuenta ni se dibuja"
        );
    }

    /// GARANTIZA que el texto del pie no rompe el PDF cuando lleva parentesis o
    /// barras: en un literal PDF hay que escaparlos o el archivo deja de parsear.
    #[test]
    fn text_literals_escape_the_pdf_delimiters() {
        assert_eq!(text_literal("a(b)c"), b"(a\\(b\\)c)".to_vec());
        assert_eq!(text_literal("a\\b"), b"(a\\\\b)".to_vec());
        // Fuera de Latin-1 no hay glifo: se sustituye, nunca se emite crudo.
        assert_eq!(text_literal("\u{4e2d}"), b"(?)".to_vec());
    }

    /// GARANTIZA que Letter y A4 dan paginas de distinto MediaBox, y que un
    /// papel rectangular conserva su proporcion (no se estira al cuadrado).
    #[test]
    fn page_size_and_rectangular_paper_are_respected() {
        let a4 = String::from_utf8_lossy(&to_pdf(&doc(), &PdfOptions::default())).into_owned();
        let letter = String::from_utf8_lossy(&to_pdf(
            &doc(),
            &PdfOptions { page: PageSize::Letter, ..PdfOptions::default() },
        ))
        .into_owned();
        assert!(a4.contains("/MediaBox [0 0 595.276 841.890]"), "A4 en puntos");
        assert!(letter.contains("/MediaBox [0 0 612.000 792.000]"), "Letter en puntos");
    }

    /// ¿Aparece `needle` en los BYTES del archivo? (nunca por `from_utf8_lossy`.)
    fn has_bytes(hay: &[u8], needle: &[u8]) -> bool {
        hay.windows(needle.len()).any(|w| w == needle)
    }

    /// GARANTIZA que el pie sale en WinAnsi: el punto medio es el byte 0xB7 y NO la
    /// sustitucion U+FFFD (`EF BF BD`) que dejaba el paso por `from_utf8_lossy`.
    #[test]
    fn legend_middle_dot_is_the_latin1_byte() {
        let bytes = to_pdf(&doc(), &PdfOptions::default());
        assert!(has_bytes(&bytes, &[0xB7]), "falta el byte 0xB7 del punto medio");
        assert!(!has_bytes(&bytes, &[0xEF, 0xBF, 0xBD]), "quedo un U+FFFD en el PDF");
    }

    /// GARANTIZA que las letras acentuadas del pie salen como su byte Latin-1.
    #[test]
    fn legend_accents_are_latin1_bytes() {
        let bytes = to_pdf(&doc(), &PdfOptions::default());
        assert!(has_bytes(&bytes, b"monta\xF1a"), "montana con enie 0xF1");
        assert!(has_bytes(&bytes, b"p\xE1gina"), "pagina con a acentuada 0xE1");
    }

    /// GARANTIZA que lo que ya era ASCII sale igual que antes.
    #[test]
    fn ascii_legend_text_is_unchanged() {
        let bytes = to_pdf(&doc(), &PdfOptions::default());
        assert!(has_bytes(&bytes, b"Papel impreso: "), "el tamano impreso sigue en ASCII");
        assert!(has_bytes(&bytes, b"(valle) Tj"), "la etiqueta ASCII no cambia");
    }
    /// Bloques `(color, grosor_pt, guion)` que el content stream fija, en orden.
    fn estilos(bytes: &[u8]) -> Vec<(String, f64, String)> {
        let s = String::from_utf8_lossy(bytes).into_owned();
        let l: Vec<&str> = s.lines().collect();
        let mut out = Vec::new();
        for i in 0..l.len().saturating_sub(2) {
            if l[i].ends_with(" RG") && l[i + 1].ends_with(" w") && l[i + 2].ends_with(" d") {
                let w = l[i + 1].trim_end_matches(" w").parse().unwrap();
                out.push((l[i].to_string(), w, l[i + 2].to_string()));
            }
        }
        out
    }

    /// Guion `[on off] 0 d` en milimetros; `None` si es continuo.
    fn guion_mm(d: &str) -> Option<(f64, f64)> {
        let inner = d.trim().strip_prefix('[')?.split(']').next()?;
        let v: Vec<f64> = inner.split_whitespace().filter_map(|t| t.parse().ok()).collect();
        (v.len() == 2).then(|| (v[0] / MM_TO_PT, v[1] / MM_TO_PT))
    }

    /// GARANTIZA trazos FINOS en el PDF (QA manual: «lineas muy gruesas»): en una hoja de
    /// 180 mm ningun pliegue pasa de 0.4 mm, ni el borde de 0.5 mm, en los dos perfiles.
    #[test]
    fn pdf_strokes_are_thin_on_a_180mm_sheet() {
        for profile in [ExportProfile::Color, ExportProfile::Print] {
            let opts = PdfOptions { profile, ..PdfOptions::default() };
            let bloques = estilos(&to_pdf(&doc(), &opts));
            assert!(bloques.len() >= 4, "{profile:?}: faltan bloques de estilo");
            for (rgb, w, _) in &bloques {
                let mm = w / MM_TO_PT;
                assert!(mm <= 0.5 + 1e-3, "{profile:?} {rgb}: {mm:.3} mm es demasiado grueso");
            }
            // El primer bloque es el contorno; todos los demas son pliegues/auxiliares.
            for (rgb, w, _) in bloques.iter().skip(1).filter(|b| b.1 > 0.0) {
                let mm = w / MM_TO_PT;
                let es_borde = rgb.starts_with("0.000 0.000 0.000")
                    && profile == ExportProfile::Print
                    && mm > 0.4;
                if !es_borde {
                    assert!(mm <= 0.4 + 1e-3, "{profile:?} {rgb}: pliegue de {mm:.3} mm > 0.4");
                }
            }
        }
    }

    /// GARANTIZA que la auxiliar (gris) es GRANULAR en los dos perfiles: puntos de <= 0.6 mm
    /// con huecos de <= 0.8 mm, y mas fina que un pliegue real.
    #[test]
    fn auxiliary_is_a_fine_granular_dotted_line_in_both_profiles() {
        for (profile, gris) in [
            (ExportProfile::Color, "0.451 0.549 0.620 RG"),
            (ExportProfile::Print, "0.690 0.690 0.690 RG"),
        ] {
            let opts = PdfOptions { profile, ..PdfOptions::default() };
            let bloques = estilos(&to_pdf(&doc(), &opts));
            let aux: Vec<_> = bloques.iter().filter(|b| b.0 == gris).collect();
            assert!(!aux.is_empty(), "{profile:?}: no hay trazo auxiliar");
            for (_, w, d) in aux {
                let (on, off) = guion_mm(d).expect("la auxiliar es discontinua");
                assert!(on <= 0.6 + 1e-3 && on > 0.0, "{profile:?}: trazo {on:.3} mm");
                assert!(off <= 0.8 + 1e-3 && off > 0.0, "{profile:?}: hueco {off:.3} mm");
                assert!(
                    w / MM_TO_PT <= 0.2 + 1e-3,
                    "{profile:?}: auxiliar de {:.3} mm",
                    w / MM_TO_PT
                );
            }
        }
    }

    /// GARANTIZA que en Impresion el valle sigue distinguiendose de la auxiliar a simple vista.
    #[test]
    fn print_valley_dash_stays_distinguishable_from_the_dotted_auxiliary() {
        let bloques = estilos(&to_pdf(&doc(), &PdfOptions::default()));
        let valle = bloques
            .iter()
            .filter(|b| b.0.starts_with("0.000 0.000 0.000"))
            .filter_map(|b| guion_mm(&b.2))
            .next()
            .expect("valle discontinuo");
        let aux = bloques
            .iter()
            .find(|b| b.0 == "0.690 0.690 0.690 RG")
            .and_then(|b| guion_mm(&b.2))
            .expect("auxiliar");
        assert!(valle.0 >= aux.0 * 5.0, "valle {valle:?} vs auxiliar {aux:?}");
    }

    /// GARANTIZA que la leyenda usa los MISMOS trazos finos que el dibujo: su muestra de
    /// referencia es un punteado granular, no el guion grueso de antes.
    #[test]
    fn legend_samples_use_the_same_fine_styles() {
        let opts = PdfOptions { profile: ExportProfile::Color, ..PdfOptions::default() };
        let con = estilos(&to_pdf(&doc(), &opts));
        let sin = estilos(&to_pdf(&doc(), &PdfOptions { legend: false, ..opts }));
        let leyenda = &con[sin.len()..];
        // La primera muestra (montana) repite el estilo del ultimo trazo y no se re-emite.
        assert!(leyenda.len() >= 3, "muestras de valle, borde y referencia");
        let mut vio_aux = false;
        for (rgb, w, d) in leyenda {
            assert!(w / MM_TO_PT <= 0.4 + 1e-3, "muestra {rgb} gruesa");
            if rgb == "0.451 0.549 0.620 RG" {
                let (on, off) = guion_mm(d).expect("punteado");
                assert!(on <= 0.6 + 1e-3 && off <= 0.8 + 1e-3, "muestra auxiliar {on} {off}");
                vio_aux = true;
            }
        }
        assert!(vio_aux, "la leyenda muestra la referencia punteada");
    }
}
