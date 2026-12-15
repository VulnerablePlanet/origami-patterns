//! Solo lectura, «Abrir igualmente» y conflicto de guardado (T17.2).

use super::recover::{copy_name, Banner, BannerAction};
use super::*;
use engine::planar::SegmentAssignment;
use project_store::{IdSource, RandomIdsForTests, Saved};

fn pid(seed: u64) -> ProjectId {
    RandomIdsForTests::new(seed).new_id()
}

fn fp() -> Fingerprint {
    Fingerprint::of(b"abierto")
}

fn editado() -> EditorDocument {
    let mut doc = EditorDocument::default();
    doc.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Valley).unwrap().unwrap();
    doc
}

fn sesion(writable: bool) -> ProjectSessionRes {
    ProjectSessionRes::begin(pid(1), writable, fp(), EditorDocument::default(), None)
        .named("Grulla")
}

fn envelope(id: u64, result: Result<StoreReply, StoreError>) -> StoreEnvelope {
    StoreEnvelope { id: ReqId(id), result }
}

fn meta_de(id: ProjectId, nombre: &str) -> project_store::ProjectMeta {
    let mut meta = crate::projects_ui::tests_thumbs_support::proyecto(id, 1).meta;
    meta.name = project_store::ProjectName::parse(nombre).unwrap();
    meta
}

/// Una sesión escribible con un conflicto de guardado ya producido.
fn con_conflicto() -> ProjectSessionRes {
    let mut s = sesion(true);
    let doc = editado();
    assert!(s.tick(AUTOSAVE_PERIOD_SECS, &doc, None).is_some());
    s.attach(ReqId(1));
    s.on_reply(&envelope(
        1,
        Err(StoreError::Conflict { current: Fingerprint::of(b"la otra ventana") }),
    ));
    assert!(matches!(s.problem(), Some(SaveProblem::Conflict { .. })));
    s
}

fn acciones(b: &Option<Banner>) -> Vec<BannerAction> {
    b.as_ref().map(|b| b.actions.clone()).unwrap_or_default()
}

// ---- Solo lectura y «Abrir igualmente» ----

#[test]
fn sin_proyecto_o_con_uno_sano_y_escribible_no_hay_banner() {
    assert_eq!(ProjectSessionRes::default().banner(), None);
    assert_eq!(sesion(true).banner(), None);
}

#[test]
fn el_solo_lectura_avisa_y_ofrece_abrir_igualmente_y_exportar_copia() {
    let b = sesion(false).banner().expect("hay banner");
    assert!(b.text.contains("otra ventana") && b.text.contains("solo lectura"), "{}", b.text);
    assert_eq!(b.actions, vec![BannerAction::OpenAnyway, BannerAction::ExportCopy]);
}

#[test]
fn abrir_igualmente_pide_confirmacion_y_no_cambia_nada_hasta_continuar() {
    let mut s = sesion(false);
    s.apply_banner(BannerAction::OpenAnyway);
    let b = s.banner().expect("advertencia");
    assert_eq!(b.actions, vec![BannerAction::ConfirmOpenAnyway, BannerAction::CancelOpenAnyway]);
    assert!(b.warning);
    assert!(b.text.contains("perder"), "advierte del riesgo: {}", b.text);
    assert!(!s.allows_edits(), "la advertencia sola no desbloquea");
    // Cancelar vuelve al banner de antes.
    s.apply_banner(BannerAction::CancelOpenAnyway);
    assert_eq!(acciones(&s.banner()), vec![BannerAction::OpenAnyway, BannerAction::ExportCopy]);
    assert!(!s.allows_edits());
}

#[test]
fn continuar_habilita_la_edicion_sin_bloqueo_y_el_banner_desaparece() {
    let mut s = sesion(false);
    s.apply_banner(BannerAction::OpenAnyway);
    s.apply_banner(BannerAction::ConfirmOpenAnyway);
    assert!(s.allows_edits() && s.writable() && s.is_forced());
    assert_eq!(s.banner(), None);
}

