//! Los trabajos del ajuste «Carpeta de proyectos…» contra DISCO REAL (tempdirs):
//! validar, mover, empezar y borrar la copia antigua (T18.3 / T18.4).

use super::*;
use crate::project_store::env::{SystemClock, UuidIds};
use project_store::block_on::block_on;
use project_store::settings::load_settings;
use project_store::{DirStore, Locks, ProjectId};

struct Entorno {
    _raiz: tempfile::TempDir,
    base: PathBuf,
    env: FolderEnv,
}

impl Entorno {
    fn config_json(&self) -> PathBuf {
        self.env.config_dir.as_ref().unwrap().join("config.json")
    }
    fn destino(&self) -> PathBuf {
        self.base.join("docs").join("Origami Patterns")
    }
    /// Lo que `config.json` dice como carpeta de proyectos.
    fn configurada(&self) -> Option<PathBuf> {
        let vfs = StdVfs::new(self.env.config_dir.clone().unwrap());
        block_on(load_settings(&vfs)).unwrap().settings.projects_dir
    }
}

fn entorno() -> Entorno {
    let raiz = tempfile::tempdir().unwrap();
    let base = raiz.path().to_path_buf();
    let env = FolderEnv {
        current_root: base.join("datos").join("proyectos"),
        default_dir: Some(base.join("datos").join("proyectos")),
        config_dir: Some(base.join("config").join("Origami Patterns")),
        install_dir: base.join("programa"),
    };
    std::fs::create_dir_all(&env.current_root).unwrap();
    std::fs::create_dir_all(&env.install_dir).unwrap();
    Entorno { _raiz: raiz, base, env }
}

type Store = DirStore<StdVfs, SystemClock, UuidIds>;

fn almacen(root: &Path) -> Store {
    DirStore::new(StdVfs::new(root), SystemClock, UuidIds)
}

/// Crea proyectos de verdad en `root`.
fn con_proyectos(root: &Path, nombres: &[&str]) -> Vec<ProjectId> {
    let s = almacen(root);
    block_on(s.init()).unwrap().unwrap();
    nombres.iter().map(|n| block_on(s.create(Some(n))).unwrap().unwrap().id).collect()
}

fn nombres_en(root: &Path) -> Vec<String> {
    let s = almacen(root);
    block_on(s.init()).unwrap().unwrap();
    let mut v: Vec<String> = block_on(s.list())
        .unwrap()
        .unwrap()
        .iter()
        .map(|p| p.meta.name.as_str().to_string())
        .collect();
    v.sort();
    v
}

// ---- Validar ----

#[test]
fn validar_acepta_una_carpeta_nueva_y_rechaza_la_instalacion_y_la_actual() {
    let e = entorno();
    let ok = run_job(FolderJob::Validate { path: e.destino() }, &e.env);
    assert!(matches!(ok, FolderResult::Validated { verdict: Ok(_), .. }), "{ok:?}");
    assert!(!e.destino().exists(), "validar no crea nada");

    let instalacion = e.env.install_dir.join("mis-proyectos");
    let r = run_job(FolderJob::Validate { path: instalacion.clone() }, &e.env);
    assert_eq!(
        r,
        FolderResult::Validated {
            path: instalacion,
            verdict: Err(PathRejection::InsideInstallDir)
        }
    );
    let dentro = e.env.current_root.join("sub");
    let r = run_job(FolderJob::Validate { path: dentro.clone() }, &e.env);
    assert_eq!(
        r,
        FolderResult::Validated { path: dentro, verdict: Err(PathRejection::InsideCurrentRoot) }
    );
}

// ---- Mover ----

