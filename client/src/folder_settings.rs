//! El ajuste «Carpeta de proyectos…» (solo ESCRITORIO; PM-LOC-1..4 / T18.1–T18.4).
//!
//! Dos mitades, como el resto de la pantalla de proyectos:
//!
//! - [`FolderSettingsRes`] es la MÁQUINA DE ESTADOS pura: qué carpeta se eligió, si
//!   sirve, qué se está haciendo (mover, empezar, borrar la copia antigua) y qué
//!   resultado hubo. No toca el disco ni sabe de egui.
//! - [`run_job`] ejecuta el trabajo pesado (validar, copiar, escribir `config.json`,
//!   borrar) con la lógica de `project-store` — aquí no se duplica ninguna regla —
//!   y un hilo lo corre para que el disco (o una unidad de red lenta) nunca
//!   congele un fotograma.
//!
//! Reglas que este módulo hace cumplir:
//!
//! - `config.json` cambia SOLO cuando el trabajo terminó bien (R-13): un movimiento
//!   a medias deja la ruta como estaba.
//! - La copia antigua NUNCA se borra sin la confirmación explícita del usuario: el
//!   borrado exige pasar por [`FolderSettingsRes::ask_delete_old`] y confirmar.
//! - Nunca se ofrece la carpeta de instalación ni una dentro de la raíz actual (lo
//!   decide `validate_projects_dir`).

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use project_store::relocate::{delete_old_copy, relocate, Confirmed, DeleteReport, RelocateReport};
use project_store::root::{validate_projects_dir, PathRejection, PathVerdict};
use project_store::settings::{
    load_settings, recommended_documents_dir, save_settings, AppSettings,
};
use project_store::{FileLocks, LockHolder, StdVfs};

/// Lo que hace falta saber del entorno para ejecutar un trabajo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderEnv {
    /// La carpeta de proyectos que se está usando ahora.
    pub current_root: PathBuf,
    /// La de por defecto (`<datos>/Origami Patterns/proyectos`), si el sistema la da.
    pub default_dir: Option<PathBuf>,
    /// Dónde vive `config.json` (`<config>/Origami Patterns`), si el sistema la da.
    pub config_dir: Option<PathBuf>,
    /// La carpeta del ejecutable: nunca vale para guardar proyectos.
    pub install_dir: PathBuf,
}

/// Un trabajo para el hilo: lo que se pide al almacén (T18.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderJob {
    /// ¿Sirve esta carpeta?
    Validate { path: PathBuf },
    /// Copiar todos los proyectos a `to` y, si todo fue bien, apuntar `config.json` allí.
    Move { to: PathBuf },
    /// Apuntar `config.json` a `to` sin copiar nada: el origen queda intacto.
    Start { to: PathBuf },
    /// Borrar del origen lo que ya se copió y verificó.
    DeleteOld { from: PathBuf, report: RelocateReport },
}

/// Lo que devuelve un trabajo.
#[derive(Debug, Clone, PartialEq)]
pub enum FolderResult {
    Validated {
        path: PathBuf,
        verdict: Result<PathVerdict, PathRejection>,
    },
    Moved {
        to: PathBuf,
        report: RelocateReport,
    },
    /// No se movió (o no del todo): `config.json` NO cambió.
    MoveFailed {
        to: PathBuf,
        message: String,
        report: Option<RelocateReport>,
    },
    Started {
        to: PathBuf,
    },
    StartFailed {
        to: PathBuf,
        message: String,
    },
    OldDeleted(DeleteReport),
    DeleteFailed(String),
}

/// Qué se está haciendo mientras el panel espera.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Work {
    Validating(PathBuf),
    Moving(PathBuf),
    Starting(PathBuf),
    DeletingOld,
}

/// En qué punto está el borrado de la copia antigua tras un movimiento.
#[derive(Debug, Clone, PartialEq)]
pub enum DeleteStage {
    /// Se ofrece «Borrar la copia antigua»; por defecto se conserva.
    Offered,
    /// Se pulsó: falta la confirmación explícita.
    Confirming,
    Deleted(DeleteReport),
    Failed(String),
}

/// El resultado que se enseña al terminar.
#[derive(Debug, Clone, PartialEq)]
// Un único valor vivo a la vez: no compensa la indirección de `Box`.
#[allow(clippy::large_enum_variant)]
pub enum Done {
    Moved { from: PathBuf, to: PathBuf, report: RelocateReport, delete: DeleteStage },
    Started { to: PathBuf },
}

