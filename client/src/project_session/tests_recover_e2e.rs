//! De extremo a extremo (almacén en memoria + sistemas reales) de los caminos de
//! recuperación de la sesión: copia ante un conflicto, «Abrir igualmente» y
//! exportar la versión propia (T17.2).

use super::*;
use engine::planar::SegmentAssignment;
use project_store::block_on::block_on;
use project_store::{Locks, ThumbPolicy};
use std::time::Duration;

type MemStore = project_store::DirStore<
    project_store::MemVfs,
    crate::project_store::env::SystemClock,
    crate::project_store::env::UuidIds,
>;

fn crease(doc: &mut EditorDocument, a: (f64, f64), b: (f64, f64)) {
    doc.add_crease(a, b, SegmentAssignment::Valley).unwrap().unwrap();
}

fn app_con_proyecto(writable: bool) -> (App, ProjectId) {
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<EditorDocumentRes>()
        .init_resource::<EditorViewRes>()
        .add_message::<StoreReplyMsg>()
        .insert_non_send_resource(StoreClientRes::inline())
        .add_systems(Update, poll_store_replies)
        .add_plugins(ProjectSessionPlugin);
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
        ProjectSessionRes::begin(id, writable, fingerprint, EditorDocument::default(), None)
            .named("Grulla");
    (app, id)
}

fn frame(app: &mut App, secs: f32) {
    app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs_f32(secs));
    app.update();
}

fn store_of(app: &App) -> &MemStore {
    app.world().non_send_resource::<StoreClientRes>().inline_store().unwrap()
}

fn session(app: &App) -> &ProjectSessionRes {
    app.world().resource::<ProjectSessionRes>()
}

fn pone_documento(app: &mut App, doc: &EditorDocument) {
    app.world_mut().resource_mut::<EditorDocumentRes>().0 = doc.clone();
}

/// Otra ventana guarda su versión antes que nosotros.
fn otra_ventana_guarda(app: &App, id: ProjectId) -> EditorDocument {
    let mut ajeno = EditorDocument::default();
    crease(&mut ajeno, (0.3, 0.3), (0.7, 0.7));
    block_on(store_of(app).save(id, &ajeno, None, None, ThumbPolicy::Skip)).unwrap().unwrap();
    ajeno
}

fn hasta_el_conflicto(app: &mut App) {
    frame(app, AUTOSAVE_PERIOD_SECS + 1.0);
    frame(app, 0.0);
    assert!(matches!(session(app).problem(), Some(SaveProblem::Conflict { .. })));
}

#[test]
fn guardar_como_copia_conserva_ambas_versiones_y_sigue_en_la_copia() {
    let (mut app, id) = app_con_proyecto(true);
    let mia = {
        let mut d = EditorDocument::default();
        crease(&mut d, (0.1, 0.1), (0.9, 0.9));
        d
    };
    pone_documento(&mut app, &mia);
    let ajeno = otra_ventana_guarda(&app, id);
    hasta_el_conflicto(&mut app);

    app.world_mut().resource_mut::<ProjectSessionRes>().apply_banner(BannerAction::SaveCopy);
    // Crear → guardar → seguimientos: unos cuantos fotogramas.
    for _ in 0..8 {
        frame(&mut app, 0.016);
    }

    let nuevo = session(&app).id().expect("sesión");
    assert_ne!(nuevo, id, "la sesión pasó a la copia");
    assert!(session(&app).writable() && session(&app).problem().is_none());
    assert_eq!(session(&app).name(), "Grulla (copia)");
    // El original conserva LO DE LA OTRA VENTANA; la copia, lo mío.
    let original = block_on(store_of(&app).open(id)).unwrap().unwrap();
    assert_eq!(original.file.document, ajeno);
    let copia = block_on(store_of(&app).open(nuevo)).unwrap().unwrap();
    assert_eq!(copia.file.document, mia);
    assert_eq!(Some(copia.fingerprint), session(&app).fingerprint());
    // La copia quedó bloqueada por nosotros y el original suelto.
    let peer = app.world().non_send_resource::<StoreClientRes>().inline_locks().unwrap().peer("x");
    assert!(block_on(peer.acquire(nuevo)).unwrap().is_err(), "la copia está bloqueada");
    assert!(block_on(peer.acquire(id)).unwrap().is_ok(), "el original quedó libre");
    // Es el proyecto activo para «Reanudar».
    let activo = block_on(store_of(&app).session()).unwrap().active;
    assert_eq!(activo, Some(nuevo));
    // Y hay exactamente dos proyectos.
    assert_eq!(block_on(store_of(&app).list()).unwrap().unwrap().len(), 2);
}

