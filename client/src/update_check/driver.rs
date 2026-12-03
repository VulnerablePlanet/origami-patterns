//! El aviso de actualizacion en marcha (change `instalador-escritorio`, lote 7). Solo escritorio.
//!
//! Etapa 1 de la estrategia de actualizacion: UNA consulta por arranque a la API de Releases de
//! GitLab, en un hilo (`ehttp`), y un aviso con enlace. NUNCA descarga ni instala nada.
//!
//! - Con `check_updates = false` o `ORIGAMI_NO_UPDATE_CHECK` no se hace ninguna peticion.
//! - Cualquier fallo (red, HTTP, JSON) es silencio: un `debug!` y nada mas. Nunca un aviso de
//!   error, nunca un panico, nunca un bloqueo del fotograma (el hilo avisa por un canal).
//! - La logica (`update_check_step`) recibe las costuras por inyeccion (`FetchFn`, `OpenFn`),
//!   de modo que los tests no tocan la red ni abren el navegador.

use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use bevy::log::debug;
use bevy::prelude::*;
use project_store::settings::load_settings;
use project_store::StdVfs;

use super::feed::parse_latest_release;
use super::policy::{decide_legacy, should_check, LegacyNotice, OPT_OUT_ENV};
use super::version::Version;
use crate::folder_settings::driver::open_in_explorer;
use crate::folder_settings::{update_settings, FolderSettingsRes};
use crate::projects_ui::{Level, ProjectsScreenRes};
use crate::toasts::UpdateRequest;

/// `owner/repo` del proyecto: UNICO sitio donde se nombra el repositorio (decision 0.8, opcion A).
pub const RELEASE_REPO: &str = "VulnerablePlanet/origami-patterns";

/// `GET /repos/{owner}/{repo}/releases/latest`: la ultima Release publicada y estable (la API
/// ya excluye borradores y prelanzamientos; se vuelve a comprobar en `feed`). Un test fija que
/// se deriva de `RELEASE_REPO`.
pub const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/VulnerablePlanet/origami-patterns/releases/latest";

/// Version de la API que se pide en `X-GitHub-Api-Version`. La nueva (no la 2022-11-28, que
/// pierde soporte en 2028): el endpoint de Releases no cambia y esto queda grabado en binarios.
pub const GITHUB_API_VERSION: &str = "2026-03-10";

/// Tope de la consulta: un servidor que no contesta no debe dejar un hilo colgado mucho rato.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Lo que devuelve una consulta: el cuerpo, o por que no hay (`Err` ya es silencio).
pub type FetchOutcome = Result<String, String>;
/// Lanza la consulta de `url` en un hilo y devuelve el canal por el que llegara el cuerpo.
pub type FetchFn = Box<dyn Fn(&str) -> Receiver<FetchOutcome> + Send + Sync>;
/// Abre `url` en el navegador del sistema.
pub type OpenFn = Box<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// El cuerpo solo vale con un 2xx y texto UTF-8.
pub fn response_body(status: u16, text: Option<&str>) -> FetchOutcome {
    match (status, text) {
        (200..=299, Some(text)) => Ok(text.to_string()),
        (200..=299, None) => Err("la respuesta no es texto".to_string()),
        _ => Err(format!("HTTP {status}")),
    }
}

/// La peticion de la consulta, sin enviarla (pura, para poder probarla).
pub fn release_request(url: &str) -> ehttp::Request {
    let user_agent = format!("origami-patterns/{}", env!("CARGO_PKG_VERSION"));
    ehttp::Request {
        headers: ehttp::Headers::new(&[
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", GITHUB_API_VERSION),
            ("User-Agent", user_agent.as_str()),
        ]),
        ..ehttp::Request::get(url)
    }
    .with_timeout(Some(REQUEST_TIMEOUT))
}

/// La consulta real: `ehttp` (ya en el arbol, con `ureq` + rustls en nativo) en su propio hilo.
pub fn fetch_with_ehttp(url: &str) -> Receiver<FetchOutcome> {
    let (tx, rx) = mpsc::channel();
    let request = release_request(url);
    ehttp::fetch(request, move |result| {
        let outcome = result
            .map_err(|e| e.to_string())
            .and_then(|response| response_body(response.status, response.text()));
        // El receptor puede haber desaparecido (la app se cierra): no es un error.
        let _ = tx.send(outcome);
    });
    rx
}

/// Host de las paginas de Releases: el UNICO al que se abre un enlace. Va aparte de la API
/// (`api.github.com`) a proposito: el enlace que se abre es la pagina HTML, no la API.
const RELEASE_HOST: &str = "github.com";