#[test]
fn mover_copia_todo_a_la_carpeta_nueva_y_solo_entonces_cambia_config_json() {
    let e = entorno();
    con_proyectos(&e.env.current_root, &["Grulla", "Rana"]);
    assert!(!e.config_json().exists());
    let r = run_job(FolderJob::Move { to: e.destino() }, &e.env);
    let FolderResult::Moved { to, report } = r else { panic!("{r:?}") };
    assert_eq!(to, e.destino());
    assert_eq!(report.copied.len(), 2);
    assert!(report.succeeded());
    // Recarga del almacén sobre la raíz NUEVA: los proyectos están.
    assert_eq!(nombres_en(&e.destino()), ["Grulla", "Rana"]);
    // El origen sigue intacto (borrarlo es otra decisión).
    assert_eq!(nombres_en(&e.env.current_root), ["Grulla", "Rana"]);
    assert_eq!(e.configurada(), Some(e.destino()));
}

#[test]
fn mover_a_la_carpeta_por_defecto_deja_la_configuracion_en_por_defecto() {
    let mut e = entorno();
    // La actual es otra; la de por defecto es el destino.
    e.env.current_root = e.base.join("otra");
    std::fs::create_dir_all(&e.env.current_root).unwrap();
    con_proyectos(&e.env.current_root, &["Grulla"]);
    e.env.default_dir = Some(e.base.join("datos").join("proyectos"));
    let destino = e.env.default_dir.clone().unwrap();
    let r = run_job(FolderJob::Move { to: destino.clone() }, &e.env);
    assert!(matches!(r, FolderResult::Moved { .. }), "{r:?}");
    assert_eq!(e.configurada(), None, "volver a la de por defecto = sin ruta guardada");
    assert!(e.config_json().exists(), "pero el archivo se escribió");
    assert_eq!(nombres_en(&destino), ["Grulla"]);
}

#[test]
fn un_movimiento_que_falla_no_toca_config_json() {
    let e = entorno();
    con_proyectos(&e.env.current_root, &["Grulla"]);
    // El destino cuelga de un ARCHIVO: no se puede crear.
    let archivo = e.base.join("archivo.txt");
    std::fs::write(&archivo, b"x").unwrap();
    let r = run_job(FolderJob::Move { to: archivo.join("proyectos") }, &e.env);
    let FolderResult::MoveFailed { message, .. } = r else { panic!("{r:?}") };
    assert!(!message.is_empty());
    assert!(!e.config_json().exists(), "la ruta NO cambia");
    assert_eq!(nombres_en(&e.env.current_root), ["Grulla"], "el origen sigue igual");
}

#[test]
fn los_proyectos_abiertos_en_otra_ventana_se_omiten_y_se_enumeran() {
    let e = entorno();
    let ids = con_proyectos(&e.env.current_root, &["Grulla", "Rana"]);
    // «Otra ventana» tiene la grulla abierta.
    let holder = LockHolder {
        pid: 4242,
        instance_id: "otra".into(),
        started_at: project_store::UtcMillis(0),
    };
    let otra = FileLocks::new(&e.env.current_root, holder);
    block_on(otra.acquire(ids[0])).unwrap().unwrap();
    let r = run_job(FolderJob::Move { to: e.destino() }, &e.env);
    let FolderResult::Moved { report, .. } = r else { panic!("{r:?}") };
    assert_eq!(report.skipped_locked, vec![ids[0]]);
    assert_eq!(report.copied, vec![ids[1]]);
    assert_eq!(nombres_en(&e.destino()), ["Rana"]);
    assert_eq!(e.configurada(), Some(e.destino()), "omitir no es fallar");
}

#[test]
fn un_proyecto_ya_presente_en_el_destino_se_conserva_y_se_informa() {
    let e = entorno();
    let ids = con_proyectos(&e.env.current_root, &["Grulla"]);
    // Primero se mueve; luego se vuelve a mover: el destino ya lo tiene igual de reciente.
    let primero = run_job(FolderJob::Move { to: e.destino() }, &e.env);
    assert!(matches!(primero, FolderResult::Moved { .. }));
    let r = run_job(FolderJob::Move { to: e.destino() }, &e.env);
    let FolderResult::Moved { report, .. } = r else { panic!("{r:?}") };
    assert_eq!(report.kept_destination, ids, "se informa de lo que ya estaba");
    assert!(report.copied.is_empty());
}

// ---- Empezar en la carpeta nueva ----

