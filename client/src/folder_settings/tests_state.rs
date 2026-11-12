//! La máquina de estados del ajuste «Carpeta de proyectos…», sin disco ni egui (T18.1).

use super::*;
use project_store::ProjectId;
use project_store::{IdSource, RandomIdsForTests};

fn env() -> FolderEnv {
    FolderEnv {
        current_root: PathBuf::from("/datos/proyectos"),
        default_dir: Some(PathBuf::from("/datos/proyectos")),
        config_dir: Some(PathBuf::from("/config/Origami Patterns")),
        install_dir: PathBuf::from("/programa"),
    }
}

fn panel() -> FolderSettingsRes {
    FolderSettingsRes::new(env(), Some(Path::new("/home/Documentos")))
}

fn nueva() -> PathBuf {
    PathBuf::from("/home/Documentos/Origami Patterns")
}

fn id() -> ProjectId {
    RandomIdsForTests::new(5).new_id()
}

/// Un panel con una carpeta válida ya elegida.
fn con_carpeta_valida() -> FolderSettingsRes {
    let mut p = panel();
    p.open();
    p.begin_choose();
    p.dialog_result(Some(nueva()));
    assert_eq!(p.take_job(), Some(FolderJob::Validate { path: nueva() }));
    p.on_result(FolderResult::Validated { path: nueva(), verdict: Ok(PathVerdict::default()) });
    p
}

fn informe_ok() -> RelocateReport {
    RelocateReport { copied: vec![id()], ..Default::default() }
}

/// Un panel que acaba de mover con éxito (el almacén aún no cambió de raíz).
fn tras_mover() -> FolderSettingsRes {
    let mut p = con_carpeta_valida();
    p.choose_move();
    p.take_job();
    p.on_result(FolderResult::Moved { to: nueva(), report: informe_ok() });
    p
}

// ---- Abrir y cerrar ----

#[test]
fn el_panel_empieza_cerrado_y_al_abrirlo_siempre_limpio() {
    let mut p = panel();
    assert!(!p.is_open());
    p.open();
    assert!(p.is_open() && *p.state() == FolderState::Idle);
    let mut p = con_carpeta_valida();
    assert!(matches!(p.state(), FolderState::Picked { .. }));
    assert!(p.close());
    assert!(!p.is_open());
    p.open();
    assert_eq!(*p.state(), FolderState::Idle, "no arrastra la carpeta anterior");
}

#[test]
fn no_se_cierra_mientras_hay_un_trabajo_en_marcha() {
    let mut p = con_carpeta_valida();
    p.choose_move();
    assert!(p.is_busy());
    assert!(!p.close());
    assert!(p.is_open());
}

// ---- Recomendación ----

#[test]
fn recomienda_documentos_salvo_que_ya_sea_la_actual_o_no_haya_documentos() {
    assert_eq!(panel().recommended(), Some(nueva().as_path()));
    assert_eq!(FolderSettingsRes::new(env(), None).recommended(), None);
    let mut e = env();
    e.current_root = nueva();
    assert_eq!(FolderSettingsRes::new(e, Some(Path::new("/home/Documentos"))).recommended(), None);
}

#[test]
fn usar_la_recomendada_valida_esa_carpeta() {
    let mut p = panel();
    p.open();
    p.use_recommended();
    assert_eq!(*p.state(), FolderState::Working(Work::Validating(nueva())));
    assert_eq!(p.take_job(), Some(FolderJob::Validate { path: nueva() }));
    // Sin recomendación no hace nada.
    let mut sin = FolderSettingsRes::new(env(), None);
    sin.open();
    sin.use_recommended();
    assert_eq!(*sin.state(), FolderState::Idle);
    assert_eq!(sin.take_job(), None);
}

// ---- Elegir carpeta ----

#[test]
fn cambiar_carpeta_pide_el_selector_una_vez_y_cancelarlo_vuelve_a_reposo() {
    let mut p = panel();
    p.open();
    p.begin_choose();
    assert_eq!(*p.state(), FolderState::Choosing);
    assert!(p.take_dialog_request());
    assert!(!p.take_dialog_request(), "una sola vez");
    p.dialog_result(None);
    assert_eq!(*p.state(), FolderState::Idle);
    assert_eq!(p.take_job(), None, "cancelar no valida nada");
}