/// El estado del panel (T18.1).
#[derive(Debug, Clone, PartialEq)]
pub enum FolderState {
    Idle,
    /// El selector de carpetas del sistema está abierto.
    Choosing,
    Working(Work),
    /// Hay una carpeta candidata y su veredicto.
    Picked {
        path: PathBuf,
        verdict: Result<PathVerdict, PathRejection>,
    },
    Done(Done),
    /// No terminó bien: `config.json` sigue como estaba.
    Failed {
        message: String,
        report: Option<RelocateReport>,
    },
}

/// El ajuste «Carpeta de proyectos…».
#[derive(Resource, Debug)]
pub struct FolderSettingsRes {
    open: bool,
    state: FolderState,
    env: FolderEnv,
    /// `<Documentos>/Origami Patterns`, si el sistema sabe dónde están los documentos.
    recommended: Option<PathBuf>,
    job: Option<FolderJob>,
    /// El resultado de un movimiento mientras se borra la copia antigua.
    parked: Option<Done>,
    /// Se elige carpeta porque la anterior no está (T18.5), no desde el panel.
    recovery: bool,
    dialog_wanted: bool,
    explorer_wanted: bool,
    switch_to: Option<PathBuf>,
    /// «Avisar de versiones nuevas» (lo que hay en `config.json`; activo por defecto).
    check_updates: bool,
    /// Lo que el usuario acaba de pedir y aun no se ha escrito.
    check_updates_change: Option<bool>,
}

impl FolderSettingsRes {
    pub fn new(env: FolderEnv, document_dir: Option<&Path>) -> Self {
        FolderSettingsRes {
            open: false,
            state: FolderState::Idle,
            env,
            recommended: recommended_documents_dir(document_dir),
            job: None,
            parked: None,
            recovery: false,
            dialog_wanted: false,
            explorer_wanted: false,
            switch_to: None,
            check_updates: true,
            check_updates_change: None,
        }
    }

    /// ¿Esta activo «Avisar de versiones nuevas»?
    pub fn check_updates(&self) -> bool {
        self.check_updates
    }

    /// El valor que traia `config.json` al arrancar. NO pide escribir nada.
    pub fn set_check_updates_loaded(&mut self, value: bool) {
        self.check_updates = value;
    }

    /// El usuario cambio el interruptor: se anota para que el conductor lo escriba.
    pub fn set_check_updates(&mut self, value: bool) {
        self.check_updates = value;
        self.check_updates_change = Some(value);
    }

    /// Lo que hay que escribir en `config.json` (una sola vez).
    pub fn take_check_updates_change(&mut self) -> Option<bool> {
        self.check_updates_change.take()
    }

    /// No se pudo escribir: el interruptor vuelve a lo que HAY en disco (`value`).
    pub fn check_updates_not_saved(&mut self, value: bool) {
        self.check_updates = value;
    }

    pub fn env(&self) -> &FolderEnv {
        &self.env
    }