#[test]
fn empezar_cambia_config_json_y_no_copia_ni_toca_el_origen() {
    let e = entorno();
    con_proyectos(&e.env.current_root, &["Grulla"]);
    let r = run_job(FolderJob::Start { to: e.destino() }, &e.env);
    assert_eq!(r, FolderResult::Started { to: e.destino() });
    assert_eq!(e.configurada(), Some(e.destino()));
    assert_eq!(nombres_en(&e.env.current_root), ["Grulla"]);
    assert!(!e.destino().exists(), "la carpeta nueva la crea el almacén al arrancar");
}

/// `commit_settings` escribia `AppSettings { projects_dir, ..Default::default() }`: al cambiar la
/// carpeta se perdian «Avisar de versiones nuevas» y la version descartada (instalador-escritorio,
/// lote 7). Ahora lee, cambia SOLO la ruta y escribe.
#[test]
fn cambiar_de_carpeta_conserva_los_ajustes_de_avisos() {
    let e = entorno();
    let dir = e.env.config_dir.clone().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let previos = AppSettings {
        check_updates: false,
        dismissed_update: Some("v0.2.0".to_string()),
        ..Default::default()
    };
    std::fs::write(e.config_json(), previos.to_json()).unwrap();

    let r = run_job(FolderJob::Start { to: e.destino() }, &e.env);

    assert_eq!(r, FolderResult::Started { to: e.destino() });
    let vfs = StdVfs::new(dir);
    let ahora = block_on(load_settings(&vfs)).unwrap().settings;
    assert_eq!(ahora.projects_dir, Some(e.destino()));
    assert!(!ahora.check_updates, "el interruptor apagado sobrevive al cambio de carpeta");
    assert_eq!(ahora.dismissed_update.as_deref(), Some("v0.2.0"));
}

// ---- Ajustes de avisos (leer, cambiar un campo, escribir) ----

#[test]
fn cambiar_los_avisos_conserva_la_carpeta_elegida() {
    let e = entorno();
    let dir = e.env.config_dir.clone().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let previos = AppSettings { projects_dir: Some(e.destino()), ..Default::default() };
    std::fs::write(e.config_json(), previos.to_json()).unwrap();

    let nuevos = update_settings(Some(&dir), |s| s.check_updates = false).unwrap();

    assert!(!nuevos.check_updates);
    assert_eq!(e.configurada(), Some(e.destino()), "la ruta no se toca");
    let vfs = StdVfs::new(dir);
    assert_eq!(block_on(load_settings(&vfs)).unwrap().settings, nuevos, "y queda en disco");
}

#[test]
fn sin_config_json_se_crea_con_los_valores_por_defecto_y_el_cambio() {
    let e = entorno();
    let dir = e.env.config_dir.clone().unwrap();
    let nuevos = update_settings(Some(&dir), |s| s.dismissed_update = Some("v1.0.0".into()));
    assert_eq!(nuevos.unwrap().dismissed_update.as_deref(), Some("v1.0.0"));
    assert!(e.config_json().exists());
    assert_eq!(e.configurada(), None);
}

/// Cambiar un aviso es una accion del usuario, pero NO autoriza a pisar un `config.json` que no
/// se pudo leer (el usuario puede querer arreglarlo a mano, o venir de una version mas nueva).
#[test]
fn un_config_ilegible_o_de_esquema_futuro_no_se_pisa_al_cambiar_los_avisos() {
    for contenido in [&b"esto no es json"[..], br#"{"schema":2,"projects_dir":"E:\\x"}"#] {
        let e = entorno();
        let dir = e.env.config_dir.clone().unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(e.config_json(), contenido).unwrap();
        let r = update_settings(Some(&dir), |s| s.check_updates = false);
        assert!(r.is_err(), "{contenido:?}");
        assert_eq!(std::fs::read(e.config_json()).unwrap(), contenido, "no se sobrescribe");
    }
}