#[test]
fn elegir_una_carpeta_la_manda_a_validar() {
    let mut p = panel();
    p.open();
    p.begin_choose();
    p.dialog_result(Some(nueva()));
    assert_eq!(*p.state(), FolderState::Working(Work::Validating(nueva())));
    assert_eq!(p.take_job(), Some(FolderJob::Validate { path: nueva() }));
    assert_eq!(p.take_job(), None);
}

#[test]
fn con_un_trabajo_en_marcha_no_se_acepta_otra_orden() {
    let mut p = con_carpeta_valida();
    p.choose_move();
    p.take_job();
    p.begin_choose();
    assert!(!p.take_dialog_request());
    p.use_recommended();
    assert_eq!(p.take_job(), None);
    assert!(matches!(p.state(), FolderState::Working(Work::Moving(_))));
}

// ---- Veredicto ----

#[test]
fn una_carpeta_valida_ofrece_mover_o_empezar() {
    let p = con_carpeta_valida();
    assert_eq!(
        *p.state(),
        FolderState::Picked { path: nueva(), verdict: Ok(PathVerdict::default()) }
    );
}

#[test]
fn una_carpeta_rechazada_enseña_la_causa_y_no_deja_mover_ni_empezar() {
    let mut p = panel();
    p.open();
    p.begin_choose();
    p.dialog_result(Some(PathBuf::from("/programa/datos")));
    p.take_job();
    p.on_result(FolderResult::Validated {
        path: PathBuf::from("/programa/datos"),
        verdict: Err(PathRejection::InsideInstallDir),
    });
    let FolderState::Picked { verdict: Err(why), .. } = p.state().clone() else {
        panic!("{:?}", p.state())
    };
    assert!(why.to_string().contains("instalación"));
    p.choose_move();
    p.choose_start();
    assert_eq!(p.take_job(), None, "ruta rechazada ⇒ sin cambios");
    assert!(matches!(p.state(), FolderState::Picked { verdict: Err(_), .. }));
    assert_eq!(p.take_switch(), None);
}

#[test]
fn un_veredicto_de_otra_carpeta_o_sin_pedirlo_se_ignora() {
    let mut p = panel();
    p.open();
    p.on_result(FolderResult::Validated { path: nueva(), verdict: Ok(PathVerdict::default()) });
    assert_eq!(*p.state(), FolderState::Idle);
    p.begin_choose();
    p.dialog_result(Some(nueva()));
    p.on_result(FolderResult::Validated {
        path: PathBuf::from("/otra"),
        verdict: Ok(PathVerdict::default()),
    });
    assert_eq!(*p.state(), FolderState::Working(Work::Validating(nueva())));
}

// ---- Mover / empezar ----

#[test]
fn mover_encarga_el_trabajo_y_solo_al_terminar_bien_pide_cambiar_de_raiz() {
    let mut p = con_carpeta_valida();
    p.choose_move();
    assert_eq!(*p.state(), FolderState::Working(Work::Moving(nueva())));
    assert_eq!(p.take_job(), Some(FolderJob::Move { to: nueva() }));
    assert_eq!(p.take_switch(), None, "aún no ha terminado");
    p.on_result(FolderResult::Moved { to: nueva(), report: informe_ok() });
    let FolderState::Done(Done::Moved { from, to, delete, .. }) = p.state().clone() else {
        panic!("{:?}", p.state())
    };
    assert_eq!(
        (from, to, delete),
        (PathBuf::from("/datos/proyectos"), nueva(), DeleteStage::Offered)
    );
    assert_eq!(p.take_switch(), Some(nueva()));
    assert_eq!(p.take_switch(), None, "una sola vez");
}

#[test]
fn un_movimiento_fallido_no_cambia_de_raiz_y_lo_cuenta() {
    let mut p = con_carpeta_valida();
    p.choose_move();
    p.take_job();
    let parcial = RelocateReport {
        failed: vec![project_store::relocate::RelocateFailure {
            what: "x".into(),
            reason: "disco lleno".into(),
        }],
        ..Default::default()
    };
    p.on_result(FolderResult::MoveFailed {
        to: nueva(),
        message: "no se pudo copiar".into(),
        report: Some(parcial.clone()),
    });
    assert_eq!(
        *p.state(),
        FolderState::Failed { message: "no se pudo copiar".into(), report: Some(parcial) }
    );
    assert_eq!(p.take_switch(), None, "la ruta no cambia");
}

