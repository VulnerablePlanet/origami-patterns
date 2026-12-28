//! El contrato que ve un agente externo (ADR-0017).

use agent_tools::compute::{self, FigureRequest, GenerateRequest};
use agent_tools::edit::{apply_edits, EditOp, FoldKind, LineKind, Pt};
use agent_tools::tree::{draw_tree, PictureFrame, SkeletonRequest};
use agent_tools::view::{document_view, revision, DocumentQuery};
use agent_tools::ErrorCode;
use editor_core::document::{EditorDocument, ElementKind};
use serde_json::json;

fn sheet() -> EditorDocument {
    EditorDocument::new(2.0, 8).unwrap()
}

fn line(from: (f64, f64), to: (f64, f64), kind: LineKind) -> EditOp {
    EditOp::AddLine { from: Pt { x: from.0, y: from.1 }, to: Pt { x: to.0, y: to.1 }, kind }
}

fn edited(doc: &EditorDocument, ops: &[EditOp]) -> (EditorDocument, Vec<u64>) {
    apply_edits(doc, ops).unwrap()
}

/// GARANTIZA que el JSON que escribe un agente es el del contrato, y que un campo mal escrito se
/// rechaza en vez de ignorarse.
#[test]
fn el_json_de_un_agente_se_lee_y_los_campos_desconocidos_se_rechazan() {
    let op: EditOp = serde_json::from_value(json!({
        "op": "add_line", "from": {"x": 0, "y": 0}, "to": {"x": 2, "y": 2}, "kind": "valley"
    }))
    .unwrap();
    assert_eq!(op, line((0.0, 0.0), (2.0, 2.0), LineKind::Valley));
    let typo = json!({"op": "delete", "ids": [1], "force": true});
    assert!(serde_json::from_value::<EditOp>(typo).is_err());
}

/// GARANTIZA todo o nada: la segunda operación falla y la primera no deja rastro.
#[test]
fn un_lote_que_falla_no_cambia_nada_y_dice_cual_fallo() {
    let doc = sheet();
    let ops = [line((0.0, 0.0), (2.0, 2.0), LineKind::Valley), EditOp::Delete { ids: vec![999] }];
    let err = apply_edits(&doc, &ops).unwrap_err();
    assert_eq!(err.code, ErrorCode::NotFound);
    assert!(err.message.starts_with("operations[1]"), "{}", err.message);
    assert!(doc.is_empty());
}

/// GARANTIZA que nada se recorta en silencio: fuera del papel es un error, al dibujar y al mover.
#[test]
fn fuera_del_papel_es_un_error_y_no_un_recorte() {
    let doc = sheet();
    let err = apply_edits(&doc, &[line((0.0, 0.0), (3.0, 1.0), LineKind::Valley)]).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
    let (doc, ids) = edited(&doc, &[line((1.0, 0.0), (1.0, 2.0), LineKind::Valley)]);
    let err = apply_edits(&doc, &[EditOp::Translate { ids, dx: 5.0, dy: 0.0 }]).unwrap_err();
    assert_eq!(err.code, ErrorCode::InvalidInput);
}

/// GARANTIZA el IMÁN: un vértice irracional leído con los decimales de `get_document` sirve para
/// dibujar hasta él, y el patrón CIERRA. Sin imán quedaría un pliegue colgante.
#[test]
fn dibujar_hasta_un_vertice_leido_con_pocos_decimales_cierra_el_patron() {
    let x = 2.0 - 2f64.sqrt();
    let (doc, _) = edited(
        &sheet(),
        &[
            line((x, 0.0), (1.0, 1.234_567), LineKind::Valley),
            line((1.0, 1.234_567), (2.0, 1.1), LineKind::Mountain),
            line((1.0, 1.234_567), (0.3, 2.0), LineKind::Valley),
        ],
    );
    let view = document_view(&doc, &DocumentQuery::default()).unwrap();
    let vertex = view.elements[0].to;
    let ops = [EditOp::AddLine {
        from: Pt { x: vertex.x + 4e-7, y: vertex.y - 4e-7 },
        to: Pt { x: 0.0, y: 0.7 },
        kind: LineKind::Valley,
    }];
    let (doc, ids) = edited(&doc, &ops);
    let ElementKind::Crease { p1, .. } = doc.element(ids[0]).unwrap().kind else { panic!() };
    assert_eq!(p1, (1.0, 1.234_567), "exactamente el vértice que ya había");
    assert!(compute::validate(&doc).closes);
}

