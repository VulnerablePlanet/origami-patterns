//! Export SVG del documento del editor (Fase 6.5): autocontenido, con el
//! MISMO convenio de color que el lienzo (montaña roja, valle azul, corte
//! ámbar, referencia gris azulado, contorno del papel gris cálido). El eje
//! `y` del SVG crece hacia abajo: se emite un `transform` de volteo para
//! que el patrón se vea como en el editor.

use editor_core::document::{EditorDocument, ElementKind};
use engine::planar::SegmentAssignment;

const MOUNTAIN: &str = "#d94033";
const VALLEY: &str = "#3373e6";
const CUT: &str = "#cc8c26";
const REFERENCE: &str = "#738c9e";
const PAPER: &str = "#bfbaae";

/// SVG del documento (solo capas VISIBLES: el export refleja lo que se ve;
/// para la geometría completa está el FOLD).
pub fn to_svg(document: &EditorDocument) -> String {
    let (w, h) = document.paper_extent();
    let stroke = document.paper_size() * 0.006;
    let mut out = String::new();
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {w} {h}\" \
         width=\"{w}\" height=\"{h}\">\n<g transform=\"translate(0,{h}) scale(1,-1)\" \
         stroke-linecap=\"round\" fill=\"none\">\n"
    ));
    // Contorno del papel.
    let outline = document.paper_outline();
    let points: Vec<String> = outline.iter().map(|(x, y)| format!("{x},{y}")).collect();
    out.push_str(&format!(
        "<polygon points=\"{}\" stroke=\"{PAPER}\" stroke-width=\"{stroke}\"/>\n",
        points.join(" ")
    ));
    for e in document.elements() {
        if !document.element_visible(e) {
            continue;
        }
        let (p1, p2) = e.kind.endpoints();
        let (color, dash) = match e.kind {
            ElementKind::Crease { assignment: SegmentAssignment::Mountain, .. } => (MOUNTAIN, ""),
            ElementKind::Crease { assignment: SegmentAssignment::Valley, .. } => (VALLEY, ""),
            ElementKind::Crease { assignment: SegmentAssignment::Cut, .. } => (CUT, ""),
            ElementKind::Reference { .. } => {
                (REFERENCE, " stroke-dasharray=\"0.04 0.04\"")
            }
        };
        out.push_str(&format!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{color}\" \
             stroke-width=\"{stroke}\"{dash}/>\n",
            p1.0, p1.1, p2.0, p2.1
        ));
    }
    out.push_str("</g>\n</svg>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::document::EditorDocument;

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
        assert!(svg.contains(MOUNTAIN), "montaña visible");
        assert!(svg.contains("stroke-dasharray"), "referencia a trazos");
        assert!(!svg.contains(VALLEY), "la capa oculta NO se exporta");
        assert!(svg.contains("viewBox=\"0 0 2 2\""));
    }
}