#[test]
fn empezar_en_la_carpeta_nueva_cambia_de_raiz_sin_copiar() {
    let mut p = con_carpeta_valida();
    p.choose_start();
    assert_eq!(*p.state(), FolderState::Working(Work::Starting(nueva())));
    assert_eq!(p.take_job(), Some(FolderJob::Start { to: nueva() }));
    p.on_result(FolderResult::Started { to: nueva() });
    assert_eq!(*p.state(), FolderState::Done(Done::Started { to: nueva() }));
    assert_eq!(p.take_switch(), Some(nueva()));
}

#[test]
fn empezar_fallido_no_cambia_de_raiz() {
    let mut p = con_carpeta_valida();
    p.choose_start();
    p.take_job();
    p.on_result(FolderResult::StartFailed { to: nueva(), message: "sin permiso".into() });
    assert!(matches!(p.state(), FolderState::Failed { .. }));
    assert_eq!(p.take_switch(), None);
}

// ---- Borrar la copia antigua ----

#[test]
fn borrar_la_copia_antigua_exige_preguntar_y_confirmar() {
    let mut p = tras_mover();
    p.take_switch();
    p.switched(nueva());
    // Confirmar SIN haber preguntado no encarga nada.
    p.confirm_delete_old();
    assert_eq!(p.take_job(), None);
    // Preguntar tampoco borra: solo pregunta.
    p.ask_delete_old();
    assert_eq!(p.take_job(), None);
    assert!(matches!(
        p.state(),
        FolderState::Done(Done::Moved { delete: DeleteStage::Confirming, .. })
    ));
    // Cancelar vuelve a ofrecerlo y no borra.
    p.cancel_delete_old();
    assert_eq!(p.take_job(), None);
    assert!(matches!(
        p.state(),
        FolderState::Done(Done::Moved { delete: DeleteStage::Offered, .. })
    ));
    // Preguntar y confirmar encarga el borrado DEL ORIGEN con el informe del movimiento.
    p.ask_delete_old();
    p.confirm_delete_old();
    assert_eq!(*p.state(), FolderState::Working(Work::DeletingOld));
    assert_eq!(
        p.take_job(),
        Some(FolderJob::DeleteOld {
            from: PathBuf::from("/datos/proyectos"),
            report: informe_ok()
        })
    );
}

#[test]
fn el_resultado_del_borrado_se_guarda_en_el_estado() {
    let mut p = tras_mover();
    p.ask_delete_old();
    p.confirm_delete_old();
    p.take_job();
    let borrado = DeleteReport { removed_projects: vec![id()], ..Default::default() };
    p.on_result(FolderResult::OldDeleted(borrado.clone()));
    assert!(matches!(
        p.state(),
        FolderState::Done(Done::Moved { delete: DeleteStage::Deleted(r), .. }) if *r == borrado
    ));
    // Y un fallo del borrado no tumba el movimiento ya hecho.
    let mut q = tras_mover();
    q.ask_delete_old();
    q.confirm_delete_old();
    q.take_job();
    q.on_result(FolderResult::DeleteFailed("acceso denegado".into()));
    assert!(matches!(
        q.state(),
        FolderState::Done(Done::Moved { delete: DeleteStage::Failed(m), .. }) if m == "acceso denegado"
    ));
}

#[test]
fn el_explorador_se_pide_una_vez_con_la_carpeta_actual() {
    let mut p = panel();
    assert_eq!(p.take_explorer_request(), None);
    p.request_explorer();
    assert_eq!(p.take_explorer_request(), Some(PathBuf::from("/datos/proyectos")));
    assert_eq!(p.take_explorer_request(), None);
}

