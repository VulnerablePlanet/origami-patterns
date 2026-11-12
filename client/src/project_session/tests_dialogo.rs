//! M4 (L19c): el aviso de cierre o despedida fallida es un DIÁLOGO centrado con ajuste
//! de línea, no una fila del encabezado (que a 800 px se salía de la pantalla).

use super::*;
use engine::planar::SegmentAssignment;
use project_store::{IdSource, RandomIdsForTests};

const ANCHO: f32 = 800.0;

fn editado() -> EditorDocument {
    let mut doc = EditorDocument::default();
    doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain).unwrap().unwrap();
    doc
}

/// Una despedida (cerrar la ventana) con el guardado fallado por un error LARGO.
fn cerrando_con_fallo() -> ProjectSessionRes {
    let id = RandomIdsForTests::new(1).new_id();
    let mut s =
        ProjectSessionRes::begin(id, true, Fingerprint::of(b"x"), EditorDocument::default(), None)
            .named("Grulla");
    assert!(s.begin_leave(AfterLeave::Exit));
    let LeaveStep::Submit(_) = s.leave_step(0.0, &editado(), None) else { panic!("Save") };
    s.attach(ReqId(1));
    let largo = "Io: el volumen de destino no tiene espacio suficiente para escribir el archivo \
                 del proyecto y el sistema operativo ha rechazado la operación";
    s.on_reply(&StoreEnvelope { id: ReqId(1), result: Err(StoreError::Io(largo.into())) });
    assert!(s.leaving().is_some_and(|l| l.failed().is_some()));
    s
}

/// Pinta el encabezado como lo hace el editor (barra superior con menú) a 800 px, dos
/// fotogramas, y devuelve el rectángulo de cada texto pintado y el de la ventana.
fn pintar(s: &mut ProjectSessionRes) -> (Vec<(String, egui::Rect)>, Option<egui::Rect>) {
    let ctx = egui::Context::default();
    let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(ANCHO, 600.0));
    let doc = editado();
    let mut textos = Vec::new();
    for _ in 0..3 {
        let input = egui::RawInput { screen_rect: Some(pantalla), ..Default::default() };
        let full = ctx.run(input, |ctx| {
            egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
                egui::MenuBar::new().ui(ui, |ui| paint_project_header(ui, s, &doc, None));
            });
        });
        textos.clear();
        for clipped in &full.shapes {
            collect(&clipped.shape, &mut textos);
        }
    }
    let ventana = ctx.memory(|m| m.area_rect(egui::Id::new(LEAVE_DIALOG_ID)));
    (textos, ventana)
}

fn collect(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.visual_bounding_rect())),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
        _ => {}
    }
}

fn contiene(t: &[(String, egui::Rect)], parte: &str) -> bool {
    t.iter().any(|(s, _)| s.contains(parte))
}

#[test]
fn a_800_px_ningun_texto_del_aviso_de_cierre_se_sale_de_la_pantalla() {
    let mut s = cerrando_con_fallo();
    let (textos, _) = pintar(&mut s);
    for (texto, rect) in &textos {
        assert!(rect.max.x <= ANCHO + 0.5 && rect.min.x >= -0.5, "«{texto}» se sale: {rect:?}");
    }
}

#[test]
fn el_dialogo_de_cierre_lleva_la_causa_completa_el_aviso_y_las_cuatro_salidas() {
    let mut s = cerrando_con_fallo();
    let (textos, ventana) = pintar(&mut s);
    // La causa entera (ajustada en varias líneas: se busca por trozos del texto).
    let todo: String = textos.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join(" ");
    for trozo in ["volumen de destino", "no tiene espacio", "rechazado la operación"] {
        assert!(todo.contains(trozo), "falta «{trozo}»: {todo}");
    }
    assert!(todo.contains("La aplicación sigue abierta"), "{todo}");
    for boton in ["Reintentar", "Exportar mi versión…", "Seguir editando", "Salir sin guardar"] {
        assert!(contiene(&textos, boton), "falta el botón «{boton}»");
    }
    let ventana = ventana.expect("es una ventana");
    let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(ANCHO, 600.0));
    assert!(pantalla.contains_rect(ventana), "la ventana cabe en 800 px: {ventana:?}");
    // Centrada (horizontalmente).
    assert!((ventana.center().x - ANCHO / 2.0).abs() < 2.0, "{ventana:?}");
}

#[test]
fn salir_sin_guardar_pide_confirmacion_dentro_del_dialogo() {
    let mut s = cerrando_con_fallo();
    s.apply(HeaderAction::AskDiscard);
    let (textos, ventana) = pintar(&mut s);
    assert!(ventana.is_some());
    for esperado in ["Se perderán los cambios sin guardar.", "Sí, salir sin guardar", "Cancelar"]
    {
        assert!(contiene(&textos, esperado), "falta «{esperado}»");
    }
    for (texto, rect) in &textos {
        assert!(rect.max.x <= ANCHO + 0.5, "«{texto}» se sale: {rect:?}");
    }
}

#[test]
fn sin_despedida_fallida_no_hay_dialogo() {
    let id = RandomIdsForTests::new(2).new_id();
    let mut s =
        ProjectSessionRes::begin(id, true, Fingerprint::of(b"x"), EditorDocument::default(), None);
    let (_, ventana) = pintar(&mut s);
    assert!(ventana.is_none());
}