/// Si `url` es la pagina de una Release del repositorio (`RELEASE_REPO`): `https://`, host
/// EXACTO `RELEASE_HOST`, sin credenciales ni puerto, y ruta `/{RELEASE_REPO}/releases/tag/{tag}`
/// con `tag` solo de `[A-Za-z0-9._+-]`, sin `..` ni `.`. El enlace viene de la red: no se fia de
/// prefijos (`github.com.evil.com`, `origami-patterns-fork`), de `userinfo`
/// (`github.com@evil.com`) ni de rutas relativas (`..`, `%2e`) que el navegador normalizaria
/// hasta salir del repositorio.
pub fn is_allowed_release_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    if url.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') {
        return false;
    }
    let (authority, path) = match rest.find('/') {
        Some(i) => rest.split_at(i),
        None => (rest, ""),
    };
    // Sin `@` (userinfo) ni `:` (puerto): el host es la autoridad entera, y en minusculas.
    if authority != RELEASE_HOST {
        return false;
    }
    let prefix = format!("/{RELEASE_REPO}/releases/tag/");
    let Some(tag) = path.strip_prefix(prefix.as_str()) else { return false };
    !tag.is_empty()
        && tag != "."
        && !tag.contains("..")
        && tag.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
}

/// Abre la pagina de la Release. SOLO las del repositorio: el enlace viene de la red.
pub fn open_release_url(url: &str) -> Result<(), String> {
    if !is_allowed_release_url(url) {
        return Err(format!("no se abre un enlace que no es una Release de {RELEASE_REPO}: {url}"));
    }
    open_in_explorer(Path::new(url))
}

enum Stage {
    /// Aun no hay donde leer los ajustes.
    Waiting,
    /// La consulta esta en vuelo.
    Fetching(Mutex<Receiver<FetchOutcome>>),
    /// Ya se consulto (o no tocaba): no se vuelve a hacer en este arranque.
    Done,
}

/// El estado del aviso de actualizacion.
#[derive(Resource)]
pub struct UpdateCheckRes {
    stage: Stage,
    local: Version,
    /// Valor de `ORIGAMI_NO_UPDATE_CHECK`.
    opt_out: Option<String>,
    /// La etiqueta que el usuario pidio no volver a avisar.
    dismissed: Option<String>,
    fetch: FetchFn,
    open: OpenFn,
}

impl UpdateCheckRes {
    pub fn new(local: Version, opt_out: Option<String>, fetch: FetchFn, open: OpenFn) -> Self {
        UpdateCheckRes { stage: Stage::Waiting, local, opt_out, dismissed: None, fetch, open }
    }

    /// El real: version del paquete, entorno del proceso, `ehttp` y el navegador del sistema.
    pub fn system(local: Version) -> Self {
        UpdateCheckRes::new(
            local,
            std::env::var(OPT_OUT_ENV).ok(),
            Box::new(fetch_with_ehttp),
            Box::new(open_release_url),
        )
    }
}

/// Un paso, una vez por fotograma: escribe lo que pidio el usuario, y lanza o recoge la consulta.
pub fn update_check_step(
    check: &mut UpdateCheckRes,
    mut panel: Option<&mut FolderSettingsRes>,
    mut projects: Option<&mut ProjectsScreenRes>,
) {
    if let (Some(panel), Some(projects)) = (panel.as_deref_mut(), projects.as_deref_mut()) {
        apply_requests(check, panel, projects);
    }
    match &check.stage {
        Stage::Done => {}
        Stage::Waiting => {
            let Some(panel) = panel else { return };
            start(check, panel);
        }
        Stage::Fetching(rx) => {
            let received = // Un candado envenenado no debe tumbar la app: el aviso es opcional y el receptor sigue
            // siendo valido (nadie lo deja a medias), asi que se recupera su contenido.
            rx.lock().unwrap_or_else(PoisonError::into_inner).try_recv();
            let body = match received {
                Err(TryRecvError::Empty) => return,
                Ok(Ok(body)) => body,
                Ok(Err(why)) => {
                    debug!("consulta de versiones sin resultado: {why}");
                    check.stage = Stage::Done;
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    debug!("el hilo de la consulta de versiones murio sin contestar");
                    check.stage = Stage::Done;
                    return;
                }
            };
            let (Some(panel), Some(projects)) = (panel, projects) else {
                // Falta con quien hablar: se conserva la respuesta para el siguiente fotograma.
                let (tx, rx) = mpsc::channel();
                let _ = tx.send(Ok(body));
                check.stage = Stage::Fetching(Mutex::new(rx));
                return;
            };
            check.stage = Stage::Done;
            let parsed = parse_latest_release(&body);
            if let Err(why) = &parsed {
                debug!("respuesta de versiones descartada: {why:?}");
            }
            // Si el usuario apago los avisos mientras se consultaba, no se avisa.
            if !panel.check_updates() {
                return;
            }
            if let LegacyNotice::NewVersion(info) =
                decide_legacy(check.local, parsed, check.dismissed.as_deref())
            {
                // Un enlace que no es de una Release del repositorio no deja aviso: el boton
                // «Ver la version» nunca llevaria a ningun sitio.
                if !is_allowed_release_url(&info.url) {
                    debug!("respuesta de versiones descartada: enlace no permitido");
                    return;
                }
                projects.toasts.push_update(
                    format!("Hay una versión nueva: {}.", info.tag),
                    info.tag,
                    info.url,
                );
            }
        }
    }
}