#[test]
fn continuar_sin_haber_pedido_abrir_igualmente_no_hace_nada() {
    let mut s = sesion(false);
    s.apply_banner(BannerAction::ConfirmOpenAnyway);
    assert!(!s.allows_edits(), "se salta la advertencia: no vale");
    // Y en un proyecto escribible tampoco hay nada que forzar.
    let mut w = sesion(true);
    w.apply_banner(BannerAction::OpenAnyway);
    assert_eq!(w.banner(), None);
    assert!(!w.is_forced());
}

/// PS-LOCK-2: «Continuar» edita con la huella del `open`; si la otra ventana guardó
/// entretanto, el primer guardado choca (no pisa).
#[test]
fn tras_continuar_se_guarda_con_la_huella_del_open() {
    let mut s = sesion(false);
    s.apply_banner(BannerAction::OpenAnyway);
    s.apply_banner(BannerAction::ConfirmOpenAnyway);
    let Some(StoreRequest::Save { expected, thumb, .. }) =
        s.tick(AUTOSAVE_PERIOD_SECS, &editado(), None)
    else {
        panic!("debio guardar")
    };
    assert_eq!(expected, Some(fp()), "la huella con la que se abrió");
    assert_eq!(thumb, ThumbPolicy::regenerate(), "primer autoguardado de la sesión");
}

#[test]
fn durante_la_despedida_no_hay_banner() {
    let mut s = sesion(false);
    s.begin_leave(AfterLeave::ToProjects);
    assert_eq!(s.banner(), None);
}

#[test]
fn exportar_copia_en_solo_lectura_pide_el_export_del_disco() {
    let mut s = sesion(false);
    s.apply_banner(BannerAction::ExportCopy);
    let Some(StoreRequest::Export { id }) = s.export_step(&EditorDocument::default(), None) else {
        panic!("debio pedir el export")
    };
    assert_eq!(Some(id), s.id());
}

// ---- Conflicto de guardado ----

#[test]
fn un_conflicto_ofrece_copia_sobrescribir_y_exportar() {
    let s = con_conflicto();
    let b = s.banner().expect("banner");
    assert!(b.text.contains("otra ventana"), "{}", b.text);
    assert!(b.warning);
    assert_eq!(
        b.actions,
        vec![BannerAction::SaveCopy, BannerAction::Overwrite, BannerAction::ExportMine]
    );
}

#[test]
fn un_proyecto_en_la_papelera_ofrece_restaurar_y_exportar_lo_propio() {
    let mut s = sesion(true);
    s.tick(AUTOSAVE_PERIOD_SECS, &editado(), None);
    s.attach(ReqId(1));
    s.on_reply(&envelope(1, Err(StoreError::InTrash)));
    let b = s.banner().expect("banner");
    assert!(b.text.contains("papelera"), "{}", b.text);
    assert_eq!(b.actions, vec![BannerAction::Restore, BannerAction::ExportMine]);
}

/// M3 (L19c): «ya no existe» (se purgó o se borró desde otra ventana) se trata como la
/// papelera: no se reintenta eternamente y se ofrece guardar su versión como COPIA o
/// sacarla a un archivo.
#[test]
fn un_proyecto_que_ya_no_existe_ofrece_copia_y_exportar_y_no_reintenta() {
    let mut s = sesion(true);
    let doc = editado();
    s.tick(AUTOSAVE_PERIOD_SECS, &doc, None);
    s.attach(ReqId(1));
    s.on_reply(&envelope(1, Err(StoreError::NotFound)));
    let b = s.banner().expect("banner");
    assert!(b.warning && b.text.contains("ya no existe"), "{}", b.text);
    assert!(b.text.contains("memoria"), "{}", b.text);
    assert_eq!(b.actions, vec![BannerAction::SaveCopy, BannerAction::ExportMine]);
    // No se reintenta periodo tras periodo contra un proyecto que no está.
    assert!(s.tick(AUTOSAVE_PERIOD_SECS * 3.0, &doc, None).is_none(), "sin reintentos");
    // «Guardar como copia» arranca el flujo de la copia.
    s.apply_banner(BannerAction::SaveCopy);
    let Some(StoreRequest::Create { .. }) = s.copy_step(&doc, None) else {
        panic!("la copia empieza creando un proyecto")
    };
}