    pub fn state(&self) -> &FolderState {
        &self.state
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Abre el panel (siempre empieza limpio).
    pub fn open(&mut self) {
        self.recovery = false;
        self.open = true;
        if !matches!(self.state, FolderState::Working(_)) {
            self.state = FolderState::Idle;
        }
    }

    /// Cierra el panel. No se cierra mientras un trabajo está en marcha.
    pub fn close(&mut self) -> bool {
        if matches!(self.state, FolderState::Working(_)) {
            return false;
        }
        self.open = false;
        self.state = FolderState::Idle;
        self.dialog_wanted = false;
        true
    }

    /// ¿Hay un trabajo en marcha (el panel no admite más órdenes)?
    pub fn is_busy(&self) -> bool {
        matches!(self.state, FolderState::Working(_) | FolderState::Choosing)
    }

    /// ¿Hay un trabajo en marcha en su hilo?
    pub fn is_working(&self) -> bool {
        matches!(self.state, FolderState::Working(_))
    }

    /// El hilo del trabajo terminó sin contestar: se cuenta como fallo y la ruta no cambia.
    pub fn job_lost(&mut self) {
        if self.is_working() {
            self.failed("El trabajo se interrumpió sin terminar.".to_string(), None);
            self.parked = None;
        }
    }

    /// Por qué no sirvió lo último que se eligió (rechazo o fallo), si no sirvió.
    pub fn rejection_note(&self) -> Option<String> {
        match &self.state {
            FolderState::Picked { verdict: Err(why), .. } => Some(why.to_string()),
            FolderState::Failed { message, .. } => Some(message.clone()),
            _ => None,
        }
    }

    /// La carpeta que se RECOMIENDA, salvo que ya sea la actual.
    pub fn recommended(&self) -> Option<&Path> {
        self.recommended.as_deref().filter(|r| *r != self.env.current_root)
    }

    /// «Cambiar carpeta…»: pide abrir el selector del sistema.
    pub fn begin_choose(&mut self) {
        if self.is_busy() {
            return;
        }
        self.state = FolderState::Choosing;
        self.dialog_wanted = true;
    }

    /// ¿Hay que abrir el selector? (una sola vez)
    pub fn take_dialog_request(&mut self) -> bool {
        std::mem::take(&mut self.dialog_wanted)
    }

    /// El usuario eligió una carpeta en el selector (o lo cerró sin elegir).
    pub fn dialog_result(&mut self, chosen: Option<PathBuf>) {
        self.dialog_wanted = false;
        if self.state != FolderState::Choosing {
            return;
        }
        match chosen {
            Some(path) => self.start_validating(path),
            None => self.state = FolderState::Idle,
        }
    }

    fn start_validating(&mut self, path: PathBuf) {
        self.state = FolderState::Working(Work::Validating(path.clone()));
        self.job = Some(FolderJob::Validate { path });
    }

    /// «Usar esta carpeta» sobre la recomendada.
    pub fn use_recommended(&mut self) {
        if self.is_busy() {
            return;
        }
        if let Some(path) = self.recommended().map(Path::to_path_buf) {
            self.start_validating(path);
        }
    }

    /// «Elegir otra» en la pantalla «No se encuentra tu carpeta de proyectos»: pide el
    /// selector y, si la carpeta sirve, la adopta SIN preguntar (no hay nada que mover).
    pub fn begin_recovery(&mut self) {
        if self.is_busy() {
            return;
        }
        self.recovery = true;
        self.open = false;
        self.state = FolderState::Choosing;
        self.dialog_wanted = true;
    }

    /// «Abrir en el explorador»: pide abrir la carpeta actual (una sola vez).
    pub fn request_explorer(&mut self) {
        self.explorer_wanted = true;
    }

    pub fn take_explorer_request(&mut self) -> Option<PathBuf> {
        std::mem::take(&mut self.explorer_wanted).then(|| self.env.current_root.clone())
    }

    /// La carpeta elegida, si ya se comprobó que sirve.
    fn valid_pick(&self) -> Option<PathBuf> {
        match &self.state {
            FolderState::Picked { path, verdict: Ok(_) } => Some(path.clone()),
            _ => None,
        }
    }

    /// «Mover mis proyectos».
    pub fn choose_move(&mut self) {
        if let Some(path) = self.valid_pick() {
            self.state = FolderState::Working(Work::Moving(path.clone()));
            self.job = Some(FolderJob::Move { to: path });
        }
    }

    /// «Empezar en la carpeta nueva».
    pub fn choose_start(&mut self) {
        if let Some(path) = self.valid_pick() {
            self.state = FolderState::Working(Work::Starting(path.clone()));
            self.job = Some(FolderJob::Start { to: path });
        }
    }

    fn delete_stage_mut(&mut self) -> Option<&mut DeleteStage> {
        match &mut self.state {
            FolderState::Done(Done::Moved { delete, .. }) => Some(delete),
            _ => None,
        }
    }

    /// «Borrar la copia antigua»: solo PREGUNTA.
    pub fn ask_delete_old(&mut self) {
        if let Some(stage @ DeleteStage::Offered) = self.delete_stage_mut() {
            *stage = DeleteStage::Confirming;
        }
    }

    pub fn cancel_delete_old(&mut self) {
        if let Some(stage @ DeleteStage::Confirming) = self.delete_stage_mut() {
            *stage = DeleteStage::Offered;
        }
    }

    /// La confirmación explícita: aquí, y solo aquí, se encarga el borrado. Sin haber
    /// preguntado antes no hace nada.
    pub fn confirm_delete_old(&mut self) {
        let FolderState::Done(Done::Moved {
            from, report, delete: DeleteStage::Confirming, ..
        }) = &self.state
        else {
            return;
        };
        self.job = Some(FolderJob::DeleteOld { from: from.clone(), report: report.clone() });
        let FolderState::Done(done) =
            std::mem::replace(&mut self.state, FolderState::Working(Work::DeletingOld))
        else {
            unreachable!("comprobado arriba")
        };
        self.parked = Some(done);
    }

    /// El trabajo que toca ejecutar (una sola vez).
    pub fn take_job(&mut self) -> Option<FolderJob> {
        self.job.take()
    }

    /// La carpeta a la que hay que cambiar el almacén porque `config.json` ya apunta
    /// a ella (una sola vez).
    pub fn take_switch(&mut self) -> Option<PathBuf> {
        self.switch_to.take()
    }

    /// El almacén ya trabaja sobre la carpeta nueva.
    pub fn switched(&mut self, new_root: PathBuf) {
        self.env.current_root = new_root;
    }

    fn failed(&mut self, message: String, report: Option<RelocateReport>) {
        self.state = FolderState::Failed { message, report };
    }

    /// Aplica el resultado de un trabajo. Lo que no corresponde a lo que se espera
    /// (un veredicto de otra carpeta, un resultado sin trabajo en marcha) se ignora.
    pub fn on_result(&mut self, result: FolderResult) {
        let FolderState::Working(work) = self.state.clone() else { return };
        match (work, result) {
            (Work::Validating(p), FolderResult::Validated { path, verdict }) if p == path => {
                let adopt = self.recovery && verdict.is_ok();
                self.state = FolderState::Picked { path, verdict };
                if adopt {
                    self.choose_start();
                }
            }
            (Work::Moving(p), FolderResult::Moved { to, report }) if p == to => {
                if report.succeeded() {
                    self.state = FolderState::Done(Done::Moved {
                        from: self.env.current_root.clone(),
                        to: to.clone(),
                        report,
                        delete: DeleteStage::Offered,
                    });
                    self.switch_to = Some(to);
                } else {
                    self.failed("No se pudieron copiar todos los proyectos.".into(), Some(report));
                }
            }
            (Work::Moving(p), FolderResult::MoveFailed { to, message, report }) if p == to => {
                self.failed(message, report);
            }
            (Work::Starting(p), FolderResult::Started { to }) if p == to => {
                self.state = FolderState::Done(Done::Started { to: to.clone() });
                self.switch_to = Some(to);
            }
            (Work::Starting(p), FolderResult::StartFailed { to, message }) if p == to => {
                self.failed(message, None);
            }
            (Work::DeletingOld, FolderResult::OldDeleted(deleted)) => {
                self.finish_delete(DeleteStage::Deleted(deleted));
            }
            (Work::DeletingOld, FolderResult::DeleteFailed(why)) => {
                self.finish_delete(DeleteStage::Failed(why));
            }
            (work, _) => self.state = FolderState::Working(work),
        }
    }

    fn finish_delete(&mut self, stage: DeleteStage) {
        match self.parked.take() {
            Some(Done::Moved { from, to, report, .. }) => {
                self.state = FolderState::Done(Done::Moved { from, to, report, delete: stage });
            }
            other => {
                self.parked = other;
                self.state = FolderState::Idle;
            }
        }
    }
}

/// Un hilo de trabajo no necesita tiempo real: basta una espera activa mínima.
fn run<T>(future: impl std::future::Future<Output = T>) -> Result<T, String> {
    project_store::block_on::block_on(future)
        .map_err(|_| "el trabajo en disco quedó pendiente".to_string())
}

fn holder() -> LockHolder {
    use project_store::Clock;
    LockHolder {
        pid: std::process::id(),
        instance_id: uuid::Uuid::new_v4().to_string(),
        started_at: crate::project_store::env::SystemClock.now(),
    }
}

/// Escribe `config.json` apuntando a `to` (o sin ruta si `to` es la de por defecto).
/// Solo se llama cuando el trabajo anterior terminó bien.
///
/// Lee antes de escribir y cambia SOLO la ruta: el resto de ajustes (avisos de versiones nuevas)
/// sobrevive. Si el archivo no se puede leer, se parte de los valores por defecto, como siempre:
/// elegir una carpeta nueva es justo como se repara un `config.json` roto.
fn commit_settings(env: &FolderEnv, to: &Path) -> Result<(), String> {
    let Some(config_dir) = &env.config_dir else {
        return Err(NO_CONFIG_DIR.to_string());
    };
    std::fs::create_dir_all(config_dir)
        .map_err(|e| format!("no se pudo crear la carpeta de configuración: {e}"))?;
    let vfs = StdVfs::new(config_dir);
    let mut settings = run(load_settings(&vfs))?.settings;
    settings.projects_dir = (env.default_dir.as_deref() != Some(to)).then(|| to.to_path_buf());
    write_settings(&vfs, &settings)
}

const NO_CONFIG_DIR: &str = "el sistema no dice dónde guardar la configuración";

fn write_settings(vfs: &StdVfs, settings: &AppSettings) -> Result<(), String> {
    match run(save_settings(vfs, settings)) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(e.to_string()),
        Err(e) => Err(e),
    }
}

