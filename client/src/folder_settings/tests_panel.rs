//! El pintado del panel «Carpeta de proyectos…» y su traducción a acciones (T18.2).

use super::panel::{delete_lines, paint_folder_panel, report_lines, FolderAction};
use super::*;
use bevy_egui::egui;
use project_store::relocate::{DeleteReport, RelocateFailure};
use project_store::root::PathWarning;
use project_store::{IdSource, ProjectId, RandomIdsForTests};

fn id(n: u64) -> ProjectId {
    RandomIdsForTests::new(n).new_id()
}

fn nueva() -> PathBuf {
    PathBuf::from("/home/Documentos/Origami Patterns")
}

fn panel() -> FolderSettingsRes {
    let env = FolderEnv {
        current_root: PathBuf::from("/datos/proyectos"),
        default_dir: Some(PathBuf::from("/datos/proyectos")),
        config_dir: Some(PathBuf::from("/config")),
        install_dir: PathBuf::from("/programa"),
    };
    let mut p = FolderSettingsRes::new(env, Some(Path::new("/home/Documentos")));
    p.open();
    p
}

fn valida(p: &mut FolderSettingsRes) {
    p.begin_choose();
    p.dialog_result(Some(nueva()));
    p.take_job();
    p.on_result(FolderResult::Validated { path: nueva(), verdict: Ok(PathVerdict::default()) });
}

fn movido(p: &mut FolderSettingsRes) {
    valida(p);
    p.choose_move();
    p.take_job();
    p.on_result(FolderResult::Moved {
        to: nueva(),
        report: RelocateReport { copied: vec![id(1), id(2)], ..Default::default() },
    });
}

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

fn posicion_de(shapes: &[egui::epaint::ClippedShape], parte: &str) -> egui::Pos2 {
    fn walk(shape: &egui::Shape, parte: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains(parte) => {
                Some(t.pos + t.galley.rect.center().to_vec2())
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, parte)),
            _ => None,
        }
    }
    shapes.iter().find_map(|s| walk(&s.shape, parte)).unwrap_or_else(|| panic!("sin «{parte}»"))
}

fn frame(
    ctx: &egui::Context,
    p: &FolderSettingsRes,
    time: f64,
    events: Vec<egui::Event>,
) -> (egui::FullOutput, Vec<FolderAction>) {
    let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 800.0));
    let input = egui::RawInput {
        screen_rect: Some(pantalla),
        time: Some(time),
        events,
        ..Default::default()
    };
    let mut actions = Vec::new();
    let full = ctx.run(input, |ctx| actions = paint_folder_panel(ctx, p));
    (full, actions)
}

fn pintado(p: &FolderSettingsRes) -> Vec<String> {
    let ctx = egui::Context::default();
    frame(&ctx, p, 0.0, vec![]);
    texts(&frame(&ctx, p, 0.1, vec![]).0.shapes)
}

fn contiene(t: &[String], parte: &str) -> bool {
    t.iter().any(|x| x.contains(parte))
}

fn pulsa(p: &FolderSettingsRes, boton: &str) -> Vec<FolderAction> {
    let ctx = egui::Context::default();
    frame(&ctx, p, 0.0, vec![]);
    let full = frame(&ctx, p, 0.1, vec![]).0;
    let pos = posicion_de(&full.shapes, boton);
    let ev = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let mut actions =
        frame(&ctx, p, 0.2, vec![egui::Event::PointerMoved(pos), ev(true), ev(false)]).1;
    actions.extend(frame(&ctx, p, 0.3, vec![]).1);
    actions
}

// ---- Informe ----

#[test]
fn un_movimiento_limpio_no_tiene_incidencias_que_contar() {
    let limpio = RelocateReport { copied: vec![id(1)], ..Default::default() };
    assert_eq!(report_lines(&limpio), Vec::<String>::new());
}

