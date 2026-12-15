//! Export SVG del documento del editor (Fase 6.5): autocontenido, en el
//! convenio de la comunidad definido en [`crate::style`] — el mismo que el PDF
//! y el PNG.
//!
//! El eje `y` del SVG crece hacia ABAJO mientras que el del documento crece
//! hacia arriba: se emite un `transform` de volteo para que el patrón se vea
//! como en el editor. (El PDF no necesita ese volteo; su origen ya está abajo
//! a la izquierda.)
//!
//! ## Qué cambió respecto a la Fase 6.5
//!
//! Este export nació copiando la paleta del LIENZO, y ahí se desviaba del
//! convenio de ORIPA en dos trazos: el corte iba ámbar y el contorno del papel
//! gris cálido, cuando la leyenda de la comunidad los pinta NEGROS a ambos
//! («the edges of the paper or cuts»). Esa desviación es correcta en pantalla
//! —sobre un lienzo oscuro el negro desaparece— pero un export lo lee otro
//! origamista y otro software. Con el perfil, la pantalla conserva su paleta y
//! el archivo habla el idioma de la comunidad.

use crate::style::{stroke_for_element, ExportProfile, Stroke, BASE_WIDTH};
use editor_core::document::EditorDocument;

/// Marca que el perfil de IMPRESIÓN pone en la etiqueta `<svg>` (11.6b): en ese perfil la montaña
/// es negra continua como el contorno, y solo con la marca sabe `svg_import` que el negro continuo
/// de DENTRO del papel es montaña (lo mismo que hace el import del PDF). Sin ella, un SVG ajeno se
/// lee como siempre.
pub const PRINT_MARK: &str = " data-origami-patterns=\"impresion\"";

/// Cómo se compone el SVG.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SvgOptions {
    pub profile: ExportProfile,
    /// Lado MAYOR del dibujo, en milímetros. El otro sale de la proporción del
    /// papel. Ver [`to_svg_with_options`] para por qué esto no es opcional.
    pub long_side_mm: f64,
}

impl Default for SvgOptions {
    /// 180 mm: el mismo tamaño al que sale el patrón en el PDF por defecto (A4
    /// con 15 mm de margen), para que los dos exports impriman igual.
    fn default() -> Self {
        SvgOptions { profile: ExportProfile::Color, long_side_mm: 180.0 }
    }
}

/// SVG del documento en el perfil de color (la leyenda de ORIPA), que es el
/// convenio que otro software del ecosistema espera al abrir el archivo.
pub fn to_svg(document: &EditorDocument) -> String {
    to_svg_with_options(document, &SvgOptions::default())
}

/// SVG del documento bajo el perfil indicado, al tamaño por defecto.
pub fn to_svg_with(document: &EditorDocument, profile: ExportProfile) -> String {
    to_svg_with_options(document, &SvgOptions { profile, ..SvgOptions::default() })
}