/// Lee `config.json`, sincroniza el interruptor del panel y decide si se consulta.
fn start(check: &mut UpdateCheckRes, panel: &mut FolderSettingsRes) {
    let loaded =
        panel.env().config_dir.as_deref().and_then(|dir| {
            project_store::block_on::block_on(load_settings(&StdVfs::new(dir))).ok()
        });
    // Un archivo ausente, ilegible o de un esquema futuro: valores por defecto (activo).
    let settings = loaded.map(|l| l.settings).unwrap_or_default();
    panel.set_check_updates_loaded(settings.check_updates);
    check.dismissed = settings.dismissed_update;
    if !should_check(settings.check_updates, check.opt_out.as_deref()) {
        check.stage = Stage::Done;
        return;
    }
    check.stage = Stage::Fetching(Mutex::new((check.fetch)(LATEST_RELEASE_URL)));
}

/// Lo que el usuario pidio con el interruptor y con los botones del aviso.
fn apply_requests(
    check: &mut UpdateCheckRes,
    panel: &mut FolderSettingsRes,
    projects: &mut ProjectsScreenRes,
) {
    let config_dir = panel.env().config_dir.clone();
    if let Some(value) = panel.take_check_updates_change() {
        match update_settings(config_dir.as_deref(), |s| s.check_updates = value) {
            // Apagado y guardado: un aviso pendiente o visible desaparece con la casilla.
            Ok(_) if !value => projects.toasts.remove_updates(),
            Ok(_) => {}
            Err(why) => {
                panel.check_updates_not_saved(!value);
                projects.push_notice(
                    Level::Warning,
                    format!("No se pudo guardar el ajuste de avisos de versiones nuevas: {why}"),
                    None,
                );
            }
        }
    }
    for request in projects.take_update_requests() {
        match request {
            UpdateRequest::OpenRelease(url) => {
                if let Err(why) = (check.open)(&url) {
                    projects.push_notice(
                        Level::Warning,
                        format!("No se pudo abrir la página de la versión: {why}"),
                        None,
                    );
                }
            }
            UpdateRequest::Dismiss(tag) => {
                let result = update_settings(config_dir.as_deref(), |s| {
                    s.dismissed_update = Some(tag.clone())
                });
                match result {
                    Ok(_) => check.dismissed = Some(tag),
                    // Descartar es un detalle: si no se puede guardar, solo se registra.
                    Err(why) => debug!("no se pudo guardar la version descartada: {why}"),
                }
            }
        }
    }
}

/// El sistema de Bevy: un paso por fotograma.
pub fn update_check_system(
    mut check: ResMut<UpdateCheckRes>,
    mut panel: Option<ResMut<FolderSettingsRes>>,
    mut projects: Option<ResMut<ProjectsScreenRes>>,
) {
    update_check_step(&mut check, panel.as_deref_mut(), projects.as_deref_mut());
}

/// Registra el aviso de actualizacion. Solo escritorio (el modulo no compila a wasm32).
pub struct UpdateCheckPlugin;

impl Plugin for UpdateCheckPlugin {
    fn build(&self, app: &mut App) {
        // Una version del paquete que no es X.Y.Z (no pasa en un build normal): sin aviso.
        let Some(local) = Version::parse(env!("CARGO_PKG_VERSION")) else {
            return;
        };
        app.insert_resource(UpdateCheckRes::system(local)).add_systems(Update, update_check_system);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder_settings::{FolderEnv, FolderSettingsRes};
    use crate::projects_ui::{Level, ProjectsScreenRes};
    use crate::toasts::ToastAction;
    use project_store::settings::AppSettings;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};

