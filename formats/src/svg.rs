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

use crate::style::{stroke_for, ExportProfile, Stroke, BASE_WIDTH};
use editor_core::document::{EditorDocument, ElementKind};

/// SVG del documento en el perfil de color (la leyenda de ORIPA), que es el
/// convenio que otro software del ecosistema espera al abrir el archivo.
pub fn to_svg(document: &EditorDocument) -> String {
    to_svg_with(document, ExportProfile::Color)
}

/// SVG del documento bajo el perfil indicado (solo capas VISIBLES: el export
/// refleja lo que se ve; para la geometría completa está el FOLD).
pub fn to_svg_with(document: &EditorDocument, profile: ExportProfile) -> String {
    let (w, h) = document.paper_extent();
    let paper = document.paper_size();
    let base = paper * BASE_WIDTH;

    let mut out = String::new();
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" \
         width=\"{w}\" height=\"{h}\">\n<g transform=\"translate(0,{h}) scale(1,-1)\" \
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
            let stroke = match e.kind {
                ElementKind::Crease { assignment, .. } => stroke_for(assignment),
                ElementKind::Reference { .. } => Stroke::Auxiliary,
            };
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