/// GARANTIZA que un extremo a mitad de otra línea cae SOBRE ella.
#[test]
fn un_extremo_junto_a_una_linea_cae_sobre_ella() {
    let (doc, _) = edited(&sheet(), &[line((0.0, 0.1), (2.0, 1.77), LineKind::Valley)]);
    let y = 0.1 + 0.6 * (1.77 - 0.1) / 2.0;
    let (doc, _) = edited(&doc, &[line((0.6, y + 5e-5), (0.61, 2.0), LineKind::Valley)]);
    assert!(compute::validate(&doc).closes);
}

/// GARANTIZA que la revisión cambia con cualquier edición y vuelve al deshacer.
#[test]
fn la_revision_identifica_el_estado() {
    let doc = sheet();
    let (next, _) = edited(&doc, &[line((0.0, 0.0), (2.0, 2.0), LineKind::Reference)]);
    assert_ne!(revision(&doc), revision(&next), "una referencia no pliega, pero es un cambio");
    assert_eq!(revision(&doc), revision(&doc.clone()));
}

/// GARANTIZA la paginación: sin huecos ni repetidos, y el resumen solo si se pide.
#[test]
fn la_lista_se_pagina_y_el_resumen_puede_ir_solo() {
    let ops: Vec<EditOp> = (1..=7)
        .map(|k| line((0.25 * k as f64, 0.0), (0.25 * k as f64, 2.0), LineKind::Valley))
        .collect();
    let (doc, ids) = edited(&sheet(), &ops);
    let page = |offset| {
        let q = DocumentQuery { offset: Some(offset), limit: Some(3), ..Default::default() };
        document_view(&doc, &q).unwrap()
    };
    let (mut seen, mut next) = (Vec::new(), Some(0));
    while let Some(offset) = next {
        let p = page(offset);
        seen.extend(p.elements.iter().map(|e| e.id));
        next = p.next_offset;
    }
    assert_eq!(seen, ids);
    let q = DocumentQuery { elements: Some(false), ..Default::default() };
    let summary = document_view(&doc, &q).unwrap();
    assert!(summary.elements.is_empty() && summary.next_offset.is_none());
    assert_eq!((summary.counts.valley, summary.matching), (7, 7));
}

/// GARANTIZA que `validate` localiza el fallo: la cruz 2M+2V viola Maekawa en el centro.
#[test]
fn validar_dice_que_falla_y_donde() {
    let (doc, ids) = edited(
        &sheet(),
        &[
            line((1.0, 0.0), (1.0, 2.0), LineKind::Mountain),
            line((0.0, 1.0), (2.0, 1.0), LineKind::Valley),
        ],
    );
    let v = compute::validate(&doc);
    assert!(v.closes && !v.locally_flat_foldable);
    assert_eq!((v.kawasaki_failures, v.maekawa_failures), (0, 1));
    assert_eq!(v.problems[0].at, Some(Pt { x: 1.0, y: 1.0 }));
    // Y `set_kind` cambia de verdad el trazo.
    let (doc, _) = edited(&doc, &[EditOp::SetKind { ids: vec![ids[0]], kind: FoldKind::Valley }]);
    let q = DocumentQuery { elements: Some(false), ..Default::default() };
    assert_eq!(document_view(&doc, &q).unwrap().counts.valley, 2);
}

