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
    app.add_plugins(default_plugins()).add_plugins(ClientPlugin);
    // AppImage: registra `.desktop` y tipos MIME en `~/.local/share` (solo con `$APPIMAGE`).
    // Un fallo se avisa y se sigue: jamas impide arrancar.
    #[cfg(target_os = "linux")]
    if let Err(why) = client::linux_integration::register_appimage_from_env() {
        warn!("no se pudo registrar el AppImage en el escritorio: {why}");
    }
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
    // Aviso de versión nueva: una consulta por arranque, solo escritorio (el módulo no compila a
    // wasm32). Se apaga desde el panel «Carpeta de proyectos…» o con `ORIGAMI_NO_UPDATE_CHECK`.
    #[cfg(not(target_arch = "wasm32"))]
    app.add_plugins(client::update_check::driver::UpdateCheckPlugin::new(
        client::update_check::install_kind::InstallFacts::from_system(),
        Default::default(),
    ));
    app.run();
}
