//! Punto de entrada del visor 3D.
// Release en Windows: subsistema `windows` (sin ventana de consola). Debug y `cargo run`
// conservan la consola.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use bevy::prelude::*;
use client::app::ClientPlugin;

/// Plugins por defecto de Bevy. En release de escritorio el registro va a archivo
/// (`logging`); si el archivo no se puede abrir, la aplicación arranca igualmente.
fn default_plugins() -> impl PluginGroup {
    let window = client::project_session::window_plugin();
    #[cfg(all(not(target_arch = "wasm32"), not(debug_assertions)))]
    {
        use bevy::log::LogPlugin;
        if client::logging::init_log_file(&client::logging::LogDirs::from_system()).is_ok() {
            client::logging::install_panic_hook();
        }
        DefaultPlugins
            .set(window)
            .set(LogPlugin { fmt_layer: client::logging::file_fmt_layer, ..default() })
    }
    #[cfg(not(all(not(target_arch = "wasm32"), not(debug_assertions))))]
    {
        DefaultPlugins.set(window)
    }
}

fn main() {
    let mut app = App::new();
    app.add_plugins(default_plugins());
    // DESPUÉS de los de Bevy, que ponen el suyo: el nuestro lo encadena.
    #[cfg(target_arch = "wasm32")]
    client::web_crash::remember_crashes();
    app.add_plugins(ClientPlugin);
    // Icono de la ventana y de la barra de tareas (en la web es el favicon).
    #[cfg(not(target_arch = "wasm32"))]
    app.add_plugins(client::window_icon::WindowIconPlugin);
    // AppImage: registra `.desktop` y tipos MIME en `~/.local/share` (solo con `$APPIMAGE`).
    // Un fallo se avisa y se sigue: jamas impide arrancar.
    #[cfg(target_os = "linux")]
    if let Err(why) = client::linux_integration::register_appimage_from_env() {
        warn!("no se pudo registrar el AppImage en el escritorio: {why}");
    }
    // Tema y demás preferencias: antes del primer fotograma, para que no se vea cambiar.
    app.insert_resource(client::settings::PreferencesRes::from_system());
    // Si la última vez se cerró por un fallo, se ofrece contarlo. En el
    // escritorio sale del registro a archivo; en la web, del almacenamiento del navegador.
    #[cfg(all(not(target_arch = "wasm32"), not(debug_assertions)))]
    app.insert_resource(client::report::window::ReportRes::after(client::logging::last_crash(
        &client::logging::LogDirs::from_system(),
        std::process::id(),
    )));
    #[cfg(target_arch = "wasm32")]
    app.insert_resource(client::report::window::ReportRes::after(client::web_crash::take()));
    // Proyectos: la aplicación arranca en la lista. En escritorio, con el almacén en su
    // carpeta; en la web, con el almacén del navegador (OPFS, o memoria con un aviso
    // rojo permanente si el navegador no lo ofrece).
    #[cfg(not(target_arch = "wasm32"))]
    app.add_plugins(client::projects_startup::ProjectsStartupPlugin::from_system());
    #[cfg(target_arch = "wasm32")]
    app.add_plugins(client::web_startup::WebStartupPlugin);
    // La pista de plegado calculada se guarda junto a los datos de la app (solo escritorio; en la
    // web vive en memoria mientras dura la sesión).
    #[cfg(not(target_arch = "wasm32"))]
    app.insert_resource(client::final_figure::TrackDiskRes::from_system());
    // Agentes externos (Claude Code, Codex…) por MCP: apagado hasta que el usuario lo encienda.
    #[cfg(not(target_arch = "wasm32"))]
    app.add_plugins(client::agents::AgentsPlugin::from_system());
    // Chat integrado: no arranca nada hasta que se abre su panel.
    #[cfg(not(target_arch = "wasm32"))]
    app.add_plugins(client::chat::ChatPlugin::real());
    // Archivos recibidos como argumentos (doble clic en un `.origami`, «Abrir con…»).
    #[cfg(not(target_arch = "wasm32"))]
    {
        let files = client::launch_args::files_from_args(std::env::args_os());
        for ignored in &files.ignored {
            warn!("argumento ignorado (no existe o no se soporta): {ignored}");
        }
        app.insert_resource(client::launch_args::LaunchArgsRes::new(files.paths))
            .add_plugins(client::launch_args::LaunchArgsPlugin);
    }
    // Versión nueva: una consulta por arranque, un aviso y, si el usuario lo pide, «Actualizar ahora».
    // Solo escritorio (el módulo no compila a wasm32). Se apaga desde el panel «Carpeta de
    // proyectos…» o con `ORIGAMI_NO_UPDATE_CHECK`.
    #[cfg(not(target_arch = "wasm32"))]
    let (facts, update) = (
        client::update_check::install_kind::InstallFacts::from_system(),
        client::update_check::handoff::UpdateHandoff::default(),
    );
    // Restos de un intento anterior, en su propio hilo. Va DESPUÉS de `from_system`, cuya sonda de
    // escritura crea y borra el mismo archivo que la limpieza mira.
    #[cfg(not(target_arch = "wasm32"))]
    drop(client::update_check::stage::spawn_cleanup(
        client::update_check::install_kind::appimage_target(&facts),
        std::env::temp_dir(),
    ));
    #[cfg(not(target_arch = "wasm32"))]
    app.add_plugins(client::update_check::driver::UpdateCheckPlugin::new(facts, update.clone()));

    app.run();

    // Aquí la aplicación YA no existe: `run` la consume y la suelta, y con ella el almacén terminó su
    // cola y liberó sus bloqueos. Solo ahora se lanza el instalador o se sustituye el AppImage, y solo
    // si la despedida se hizo para eso; en un cierre normal no hay plan y no pasa nada.
    #[cfg(not(target_arch = "wasm32"))]
    client::update_check::apply::apply_after_exit(
        &update,
        &std::env::vars_os().collect::<Vec<_>>(),
        &client::update_check::apply::system_spawn,
        &show_update_failure,
    );
}

/// Cuenta un fallo al aplicar la actualización, con la aplicación ya cerrada: un diálogo del sistema.
///
/// Va en un hilo propio: el principal acaba de salir del bucle de eventos de la ventana, y el diálogo
/// de Windows tiene el suyo, que no debe heredar mensajes pendientes. En Linux lo pinta `zenity`.
#[cfg(not(target_arch = "wasm32"))]
fn show_update_failure(notice: &client::update_check::apply::FailureNotice) {
    use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};

    let notice = notice.clone();
    let shown = std::thread::Builder::new().name("update-failure".to_string()).spawn(move || {
        let dialog =
            MessageDialog::new().set_level(MessageLevel::Warning).set_title("Origami Patterns");
        let Some(page) = notice.page else {
            dialog.set_description(notice.text).set_buttons(MessageButtons::Ok).show();
            return;
        };
        let question =
            format!("{}\n\n¿Abrir la página de la versión para descargarla a mano?", notice.text);
        let answer = dialog.set_description(question).set_buttons(MessageButtons::YesNo).show();
        if answer == MessageDialogResult::Yes {
            if let Err(why) = client::update_check::driver::open_notice_url(&page) {
                error!("no se pudo abrir la página de la versión: {why}");
            }
        }
    });
    // Se espera al diálogo: si `main` volviera antes, el proceso se lo llevaría por delante.
    if let Ok(thread) = shown {
        let _ = thread.join();
    }
}
