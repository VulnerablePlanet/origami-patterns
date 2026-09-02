//! Genera muestras del export a PDF en los dos perfiles, para inspeccionarlas
//! con un visor real — lo único que ningún test automático puede comprobar: que
//! el patrón SE VEA bien impreso.
//!
//! ```text
//! cargo run -p formats --example export_pdf -- <directorio>
//! ```

use editor_core::document::EditorDocument;
use engine::planar::SegmentAssignment::{Cut, Mountain, Valley};
use formats::pdf::{to_pdf, PdfOptions};
use formats::style::ExportProfile;

/// Patrón de demostración con los CUATRO trazos que el export distingue, para
/// poder juzgar la leyenda y el contraste entre perfiles de un vistazo.
fn demo() -> EditorDocument {
    let s = 2.0;
    let mut d = EditorDocument::new(s, 8).unwrap();
    let h = s / 2.0;

    // Diagonales: montaña.
    d.add_crease((0.0, 0.0), (s, s), Mountain).unwrap().unwrap();
    d.add_crease((0.0, s), (s, 0.0), Mountain).unwrap().unwrap();

    // Rombo de los puntos medios: valle.
    d.add_crease((h, 0.0), (s, h), Valley).unwrap().unwrap();
    d.add_crease((s, h), (h, s), Valley).unwrap().unwrap();
    d.add_crease((h, s), (0.0, h), Valley).unwrap().unwrap();
    d.add_crease((0.0, h), (h, 0.0), Valley).unwrap().unwrap();

    // Un corte kirigami interior: debe salir NEGRO, como el contorno.
    d.add_crease((h * 0.6, h), (h * 1.4, h), Cut).unwrap().unwrap();

    // Referencias: la retícula de tercios, que no pliega.
    d.add_reference((0.0, s / 3.0), (s, s / 3.0)).unwrap().unwrap();
    d.add_reference((0.0, 2.0 * s / 3.0), (s, 2.0 * s / 3.0)).unwrap().unwrap();

    d
}

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".to_string());
    let d = demo();

    for (profile, name) in [
        (ExportProfile::Print, "patron-impresion.pdf"),
        (ExportProfile::Color, "patron-color.pdf"),
    ] {
        let bytes = to_pdf(&d, &PdfOptions { profile, ..PdfOptions::default() });
        let path = format!("{dir}/{name}");
        std::fs::write(&path, &bytes).expect("no se pudo escribir el PDF");
        println!("{path}  ({} bytes, perfil {})", bytes.len(), profile.label());
    }
}
