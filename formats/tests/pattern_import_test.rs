//! Integración Front D (Fase 4, tareas 4.8/4.9/4.10): `.cp` real → documento
//! editable y PLEGABLE, cableando `formats::cp::parse` con
//! `editor_core::import::document_from_crease_pattern_with`; y regresión del
//! round-trip FOLD tras Front C (Fase 3) usando la nueva firma
//! `formats::fold::FoldOutcome`.
//!
//! Vive en `formats/tests` porque `formats` YA depende de `editor-core` y de
//! `engine` en dependencias normales, así que desde aquí se ven las dos
//! puntas del cable sin inventar nada. Ponerlo en `editor-core/tests` exigía
//! un `dev-dependency` de `editor-core` sobre `formats` — un ciclo que Cargo
//! tolera pero que INVIERTE la capa declarada del repo (`engine` →
//! `editor-core` → `formats` → `client`). Un ciclo legal sigue siendo un
//! ciclo, y aquí no hacía ninguna falta.

use editor_core::document::EditorDocument;
use editor_core::import::{
    document_from_crease_pattern_with, ImportNote, ImportOptions, PaperFallback,
};
use engine::planar::SegmentAssignment;
use formats::cp::parse as parse_cp;
use formats::fold::{from_fold, to_fold};

/// GARANTIZA (tarea 4.8/4.9): un `.cp` real de ORIPA SIN contorno `Border`
/// declarado — el caso más común de los patrones de la comunidad, ver
/// Decisión 5 de `design.md` — importa con el fallback de caja envolvente y
/// produce un documento cuyo `CreasePattern` reconstruido PLIEGA: las cuatro
/// medias-diagonales comparten el vértice central al re-planarizar (por
/// POSICIÓN, no por índice — ver el límite declarado en `formats::cp`).
#[test]
fn cp_real_produce_documento_plegable() {
    // Vértice tipo "base preliminar": dos diagonales de un cuadrado unidad,
    // cada una partida en dos líneas `.cp` independientes desde el centro
    // (0.5, 0.5) — así como un exportador de ORIPA las escribiría, sin
    // fusionar sus extremos por índice.
    let cp_text = "\
2 0.5 0.5 0.0 0.0
3 0.5 0.5 1.0 0.0
2 0.5 0.5 1.0 1.0
3 0.5 0.5 0.0 1.0
";
    let outcome = parse_cp(cp_text);
    assert!(outcome.notes.is_empty(), "fixture bien formada: sin líneas rotas ni código 9");
    assert_eq!(outcome.cp.creases.len(), 4, "las 4 medias-diagonales, una por línea");

    let imported = document_from_crease_pattern_with(
        &outcome.cp,
        &ImportOptions {
            grid_divisions: 8,
            paper_fallback: PaperFallback::BoundingBox,
            roles: None,
        },
    )
    .expect(".cp sin contorno Border declarado importa igual, con la caja envolvente");
    assert!(
        imported.notes.contains(&ImportNote::PaperInferred { from_bbox: true }),
        "el papel inferido se avisa siempre, nunca en silencio"
    );

    let rebuilt = imported
        .document
        .to_crease_pattern()
        .expect("el documento importado planariza: las medias-diagonales se sueldan por posición");
    let folds = rebuilt.creases.iter().filter(|c| c.assignment.is_fold()).count();
    assert_eq!(
        folds, 4,
        "las cuatro medias-diagonales sobreviven como pliegues montaña/valle: el documento pliega"
    );
}

/// GARANTIZA (tarea 4.10, regresión tras Front C): el pipeline COMPLETO
/// documento → CP → FOLD → CP → documento sigue siendo la identidad (en
/// número de pliegues) con la nueva firma `FoldOutcome` de
/// `formats::fold::from_fold` — Front C cambió `from_fold` para devolver
/// `{ cp, notes }` en vez de un `CreasePattern` desnudo, y este test es la
/// red de seguridad de que `editor-core` sigue sabiendo consumirlo.
#[test]
fn fold_roundtrip_no_regresa_tras_front_c() {
    let mut doc1 = EditorDocument::new(2.0, 8).unwrap();
    doc1.add_crease((1.0, 0.0), (1.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
    doc1.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
    let cp1 = doc1.to_crease_pattern().expect("planariza");

    let fold_text = to_fold(&cp1);
    let outcome = from_fold(&fold_text).expect("el FOLD recién exportado se re-importa");
    assert!(outcome.notes.is_empty(), "sin frame_unit declarado, from_fold no reporta nada");

    let imported = document_from_crease_pattern_with(
        &outcome.cp,
        &ImportOptions { grid_divisions: 8, paper_fallback: PaperFallback::Strict, roles: None },
    )
    .expect("el CP re-importado SÍ tiene un lazo Border: el modo ESTRICTO basta");
    let cp2 = imported.document.to_crease_pattern().expect("re-planariza");

    let folds1 = cp1.creases.iter().filter(|c| c.assignment.is_fold()).count();
    let folds2 = cp2.creases.iter().filter(|c| c.assignment.is_fold()).count();
    assert_eq!(
        folds1, folds2,
        "el número de pliegues sobrevive el pipeline documento→FOLD→documento"
    );
    // Cada trazo se PARTE en el cruce al planarizar (mismo criterio que
    // `import::tests::import_translates_simplifies_and_drops_border`): los
    // 2 trazos crudos (vertical + horizontal) cruzándose en el centro dan 4
    // medias creases, no 2.
    assert_eq!(
        folds1, 4,
        "sanity: los 2 trazos cruzados se parten en 4 medias creases al planarizar"
    );
}
