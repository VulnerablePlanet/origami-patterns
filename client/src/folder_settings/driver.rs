//! El CONDUCTOR del ajuste «Carpeta de proyectos…»: une la máquina de estados con el
//! mundo (selector de carpetas del sistema, hilos de trabajo, explorador y cambio del
//! almacén de proyectos). Todo lo que toca el sistema operativo entra por [`FolderIo`],
//! de modo que los tests lo sustituyen y nunca abren una ventana de verdad.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Mutex;

use bevy::prelude::*;
use bevy_egui::EguiContexts;

use super::panel::paint_folder_panel;
use super::{spawn_job, FolderResult, FolderSettingsRes};
use crate::project_store::StoreClientRes;
use crate::projects_ui::{Level, ProjectsScreenRes};

/// El sistema operativo en el que corre (para elegir el explorador de archivos).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    Mac,
    Linux,
}

impl Os {
    pub fn current() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }
}

/// El programa y los argumentos que abren `path` en el explorador de archivos.
pub fn explorer_command(os: Os, path: &Path) -> (&'static str, Vec<OsString>) {
    let program = match os {
        Os::Windows => "explorer",
        Os::Mac => "open",
        Os::Linux => "xdg-open",
    };
    (program, vec![path.as_os_str().to_os_string()])
}

/// Abre la carpeta en el explorador del sistema. No espera a que termine (el
/// explorador de Windows devuelve un código de salida distinto de 0 aunque funcione).
pub fn open_in_explorer(path: &Path) -> Result<(), String> {
    let (program, args) = explorer_command(Os::current(), path);
    std::process::Command::new(program)
        .args(args)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("no se pudo abrir el explorador ({program}): {e}"))
}

/// El selector de carpetas del sistema, en un hilo: el diálogo nativo bloquea y no
/// debe congelar el fotograma. Devuelve el canal por el que llegará la elección.
pub fn pick_folder_in_thread(start: &Path) -> Receiver<Option<PathBuf>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let start = start.to_path_buf();
    let spawned = std::thread::Builder::new().name("origami-folder-dialog".into()).spawn({
        let tx = tx.clone();
        move || {
            let mut dialog = rfd::FileDialog::new().set_title("Elige la carpeta de tus proyectos");
            if start.is_dir() {
                dialog = dialog.set_directory(&start);
            }
            let _ = tx.send(dialog.pick_folder());
        }
    });
    if spawned.is_err() {
        let _ = tx.send(None);
    }
    rx
}

/// Abre el selector de carpetas y devuelve el canal de la elección.
pub type PickFn = Box<dyn Fn(&Path) -> Receiver<Option<PathBuf>> + Send + Sync>;
/// Abre una carpeta en el explorador de archivos.
pub type ExplorerFn = Box<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

/// Todo lo que el ajuste necesita del sistema operativo.
#[derive(Resource)]
pub struct FolderIo {
    pub pick: PickFn,
    pub explorer: ExplorerFn,
}

impl Default for FolderIo {
    fn default() -> Self {
        FolderIo { pick: Box::new(pick_folder_in_thread), explorer: Box::new(open_in_explorer) }
    }
}

/// Lo que está en vuelo: el selector abierto y el trabajo en su hilo.
#[derive(Resource, Default)]
pub struct FolderInflight {
    pick: Mutex<Option<Receiver<Option<PathBuf>>>>,
    job: Mutex<Option<Receiver<FolderResult>>>,
}