/// Cambia un ajuste suelto de `config.json` (leer, `change`, escribir) y devuelve el resultado.
///
/// A diferencia de [`commit_settings`] NO parte de los valores por defecto si el archivo no se
/// pudo leer (corrupto o de un esquema futuro): lo deja como esta y devuelve el error. Cambiar un
/// aviso no autoriza a pisar un archivo que el usuario puede querer arreglar a mano.
pub fn update_settings(
    config_dir: Option<&Path>,
    change: impl FnOnce(&mut AppSettings),
) -> Result<AppSettings, String> {
    let Some(config_dir) = config_dir else {
        return Err(NO_CONFIG_DIR.to_string());
    };
    let vfs = StdVfs::new(config_dir);
    let loaded = run(load_settings(&vfs))?;
    if let Some(warning) = loaded.warning {
        return Err(warning);
    }
    let mut settings = loaded.settings;
    change(&mut settings);
    std::fs::create_dir_all(config_dir)
        .map_err(|e| format!("no se pudo crear la carpeta de configuración: {e}"))?;
    write_settings(&vfs, &settings)?;
    Ok(settings)
}

fn move_projects(env: &FolderEnv, to: PathBuf) -> FolderResult {
    let (from_vfs, to_vfs) = (StdVfs::new(&env.current_root), StdVfs::new(&to));
    let locks = FileLocks::new(&env.current_root, holder());
    let failed =
        |message: String, report| FolderResult::MoveFailed { to: to.clone(), message, report };
    match run(relocate(&from_vfs, &to_vfs, &locks)) {
        Ok(Ok(report)) if report.succeeded() => match commit_settings(env, &to) {
            Ok(()) => FolderResult::Moved { to, report },
            Err(why) => failed(
                format!("Se copiaron los proyectos, pero no se pudo guardar la nueva ruta: {why}."),
                Some(report),
            ),
        },
        Ok(Ok(report)) => {
            failed("No se pudieron copiar todos los proyectos.".to_string(), Some(report))
        }
        Ok(Err(e)) => failed(format!("No se pudo mover: {e}."), None),
        Err(e) => failed(e, None),
    }
}