/// W2: un fallo de disco o de cuota NO deja al usuario sin salida:
/// el banner le ofrece sacar SU versión (la de memoria) a un archivo.
#[test]
fn un_fallo_de_guardado_ofrece_exportar_lo_propio_desde_memoria() {
    for fallo in [StoreError::Io("disco lleno".into()), StoreError::QuotaExceeded] {
        let mut s = sesion(true);
        let doc = editado();
        s.tick(AUTOSAVE_PERIOD_SECS, &doc, None);
        s.attach(ReqId(1));
        s.on_reply(&envelope(1, Err(fallo.clone())));
        let b = s.banner().expect("hay banner con el fallo");
        assert!(b.warning, "{fallo:?}");
        assert!(b.text.contains("memoria"), "{}", b.text);
        assert_eq!(b.actions, vec![BannerAction::ExportMine], "{fallo:?}");
        s.apply_banner(BannerAction::ExportMine);
        let bytes = s.take_memory_export(&doc, None).expect("bytes");
        let file = formats::project::load_project(std::str::from_utf8(&bytes).unwrap()).unwrap();
        assert_eq!(file.document, doc);
    }
}

// ---- Restaurar de la papelera (W2) ----

fn en_papelera() -> ProjectSessionRes {
    let mut s = sesion(true);
    s.tick(AUTOSAVE_PERIOD_SECS, &editado(), None);
    s.attach(ReqId(1));
    s.on_reply(&envelope(1, Err(StoreError::InTrash)));
    assert_eq!(s.problem(), Some(&SaveProblem::InTrash));
    s
}

#[test]
fn restaurar_pide_sacarlo_de_la_papelera_y_al_confirmarse_reintenta_el_guardado() {
    let mut s = en_papelera();
    assert_eq!(s.restore_step(), None, "nadie lo pidió");
    s.apply_banner(BannerAction::Restore);
    assert_eq!(s.restore_step(), Some(StoreRequest::Restore { id: pid(1) }));
    s.attach_restore(ReqId(30));
    assert_eq!(s.restore_step(), None, "una sola petición");
    assert_eq!(s.problem(), Some(&SaveProblem::InTrash), "hasta que responda sigue igual");
    assert!(s.on_reply(&envelope(30, Ok(StoreReply::Restored(meta_de(pid(1), "Grulla"))))));
    assert_eq!(s.problem(), None);
    // El guardado se reintenta ya, sin esperar otro periodo entero.
    let Some(StoreRequest::Save { id, document, .. }) = s.tick(0.0, &editado(), None) else {
        panic!("debio reintentar el guardado")
    };
    assert_eq!(id, pid(1));
    assert_eq!(*document, editado());
}

#[test]
fn si_restaurar_falla_sigue_en_la_papelera_y_lo_dice() {
    let mut s = en_papelera();
    s.apply_banner(BannerAction::Restore);
    s.restore_step();
    s.attach_restore(ReqId(30));
    assert!(s.on_reply(&envelope(30, Err(StoreError::NotFound))));
    assert_eq!(s.problem(), Some(&SaveProblem::InTrash));
    let b = s.banner().expect("banner");
    assert!(b.text.contains("No se pudo restaurar"), "{}", b.text);
    assert_eq!(b.actions, vec![BannerAction::Restore, BannerAction::ExportMine]);
}

#[test]
fn restaurar_solo_vale_con_el_proyecto_en_la_papelera() {
    let mut s = con_conflicto();
    s.apply_banner(BannerAction::Restore);
    assert_eq!(s.restore_step(), None);
    let mut sano = sesion(true);
    sano.apply_banner(BannerAction::Restore);
    assert_eq!(sano.restore_step(), None);
}

