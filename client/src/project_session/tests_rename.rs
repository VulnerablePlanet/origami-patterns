//! Renombrar el proyecto abierto desde el encabezado del editor (T15.4).

use super::*;
use bevy_egui::egui;
use project_store::block_on::block_on;
use project_store::{Fingerprint, IdSource, ProjectId, RandomIdsForTests};

fn pid() -> ProjectId {
    RandomIdsForTests::new(77).new_id()
}

fn sesion() -> ProjectSessionRes {
    ProjectSessionRes::begin(pid(), true, Fingerprint::of(b"x"), EditorDocument::default(), None)
        .named("Grulla")
}

#[test]
fn empezar_a_renombrar_edita_con_el_nombre_del_proyecto() {
    let mut s = sesion();
    assert!(!s.is_renaming());
    assert!(s.begin_rename());
    assert!(s.is_renaming());
    assert_eq!(s.rename_text(), Some("Grulla"));
}

#[test]
fn sin_proyecto_o_en_solo_lectura_no_se_renombra() {
    let mut vacia = ProjectSessionRes::default();
    assert!(!vacia.begin_rename());
    let mut lectura = ProjectSessionRes::begin(
        pid(),
        false,
        Fingerprint::of(b"x"),
        EditorDocument::default(),
        None,
    )
    .named("Ajena");
    assert!(!lectura.begin_rename());
    assert!(!lectura.is_renaming());
}

#[test]
fn confirmar_deja_una_sola_peticion_de_rename() {
    let mut s = sesion();
    s.begin_rename();
    s.set_rename_text("  Garza  ");
    s.confirm_rename();
    s.confirm_rename(); // Enter y la pérdida de foco que provoca
    assert_eq!(
        s.take_rename_request(),
        Some(StoreRequest::Rename { id: pid(), name: "Garza".into() })
    );
    assert_eq!(s.take_rename_request(), None, "una sola");
    assert!(!s.is_renaming());
}

#[test]
fn igual_vacio_o_cancelado_no_piden_nada() {
    let mut s = sesion();
    s.begin_rename();
    s.confirm_rename();
    assert_eq!(s.take_rename_request(), None, "igual");

    s.begin_rename();
    s.set_rename_text("   ");
    s.confirm_rename();
    assert_eq!(s.take_rename_request(), None, "vacío");
    let aviso = s.rename_notice().expect("lo dice");
    assert!(aviso.contains("vacío") && aviso.contains("Grulla"), "{aviso}");

    s.begin_rename();
    s.set_rename_text("Garza");
    s.cancel_rename();
    s.confirm_rename();
    assert_eq!(s.take_rename_request(), None, "cancelado");
    assert_eq!(s.name(), "Grulla");
}

fn respuesta(id: u64, result: Result<StoreReply, StoreError>) -> StoreEnvelope {
    StoreEnvelope { id: ReqId(id), result }
}

#[test]
fn la_respuesta_del_rename_pone_el_nombre_nuevo_y_un_fallo_lo_deja_y_avisa() {
    let mut s = sesion();
    s.begin_rename();
    s.set_rename_text("Garza");
    s.confirm_rename();
    s.take_rename_request().unwrap();
    s.attach_rename(ReqId(8));
    let mut meta = project_store::ProjectMeta {
        id: pid(),
        name: project_store::ProjectName::parse("Garza").unwrap(),
        created_at: project_store::UtcMillis(0),
        modified_at: project_store::UtcMillis(0),
        trashed_at: None,
        format_version: 1,
        revision: 0,
    };
    // Una respuesta que no es la nuestra no cambia nada.
    assert!(!s.on_reply(&respuesta(99, Ok(StoreReply::Renamed(meta.clone())))));
    assert_eq!(s.name(), "Grulla");
    assert!(s.on_reply(&respuesta(8, Ok(StoreReply::Renamed(meta.clone())))));
    assert_eq!(s.name(), "Garza");

    s.begin_rename();
    s.set_rename_text("Otra");
    s.confirm_rename();
    s.take_rename_request().unwrap();
    s.attach_rename(ReqId(9));
    meta.name = project_store::ProjectName::parse("Otra").unwrap();
    assert!(s.on_reply(&respuesta(9, Err(StoreError::NotFound))));
    assert_eq!(s.name(), "Garza", "el nombre no cambia si el almacén falló");
    assert!(s.rename_notice().is_some_and(|t| t.contains("No se pudo renombrar")));
}

#[test]
fn el_renombrado_en_curso_no_altera_el_guardado() {
    // Renombrar no es editar el documento: ni "sin guardar" ni nada.
    let mut s = sesion();
    let doc = EditorDocument::default();
    s.begin_rename();
    s.set_rename_text("Garza");
    assert!(!s.is_dirty(&doc, None));
}

// ---- El sistema que envía la petición ----

#[test]
fn el_sistema_envia_el_rename_y_el_encabezado_recoge_el_nombre() {
    use crate::app_screen::AppScreenPlugin;
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<EditorDocumentRes>()
        .init_resource::<EditorViewRes>()
        .init_resource::<ButtonInput<KeyCode>>()
        .insert_non_send_resource(StoreClientRes::inline())
        .add_plugins((AppScreenPlugin, ProjectSessionPlugin));
    let (id, fingerprint) = {
        let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
        client.submit(StoreRequest::Create { name: Some("Grulla".into()) });
        let Ok(StoreReply::Created(meta)) = client.drain().remove(0).result else {
            panic!("Create")
        };
        let opened = block_on(client.inline_store().unwrap().open(meta.id)).unwrap().unwrap();
        (meta.id, opened.fingerprint)
    };
    *app.world_mut().resource_mut::<ProjectSessionRes>() =
        ProjectSessionRes::begin(id, true, fingerprint, EditorDocument::default(), None)
            .named("Grulla");
    {
        let mut s = app.world_mut().resource_mut::<ProjectSessionRes>();
        s.begin_rename();
        s.set_rename_text("Garza");
        s.confirm_rename();
    }
    for _ in 0..4 {
        app.update();
    }
    assert_eq!(app.world().resource::<ProjectSessionRes>().name(), "Garza");
    let mut client = app.world_mut().non_send_resource_mut::<StoreClientRes>();
    client.submit(StoreRequest::List);
    let Ok(StoreReply::Listed(lista)) = client.drain().pop().unwrap().result else {
        panic!("List")
    };
    assert_eq!(lista[0].meta.name.as_str(), "Garza", "y en el almacén");
}