    const NUEVA: &str = r#"{"tag_name":"v0.2.0","html_url":"https://github.com/VulnerablePlanet/origami-patterns/releases/tag/v0.2.0"}"#;

    struct Mundo {
        _tmp: tempfile::TempDir,
        config_dir: PathBuf,
        panel: FolderSettingsRes,
        projects: ProjectsScreenRes,
        llamadas: Arc<AtomicUsize>,
        abiertas: Arc<Mutex<Vec<String>>>,
        check: UpdateCheckRes,
    }

    /// `respuesta` es lo que contesta la red (un `Err` es «sin conexion»).
    fn mundo(
        respuesta: Result<&'static str, &'static str>,
        entorno: Option<&str>,
        config: Option<&AppSettings>,
    ) -> Mundo {
        let tmp = tempfile::tempdir().unwrap();
        let config_dir = tmp.path().join("config");
        if let Some(c) = config {
            std::fs::create_dir_all(&config_dir).unwrap();
            std::fs::write(config_dir.join("config.json"), c.to_json()).unwrap();
        }
        let env = FolderEnv {
            current_root: tmp.path().join("proyectos"),
            default_dir: None,
            config_dir: Some(config_dir.clone()),
            install_dir: tmp.path().join("programa"),
        };
        let llamadas = Arc::new(AtomicUsize::new(0));
        let abiertas = Arc::new(Mutex::new(Vec::new()));
        let fetch: FetchFn = {
            let llamadas = llamadas.clone();
            Box::new(move |_url| {
                llamadas.fetch_add(1, Ordering::SeqCst);
                let (tx, rx) = mpsc::channel();
                tx.send(respuesta.map(str::to_string).map_err(str::to_string)).unwrap();
                rx
            })
        };
        let open: OpenFn = {
            let abiertas = abiertas.clone();
            Box::new(move |url| {
                abiertas.lock().unwrap().push(url.to_string());
                Ok(())
            })
        };
        Mundo {
            _tmp: tmp,
            config_dir,
            panel: FolderSettingsRes::new(env, None),
            projects: ProjectsScreenRes::default(),
            llamadas,
            abiertas,
            check: UpdateCheckRes::new(
                Version::parse("0.1.0").unwrap(),
                entorno.map(str::to_string),
                fetch,
                open,
            ),
        }
    }

    impl Mundo {
        /// Varios fotogramas del conductor.
        fn pasos(&mut self, n: usize) {
            for _ in 0..n {
                update_check_step(&mut self.check, Some(&mut self.panel), Some(&mut self.projects));
            }
        }
        fn en_disco(&self) -> AppSettings {
            let vfs = project_store::StdVfs::new(&self.config_dir);
            project_store::block_on::block_on(project_store::settings::load_settings(&vfs))
                .unwrap()
                .settings
        }
        fn consultas(&self) -> usize {
            self.llamadas.load(Ordering::SeqCst)
        }
        fn avisos_de_version(&self) -> usize {
            self.projects
                .toasts
                .items()
                .iter()
                .filter(|t| matches!(t.action, Some(ToastAction::Update { .. })))
                .count()
        }
    }

    #[test]
    fn sin_el_almacen_de_ajustes_espera_sin_consultar() {
        let mut m = mundo(Ok(NUEVA), None, None);
        update_check_step(&mut m.check, None, Some(&mut m.projects));
        assert_eq!(m.consultas(), 0);
        m.pasos(1); // ya hay panel: ahora si
        assert_eq!(m.consultas(), 1);
    }

    #[test]
    fn una_version_nueva_deja_un_aviso_con_la_etiqueta_y_el_enlace() {
        let mut m = mundo(Ok(NUEVA), None, None);
        m.pasos(3);
        let toasts = m.projects.toasts.items();
        assert_eq!(toasts.len(), 1);
        assert!(toasts[0].text.contains("v0.2.0"), "{}", toasts[0].text);
        assert_eq!(
            toasts[0].action,
            Some(ToastAction::Update {
                tag: "v0.2.0".to_string(),
                url: "https://github.com/VulnerablePlanet/origami-patterns/releases/tag/v0.2.0"
                    .to_string()
            })
        );
    }

    #[test]
    fn solo_se_consulta_una_vez_por_arranque() {
        let mut m = mundo(Ok(NUEVA), None, None);
        m.pasos(20);
        assert_eq!(m.consultas(), 1);
        assert_eq!(m.avisos_de_version(), 1);
    }