/// Política de miniatura de «Sobrescribir» (T17.2): es un guardado A MITAD DE SESIÓN,
/// como el autoguardado, así que NO regenera la miniatura (150 ms en debug, en el
/// hilo principal en la web); la miniatura se regenera al VOLVER, y «Sobrescribir y
/// volver» sí pasa por ahí. Ambos caminos fijados.
#[test]
fn sobrescribir_no_regenera_la_miniatura_pero_sobrescribir_y_volver_si() {
    let mut s = con_conflicto();
    s.apply_banner(BannerAction::Overwrite);
    let Some(StoreRequest::Save { expected, thumb, .. }) = s.tick(0.016, &editado(), None) else {
        panic!("debio guardar en el siguiente paso")
    };
    assert_eq!(expected, None, "sin huella: es una decisión del usuario");
    assert_eq!(thumb, ThumbPolicy::Skip, "a mitad de sesión no se regenera");
    assert_eq!(s.problem(), None);

    let mut s = con_conflicto();
    s.begin_leave(AfterLeave::ToProjects);
    let doc = editado();
    // El guardado de despedida choca; el usuario elige «Sobrescribir y volver».
    let LeaveStep::Submit(_) = s.leave_step(0.016, &doc, None) else { panic!("guardado") };
    s.attach(ReqId(9));
    s.on_reply(&envelope(
        9,
        Err(StoreError::Conflict { current: Fingerprint::of(b"la otra ventana") }),
    ));
    s.retry_leave(true);
    let LeaveStep::Submit(StoreRequest::Save { expected, thumb, .. }) =
        s.leave_step(0.016, &doc, None)
    else {
        panic!("debio reintentar")
    };
    assert_eq!(expected, None);
    assert_eq!(thumb, ThumbPolicy::regenerate(), "al salir sí se regenera");
}

#[test]
fn el_boton_sobrescribir_solo_vive_en_el_banner_no_en_el_encabezado() {
    let s = con_conflicto();
    assert_eq!(s.header_actions(), vec![HeaderAction::Back]);
}

// ---- Guardar como copia ----

#[test]
fn el_nombre_de_la_copia_lleva_copia_y_cabe_en_120_caracteres() {
    assert_eq!(copy_name("Grulla"), "Grulla (copia)");
    assert_eq!(copy_name("  Grulla  "), "Grulla (copia)");
    assert_eq!(copy_name(""), "Proyecto (copia)");
    let largo = "ñ".repeat(120);
    let copia = copy_name(&largo);
    assert_eq!(copia.chars().count(), 120, "exacto, sin pasarse");
    assert!(copia.ends_with(" (copia)"));
    assert!(project_store::ProjectName::parse(&copia).is_ok());
}

#[test]
fn guardar_como_copia_solo_se_ofrece_ante_un_conflicto() {
    let mut s = sesion(true);
    s.apply_banner(BannerAction::SaveCopy);
    assert_eq!(s.copy_step(&editado(), None), None, "sin conflicto no hay copia");
}

/// La copia entera: crear, guardar MI versión y pasar a trabajar en ella.
#[test]
fn guardar_como_copia_crea_guarda_lo_propio_y_pasa_a_la_copia() {
    let mut s = con_conflicto();
    let mia = editado();
    s.apply_banner(BannerAction::SaveCopy);
    assert_eq!(acciones(&s.banner()), vec![], "mientras se copia no se ofrece nada más");
    // 1. Crear.
    let Some(StoreRequest::Create { name }) = s.copy_step(&mia, None) else {
        panic!("debio crear")
    };
    assert_eq!(name.as_deref(), Some("Grulla (copia)"));
    assert_eq!(s.copy_step(&mia, None), None, "esperando la respuesta no repite");
    s.attach_copy(ReqId(20));
    // 2. Guardar lo de la pantalla EN LA COPIA, sin huella y con miniatura.
    let nuevo = pid(2);
    s.on_reply(&envelope(20, Ok(StoreReply::Created(meta_de(nuevo, "Grulla (copia)")))));
    // Lo que se dibuje mientras tanto no cambia lo que se copia.
    let mut mas = mia.clone();
    mas.add_crease((0.2, 0.8), (0.8, 0.2), SegmentAssignment::Mountain).unwrap().unwrap();
    let Some(StoreRequest::Save { id, document, expected, thumb, .. }) = s.copy_step(&mas, None)
    else {
        panic!("debio guardar la copia")
    };
    assert_eq!(
        (id, *document, expected, thumb),
        (nuevo, mia.clone(), None, ThumbPolicy::regenerate())
    );
    s.attach_copy(ReqId(21));
    let saved = Saved {
        fingerprint: Fingerprint::of(b"copia"),
        meta: meta_de(nuevo, "Grulla (copia)"),
        cache_stale: false,
    };
    assert!(s.on_reply(&envelope(21, Ok(StoreReply::Saved(saved)))));
    // 3. La sesión es ahora la de la copia, escribible y sin problema.
    assert_eq!(s.id(), Some(nuevo));
    assert!(s.writable() && s.problem().is_none() && !s.is_forced());
    assert_eq!(s.name(), "Grulla (copia)");
    assert_eq!(s.fingerprint(), Some(Fingerprint::of(b"copia")));
    assert!(!s.is_dirty(&mia, None), "lo copiado es lo guardado");
    assert!(s.is_dirty(&mas, None), "lo dibujado después sigue pendiente");
    assert_eq!(
        s.take_followups(),
        vec![
            StoreRequest::Release { id: pid(1) },
            StoreRequest::Acquire { id: nuevo },
            StoreRequest::SetSession { active: Some(nuevo) },
        ]
    );
    assert_eq!(s.take_followups(), vec![], "una sola vez");
    // El banner cuenta qué pasó y se puede quitar.
    let b = s.banner().expect("aviso");
    assert!(b.text.contains("Grulla (copia)"), "{}", b.text);
    assert_eq!(b.actions, vec![BannerAction::Dismiss]);
    s.apply_banner(BannerAction::Dismiss);
    assert_eq!(s.banner(), None);
}