#[test]
fn el_informe_cuenta_lo_omitido_lo_conservado_lo_sustituido_y_lo_que_fallo() {
    let r = RelocateReport {
        skipped_locked: vec![id(1), id(2)],
        kept_destination: vec![id(3)],
        replaced_destination: vec![id(4)],
        failed: vec![RelocateFailure { what: "prefs.json".into(), reason: "disco lleno".into() }],
        ..Default::default()
    };
    let lines = report_lines(&r);
    let todo = lines.join("\n");
    assert!(todo.contains("2") && todo.contains("otra ventana"), "{todo}");
    assert!(todo.contains("más reciente"), "{todo}");
    assert!(todo.contains("prefs.json") && todo.contains("disco lleno"), "{todo}");
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert!(lines[1].contains("ya estaba"), "{lines:?}");
}

#[test]
fn lo_que_cambio_en_el_origen_se_cuenta_en_el_resultado_del_borrado() {
    let limpio = DeleteReport { removed_projects: vec![id(1)], ..Default::default() };
    assert_eq!(delete_lines(&limpio), Vec::<String>::new());
    let uno = DeleteReport { kept_changed: vec![id(2)], ..Default::default() };
    let t = delete_lines(&uno).join("\n");
    assert!(t.contains("1 proyecto") && t.contains("cambió"), "{t}");
    assert!(t.contains("se conservó"), "{t}");
    let dos = DeleteReport { kept_changed: vec![id(2), id(3)], ..Default::default() };
    let t = delete_lines(&dos).join("\n");
    assert!(t.contains("2 proyectos") && t.contains("cambiaron"), "{t}");
}

// ---- Estados ----

#[test]
fn cerrado_no_pinta_nada() {
    let mut p = panel();
    p.close();
    let ctx = egui::Context::default();
    let (full, actions) = frame(&ctx, &p, 0.0, vec![]);
    assert!(texts(&full.shapes).is_empty());
    assert!(actions.is_empty());
}

#[test]
fn en_reposo_enseña_la_ruta_actual_el_explorador_el_cambio_y_la_recomendacion() {
    let t = pintado(&panel());
    for esperado in [
        "Carpeta de proyectos",
        "/datos/proyectos",
        "Abrir en el explorador",
        "Cambiar carpeta",
        "Origami Patterns",
        "copia de seguridad",
        "Usar esta carpeta",
    ] {
        assert!(contiene(&t, esperado), "falta «{esperado}»: {t:?}");
    }
}

#[test]
fn si_ya_se_usa_la_recomendada_no_se_vuelve_a_recomendar() {
    let env = FolderEnv {
        current_root: nueva(),
        default_dir: None,
        config_dir: None,
        install_dir: PathBuf::from("/programa"),
    };
    let mut p = FolderSettingsRes::new(env, Some(Path::new("/home/Documentos")));
    p.open();
    let t = pintado(&p);
    assert!(!contiene(&t, "Usar esta carpeta"), "{t:?}");
}

#[test]
fn una_carpeta_valida_ofrece_mover_o_empezar_y_explica_la_diferencia() {
    let mut p = panel();
    valida(&mut p);
    let t = pintado(&p);
    for esperado in ["Mover mis proyectos", "Empezar en la carpeta nueva", "papelera"] {
        assert!(contiene(&t, esperado), "falta «{esperado}»: {t:?}");
    }
}

#[test]
fn una_unidad_de_red_avisa_sin_rechazar() {
    let mut p = panel();
    p.begin_choose();
    p.dialog_result(Some(nueva()));
    p.take_job();
    p.on_result(FolderResult::Validated {
        path: nueva(),
        verdict: Ok(PathVerdict { warnings: vec![PathWarning::NetworkDrive] }),
    });
    let t = pintado(&p);
    assert!(contiene(&t, "unidad de red"), "{t:?}");
    assert!(contiene(&t, "Mover mis proyectos"), "avisar no es rechazar");
}