    #[test]
    fn con_el_ajuste_apagado_no_se_lanza_la_consulta_y_el_panel_lo_refleja() {
        let apagado = AppSettings { check_updates: false, ..Default::default() };
        let mut m = mundo(Ok(NUEVA), None, Some(&apagado));
        m.pasos(5);
        assert_eq!(m.consultas(), 0, "ninguna peticion");
        assert!(!m.panel.check_updates(), "el interruptor del panel dice la verdad");
        assert_eq!(m.avisos_de_version(), 0);
    }

    #[test]
    fn la_variable_de_entorno_apaga_la_consulta_sin_tocar_el_ajuste() {
        let mut m = mundo(Ok(NUEVA), Some("1"), None);
        m.pasos(5);
        assert_eq!(m.consultas(), 0);
        assert!(m.panel.check_updates(), "el ajuste del usuario sigue activo");
        assert_eq!(m.panel.take_check_updates_change(), None);
    }

    #[test]
    fn la_misma_version_o_una_anterior_no_avisa() {
        for tag in ["v0.1.0", "v0.0.9"] {
            let cuerpo: &'static str = Box::leak(
                format!(r#"{{"tag_name":"{tag}","html_url":"https://x/r"}}"#).into_boxed_str(),
            );
            let mut m = mundo(Ok(cuerpo), None, None);
            m.pasos(5);
            assert_eq!(m.consultas(), 1);
            assert_eq!(m.avisos_de_version(), 0, "{tag}");
        }
    }

    #[test]
    fn la_version_descartada_no_vuelve_a_avisar() {
        let descartada =
            AppSettings { dismissed_update: Some("v0.2.0".into()), ..Default::default() };
        let mut m = mundo(Ok(NUEVA), None, Some(&descartada));
        m.pasos(5);
        assert_eq!(m.consultas(), 1, "se consulta, pero no se avisa");
        assert_eq!(m.avisos_de_version(), 0);
    }