/// SVG del documento (solo capas VISIBLES: el export refleja lo que se ve;
/// para la geometría completa está el FOLD).
///
/// ## Por qué `width`/`height` van en MILÍMETROS y no en unidades del papel
///
/// Hasta aquí este export emitía `width="{w}" height="{h}"` con las unidades
/// del documento — para un papel de lado 2.0, literalmente `width="2"`. Y un
/// `width` sin unidad son PÍXELES: el archivo declaraba un lienzo de 2×2 px con
/// el patrón entero dentro. Un editor vectorial lo disimula porque hace *zoom
/// to fit* al abrir, pero un navegador lo dibuja tal cual y parece una página
/// en blanco — el código está ahí, medido en dos píxeles.
///
/// El `viewBox` sigue en unidades del papel (es el sistema de coordenadas del
/// dibujo); `width`/`height` declaran el tamaño FÍSICO al que se imprime, igual
/// que hace el pie del PDF. La proporción del papel se conserva.
pub fn to_svg_with_options(document: &EditorDocument, options: &SvgOptions) -> String {
    let profile = options.profile;
    let (w, h) = document.paper_extent();
    let paper = document.paper_size();
    let base = paper * BASE_WIDTH;

    // Tamaño físico: el lado mayor manda y el otro sale de la proporción, de
    // modo que un papel rectangular nunca se estira.
    let longest = w.max(h);
    let k = if longest > 0.0 { options.long_side_mm / longest } else { 1.0 };
    let (mm_w, mm_h) = (w * k, h * k);

    let mut out = String::new();
    let marca = if profile == ExportProfile::Print { PRINT_MARK } else { "" };
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" \
         width=\"{mm_w:.3}mm\" height=\"{mm_h:.3}mm\"{marca}>\n\
         <g transform=\"translate(0,{h}) scale(1,-1)\" \
         stroke-linecap=\"round\" fill=\"none\">\n"
    ));

    let attrs = |stroke: Stroke| -> String {
        let st = profile.style(stroke);
        let (r, g, b) = st.rgb;
        let dash = match st.dash {
            Some((on, off)) => {
                format!(" stroke-dasharray=\"{} {}\"", on * paper, off * paper)
            }
            None => String::new(),
        };
        format!(
            "stroke=\"#{r:02x}{g:02x}{b:02x}\" stroke-width=\"{}\"{dash}",
            base * st.width_factor
        )
    };

    // Contorno del papel, con el trazo de borde.
    let points: Vec<String> =
        document.paper_outline().iter().map(|(x, y)| format!("{x},{y}")).collect();
    out.push_str(&format!(
        "<polygon points=\"{}\" {}/>\n",
        points.join(" "),
        attrs(Stroke::Border)
    ));

    // Mismo orden que el PDF y el PNG: las auxiliares al fondo y las montañas
    // arriba, de modo que un pliegue nunca queda tapado por una construcción.
    // En SVG el orden del documento ES el orden de pintado.
    let order = [Stroke::Auxiliary, Stroke::Border, Stroke::Valley, Stroke::Mountain];
    for target in order {
        let a = attrs(target);
        for e in document.elements() {
            if !document.element_visible(e) {
                continue;
            }
            let stroke = stroke_for_element(e);
            if stroke != target {
                continue;
            }
            let (p1, p2) = e.kind.endpoints();
            out.push_str(&format!(
                "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" {a}/>\n",
                p1.0, p1.1, p2.0, p2.1
            ));
        }
    }

    out.push_str("</g>\n</svg>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::document::EditorDocument;
    use engine::planar::SegmentAssignment;

    /// GARANTIZA: el SVG contiene el contorno, los elementos VISIBLES con su
    /// color canónico, excluye capas ocultas, y las referencias van a trazos.
    #[test]
    fn svg_reflects_visible_elements_with_canonical_colors() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_reference((0.0, 1.0), (2.0, 1.0)).unwrap().unwrap();
        let hidden = d.add_layer("Oculta");
        d.set_active_layer(hidden).unwrap();
        d.add_crease((0.0, 2.0), (2.0, 0.0), SegmentAssignment::Valley).unwrap().unwrap();
        d.set_layer_visible(hidden, false).unwrap();

        let svg = to_svg(&d);
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains("<polygon"), "contorno del papel");
        assert!(svg.contains("#d94033"), "montaña roja de ORIPA");
        assert!(svg.contains("stroke-dasharray"), "referencia a trazos");
        assert!(!svg.contains("#3373e6"), "la capa oculta NO se exporta");
        assert!(svg.contains("viewBox=\"0 0 2 2\""));
    }

    /// GARANTIZA que el SVG declara un tamano FISICO y no las unidades del
    /// papel. Es una regresion real de la Fase 6.5: emitia `width="2"` para un
    /// papel de lado 2.0, y un `width` sin unidad son PIXELES — el archivo
    /// declaraba un lienzo de 2x2 px con el patron entero dentro, que en un
    /// navegador se ve como una pagina en blanco.
    #[test]
    fn declares_a_physical_size_not_document_units() {
        let d = EditorDocument::new(2.0, 8).unwrap();
        let svg = to_svg(&d);

        assert!(svg.contains("viewBox=\"0 0 2 2\""), "el viewBox SI va en unidades del papel");
        assert!(!svg.contains("width=\"2\""), "width en unidades del papel = 2 pixeles");
        assert!(svg.contains("width=\"180.000mm\""), "lado mayor al tamano pedido");
        assert!(svg.contains("height=\"180.000mm\""), "papel cuadrado -> alto igual");
    }

    /// GARANTIZA que un papel RECTANGULAR no se estira: el lado mayor toma el
    /// tamano pedido y el menor sale de la proporcion.
    #[test]
    fn rectangular_paper_keeps_its_aspect_in_millimetres() {
        let d = EditorDocument::with_rect_paper(4.0, 2.0, 8).unwrap();
        let svg =
            to_svg_with_options(&d, &SvgOptions { long_side_mm: 100.0, ..SvgOptions::default() });
        assert!(svg.contains("width=\"100.000mm\""), "el lado mayor manda");
        assert!(svg.contains("height=\"50.000mm\""), "proporcion 2:1 conservada");
    }

    /// GARANTIZA que el export sigue la leyenda de ORIPA y NO la paleta del
    /// lienzo: el contorno del papel y el corte salen NEGROS, no ambar ni gris
    /// calido como los pintaba la version de la Fase 6.5.
    #[test]
    fn border_and_cut_follow_oripa_not_the_canvas_palette() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.add_crease((0.5, 1.0), (1.5, 1.0), SegmentAssignment::Cut).unwrap().unwrap();

        let svg = to_svg(&d);
        assert!(svg.contains("#000000"), "borde y corte en negro");
        assert!(!svg.contains("#cc8c26"), "el ambar del lienzo no debe viajar al export");
        assert!(!svg.contains("#bfbaae"), "el gris calido del lienzo tampoco");
    }

    /// GARANTIZA que el perfil de impresion no emite NINGUN color en el SVG:
    /// cada trazo es gris puro. Es la misma invariante que verifica el PDF.
    #[test]
    fn print_profile_emits_no_color() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_crease((0.0, 2.0), (2.0, 0.0), SegmentAssignment::Valley).unwrap().unwrap();

        let svg = to_svg_with(&d, ExportProfile::Print);
        for token in svg.split("stroke=\"#").skip(1) {
            let hex = &token[..6];
            let (r, g, b) = (&hex[0..2], &hex[2..4], &hex[4..6]);
            assert!(r == g && g == b, "el perfil de impresion emitio un color: #{hex}");
        }
        // Y montana y valle siguen distinguiendose por el guion.
        assert!(svg.contains("stroke-dasharray"), "el valle va discontinuo en impresion");
    }
}