/// GARANTIZA que cada fallo trae los DATOS para corregirlo: qué trazos llegan al vértice, los
/// sectores entre ellos y lo que se desvía.
#[test]
fn un_fallo_trae_los_trazos_y_los_angulos() {
    let (doc, ids) = edited(
        &sheet(),
        &[
            line((1.0, 1.0), (2.0, 1.0), LineKind::Mountain),
            line((1.0, 1.0), (1.0, 2.0), LineKind::Mountain),
            line((1.0, 1.0), (0.0, 1.0), LineKind::Mountain),
            line((1.0, 1.0), (0.0, 0.0), LineKind::Valley),
        ],
    );
    let v = compute::validate(&doc);
    let vertex = v.problems.iter().find(|p| p.rule == "kawasaki").unwrap().vertex.clone().unwrap();
    assert_eq!(
        vertex.lines.iter().map(|l| l.id.unwrap()).collect::<Vec<_>>(),
        [ids[3], ids[0], ids[1], ids[2]]
    );
    assert_eq!(vertex.lines[0].direction, 225.0);
    assert_eq!(vertex.sectors, [135.0, 90.0, 90.0, 45.0]);
    assert_eq!(vertex.angle_error, Some(90.0));
    // Girar una sola línea hasta ahí bastaría: 270, 0, 90 y 180 son cuatro ángulos rectos.
    assert_eq!(vertex.lines[0].needed_direction, Some(270.0));
    assert_eq!((vertex.mountains, vertex.valleys), (3, 1));

    // El mismo detalle cuando no se pueden calcular los montes y valles.
    let err = compute::assign_folds(&doc, false, || true).unwrap_err();
    assert_eq!(err.code, ErrorCode::Unsolvable);
    let at = |p: &&compute::Problem| p.at == Some(Pt { x: 1.0, y: 1.0 });
    let culprit = err.problems.iter().find(at).unwrap();
    assert_eq!(culprit.rule, "kawasaki");
    assert_eq!(culprit.vertex.as_ref().unwrap().sectors, vertex.sectors);
}

/// GARANTIZA que el cálculo de montes y valles arregla esa cruz sin tocar el original.
#[test]
fn asignar_montes_y_valles_deja_un_patron_que_pliega_localmente() {
    let (doc, _) = edited(
        &sheet(),
        &[
            line((1.0, 0.0), (1.0, 2.0), LineKind::Mountain),
            line((0.0, 1.0), (2.0, 1.0), LineKind::Mountain),
        ],
    );
    let before = revision(&doc);
    let (next, summary) = compute::assign_folds(&doc, false, || true).unwrap();
    assert!(compute::validate(&next).locally_flat_foldable, "{summary:?}");
    assert_eq!(revision(&doc), before);
    let stopped = compute::assign_folds(&doc, false, || false).unwrap_err();
    assert_eq!(stopped.code, ErrorCode::Timeout);
}

/// GARANTIZA los generadores por defecto y que un tamaño disparatado se rechaza ANTES de calcular.
#[test]
fn los_generadores_producen_patrones_que_cierran() {
    for req in [
        GenerateRequest::Blank { width: 3.0, height: 2.0 },
        GenerateRequest::Miura { columns: 3, rows: 3, angle_degrees: None, scale: None },
        GenerateRequest::Accordion { panels: 4, panel_width: 1, height: 2, pitch: 0.5 },
        GenerateRequest::Waterbomb { cells: 2, cell_size: 1.0 },
        GenerateRequest::Star { flaps: 4, flap_length: 1.0 },
    ] {
        let doc = compute::generate(&req).unwrap_or_else(|e| panic!("{req:?}: {e}"));
        assert!(compute::validate(&doc).closes, "{req:?}");
    }
    let huge = GenerateRequest::Waterbomb { cells: 1_000_000, cell_size: 1.0 };
    assert_eq!(compute::generate(&huge).unwrap_err().code, ErrorCode::InvalidInput);
}

fn figure(json: serde_json::Value) -> FigureRequest {
    serde_json::from_value(json).unwrap()
}