#[test]
fn una_carpeta_rechazada_enseña_la_causa_y_no_ofrece_mover() {
    let mut p = panel();
    p.begin_choose();
    p.dialog_result(Some(PathBuf::from("/programa/x")));
    p.take_job();
    p.on_result(FolderResult::Validated {
        path: PathBuf::from("/programa/x"),
        verdict: Err(PathRejection::InsideInstallDir),
    });
    let t = pintado(&p);
    assert!(contiene(&t, "carpeta de instalación"), "{t:?}");
    assert!(
        !contiene(&t, "Mover mis proyectos") && !contiene(&t, "Empezar en la carpeta"),
        "{t:?}"
    );
}

#[test]
fn mientras_trabaja_lo_dice() {
    let mut p = panel();
    valida(&mut p);
    p.choose_move();
    let t = pintado(&p);
    assert!(contiene(&t, "Moviendo tus proyectos"), "{t:?}");
}

#[test]
fn tras_mover_cuenta_el_resultado_y_ofrece_borrar_la_copia_antigua() {
    let mut p = panel();
    movido(&mut p);
    let t = pintado(&p);
    assert!(contiene(&t, "Se movieron 2 proyectos"), "{t:?}");
    assert!(contiene(&t, "Borrar la copia antigua"), "{t:?}");
    assert!(contiene(&t, "/datos/proyectos"), "dice dónde siguen los originales: {t:?}");
}

#[test]
fn borrar_la_copia_antigua_pide_confirmacion_explicita_con_conservarla_a_mano() {
    let mut p = panel();
    movido(&mut p);
    p.take_switch();
    p.ask_delete_old();
    let t = pintado(&p);
    for esperado in ["no se puede deshacer", "Sí, borrar la copia antigua", "Conservarla"] {
        assert!(contiene(&t, esperado), "falta «{esperado}»: {t:?}");
    }
}

#[test]
fn un_fallo_dice_que_la_carpeta_no_cambio() {
    let mut p = panel();
    valida(&mut p);
    p.choose_move();
    p.take_job();
    p.on_result(FolderResult::MoveFailed {
        to: nueva(),
        message: "No se pudieron copiar todos los proyectos.".into(),
        report: None,
    });
    let t = pintado(&p);
    assert!(contiene(&t, "No se pudieron copiar"), "{t:?}");
    assert!(contiene(&t, "no ha cambiado"), "{t:?}");
}

// ---- Clics ----

#[test]
fn los_botones_del_reposo_piden_lo_que_dicen() {
    let p = panel();
    assert_eq!(pulsa(&p, "Abrir en el explorador"), vec![FolderAction::OpenExplorer]);
    assert_eq!(pulsa(&p, "Cambiar carpeta"), vec![FolderAction::Change]);
    assert_eq!(pulsa(&p, "Usar esta carpeta"), vec![FolderAction::UseRecommended]);
    assert_eq!(pulsa(&p, "Cerrar"), vec![FolderAction::Close]);
}

#[test]
fn los_botones_de_una_carpeta_valida_piden_mover_o_empezar() {
    let mut p = panel();
    valida(&mut p);
    assert_eq!(pulsa(&p, "Mover mis proyectos"), vec![FolderAction::Move]);
    assert_eq!(pulsa(&p, "Empezar en la carpeta nueva"), vec![FolderAction::Start]);
}

#[test]
fn los_botones_del_borrado_recorren_ofrecer_preguntar_y_confirmar() {
    let mut p = panel();
    movido(&mut p);
    p.take_switch();
    assert_eq!(pulsa(&p, "Borrar la copia antigua"), vec![FolderAction::AskDelete]);
    p.ask_delete_old();
    assert_eq!(pulsa(&p, "Sí, borrar la copia antigua"), vec![FolderAction::ConfirmDelete]);
    assert_eq!(pulsa(&p, "Conservarla"), vec![FolderAction::CancelDelete]);
}