#[test]
fn si_no_se_puede_crear_la_copia_la_sesion_sigue_con_su_conflicto() {
    let mut s = con_conflicto();
    s.apply_banner(BannerAction::SaveCopy);
    s.copy_step(&editado(), None);
    s.attach_copy(ReqId(20));
    s.on_reply(&envelope(20, Err(StoreError::QuotaExceeded)));
    assert!(matches!(s.problem(), Some(SaveProblem::Conflict { .. })));
    assert_eq!(s.id(), Some(pid(1)));
    assert_eq!(s.take_followups(), vec![]);
    let b = s.banner().expect("banner");
    assert!(b.text.contains("No se pudo guardar la copia"), "{}", b.text);
    // Y se puede volver a intentar.
    assert!(b.actions.contains(&BannerAction::SaveCopy));
}

#[test]
fn si_falla_guardar_en_la_copia_creada_se_tira_para_no_dejar_un_proyecto_vacio() {
    let mut s = con_conflicto();
    s.apply_banner(BannerAction::SaveCopy);
    s.copy_step(&editado(), None);
    s.attach_copy(ReqId(20));
    let nuevo = pid(2);
    s.on_reply(&envelope(20, Ok(StoreReply::Created(meta_de(nuevo, "Grulla (copia)")))));
    s.copy_step(&editado(), None);
    s.attach_copy(ReqId(21));
    s.on_reply(&envelope(21, Err(StoreError::Io("disco lleno".into()))));
    assert_eq!(s.id(), Some(pid(1)), "no se cambió de proyecto");
    assert_eq!(
        s.take_followups(),
        vec![StoreRequest::Trash { id: nuevo }, StoreRequest::Purge { id: nuevo }]
    );
    assert!(s.banner().unwrap().text.contains("No se pudo guardar la copia"));
}

#[test]
fn una_respuesta_ajena_durante_la_copia_no_la_confunde() {
    let mut s = con_conflicto();
    s.apply_banner(BannerAction::SaveCopy);
    s.copy_step(&editado(), None);
    s.attach_copy(ReqId(20));
    assert!(!s.on_reply(&envelope(99, Ok(StoreReply::Released))));
}

// ---- Exportar MI versión ----

#[test]
fn exportar_ante_un_conflicto_saca_lo_de_la_pantalla_no_lo_del_disco() {
    let mut s = con_conflicto();
    assert_eq!(s.take_memory_export(&editado(), None), None, "nadie lo pidió");
    s.apply_banner(BannerAction::ExportMine);
    let mia = editado();
    let bytes = s.take_memory_export(&mia, None).expect("bytes");
    let file = formats::project::load_project(std::str::from_utf8(&bytes).unwrap()).unwrap();
    assert_eq!(file.document, mia);
    assert_eq!(s.take_memory_export(&mia, None), None, "una sola vez");
}