#[test]
fn sin_carpeta_de_configuracion_no_se_pueden_cambiar_los_avisos() {
    let r = update_settings(None, |s| s.check_updates = false);
    assert!(r.unwrap_err().contains("configuración"));
}

#[test]
fn empezar_sin_donde_escribir_la_configuracion_falla_sin_cambios() {
    let mut e = entorno();
    e.env.config_dir = None;
    let r = run_job(FolderJob::Start { to: e.destino() }, &e.env);
    let FolderResult::StartFailed { message, .. } = r else { panic!("{r:?}") };
    assert!(message.contains("configuración"), "{message}");
}

// ---- Borrar la copia antigua ----

#[test]
fn borrar_la_copia_antigua_quita_solo_lo_copiado_y_deja_la_carpeta_y_lo_ajeno() {
    let e = entorno();
    con_proyectos(&e.env.current_root, &["Grulla", "Rana"]);
    std::fs::write(e.env.current_root.join("mis-notas.txt"), b"ajeno").unwrap();
    let FolderResult::Moved { report, .. } = run_job(FolderJob::Move { to: e.destino() }, &e.env)
    else {
        panic!("mover")
    };
    let r = run_job(
        FolderJob::DeleteOld { from: e.env.current_root.clone(), report: report.clone() },
        &e.env,
    );
    let FolderResult::OldDeleted(borrado) = r else { panic!("{r:?}") };
    assert_eq!(borrado.removed_projects.len(), 2);
    assert!(e.env.current_root.is_dir(), "la carpeta raíz NO se borra");
    assert!(e.env.current_root.join("mis-notas.txt").exists(), "lo ajeno NO se borra");
    assert_eq!(nombres_en(&e.destino()), ["Grulla", "Rana"], "la copia nueva está entera");
}

#[test]
fn con_un_informe_de_movimiento_fallido_no_se_borra_nada() {
    let e = entorno();
    con_proyectos(&e.env.current_root, &["Grulla"]);
    let malo = RelocateReport {
        copied: vec![ProjectId::parse("00000000-0000-4000-8000-000000000000").unwrap()],
        failed: vec![project_store::relocate::RelocateFailure {
            what: "x".into(),
            reason: "y".into(),
        }],
        ..Default::default()
    };
    let r =
        run_job(FolderJob::DeleteOld { from: e.env.current_root.clone(), report: malo }, &e.env);
    assert!(matches!(r, FolderResult::DeleteFailed(_)), "{r:?}");
    assert_eq!(nombres_en(&e.env.current_root), ["Grulla"]);
}

// ---- En un hilo ----

#[test]
fn el_hilo_ejecuta_el_trabajo_y_devuelve_el_resultado_por_el_canal() {
    let e = entorno();
    con_proyectos(&e.env.current_root, &["Grulla"]);
    let rx = spawn_job(FolderJob::Move { to: e.destino() }, e.env.clone());
    let r = rx.recv_timeout(std::time::Duration::from_secs(30)).expect("el hilo respondió");
    assert!(matches!(r, FolderResult::Moved { .. }), "{r:?}");
}

/// R-13: un proyecto que NO se pudo copiar (aquí, su `.origami` es una carpeta) hace
/// fallar el movimiento entero: la ruta queda como estaba y el destino sin restos.
#[test]
fn un_proyecto_que_no_se_puede_copiar_deja_la_ruta_como_estaba() {
    let e = entorno();
    let ids = con_proyectos(&e.env.current_root, &["Grulla", "Rana"]);
    let origami = e.env.current_root.join(ids[0].as_dir_name()).join("project.origami");
    std::fs::remove_file(&origami).unwrap();
    std::fs::create_dir(&origami).unwrap();
    let r = run_job(FolderJob::Move { to: e.destino() }, &e.env);
    let FolderResult::MoveFailed { report: Some(report), .. } = r else { panic!("{r:?}") };
    assert_eq!(report.failed.len(), 1, "{report:?}");
    assert!(!e.config_json().exists(), "la ruta NO cambia");
    assert!(!e.destino().join(ids[0].as_dir_name()).exists(), "sin carpetas a medias");
}