#[test]
fn las_acciones_del_panel_llegan_a_la_maquina_de_estados() {
    let mut p = panel();
    valida(&mut p);
    p.apply(FolderAction::Move);
    assert_eq!(p.take_job(), Some(FolderJob::Move { to: nueva() }));
    let mut q = panel();
    q.apply(FolderAction::OpenExplorer);
    assert!(q.take_explorer_request().is_some());
    q.apply(FolderAction::Close);
    assert!(!q.is_open());
}

#[test]
fn cada_accion_del_panel_llega_a_su_transicion() {
    // Empezar.
    let mut p = panel();
    valida(&mut p);
    p.apply(FolderAction::Start);
    assert_eq!(p.take_job(), Some(FolderJob::Start { to: nueva() }));
    // Cambiar y usar la recomendada.
    let mut p = panel();
    p.apply(FolderAction::Change);
    assert!(p.take_dialog_request());
    let mut p = panel();
    p.apply(FolderAction::UseRecommended);
    assert_eq!(p.take_job(), Some(FolderJob::Validate { path: nueva() }));
    // El borrado: preguntar, cancelar, preguntar y confirmar.
    let mut p = panel();
    movido(&mut p);
    p.apply(FolderAction::AskDelete);
    assert!(matches!(
        p.state(),
        FolderState::Done(Done::Moved { delete: DeleteStage::Confirming, .. })
    ));
    p.apply(FolderAction::CancelDelete);
    assert!(matches!(
        p.state(),
        FolderState::Done(Done::Moved { delete: DeleteStage::Offered, .. })
    ));
    p.apply(FolderAction::AskDelete);
    p.apply(FolderAction::ConfirmDelete);
    assert!(matches!(p.take_job(), Some(FolderJob::DeleteOld { .. })));
}

// ---- «Avisar de versiones nuevas» (instalador-escritorio, lote 7) ----

const AVISOS: &str = "Avisar de versiones nuevas";

#[test]
fn el_panel_ofrece_el_interruptor_de_avisos_y_empieza_activo() {
    let p = panel();
    assert!(p.check_updates(), "por defecto el aviso esta activo");
    assert!(contiene(&pintado(&p), AVISOS));
}

#[test]
fn pulsar_el_interruptor_activo_pide_apagar_los_avisos() {
    let p = panel();
    let acciones = pulsa(&p, AVISOS);
    assert!(acciones.contains(&FolderAction::SetCheckUpdates(false)), "{acciones:?}");
    assert!(!acciones.contains(&FolderAction::SetCheckUpdates(true)), "{acciones:?}");
}

#[test]
fn pulsar_el_interruptor_apagado_pide_encender_los_avisos() {
    let mut p = panel();
    p.set_check_updates_loaded(false);
    let acciones = pulsa(&p, AVISOS);
    assert!(acciones.contains(&FolderAction::SetCheckUpdates(true)), "{acciones:?}");
}

#[test]
fn el_interruptor_deja_una_peticion_de_escritura_que_se_entrega_una_vez() {
    let mut p = panel();
    p.apply(FolderAction::SetCheckUpdates(false));
    assert!(!p.check_updates());
    assert_eq!(p.take_check_updates_change(), Some(false));
    assert_eq!(p.take_check_updates_change(), None, "una sola vez");
}

#[test]
fn lo_leido_de_config_json_no_genera_una_escritura() {
    let mut p = panel();
    p.set_check_updates_loaded(false);
    assert!(!p.check_updates());
    assert_eq!(p.take_check_updates_change(), None, "leer no escribe");
}

#[test]
fn si_no_se_pudo_guardar_el_interruptor_vuelve_a_su_valor_y_lo_dice() {
    let mut p = panel();
    p.apply(FolderAction::SetCheckUpdates(false));
    p.take_check_updates_change();
    p.check_updates_not_saved(true);
    assert!(p.check_updates(), "el interruptor refleja lo que HAY en disco");
}