// ---- Pintado (humo headless) ----

mod pintado {
    use super::*;
    use bevy_egui::egui;

    fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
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

    /// Pinta DOS fotogramas y devuelve el texto del segundo.
    fn pintado(banner: &Banner) -> Vec<String> {
        let ctx = egui::Context::default();
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
        let mut out = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(pantalla), ..Default::default() };
            let full = ctx.run(input, |ctx| {
                assert_eq!(super::super::recover::paint_banner(ctx, banner), None);
            });
            out = texts(&full.shapes);
        }
        out
    }

    fn contiene(textos: &[String], parte: &str) -> bool {
        textos.iter().any(|t| t.contains(parte))
    }

    #[test]
    fn el_banner_de_solo_lectura_enseña_el_aviso_y_sus_dos_botones() {
        let t = pintado(&sesion(false).banner().unwrap());
        for esperado in ["solo lectura", "Abrir igualmente", "Exportar copia"] {
            assert!(contiene(&t, esperado), "falta «{esperado}»: {t:?}");
        }
    }

    #[test]
    fn la_advertencia_de_abrir_igualmente_enseña_continuar_y_cancelar() {
        let mut s = sesion(false);
        s.apply_banner(BannerAction::OpenAnyway);
        let t = pintado(&s.banner().unwrap());
        for esperado in ["perder cambios", "Continuar", "Cancelar"] {
            assert!(contiene(&t, esperado), "falta «{esperado}»: {t:?}");
        }
    }

    #[test]
    fn el_banner_de_conflicto_enseña_las_tres_salidas() {
        let t = pintado(&con_conflicto().banner().unwrap());
        for esperado in ["cambió en otra ventana", "Guardar como copia", "Sobrescribir", "Exportar"]
        {
            assert!(contiene(&t, esperado), "falta «{esperado}»: {t:?}");
        }
    }
}

mod pintado_w2 {
    use super::*;
    use bevy_egui::egui;

    fn textos(banner: &Banner) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1800.0, 700.0));
        let mut out = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(pantalla), ..Default::default() };
            let full = ctx.run(input, |ctx| {
                super::super::recover::paint_banner(ctx, banner);
            });
            out.clear();
            full.shapes.iter().for_each(|s| walk(&s.shape, &mut out));
        }
        out
    }

    #[test]
    fn el_banner_de_fallo_enseña_exportar_y_el_de_papelera_restaurar() {
        let mut s = sesion(true);
        s.tick(AUTOSAVE_PERIOD_SECS, &editado(), None);
        s.attach(ReqId(1));
        s.on_reply(&envelope(1, Err(StoreError::QuotaExceeded)));
        let t = textos(&s.banner().unwrap());
        assert!(t.iter().any(|x| x == "Exportar"), "{t:?}");
        assert!(t.iter().any(|x| x.contains("No se pudo guardar tu trabajo")), "{t:?}");
        let t = textos(&super::en_papelera().banner().unwrap());
        for esperado in ["Restaurar", "Exportar"] {
            assert!(t.iter().any(|x| x == esperado), "falta «{esperado}»: {t:?}");
        }
    }
}