/// GARANTIZA el camino de la FORMA al patrón: un cuadrúpedo descrito con palabras da un patrón
/// que pliega plano (certificado aparte), simétrico y con las longitudes pedidas; el árbol queda
/// en el documento para que el usuario lo retoque, y diseñar otra vez sin `parts` lo usa.
#[test]
fn una_figura_con_palabras_da_un_patron_simetrico_que_pliega_plano() {
    use engine::flat_diagnosis::{diagnose_flat, FlatVerdict};
    let deer = figure(json!({"parts": [
        {"name": "head", "length": 2},
        {"name": "hip", "from": "body", "length": 3},
        {"name": "tail", "from": "hip", "length": 1},
        {"name": "front legs", "length": 3, "pair": true},
        {"name": "hind legs", "from": "hip", "length": 3, "pair": true}
    ]}));
    let (doc, summary) = compute::design_from_tree(&sheet(), &deer, || true).unwrap();
    assert_eq!((summary.tips, summary.symmetric), (6, Some(true)));
    assert_eq!(summary.length_error_percent, 0.0);
    assert_eq!(doc.paper_extent(), (2.0, 2.0), "la hoja que ya había");
    let cp = doc.to_crease_pattern().unwrap();
    assert_eq!(diagnose_flat(&cp, &Default::default()).verdict, FlatVerdict::Flat);
    assert!(compute::validate(&doc).locally_flat_foldable);

    let view = document_view(&doc, &DocumentQuery::default()).unwrap();
    let tree = view.tree.unwrap();
    assert_eq!((tree.tips, tree.bones.len()), (6, 7));
    assert_eq!(tree.bones[1].length, 3.0);
    let summary_only = DocumentQuery { elements: Some(false), ..Default::default() };
    assert!(document_view(&doc, &summary_only).unwrap().tree.is_none());

    let again = figure(json!({"paper_size": 5, "symmetric": false}));
    let (other, summary) = compute::design_from_tree(&doc, &again, || true).unwrap();
    assert_eq!((other.tree(), other.paper_size()), (doc.tree(), 5.0));
    assert_eq!(summary.symmetric, None);
}

/// GARANTIZA que cada error dice qué corregir, que se puede cancelar y que un campo mal escrito
/// no se ignora.
#[test]
fn una_figura_imposible_se_explica_y_el_calculo_se_cancela() {
    let fail = |json| compute::design_from_tree(&sheet(), &figure(json), || true).unwrap_err();
    let err = fail(json!({}));
    assert!(err.code == ErrorCode::InvalidInput && err.message.contains("parts"), "{err}");
    let err = fail(json!({"parts": [{"name": "leg", "from": "hip", "length": 1}]}));
    assert!(err.code == ErrorCode::InvalidInput && err.message.contains("«hip»"), "{err}");
    let one = json!([{"name": "leg", "length": 1}]);
    assert_eq!(fail(json!({"parts": one, "paper_size": 0})).code, ErrorCode::InvalidInput);
    let many: Vec<_> = (0..200).map(|i| json!({"name": format!("{i}"), "length": 1})).collect();
    assert_eq!(fail(json!({"parts": many})).code, ErrorCode::InvalidInput);

    let star = figure(json!({"parts": [{"name": "arm", "length": 1, "pair": true}]}));
    let err = compute::design_from_tree(&sheet(), &star, || false).unwrap_err();
    assert_eq!(err.code, ErrorCode::Timeout);
    let typo = json!({"parts": [{"name": "arm", "length": 1, "paired": true}]});
    assert!(serde_json::from_value::<FigureRequest>(typo).is_err());
}

fn skeleton(json: serde_json::Value) -> SkeletonRequest {
    serde_json::from_value(json!({ "joints": json })).unwrap()
}

