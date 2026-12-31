//! Un papel redondo sale a un archivo y vuelve redondo, con sus pliegues hasta el borde.

use editor_core::document::EditorDocument;
use editor_core::generators::{radial_star, round_twist};
use editor_core::import::{document_from_crease_pattern_with, ImportOptions, PaperFallback};
use engine::cp::CreasePattern;

fn vuelve(nombre: &str, original: &EditorDocument, cp: &CreasePattern) {
    let options = ImportOptions {
        grid_divisions: 8,
        paper_fallback: PaperFallback::BoundingBox,
        roles: None,
    };
    let doc = document_from_crease_pattern_with(cp, &options).expect("importa").document;
    assert!(doc.round_paper().is_some(), "{nombre}: el papel ya no es redondo");
    assert_eq!(doc.len(), original.len(), "{nombre}: pliegues");
    let caras = |d: &EditorDocument| d.to_crease_pattern().map(|cp| cp.faces.len());
    assert_eq!(caras(&doc).ok(), caras(original).ok(), "{nombre}: caras");
}

#[test]
fn un_papel_redondo_vuelve_de_un_archivo() {
    for doc in [radial_star(14, 2.0).unwrap(), round_twist(5, 0.3, 30.0, 3.0).unwrap()] {
        let cp = doc.to_crease_pattern().unwrap();
        let fold = formats::fold::from_fold(&formats::fold::to_fold(&cp)).expect("lee FOLD");
        vuelve("FOLD", &doc, &fold.cp);
        vuelve(".cp", &doc, &formats::cp::parse(&formats::cp::to_cp(&cp)).cp);
    }
}