    /// Spec «silencio sin red o con error»: ni aviso, ni error visible, ni panico.
    #[test]
    fn cualquier_fallo_es_silencio() {
        let casos: [Result<&'static str, &'static str>; 7] = [
            Err("sin conexion"),
            Ok("<html>502</html>"),
            Ok("{"),
            Ok(r#"{"message":"Not Found"}"#),
            Ok(r#"{"tag_name":"v9.0.0","html_url":"javascript:alert(1)"}"#),
            Ok(r#"{"tag_name":"v9.0.0","html_url":"https://x/r","draft":true}"#),
            Ok(r#"{"tag_name":"v9.0.0","html_url":"https://x/r","prerelease":true}"#),
        ];
        for respuesta in casos {
            let mut m = mundo(respuesta, None, None);
            m.pasos(5);
            assert_eq!(m.avisos_de_version(), 0, "{respuesta:?}");
            assert!(m.projects.toasts.items().is_empty(), "{respuesta:?}");
            assert!(m.projects.notices().is_empty(), "ni un aviso de error: {respuesta:?}");
        }
    }

    #[test]
    fn si_el_hilo_de_la_consulta_muere_sin_contestar_es_silencio() {
        let mut m = mundo(Ok(NUEVA), None, None);
        m.check.fetch = Box::new(|_| mpsc::channel().1); // el emisor ya no existe
        m.pasos(5);
        assert_eq!(m.avisos_de_version(), 0);
        assert!(m.projects.notices().is_empty());
    }

    #[test]
    fn si_el_usuario_apaga_los_avisos_mientras_se_consulta_no_aparece_el_aviso() {
        let mut m = mundo(Ok(NUEVA), None, None);
        // Una respuesta que llega tarde: el canal sigue vivo.
        let (tx, rx) = mpsc::channel();
        let rx = Mutex::new(Some(rx));
        m.check.fetch = Box::new(move |_| rx.lock().unwrap().take().unwrap());
        m.pasos(2); // lanzada, sin respuesta
        m.panel.apply(crate::folder_settings::panel::FolderAction::SetCheckUpdates(false));
        tx.send(Ok(NUEVA.to_string())).unwrap();
        m.pasos(3);
        assert_eq!(m.avisos_de_version(), 0);
    }

    #[test]
    fn cerrar_el_aviso_sin_no_avisar_de_esta_no_guarda_nada_y_el_siguiente_arranque_avisa() {
        let mut m = mundo(Ok(NUEVA), None, None);
        m.pasos(3);
        let id = m.projects.toasts.items()[0].id;
        let mut c = crate::project_store::StoreClientRes::inline();
        m.projects.apply_intent(crate::projects_ui::Intent::DismissToast(id), 0.0, &mut c);
        m.pasos(3);
        assert_eq!(m.avisos_de_version(), 0, "oculto en esta sesion");
        assert_eq!(m.consultas(), 1, "y no se vuelve a consultar");
        assert_eq!(m.en_disco().dismissed_update, None, "no se guarda como descartada");
        // Otro arranque: mismo config.json, otra sesion.
        let mut siguiente = mundo(Ok(NUEVA), None, Some(&m.en_disco()));
        siguiente.pasos(3);
        assert_eq!(siguiente.avisos_de_version(), 1, "vuelve a avisar");
    }

    #[test]
    fn apagar_la_casilla_con_el_aviso_pendiente_lo_retira() {
        let mut m = mundo(Ok(NUEVA), None, None);
        m.pasos(3);
        assert_eq!(m.avisos_de_version(), 1);
        m.panel.apply(crate::folder_settings::panel::FolderAction::SetCheckUpdates(false));
        m.pasos(1);
        assert_eq!(m.avisos_de_version(), 0, "el usuario dijo que no quiere avisos");
        assert!(!m.en_disco().check_updates);
    }

    #[test]
    fn si_apagar_la_casilla_no_se_puede_guardar_el_aviso_se_queda() {
        let mut m = mundo(Ok(NUEVA), None, None);
        m.pasos(3);
        std::fs::create_dir_all(&m.config_dir).unwrap();
        std::fs::write(m.config_dir.join("config.json"), b"esto no es json").unwrap();
        m.panel.apply(crate::folder_settings::panel::FolderAction::SetCheckUpdates(false));
        m.pasos(1);
        assert!(m.panel.check_updates(), "el interruptor vuelve a lo que hay en disco");
        assert_eq!(m.avisos_de_version(), 1, "y el aviso sigue: no se apago nada");
    }

    #[test]
    fn el_interruptor_del_panel_se_escribe_en_config_json_conservando_lo_demas() {
        let previo = AppSettings {
            projects_dir: Some(PathBuf::from("/mis/proyectos")),
            dismissed_update: Some("v0.1.5".into()),
            ..Default::default()
        };
        let mut m = mundo(Ok(NUEVA), Some("1"), Some(&previo));
        m.pasos(1);
        m.panel.apply(crate::folder_settings::panel::FolderAction::SetCheckUpdates(false));
        m.pasos(1);
        let ahora = m.en_disco();
        assert!(!ahora.check_updates);
        assert_eq!(ahora.projects_dir, previo.projects_dir);
        assert_eq!(ahora.dismissed_update, previo.dismissed_update);
        m.pasos(1);
        assert_eq!(m.panel.take_check_updates_change(), None, "se escribe una sola vez");
    }

    #[test]
    fn si_no_se_puede_escribir_el_interruptor_vuelve_y_se_avisa() {
        let mut m = mundo(Ok(NUEVA), Some("1"), None);
        std::fs::create_dir_all(&m.config_dir).unwrap();
        std::fs::write(m.config_dir.join("config.json"), b"esto no es json").unwrap();
        m.pasos(1);
        m.panel.apply(crate::folder_settings::panel::FolderAction::SetCheckUpdates(false));
        m.pasos(1);
        assert!(m.panel.check_updates(), "el interruptor refleja lo que HAY en disco");
        assert_eq!(
            std::fs::read(m.config_dir.join("config.json")).unwrap(),
            b"esto no es json",
            "no se pisa un archivo ilegible"
        );
        let avisos = m.projects.notices();
        assert_eq!(avisos.len(), 1, "se le dice al usuario, que ha actuado");
        assert_eq!(avisos[0].level, Level::Warning);
    }

    #[test]
    fn no_avisar_de_esta_guarda_la_etiqueta_en_config_json() {
        let mut m = mundo(Ok(NUEVA), None, None);
        m.pasos(3);
        let id = m.projects.toasts.items()[0].id;
        let mut c = crate::project_store::StoreClientRes::inline();
        m.projects.apply_intent(crate::projects_ui::Intent::UpdateDismiss(id), 0.0, &mut c);
        m.pasos(1);
        assert_eq!(m.en_disco().dismissed_update.as_deref(), Some("v0.2.0"));
        assert!(m.en_disco().check_updates, "el interruptor no se toca");
        assert!(m.abiertas.lock().unwrap().is_empty());
    }

    #[test]
    fn ver_la_version_abre_el_enlace_https_y_nada_mas() {
        let mut m = mundo(Ok(NUEVA), None, None);
        m.pasos(3);
        let id = m.projects.toasts.items()[0].id;
        let mut c = crate::project_store::StoreClientRes::inline();
        m.projects.apply_intent(crate::projects_ui::Intent::UpdateOpen(id), 0.0, &mut c);
        m.pasos(1);
        assert_eq!(
            *m.abiertas.lock().unwrap(),
            ["https://github.com/VulnerablePlanet/origami-patterns/releases/tag/v0.2.0"]
        );
        assert_eq!(m.en_disco().dismissed_update, None);
    }

    #[test]
    fn solo_se_abren_enlaces_https() {
        let mut m = mundo(Ok(NUEVA), None, None);
        m.pasos(1);
        for url in ["http://x/r", "file:///C:/Windows/notepad.exe", "javascript:alert(1)", ""] {
            assert!(open_release_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn el_candado_envenenado_de_la_consulta_no_tumba_la_app() {
        let mut m = mundo(Ok(NUEVA), None, None);
        m.pasos(1); // sin consulta lanzada aun: se sustituye la etapa a mano
        let (tx, rx) = mpsc::channel::<FetchOutcome>();
        let candado = Arc::new(Mutex::new(rx));
        let otro = Arc::clone(&candado);
        // Un hilo que muere con el candado tomado lo envenena.
        let _ = std::thread::spawn(move || {
            let _guarda = otro.lock().unwrap();
            panic!("envenenando el candado a proposito");
        })
        .join();
        assert!(candado.is_poisoned());
        tx.send(Ok(NUEVA.to_string())).unwrap();
        m.check.stage = Stage::Fetching(Arc::try_unwrap(candado).ok().unwrap());
        m.pasos(3); // no debe entrar en panico
        assert_eq!(m.avisos_de_version(), 1, "y la respuesta se sigue leyendo");
    }

    const BASE: &str = "https://github.com/VulnerablePlanet/origami-patterns";

    #[test]
    fn se_abre_la_pagina_de_una_release_del_repositorio() {
        for ok in [
            "https://github.com/VulnerablePlanet/origami-patterns/releases/tag/v0.2.0",
            "https://github.com/VulnerablePlanet/origami-patterns/releases/tag/v0.2.0-rc.1+b5",
            "https://github.com/VulnerablePlanet/origami-patterns/releases/tag/0.10.3",
        ] {
            assert!(is_allowed_release_url(ok), "{ok}");
        }
        assert!(is_allowed_release_url(&format!("{BASE}/releases/tag/v0.2.0")));
    }

    #[test]
    fn no_se_abre_un_host_disfrazado_ni_otro_esquema_puerto_o_subdominio() {
        for mal in [
            "https://github.com.evil.example/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "https://github.com@evil.example/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "https://x@github.com/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "https://github.com:444/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "https://github.com:443/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "https://github.com./VulnerablePlanet/origami-patterns/releases/tag/v1",
            "https://github.com\\@evil.example/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "http://github.com/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "HTTPS://github.com/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "https://gist.github.com/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "https://api.github.com/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "https://www.github.com/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "https://objects.githubusercontent.com/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "https://evilgithub.com/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "https://evil.example/github.com/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "https://evil.example?u=https://github.com/VulnerablePlanet/origami-patterns/releases/tag/v1",
        ] {
            assert!(!is_allowed_release_url(mal), "{mal:?}");
        }
    }

    #[test]
    fn no_se_abre_otro_repositorio_ni_un_prefijo_parecido() {
        for mal in [
            "https://github.com/otro/repo/releases/tag/v0.2.0",
            "https://github.com/VulnerablePlanet/otro/releases/tag/v0.2.0",
            "https://github.com/vulnerableplanet/origami-patterns/releases/tag/v0.2.0",
            "https://github.com/VulnerablePlanet/origami-patterns-fork/releases/tag/v0.2.0",
            "https://github.com/VulnerablePlanet/origami-patterns-fork/releases",
            "https://github.com/VulnerablePlanet/origami-patternsX/releases/tag/v0.2.0",
            "https://github.com/VulnerablePlanet",
            "https://github.com/VulnerablePlanet/origami-patterns",
            "https://github.com/VulnerablePlanet/origami-patterns/",
            "https://github.com/VulnerablePlanet/origami-patterns/releases",
            "https://github.com/VulnerablePlanet/origami-patterns/releases/tag",
            "https://github.com/VulnerablePlanet/origami-patterns/releases/tag/",
            "https://github.com/VulnerablePlanet/origami-patterns/issues/1",
            "https://github.com/login/oauth/authorize",
            "https://github.com",
        ] {
            assert!(!is_allowed_release_url(mal), "{mal:?}");
        }
    }

    #[test]
    fn no_se_abre_una_etiqueta_con_caracteres_fuera_de_la_lista_ni_con_rutas_relativas() {
        for tag in [
            "..",
            ".",
            "v0.2.0/..",
            "../../../login",
            "v1/../../x",
            "%2e%2e",
            "%2E",
            "v0.2.0%2f..",
            "v0.2.0?x=1",
            "v0.2.0#x",
            "v0.2.0/",
            "v 1",
            "v0.2.0\n",
            "v0.2.0\t",
            "a/b",
            "v0.2.0@x",
            "v0.2.0:x",
            "v\u{f1}",
            "v0.2.0\\",
            "v0..2",
        ] {
            let url = format!("{BASE}/releases/tag/{tag}");
            assert!(!is_allowed_release_url(&url), "{url:?}");
        }
        for mal in ["https://", "", "x", "javascript:alert(1)", "file:///C:/Windows/notepad.exe"] {
            assert!(!is_allowed_release_url(mal), "{mal:?}");
        }
    }

    #[test]
    fn abrir_una_pagina_no_permitida_es_un_error_y_no_abre_nada() {
        for mal in [
            "https://github.com.evil.example/VulnerablePlanet/origami-patterns/releases/tag/v1",
            "https://github.com/otro/repo/releases/tag/v1",
            "https://gitlab.com/recyclators/origami-patterns/-/releases/v0.2.0",
        ] {
            assert!(open_release_url(mal).is_err(), "{mal}");
        }
    }

    /// Spec «aviso sin accion automatica», escenario «enlace no permitido»: una Release mas nueva
    /// cuyo `html_url` no pasa `is_allowed_release_url` no deja aviso.
    #[test]
    fn una_release_nueva_con_enlace_no_permitido_no_deja_aviso() {
        let casos: [&'static str; 4] = [
            r#"{"tag_name":"v0.2.0","html_url":"https://evil.example/VulnerablePlanet/origami-patterns/releases/tag/v0.2.0"}"#,
            r#"{"tag_name":"v0.2.0","html_url":"https://github.com/otro/repo/releases/tag/v0.2.0"}"#,
            r#"{"tag_name":"v0.2.0","html_url":"https://github.com@evil.example/VulnerablePlanet/origami-patterns/releases/tag/v0.2.0"}"#,
            r#"{"tag_name":"v0.2.0","html_url":"https://x/r"}"#,
        ];
        for cuerpo in casos {
            let mut m = mundo(Ok(cuerpo), None, None);
            m.pasos(5);
            assert_eq!(m.consultas(), 1, "{cuerpo}");
            assert_eq!(m.avisos_de_version(), 0, "{cuerpo}");
            assert!(m.projects.notices().is_empty(), "ni un error visible: {cuerpo}");
        }
    }

    /// Spec «limite de peticiones»: 60/h anonimas. Un 403 o un 429 no es un cuerpo que leer.
    #[test]
    fn el_limite_de_peticiones_de_la_api_es_un_error_sin_cuerpo_que_leer() {
        let limite = r#"{"message":"API rate limit exceeded for 203.0.113.7.","status":"403"}"#;
        for status in [403, 429] {
            assert!(response_body(status, Some(limite)).is_err(), "{status}");
            assert!(response_body(status, None).is_err(), "{status} sin texto");
        }
    }

    /// Y de punta a punta: el 403/429 no deja aviso, ni error visible, ni segunda consulta.
    #[test]
    fn un_limite_de_peticiones_no_avisa_ni_se_reintenta() {
        for status in [403u16, 429] {
            let limite = response_body(status, Some(r#"{"message":"API rate limit exceeded"}"#));
            let cuerpo: &'static str = Box::leak(format!("{limite:?}").into_boxed_str());
            let mut m = mundo(Err(cuerpo), None, None);
            m.pasos(20);
            assert_eq!(m.consultas(), 1, "{status}: una sola peticion, sin reintento");
            assert_eq!(m.avisos_de_version(), 0, "{status}");
            assert!(m.projects.toasts.items().is_empty(), "{status}");
            assert!(m.projects.notices().is_empty(), "{status}: ni un error visible");
        }
    }

    #[test]
    fn el_cuerpo_solo_vale_con_2xx_y_texto() {
        assert_eq!(response_body(200, Some("{}")), Ok("{}".to_string()));
        assert_eq!(response_body(204, Some("")), Ok(String::new()));
        assert!(response_body(404, Some("{\"message\":\"404 Not found\"}")).is_err());
        assert!(response_body(500, None).is_err());
        assert!(response_body(200, None).is_err(), "sin texto UTF-8 no hay nada que leer");
    }
}