/// Ya borrada (o en curso) la copia antigua, no se puede volver a preguntar ni encargar.
#[test]
fn una_copia_ya_borrada_no_se_puede_volver_a_borrar() {
    let mut p = tras_mover();
    p.ask_delete_old();
    p.confirm_delete_old();
    p.take_job();
    p.on_result(FolderResult::OldDeleted(DeleteReport::default()));
    p.ask_delete_old();
    p.confirm_delete_old();
    assert_eq!(p.take_job(), None);
    assert!(matches!(
        p.state(),
        FolderState::Done(Done::Moved { delete: DeleteStage::Deleted(_), .. })
    ));
}

// ---- Recuperar una carpeta que ya no está (T18.5) ----

#[test]
fn recuperar_pide_el_selector_sin_abrir_el_panel() {
    let mut p = panel();
    p.begin_recovery();
    assert!(!p.is_open(), "es la pantalla «No se encuentra tu carpeta», no el panel");
    assert!(p.take_dialog_request());
    assert_eq!(*p.state(), FolderState::Choosing);
}

/// No hay nada que mover (la carpeta vieja no está): una carpeta válida se adopta
/// directamente, sin pasar por «Mover / Empezar».
#[test]
fn recuperar_con_una_carpeta_valida_empieza_en_ella_sin_preguntar() {
    let mut p = panel();
    p.begin_recovery();
    p.take_dialog_request();
    p.dialog_result(Some(nueva()));
    p.take_job();
    p.on_result(FolderResult::Validated { path: nueva(), verdict: Ok(PathVerdict::default()) });
    assert_eq!(*p.state(), FolderState::Working(Work::Starting(nueva())));
    assert_eq!(p.take_job(), Some(FolderJob::Start { to: nueva() }));
    p.on_result(FolderResult::Started { to: nueva() });
    assert_eq!(p.take_switch(), Some(nueva()));
}

#[test]
fn recuperar_con_una_carpeta_rechazada_se_queda_con_la_causa_y_sin_cambios() {
    let mut p = panel();
    p.begin_recovery();
    p.take_dialog_request();
    p.dialog_result(Some(PathBuf::from("/programa/x")));
    p.take_job();
    p.on_result(FolderResult::Validated {
        path: PathBuf::from("/programa/x"),
        verdict: Err(PathRejection::InsideInstallDir),
    });
    assert!(matches!(p.state(), FolderState::Picked { verdict: Err(_), .. }));
    assert_eq!(p.take_job(), None);
    assert_eq!(p.take_switch(), None);
    // Y se puede volver a elegir otra.
    p.begin_recovery();
    assert!(p.take_dialog_request());
}

#[test]
fn el_panel_normal_no_adopta_la_carpeta_sin_preguntar() {
    // Contrapunto: fuera de la recuperación SÍ hay que elegir Mover o Empezar.
    let p = con_carpeta_valida();
    assert!(matches!(p.state(), FolderState::Picked { verdict: Ok(_), .. }));
}

// ---- Trabajo perdido y notas ----

#[test]
fn un_hilo_que_muere_sin_contestar_es_un_fallo_y_la_ruta_no_cambia() {
    let mut p = con_carpeta_valida();
    p.choose_move();
    p.take_job();
    assert!(p.is_working());
    p.job_lost();
    assert!(!p.is_working());
    let FolderState::Failed { message, .. } = p.state().clone() else { panic!("{:?}", p.state()) };
    assert!(message.contains("interrumpió"), "{message}");
    assert_eq!(p.take_switch(), None);
    // Sin trabajo en marcha no hace nada.
    let mut q = panel();
    q.job_lost();
    assert_eq!(*q.state(), FolderState::Idle);
}

#[test]
fn la_nota_de_rechazo_es_la_causa_o_el_fallo_y_nada_mas() {
    let mut p = panel();
    assert_eq!(p.rejection_note(), None);
    p.open();
    p.begin_choose();
    p.dialog_result(Some(PathBuf::from("/programa/x")));
    p.take_job();
    p.on_result(FolderResult::Validated {
        path: PathBuf::from("/programa/x"),
        verdict: Err(PathRejection::InsideInstallDir),
    });
    assert!(p.rejection_note().unwrap().contains("instalación"));
    let q = con_carpeta_valida();
    assert_eq!(q.rejection_note(), None, "una carpeta válida no es un rechazo");
}