/// Cambia el almacén de proyectos a la carpeta `path` (que `config.json` ya señala).
pub fn switch_root(world: &mut World, path: PathBuf) {
    match StoreClientRes::threaded(path.clone()) {
        Ok(client) => {
            // El almacén anterior se jubila SIN esperarlo: el hilo principal no se
            // bloquea con un disco lento, y lo que tuviera en cola se termina aparte.
            let old = world.remove_non_send_resource::<StoreClientRes>();
            world.insert_non_send_resource(client);
            if let Some(old) = old {
                old.retire();
            }
            if let Some(mut projects) = world.get_resource_mut::<ProjectsScreenRes>() {
                projects.reset_for_new_root();
                projects.set_root_problem(None);
                projects.set_root_note(None);
            }
            if let Some(mut panel) = world.get_resource_mut::<FolderSettingsRes>() {
                panel.switched(path);
            }
        }
        Err(e) => {
            if let Some(mut projects) = world.get_resource_mut::<ProjectsScreenRes>() {
                projects.push_notice(
                    Level::Error,
                    format!(
                        "La ruta se guardó, pero no se pudo abrir «{}»: {e}. Reinicia la \
                         aplicación para reintentarlo.",
                        path.display()
                    ),
                    None,
                );
            }
        }
    }
}

/// Un paso del conductor, una vez por fotograma.
pub fn folder_settings_driver(world: &mut World) {
    if world.resource_mut::<ProjectsScreenRes>().take_folder_request() {
        world.resource_mut::<FolderSettingsRes>().open();
    }
    let mut switch = None;
    let mut explorer_error = None;
    let mut working = false;
    let mut note = None;
    world.resource_scope(|world, mut panel: Mut<FolderSettingsRes>| {
        let io = world.resource::<FolderIo>();
        let inflight = world.resource::<FolderInflight>();

        // El selector de carpetas del sistema.
        if panel.take_dialog_request() {
            let rx = (io.pick)(&panel.env().current_root);
            *inflight.pick.lock().expect("candado del selector") = Some(rx);
        }
        let picked = {
            let mut slot = inflight.pick.lock().expect("candado del selector");
            match slot.as_ref().map(Receiver::try_recv) {
                Some(Ok(chosen)) => {
                    *slot = None;
                    Some(chosen)
                }
                // El hilo del diálogo murió sin contestar: como cancelar.
                Some(Err(TryRecvError::Disconnected)) => {
                    *slot = None;
                    Some(None)
                }
                _ => None,
            }
        };
        if let Some(chosen) = picked {
            panel.dialog_result(chosen);
        }

        // El trabajo en su hilo.
        if let Some(job) = panel.take_job() {
            let rx = spawn_job(job, panel.env().clone());
            *inflight.job.lock().expect("candado del trabajo") = Some(rx);
        }
        let finished = {
            let mut slot = inflight.job.lock().expect("candado del trabajo");
            match slot.as_ref().map(Receiver::try_recv) {
                Some(Ok(result)) => {
                    *slot = None;
                    Some(Some(result))
                }
                Some(Err(TryRecvError::Disconnected)) => {
                    *slot = None;
                    Some(None)
                }
                _ => None,
            }
        };
        match finished {
            Some(Some(result)) => panel.on_result(result),
            Some(None) => panel.job_lost(),
            None => {}
        }

        if let Some(path) = panel.take_explorer_request() {
            explorer_error = (io.explorer)(&path).err();
        }
        switch = panel.take_switch();
        working = panel.is_working();
        note = panel.rejection_note();
    });

    if let Some(mut projects) = world.get_resource_mut::<ProjectsScreenRes>() {
        projects.set_folder_busy(working);
        // En «No se encuentra tu carpeta», lo que no sirvió de lo elegido se cuenta ahí.
        if projects.root_problem().is_some() {
            projects.set_root_note(note);
        }
        if let Some(why) = explorer_error {
            projects.push_notice(Level::Error, why, None);
        }
    }
    if let Some(path) = switch {
        switch_root(world, path);
    }
}

/// Pinta el panel y traslada a la máquina de estados lo que se pidió.
pub fn folder_settings_ui(
    mut contexts: EguiContexts,
    mut panel: ResMut<FolderSettingsRes>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    for action in paint_folder_panel(ctx, &panel) {
        panel.apply(action);
    }
    Ok(())
}