/// Ejecuta un trabajo (bloqueante: lo corre un hilo). Reutiliza `project-store`.
pub fn run_job(job: FolderJob, env: &FolderEnv) -> FolderResult {
    match job {
        FolderJob::Validate { path } => {
            let verdict = validate_projects_dir(&path, &env.current_root, &env.install_dir);
            FolderResult::Validated { path, verdict }
        }
        FolderJob::Move { to } => move_projects(env, to),
        FolderJob::Start { to } => match commit_settings(env, &to) {
            Ok(()) => FolderResult::Started { to },
            Err(why) => FolderResult::StartFailed {
                to,
                message: format!("No se pudo guardar la nueva ruta: {why}."),
            },
        },
        FolderJob::DeleteOld { from, report } => {
            let confirmed = Confirmed::by_explicit_user_action();
            match run(delete_old_copy(&StdVfs::new(&from), &report, confirmed)) {
                Ok(Ok(deleted)) => FolderResult::OldDeleted(deleted),
                Ok(Err(e)) => FolderResult::DeleteFailed(e.to_string()),
                Err(e) => FolderResult::DeleteFailed(e),
            }
        }
    }
}

/// Lanza el trabajo en un hilo y devuelve el canal por el que llegará el resultado.
pub fn spawn_job(job: FolderJob, env: FolderEnv) -> std::sync::mpsc::Receiver<FolderResult> {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new().name("origami-folder-settings".into()).spawn({
        let tx = tx.clone();
        move || {
            let _ = tx.send(run_job(job, &env));
        }
    });
    if let Err(e) = spawned {
        let _ = tx.send(FolderResult::DeleteFailed(format!("no se pudo lanzar el trabajo: {e}")));
    }
    rx
}

#[cfg(test)]
mod tests_state;

#[cfg(test)]
mod tests_jobs;

pub mod panel;

#[cfg(test)]
mod tests_panel;

pub mod driver;

#[cfg(test)]
mod tests_driver;