// ---- El encabezado ----

fn textos(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

fn pasada(ctx: &egui::Context, s: &mut ProjectSessionRes, events: Vec<egui::Event>) -> Vec<String> {
    let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(2000.0, 600.0));
    let input = egui::RawInput { screen_rect: Some(pantalla), events, ..Default::default() };
    let doc = EditorDocument::default();
    let full = ctx.run(input, |ctx| {
        egui::TopBottomPanel::top("h").show(ctx, |ui| {
            ui.horizontal(|ui| paint_project_header(ui, s, &doc, None));
        });
    });
    textos(&full.shapes)
}

fn tecla(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn el_encabezado_enseña_el_nombre_del_proyecto() {
    let mut s = sesion();
    let t = pasada(&egui::Context::default(), &mut s, vec![]);
    assert!(t.iter().any(|x| x.contains("Grulla")), "{t:?}");
}

#[test]
fn mientras_se_renombra_el_encabezado_enseña_el_cuadro_con_lo_escrito() {
    let mut s = sesion();
    s.begin_rename();
    s.set_rename_text("Garza nueva");
    let ctx = egui::Context::default();
    let mut t = Vec::new();
    for _ in 0..3 {
        t = pasada(&ctx, &mut s, vec![]);
    }
    assert!(t.iter().any(|x| x.contains("Garza nueva")), "{t:?}");
}

#[test]
fn enter_en_el_encabezado_confirma_y_escape_cancela() {
    let ctx = egui::Context::default();
    let mut s = sesion();
    s.begin_rename();
    s.set_rename_text("Garza");
    for _ in 0..3 {
        pasada(&ctx, &mut s, vec![]);
    }
    assert_eq!(s.take_rename_request(), None, "sin pulsar nada no se pide nada");
    pasada(&ctx, &mut s, vec![tecla(egui::Key::Enter)]);
    assert_eq!(
        s.take_rename_request(),
        Some(StoreRequest::Rename { id: pid(), name: "Garza".into() })
    );

    let ctx = egui::Context::default();
    let mut s = sesion();
    s.begin_rename();
    s.set_rename_text("Garza");
    for _ in 0..3 {
        pasada(&ctx, &mut s, vec![]);
    }
    pasada(&ctx, &mut s, vec![tecla(egui::Key::Escape)]);
    assert!(!s.is_renaming());
    assert_eq!(s.take_rename_request(), None);
}

#[test]
fn el_nombre_de_otro_proyecto_no_cambia_el_de_la_sesion() {
    let mut s = sesion();
    s.begin_rename();
    s.set_rename_text("Garza");
    s.confirm_rename();
    s.take_rename_request().unwrap();
    s.attach_rename(ReqId(8));
    let otro = RandomIdsForTests::new(1234).new_id();
    let meta = project_store::ProjectMeta {
        id: otro,
        name: project_store::ProjectName::parse("Ajeno").unwrap(),
        created_at: project_store::UtcMillis(0),
        modified_at: project_store::UtcMillis(0),
        trashed_at: None,
        format_version: 1,
        revision: 0,
    };
    s.on_reply(&respuesta(8, Ok(StoreReply::Renamed(meta))));
    assert_eq!(s.name(), "Grulla");
}

/// W1/M4: el aviso de cierre con el guardado fallido se PINTA (en su diálogo: una ventana
/// necesita un fotograma para medirse), con sus salidas.
#[test]
fn al_cerrar_con_fallo_el_encabezado_enseña_el_aviso_y_las_salidas() {
    use engine::planar::SegmentAssignment;
    let mut doc = EditorDocument::default();
    doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain).unwrap().unwrap();
    let mut s = sesion();
    s.begin_leave(AfterLeave::Exit);
    let LeaveStep::Submit(_) = s.leave_step(0.016, &doc, None) else { panic!("Save") };
    s.attach(crate::project_store::ReqId(1));
    s.leave_step(EXIT_WAIT_SECS, &doc, None);
    let ctx = egui::Context::default();
    pasada(&ctx, &mut s, vec![]);
    let t = pasada(&ctx, &mut s, vec![]);
    for wanted in ["Reintentar", "Exportar mi versión…", "Seguir editando", "Salir sin guardar"]
    {
        assert!(t.iter().any(|x| x == wanted), "falta «{wanted}» en {t:?}");
    }
    assert!(t.iter().any(|x| x.contains("sigue abierta")), "{t:?}");
    s.apply(HeaderAction::AskDiscard);
    pasada(&ctx, &mut s, vec![]);
    let t = pasada(&ctx, &mut s, vec![]);
    assert!(t.iter().any(|x| x == "Sí, salir sin guardar"), "{t:?}");
    assert!(t.iter().any(|x| x == "Cancelar"), "{t:?}");
    assert!(t.iter().any(|x| x.contains("Se perderán")), "{t:?}");
}