/// L19c: salir (cerrar la ventana) DURANTE «Guardar como copia» no deja una copia vacía
/// visible en la lista: la despedida espera a que la copia termine (con su documento
/// dentro) y solo entonces se despide.
#[test]
fn salir_durante_guardar_como_copia_espera_a_que_la_copia_termine() {
    let mut s = con_conflicto();
    let mia = editado();
    s.apply_banner(BannerAction::SaveCopy);
    let Some(StoreRequest::Create { .. }) = s.copy_step(&mia, None) else { panic!("Create") };
    s.attach_copy(ReqId(20));
    // El usuario cierra la ventana con la copia creándose.
    assert!(s.begin_leave(AfterLeave::Exit));
    assert_eq!(s.leave_step(0.016, &mia, None), LeaveStep::Wait, "no se va con la copia a medias");
    assert!(s.is_active(), "la sesión sigue");
    // Llega «creada»: toca guardar en ella; la despedida sigue esperando.
    let nuevo = pid(2);
    s.on_reply(&envelope(20, Ok(StoreReply::Created(meta_de(nuevo, "Grulla (copia)")))));
    let Some(StoreRequest::Save { .. }) = s.copy_step(&mia, None) else { panic!("Save") };
    s.attach_copy(ReqId(21));
    assert_eq!(s.leave_step(0.016, &mia, None), LeaveStep::Wait);
    // La copia queda guardada: ahora sí se despide, de LA COPIA (que tiene el documento).
    let saved = Saved {
        fingerprint: Fingerprint::of(b"copia"),
        meta: meta_de(nuevo, "Grulla (copia)"),
        cache_stale: false,
    };
    s.on_reply(&envelope(21, Ok(StoreReply::Saved(saved))));
    // Ahora sí se despide, y de LA COPIA (que tiene el documento): guarda por última vez...
    let LeaveStep::Submit(StoreRequest::Save { id, .. }) = s.leave_step(0.016, &mia, None) else {
        panic!("debio guardar al despedirse")
    };
    assert_eq!(id, nuevo);
    s.attach(ReqId(30));
    let saved = Saved {
        fingerprint: Fingerprint::of(b"copia2"),
        meta: meta_de(nuevo, "Grulla (copia)"),
        cache_stale: false,
    };
    s.on_reply(&envelope(30, Ok(StoreReply::Saved(saved))));
    // ...y se va de la copia, no del original.
    match s.leave_step(0.016, &mia, None) {
        LeaveStep::Finish { id, .. } => assert_eq!(id, nuevo),
        other => panic!("debio despedirse de la copia: {other:?}"),
    }
}

/// Si el almacén no contesta nunca, la espera tiene tope (no se queda para siempre).
#[test]
fn la_espera_de_la_copia_al_salir_tiene_tope() {
    let mut s = con_conflicto();
    let mia = editado();
    s.apply_banner(BannerAction::SaveCopy);
    s.copy_step(&mia, None);
    s.attach_copy(ReqId(20));
    s.begin_leave(AfterLeave::Exit);
    assert_eq!(s.leave_step(0.016, &mia, None), LeaveStep::Wait);
    let paso = s.leave_step(EXIT_WAIT_SECS + 1.0, &mia, None);
    assert_ne!(paso, LeaveStep::Wait, "pasado el tope sigue el camino de siempre: {paso:?}");
}

/// S3: que OTRA pestaña tenga el archivo ocupado no es un fallo del disco: el
/// banner alarmante («No se pudo guardar tu trabajo…») no sale, el indicador no se
/// pone en rojo («Error»), el texto propio queda en el globo y el siguiente periodo
/// lo reintenta solo.
#[test]
fn ocupado_en_otra_pestana_se_reintenta_sin_banner_ni_error_rojo() {
    let mut s = sesion(true);
    let doc = editado();
    s.tick(AUTOSAVE_PERIOD_SECS, &doc, None);
    s.attach(ReqId(1));
    s.on_reply(&envelope(1, Err(StoreError::Busy)));

    assert_eq!(s.problem(), Some(&SaveProblem::Busy));
    assert!(s.banner().is_none(), "sin banner alarmante: {:?}", s.banner());
    assert_eq!(s.indicator(&doc, None), Some(SaveIndicator::Unsaved));
    let texto = s.problem_text().expect("el globo explica por qué");
    assert!(texto.contains("ocupado en otra pestaña"), "{texto}");
    assert!(
        matches!(s.tick(AUTOSAVE_PERIOD_SECS, &doc, None), Some(StoreRequest::Save { .. })),
        "se reintenta en el siguiente periodo"
    );
    // Reintentado y guardado: el aviso desaparece.
    s.attach(ReqId(2));
    let saved = Saved {
        fingerprint: Fingerprint::of(b"ok"),
        meta: meta_de(pid(1), "Grulla"),
        cache_stale: false,
    };
    s.on_reply(&envelope(2, Ok(StoreReply::Saved(saved))));
    assert_eq!(s.problem(), None);
}