/// GARANTIZA que cada articulación cae en su sitio de la imagen que el usuario tiene en el lienzo,
/// que los pliegues no se tocan y que de ese esqueleto sale un patrón que se pliega.
#[test]
fn un_esqueleto_se_coloca_sobre_la_imagen_y_da_un_patron() {
    let (doc, _) = edited(&sheet(), &[line((0.0, 0.0), (2.0, 2.0), LineKind::Valley)]);
    let frame = PictureFrame { center: [10.0, 5.0], size: [20.0, 10.0] };
    let dog = skeleton(json!([
        {"name": "shoulder", "x": 350, "y": 400},
        {"name": "hip", "from": "shoulder", "x": 700, "y": 420},
        {"name": "nose", "from": "shoulder", "x": 100, "y": 200},
        {"name": "front paw", "from": "shoulder", "x": 340, "y": 950},
        {"name": "back paw", "from": "hip", "x": 720, "y": 950},
        {"name": "tail", "from": "hip", "x": 900, "y": 150}
    ]));
    let (next, summary) = draw_tree(&doc, &dog, Some(frame)).unwrap();
    assert_eq!((summary.tips, summary.bones.len()), (4, 5));
    let nose = next.tree().nodes()[2];
    assert!((nose.x - 2.0).abs() < 1e-9 && (nose.y - 8.0).abs() < 1e-9, "{nose}");
    assert_eq!(next.elements(), doc.elements());

    let (made, design) = compute::design_from_tree(&next, &figure(json!({})), || true).unwrap();
    assert_eq!(design.tips, 4);
    assert!(design.length_error_percent < 15.0, "{}", design.length_error_percent);
    assert!(compute::validate(&made).locally_flat_foldable);
}

/// GARANTIZA que con parejas la figura es simétrica de verdad aunque el modelo apunte un poco
/// mal, también si la pata se refleja después que su pie.
#[test]
fn las_parejas_salen_simetricas() {
    let front = skeleton(json!([
        {"name": "body", "x": 500, "y": 500},
        {"name": "neck", "from": "body", "x": 512, "y": 300},
        {"name": "ear", "from": "neck", "x": 400, "y": 100},
        {"name": "ear 2", "mirror_of": "ear"},
        {"name": "knee", "from": "body", "x": 350, "y": 700},
        {"name": "foot", "from": "knee", "x": 300, "y": 900},
        {"name": "foot 2", "mirror_of": "foot"},
        {"name": "knee 2", "mirror_of": "knee"}
    ]));
    let (next, summary) = draw_tree(&sheet(), &front, None).unwrap();
    assert_eq!(summary.tips, 4);
    let tree = next.tree();
    assert!((0..8).all(|i| tree.twin(i).is_some()), "{tree:?}");
    let (_, design) = compute::design_from_tree(&next, &figure(json!({})), || true).unwrap();
    assert_eq!(design.symmetric, Some(true));
}

/// GARANTIZA que lo que no se puede dibujar se explica con el nombre de la articulación.
#[test]
fn un_esqueleto_mal_descrito_dice_que_corregir() {
    let body = json!({"name": "body", "x": 500, "y": 500});
    for (joint, says) in [
        (json!({"name": "leg", "from": "hip", "x": 1, "y": 1}), "«hip»"),
        (json!({"name": "leg", "x": 1, "y": 1}), "from"),
        (json!({"name": "leg", "from": "body", "x": 1200, "y": 1}), "1000"),
        (json!({"name": "leg", "from": "body", "x": 1}), "faltan"),
        (json!({"name": "body", "from": "body", "x": 1, "y": 1}), "repetida"),
        (json!({"name": "leg", "from": "body", "x": 501, "y": 500}), "encima"),
        (json!({"name": "leg", "mirror_of": "body"}), "pareja"),
    ] {
        let err = draw_tree(&sheet(), &skeleton(json!([body, joint])), None).unwrap_err();
        assert!(err.code == ErrorCode::InvalidInput && err.message.contains(says), "{err}");
    }
    assert!(draw_tree(&sheet(), &skeleton(json!([body])), None).is_err());
    assert!(draw_tree(&sheet(), &skeleton(json!([])), None).is_err());
}