#[test]
fn sobrescribir_desde_el_banner_pisa_lo_de_la_otra_ventana() {
    let (mut app, id) = app_con_proyecto(true);
    let mut mia = EditorDocument::default();
    crease(&mut mia, (0.1, 0.1), (0.9, 0.9));
    pone_documento(&mut app, &mia);
    otra_ventana_guarda(&app, id);
    hasta_el_conflicto(&mut app);
    app.world_mut().resource_mut::<ProjectSessionRes>().apply_banner(BannerAction::Overwrite);
    frame(&mut app, 0.016);
    frame(&mut app, 0.016);
    assert_eq!(session(&app).problem(), None);
    let en_disco = block_on(store_of(&app).open(id)).unwrap().unwrap();
    assert_eq!(en_disco.file.document, mia);
}

#[test]
fn abrir_igualmente_edita_sin_bloqueo_y_si_la_otra_ventana_guardo_hay_conflicto() {
    let (mut app, id) = app_con_proyecto(false);
    {
        let mut s = app.world_mut().resource_mut::<ProjectSessionRes>();
        s.apply_banner(BannerAction::OpenAnyway);
        s.apply_banner(BannerAction::ConfirmOpenAnyway);
    }
    let mut mia = EditorDocument::default();
    crease(&mut mia, (0.1, 0.1), (0.9, 0.9));
    pone_documento(&mut app, &mia);
    let ajeno = otra_ventana_guarda(&app, id);
    hasta_el_conflicto(&mut app);
    let en_disco = block_on(store_of(&app).open(id)).unwrap().unwrap();
    assert_eq!(en_disco.file.document, ajeno, "no se pisó nada");
}

#[test]
fn abrir_igualmente_sin_que_nadie_mas_guarde_guarda_con_normalidad() {
    let (mut app, id) = app_con_proyecto(false);
    {
        let mut s = app.world_mut().resource_mut::<ProjectSessionRes>();
        s.apply_banner(BannerAction::OpenAnyway);
        s.apply_banner(BannerAction::ConfirmOpenAnyway);
    }
    let mut mia = EditorDocument::default();
    crease(&mut mia, (0.1, 0.1), (0.9, 0.9));
    pone_documento(&mut app, &mia);
    frame(&mut app, AUTOSAVE_PERIOD_SECS + 1.0);
    frame(&mut app, 0.0);
    assert_eq!(session(&app).problem(), None);
    let en_disco = block_on(store_of(&app).open(id)).unwrap().unwrap();
    assert_eq!(en_disco.file.document, mia);
}

#[test]
fn exportar_mi_version_entrega_un_origami_con_lo_de_la_pantalla() {
    let (mut app, id) = app_con_proyecto(true);
    let mut mia = EditorDocument::default();
    crease(&mut mia, (0.1, 0.1), (0.9, 0.9));
    pone_documento(&mut app, &mia);
    otra_ventana_guarda(&app, id);
    hasta_el_conflicto(&mut app);
    app.world_mut().resource_mut::<ProjectSessionRes>().apply_banner(BannerAction::ExportMine);
    frame(&mut app, 0.016);
    let ready = app.world_mut().resource_mut::<ExportReadyRes>().0.take().expect("export listo");
    assert_eq!(ready.file_name, "Grulla.origami");
    let file = formats::project::load_project(std::str::from_utf8(&ready.bytes).unwrap()).unwrap();
    assert_eq!(file.document, mia, "MI versión, no la del disco");
}

#[test]
fn restaurar_desde_el_banner_saca_el_proyecto_de_la_papelera_y_guarda_lo_mio() {
    let (mut app, id) = app_con_proyecto(true);
    let mut mia = EditorDocument::default();
    crease(&mut mia, (0.1, 0.1), (0.9, 0.9));
    pone_documento(&mut app, &mia);
    block_on(store_of(&app).trash(id)).unwrap().unwrap();
    frame(&mut app, AUTOSAVE_PERIOD_SECS + 1.0);
    frame(&mut app, 0.0);
    assert_eq!(session(&app).problem(), Some(&SaveProblem::InTrash));
    app.world_mut().resource_mut::<ProjectSessionRes>().apply_banner(BannerAction::Restore);
    for _ in 0..6 {
        frame(&mut app, 0.016);
    }
    assert_eq!(session(&app).problem(), None);
    let meta = block_on(store_of(&app).open(id)).unwrap().unwrap().meta;
    assert_eq!(meta.trashed_at, None, "ya no esta en la papelera");
    let en_disco = block_on(store_of(&app).open(id)).unwrap().unwrap();
    assert_eq!(en_disco.file.document, mia, "y lo guardado es MI version");
}
