//! El aviso de actualizacion en marcha (change `instalador-escritorio`, lote 7; feed y transporte
//! de `actualizacion-automatica`, lote 1). Solo escritorio.
//!
//! UNA consulta por arranque al feed de versiones (`UPDATE_FEED_URL`, un manifiesto en GitHub
//! Pages), en un hilo, y un aviso con enlace. NUNCA descarga ni instala nada por si sola: el
//! `url` del paquete que trae el manifiesto no se pide sin una accion explicita del usuario
//! («Actualizar ahora», que lleva `install`).
//!
//! - Con `check_updates = false` o `ORIGAMI_NO_UPDATE_CHECK` no se hace ninguna peticion.
//! - Cualquier fallo (red, HTTP, redireccion, tope, JSON) es silencio: un `debug!` y nada mas.
//!   Nunca un aviso de error, nunca un panico, nunca un bloqueo del fotograma (el hilo avisa por
//!   un canal).
//! - La logica (`update_check_step`) recibe las costuras por inyeccion (`FetchFn`, `OpenFn`),
//!   de modo que los tests no tocan la red ni abren el navegador.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bevy::log::debug;
use bevy::prelude::*;
use project_store::settings::load_settings;
use project_store::StdVfs;

use super::endpoints::{
    is_allowed_notice_url, TransportRule, FEED_MAX_BYTES, FEED_TIMEOUT, PACKAGE_BODY_TIMEOUT,
};
use super::feed::{parse_manifest, platform_key};
use super::handoff::UpdateHandoff;
use super::install::{
    package_downloader, DownloadFn, InstallSetup, InstallTools, Installer, Offered,
};
use super::install_kind::{appimage_target, install_kind, InstallFacts, InstallKind};
use super::keys::{production_endpoints, select_endpoints, UpdateEndpoints};
use super::policy::{decide, should_check, Notice, OPT_OUT_ENV};
use super::transport::{fetch, ureq_http, FetchSpec, HttpFn};
use super::version::Version;
use crate::folder_settings::driver::open_in_explorer;
use crate::folder_settings::{update_settings, FolderSettingsRes};
use crate::project_session::{project_leave_driver, ExitForUpdate, ProjectSessionRes};
use crate::projects_ui::{Level, ProjectsScreenRes};
use crate::toasts::UpdateRequest;

/// Lo que devuelve una consulta: el cuerpo, o por que no hay (`Err` ya es silencio).
pub type FetchOutcome = Result<String, String>;
/// Lanza la consulta de `url` en un hilo y devuelve el canal por el que llegara el cuerpo.
pub type FetchFn = Box<dyn Fn(&str) -> Receiver<FetchOutcome> + Send + Sync>;
/// Construye un transporte con esa regla y ese tiempo para recibir el cuerpo.
pub type MakeHttp<'a> = dyn Fn(TransportRule, Option<Duration>) -> Arc<HttpFn<'static>> + 'a;
/// Abre `url` en el navegador del sistema.
pub type OpenFn = Box<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// La consulta real: el transporte propio (`transport::fetch`, saltos a mano, tope de tamano y
/// de tiempo) en su propio hilo, sobre la `HttpFn` dada. La URL inicial solo se comprueba contra
/// el host del feed con la regla de produccion.
pub fn feed_fetcher(http: Arc<HttpFn<'static>>, rule: TransportRule) -> FetchFn {
    Box::new(move |url: &str| {
        let (tx, rx) = mpsc::channel();
        let (http, url) = (Arc::clone(&http), url.to_string());
        let spawned =
            std::thread::Builder::new().name("update-feed".to_string()).spawn(move || {
                let spec = FetchSpec {
                    url: &url,
                    rule,
                    limit: FEED_MAX_BYTES,
                    total_timeout: Some(FEED_TIMEOUT),
                    check_initial_host: rule == TransportRule::Https,
                };
                let outcome = fetch(&spec, &*http, &mut |_, _| {}, &AtomicBool::new(false))
                    .map_err(|e| format!("{e:?}"))
                    .and_then(|bytes| {
                        String::from_utf8(bytes)
                            .map_err(|_| "el manifiesto no es UTF-8".to_string())
                    });
                // El receptor puede haber desaparecido (la app se cierra): no es un error.
                let _ = tx.send(outcome);
            });
        if let Err(why) = spawned {
            // `tx` se suelta con el cierre fallido: el receptor ve `Disconnected` (silencio).
            debug!("no se pudo lanzar el hilo de la consulta de versiones: {why}");
        }
        rx
    })
}

/// Abre la pagina de una version. SOLO la que pasa `is_allowed_notice_url`: el enlace viene de la
/// red. La version se lee de la propia etiqueta del enlace; que sea la del aviso ya lo garantizo
/// `decide` al ofrecerlo, aqui se vuelve a exigir la FORMA (host, segmentos, sin puerto...).
pub fn open_notice_url(url: &str) -> Result<(), String> {
    let version = url.rsplit_once("/releases/tag/v").map_or("", |(_, version)| version);
    if !is_allowed_notice_url(url, version) {
        return Err(format!("no se abre un enlace que no es la pagina de una version: {url}"));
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
    /// Como esta instalada la app: de ello depende que se ofrezca «Actualizar ahora».
    install_kind: InstallKind,
    /// A donde se consulta, con que claves se verifica y con que regla de transporte. En
    /// produccion son los fijos; una build de depuracion puede cambiarlos por entorno.
    endpoints: UpdateEndpoints,
    /// «Actualizar ahora»: de la peticion del usuario a la despedida.
    installer: Installer,
}

impl UpdateCheckRes {
    pub fn new(
        local: Version,
        opt_out: Option<String>,
        fetch: FetchFn,
        download: Arc<DownloadFn>,
        open: OpenFn,
        setup: InstallSetup,
    ) -> Self {
        let tools = InstallTools {
            download,
            other_instances: setup.other_instances,
            temp_root: setup.temp_root,
            appimage: appimage_target(&setup.facts),
        };
        UpdateCheckRes {
            stage: Stage::Waiting,
            local,
            opt_out,
            dismissed: None,
            fetch,
            open,
            install_kind: install_kind(&setup.facts),
            endpoints: production_endpoints(),
            installer: Installer::new(tools, setup.handoff),
        }
    }

    /// El real: version del paquete, entorno del proceso, transporte `ureq` y el navegador.
    pub fn system(local: Version, setup: InstallSetup) -> Self {
        UpdateCheckRes::with_env(
            local,
            &|name| std::env::var(name).ok(),
            &|rule, body_timeout| Arc::new(ureq_http(rule, body_timeout)),
            Box::new(open_notice_url),
            setup,
        )
    }

    /// Como `system`, con el entorno, el transporte y el navegador inyectados. Los destinos salen
    /// de `select_endpoints`: produccion, salvo en una build de depuracion con las dos variables
    /// de prueba. Los dos transportes (la consulta y el paquete, que tiene su propio tiempo para el
    /// cuerpo) se construyen con la regla que toque: `http` a loopback solo en ese modo.
    pub fn with_env(
        local: Version,
        get_env: &dyn Fn(&str) -> Option<String>,
        make_http: &MakeHttp<'_>,
        open: OpenFn,
        setup: InstallSetup,
    ) -> Self {
        let endpoints = select_endpoints(get_env);
        let rule = endpoints.rule;
        let fetch = feed_fetcher(make_http(rule, None), rule);
        let download = package_downloader(make_http(rule, Some(PACKAGE_BODY_TIMEOUT)), rule);
        let opt_out = get_env(OPT_OUT_ENV);
        let mut check = UpdateCheckRes::new(local, opt_out, fetch, download, open, setup);
        check.endpoints = endpoints;
        check
    }

    /// Las claves con las que se verifica un paquete (las dos embebidas, o la de prueba).
    pub fn keys(&self) -> &[minisign_verify::PublicKey] {
        &self.endpoints.keys
    }

    /// El tipo de instalacion con el que decide el aviso.
    pub fn install_kind(&self) -> InstallKind {
        self.install_kind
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
            let parsed = parse_manifest(&body, platform_key(), check.endpoints.rule);
            if let Err(why) = &parsed {
                debug!("manifiesto de versiones descartado: {why:?}");
            }
            // Si el usuario apago los avisos mientras se consultaba, no se avisa.
            if !panel.check_updates() {
                return;
            }
            let found = parsed.as_ref().ok().map(|m| (m.version, m.platform.clone()));
            let Notice::NewVersion(offer) =
                decide(check.local, parsed, check.dismissed.as_deref(), check.install_kind)
            else {
                return;
            };
            let text = notice_text(&offer.tag, check.install_kind);
            // Lo que hara falta si el usuario pulsa «Actualizar ahora». Nada se pide hasta entonces.
            if let (true, Some((version, Some(package)))) = (offer.install, found) {
                check.installer.offer(Offered {
                    tag: offer.tag.clone(),
                    text: text.clone(),
                    page: offer.page.clone(),
                    version,
                    package,
                });
            }
            projects.toasts.push_update(text, offer.tag, offer.page, offer.install);
        }
    }
}

/// El texto del aviso. En un `.deb` manda el gestor de paquetes: la aplicacion no se toca a si misma.
fn notice_text(tag: &str, kind: InstallKind) -> String {
    let text = format!("Hay una versión nueva: {tag}.");
    match kind {
        InstallKind::Deb => {
            format!("{text} Descarga el .deb e instálalo con tu gestor de paquetes.")
        }
        InstallKind::Nsis | InstallKind::AppImage | InstallKind::Unmanaged => text,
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
    check.stage = Stage::Fetching(Mutex::new((check.fetch)(&check.endpoints.feed_url)));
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
            Ok(_) if !value => {
                projects.toasts.remove_updates();
                check.installer.discard();
            }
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
            UpdateRequest::Install(tag) => {
                let keys = &check.endpoints.keys;
                check.installer.begin(&tag, check.local, keys, &mut projects.toasts);
            }
            UpdateRequest::Cancel(tag) => check.installer.cancel(&tag, &mut projects.toasts),
            UpdateRequest::Dismiss(tag) => {
                check.installer.discard();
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

/// El sistema de Bevy: un paso por fotograma. Las peticiones del usuario van ANTES de mirar el hilo de
/// la actualizacion: un «Cancelar» gana a un resultado que llega en el mismo fotograma.
pub fn update_check_system(
    mut check: ResMut<UpdateCheckRes>,
    mut panel: Option<ResMut<FolderSettingsRes>>,
    mut projects: Option<ResMut<ProjectsScreenRes>>,
    mut session: Option<ResMut<ProjectSessionRes>>,
    mut exit: MessageWriter<AppExit>,
    mut for_update: MessageWriter<ExitForUpdate>,
) {
    // Los botones del aviso se atienden AQUI (y no solo en `projects_actions`, que no corre en el editor
    // ni tiene un orden fijado con este sistema).
    if let Some(projects) = projects.as_deref_mut() {
        projects.apply_update_intents();
    }
    update_check_step(&mut check, panel.as_deref_mut(), projects.as_deref_mut());
    if !check.installer.is_active() {
        return;
    }
    let Some(projects) = projects.as_deref_mut() else { return };
    // Con un proyecto abierto, quien cierra y lo anuncia es su despedida (`project_leave_driver`).
    if check.installer.step(&mut projects.toasts, session.as_deref_mut()) {
        for_update.write(ExitForUpdate);
        exit.write(AppExit::Success);
    }
}

/// La despedida para actualizar TERMINO (todo guardado y suelto): se compromete el plan, y `main` lo
/// aplicara cuando la aplicacion ya no exista. Corre en `Last`, en el mismo fotograma del anuncio. Sin
/// plan preparado, `commit` no hace nada.
pub fn commit_update(mut announced: MessageReader<ExitForUpdate>, check: Res<UpdateCheckRes>) {
    if announced.read().count() > 0 {
        check.installer.handoff().commit();
    }
}

/// Cablea los sistemas (aparte del plugin para probarlos con un `UpdateCheckRes` de mentira).
pub fn add_update_systems(app: &mut App) {
    app.add_message::<ExitForUpdate>()
        // Antes de la despedida: si el usuario eligio «Seguir editando», el plan sale del relevo antes
        // de que nada mas pueda terminar en este fotograma.
        .add_systems(Update, update_check_system.before(project_leave_driver))
        .add_systems(Last, commit_update);
}

/// Registra el aviso de actualizacion. Solo escritorio (el modulo no compila a wasm32).
pub struct UpdateCheckPlugin {
    facts: InstallFacts,
    handoff: UpdateHandoff,
}

impl UpdateCheckPlugin {
    /// `facts`: como esta instalada la aplicacion. `handoff`: el relevo que `main` mirara despues de
    /// que `app.run()` vuelva.
    pub fn new(facts: InstallFacts, handoff: UpdateHandoff) -> Self {
        UpdateCheckPlugin { facts, handoff }
    }
}

impl Plugin for UpdateCheckPlugin {
    fn build(&self, app: &mut App) {
        // Una version del paquete que no es X.Y.Z (no pasa en un build normal): sin aviso.
        let Some(local) = Version::parse(env!("CARGO_PKG_VERSION")) else {
            return;
        };
        let setup = InstallSetup::system(self.facts.clone(), self.handoff.clone());
        app.insert_resource(UpdateCheckRes::system(local, setup));
        add_update_systems(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder_settings::{FolderEnv, FolderSettingsRes};
    use crate::projects_ui::{Level, ProjectsScreenRes};
    use crate::toasts::ToastAction;
    use crate::update_check::endpoints::UPDATE_FEED_URL;
    use crate::update_check::feed::platform_key;
    use crate::update_check::transport::Resp;
    use project_store::settings::AppSettings;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};

    const PAGE: &str = "https://github.com/o/r/releases/tag/v0.2.0";
    /// Manifiesto minimo de una version nueva, con su pagina.
    const NUEVA: &str =
        r#"{"version":"0.2.0","page":"https://github.com/o/r/releases/tag/v0.2.0"}"#;

    struct Mundo {
        _tmp: tempfile::TempDir,
        config_dir: PathBuf,
        panel: FolderSettingsRes,
        projects: ProjectsScreenRes,
        llamadas: Arc<AtomicUsize>,
        /// Toda URL que se pidio (al fetch de la consulta, o a la red falsa por salto).
        urls: Arc<Mutex<Vec<String>>>,
        abiertas: Arc<Mutex<Vec<String>>>,
        check: UpdateCheckRes,
    }

    /// El entorno de la pantalla, con `fetch` a elegir.
    fn mundo_con(
        fetch: FetchFn,
        urls: Arc<Mutex<Vec<String>>>,
        llamadas: Arc<AtomicUsize>,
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
        let abiertas = Arc::new(Mutex::new(Vec::new()));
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
            urls,
            abiertas,
            check: UpdateCheckRes::new(
                Version::parse("0.1.0").unwrap(),
                entorno.map(str::to_string),
                fetch,
                Arc::new(|_: &str, _: &mut dyn FnMut(u64, Option<u64>), _: &AtomicBool| {
                    panic!("sin un clic no se pide el paquete")
                }),
                open,
                instalacion_suelta(),
            ),
        }
    }

    /// Una ejecucion que no se gestiona (como la de desarrollo).
    fn instalacion_suelta() -> InstallSetup {
        InstallSetup {
            facts: InstallFacts::from_parts(
                crate::update_check::install_kind::Os::Other,
                None,
                None,
                None,
            ),
            other_instances: Arc::new(|| panic!("sin un clic no se pregunta por otras ventanas")),
            temp_root: PathBuf::from("sin-usar"),
            handoff: UpdateHandoff::default(),
        }
    }

    /// `respuesta` es lo que contesta la red (un `Err` es «sin conexion»): el cuerpo YA leido.
    fn mundo(
        respuesta: Result<&'static str, &'static str>,
        entorno: Option<&str>,
        config: Option<&AppSettings>,
    ) -> Mundo {
        let llamadas = Arc::new(AtomicUsize::new(0));
        let urls = Arc::new(Mutex::new(Vec::new()));
        let fetch: FetchFn = {
            let (llamadas, urls) = (llamadas.clone(), urls.clone());
            Box::new(move |url| {
                llamadas.fetch_add(1, Ordering::SeqCst);
                urls.lock().unwrap().push(url.to_string());
                let (tx, rx) = mpsc::channel();
                tx.send(respuesta.map(str::to_string).map_err(str::to_string)).unwrap();
                rx
            })
        };
        mundo_con(fetch, urls, llamadas, entorno, config)
    }

    /// Una respuesta HTTP falsa con el cuerpo ya en memoria (sin leer hasta que se pida).
    fn resp(status: u16, location: Option<&str>, cuerpo: &str) -> Result<Resp, String> {
        Ok(Resp {
            status,
            location: location.map(str::to_string),
            content_length: Some(cuerpo.len() as u64),
            body: Box::new(std::io::Cursor::new(cuerpo.as_bytes().to_vec())),
        })
    }

    /// El flujo REAL de la consulta (hilo + saltos + tope + manifiesto) sobre una red falsa.
    fn mundo_con_red(
        red: impl Fn(&str) -> Result<Resp, String> + Send + Sync + 'static,
        entorno: Option<&str>,
        config: Option<&AppSettings>,
    ) -> Mundo {
        let urls = Arc::new(Mutex::new(Vec::new()));
        let http: Arc<HttpFn<'static>> = {
            let urls = urls.clone();
            Arc::new(move |url: &str, _resto| {
                urls.lock().unwrap().push(url.to_string());
                red(url)
            })
        };
        let fetch = feed_fetcher(http, TransportRule::Https);
        mundo_con(fetch, urls, Arc::new(AtomicUsize::new(0)), entorno, config)
    }

    impl Mundo {
        /// Varios fotogramas del conductor.
        fn pasos(&mut self, n: usize) {
            for _ in 0..n {
                update_check_step(&mut self.check, Some(&mut self.panel), Some(&mut self.projects));
            }
        }
        /// Fotogramas hasta que la consulta (en su hilo) termina.
        fn hasta_terminar(&mut self) {
            for _ in 0..1000 {
                self.pasos(1);
                if matches!(self.check.stage, Stage::Done) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            panic!("la consulta no termino");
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
        fn peticiones(&self) -> Vec<String> {
            self.urls.lock().unwrap().clone()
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

    /// Un manifiesto con el paquete de ESTA plataforma en el formato indicado.
    fn manifiesto_con_paquete(formato: &str) -> String {
        format!(
            r#"{{"version":"0.2.0","page":"{PAGE}","platforms":{{"{}":{{"url":"https://github.com/o/r/releases/download/v0.2.0/paquete","signature":"dGVzdA==","format":"{formato}"}}}}}}"#,
            platform_key()
        )
    }

    #[cfg(debug_assertions)]
    /// Un `Mundo` cuyo conductor se construye con `with_env` sobre una red falsa. Devuelve las
    /// reglas con las que se pidio el transporte (dos: la consulta y el paquete).
    fn mundo_con_entorno(
        env: &[(&str, &str)],
        red: impl Fn(&str) -> Result<Resp, String> + Send + Sync + 'static,
    ) -> (Mundo, Arc<Mutex<Vec<TransportRule>>>) {
        let urls = Arc::new(Mutex::new(Vec::new()));
        let reglas = Arc::new(Mutex::new(Vec::new()));
        let mut m = mundo_con(
            Box::new(|_| mpsc::channel().1),
            urls.clone(),
            Arc::new(AtomicUsize::new(0)),
            None,
            None,
        );
        let entorno: std::collections::HashMap<String, String> =
            env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let red = Arc::new(red);
        let make_http = {
            let (urls, reglas) = (urls.clone(), reglas.clone());
            move |rule: TransportRule, _cuerpo: Option<Duration>| -> Arc<HttpFn<'static>> {
                reglas.lock().unwrap().push(rule);
                let (urls, red) = (urls.clone(), red.clone());
                Arc::new(move |url: &str, _resto| {
                    urls.lock().unwrap().push(url.to_string());
                    red(url)
                })
            }
        };
        m.check = UpdateCheckRes::with_env(
            Version::parse("0.1.0").unwrap(),
            &|name| entorno.get(name).cloned(),
            &make_http,
            Box::new(|_| Ok(())),
            instalacion_suelta(),
        );
        (m, reglas)
    }

    /// Spec auto-update, «modo de depuracion»: en una build de depuracion, con las DOS variables,
    /// la consulta va al feed de prueba, se verifica SOLO con la clave de prueba, y un paquete en
    /// `http://127.0.0.1:...` es utilizable (el E2E 4.11 lo necesita para ofrecer instalar).
    #[cfg(debug_assertions)]
    mod modo_de_depuracion {
        use super::*;
        use crate::update_check::keys::embedded_keys;
        use crate::update_check::keys::prueba::{ENV_FEED, ENV_PUBKEY};

        const FEED_PRUEBA: &str = "http://127.0.0.1:8000/latest.json";
        const PUB_PRUEBA: &str = include_str!("testdata/prueba-principal.pub");

        fn manifiesto_loopback(formato: &str) -> String {
            format!(
                r#"{{"version":"0.2.0","page":"{PAGE}","platforms":{{"{}":{{"url":"http://127.0.0.1:8000/origami-patterns-0.2.0-paquete","signature":"dGVzdA==","format":"{formato}"}}}}}}"#,
                platform_key()
            )
        }

        fn formato_de_aqui() -> (InstallKind, &'static str) {
            if platform_key().starts_with("windows") {
                (InstallKind::Nsis, "nsis")
            } else {
                (InstallKind::AppImage, "appimage")
            }
        }

        #[test]
        fn las_variables_cambian_el_feed_la_clave_y_la_regla() {
            let (mut m, reglas) =
                mundo_con_entorno(&[(ENV_FEED, FEED_PRUEBA), (ENV_PUBKEY, PUB_PRUEBA)], |_| {
                    resp(200, None, NUEVA)
                });
            m.hasta_terminar();
            assert_eq!(m.peticiones(), [FEED_PRUEBA.to_string()]);
            assert_eq!(*reglas.lock().unwrap(), [TransportRule::LoopbackHttp; 2]);
            assert_eq!(m.check.keys(), [minisign_verify::PublicKey::decode(PUB_PRUEBA).unwrap()]);
        }

        #[test]
        fn un_paquete_en_loopback_se_ofrece_para_instalar_solo_con_la_regla_de_depuracion() {
            let (tipo, formato) = formato_de_aqui();
            let cuerpo = manifiesto_loopback(formato);
            let (mut m, _) = mundo_con_entorno(
                &[(ENV_FEED, FEED_PRUEBA), (ENV_PUBKEY, PUB_PRUEBA)],
                move |_| resp(200, None, &cuerpo),
            );
            m.check.install_kind = tipo;
            m.hasta_terminar();
            assert!(
                matches!(
                    m.projects.toasts.items()[0].action,
                    Some(ToastAction::Update { install: true, .. })
                ),
                "{:?}",
                m.projects.toasts.items()[0].action
            );
        }

        #[test]
        fn con_https_el_mismo_paquete_en_loopback_es_solo_un_aviso() {
            // Sin variables: produccion. El manifiesto (que llega del feed fijo) anuncia un
            // paquete en `http://127.0.0.1`: se sigue rechazando, no se ofrece instalar.
            let (tipo, formato) = formato_de_aqui();
            let cuerpo = manifiesto_loopback(formato);
            let (mut m, reglas) = mundo_con_entorno(&[], move |_| resp(200, None, &cuerpo));
            m.check.install_kind = tipo;
            m.hasta_terminar();
            assert_eq!(*reglas.lock().unwrap(), [TransportRule::Https; 2]);
            assert_eq!(m.peticiones(), [UPDATE_FEED_URL.to_string()]);
            assert_eq!(m.check.keys(), embedded_keys());
            assert!(matches!(
                m.projects.toasts.items()[0].action,
                Some(ToastAction::Update { install: false, .. })
            ));
        }

        #[test]
        fn una_sola_variable_deja_produccion() {
            for env in [[(ENV_FEED, FEED_PRUEBA)], [(ENV_PUBKEY, PUB_PRUEBA)]] {
                let (mut m, reglas) = mundo_con_entorno(&env, |_| resp(200, None, NUEVA));
                m.hasta_terminar();
                assert_eq!(m.peticiones(), [UPDATE_FEED_URL.to_string()]);
                assert_eq!(*reglas.lock().unwrap(), [TransportRule::Https; 2]);
                assert_eq!(m.check.keys(), embedded_keys());
            }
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
    fn una_version_nueva_deja_un_aviso_con_la_etiqueta_y_la_pagina() {
        let mut m = mundo(Ok(NUEVA), None, None);
        m.pasos(3);
        let toasts = m.projects.toasts.items();
        assert_eq!(toasts.len(), 1);
        assert!(toasts[0].text.contains("v0.2.0"), "{}", toasts[0].text);
        assert_eq!(
            toasts[0].action,
            Some(ToastAction::Update {
                tag: "v0.2.0".to_string(),
                page: Some(PAGE.to_string()),
                install: false
            })
        );
    }

    /// Spec update-notice, «una sola peticion»: UNA al feed y ninguna a la API de GitHub.
    #[test]
    fn una_sola_peticion_al_feed_y_ninguna_a_la_api() {
        let mut m = mundo(Ok(NUEVA), None, None);
        m.pasos(20);
        assert_eq!(m.peticiones(), [UPDATE_FEED_URL.to_string()]);
        assert!(m.peticiones().iter().all(|u| !u.contains("api.github.com")));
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
        for version in ["0.1.0", "0.0.9"] {
            let cuerpo: &'static str =
                Box::leak(format!(r#"{{"version":"{version}"}}"#).into_boxed_str());
            let mut m = mundo(Ok(cuerpo), None, None);
            m.pasos(5);
            assert_eq!(m.consultas(), 1);
            assert_eq!(m.avisos_de_version(), 0, "{version}");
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
            Ok(r#"{"version":"9.0.0-rc.1","page":"https://x/r"}"#),
            Ok(r#"{"version":"latest"}"#),
            Ok(r#"{"version":7}"#),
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
    fn ver_la_version_abre_la_pagina_https_y_nada_mas() {
        let mut m = mundo(Ok(NUEVA), None, None);
        m.pasos(3);
        let id = m.projects.toasts.items()[0].id;
        let mut c = crate::project_store::StoreClientRes::inline();
        m.projects.apply_intent(crate::projects_ui::Intent::UpdateOpen(id), 0.0, &mut c);
        m.pasos(1);
        assert_eq!(*m.abiertas.lock().unwrap(), [PAGE]);
        assert_eq!(m.en_disco().dismissed_update, None);
    }

    #[test]
    fn solo_se_abren_enlaces_de_una_pagina_de_version() {
        for url in [
            "http://x/r",
            "file:///C:/Windows/notepad.exe",
            "javascript:alert(1)",
            "",
            "https://github.com.evil.example/o/r/releases/tag/v0.2.0",
            "https://github.com/o/r/issues/1",
            "https://vulnerableplanet.github.io/updates/origami-patterns/latest.json",
        ] {
            assert!(open_notice_url(url).is_err(), "{url}");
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

    /// Spec «aviso sin accion automatica», «enlace no permitido»: el aviso SE MUESTRA, pero sin
    /// «Ver la version» (`page: None`).
    #[test]
    fn un_page_que_no_pasa_la_regla_deja_el_aviso_sin_ver_la_version() {
        let casos: [&'static str; 5] = [
            r#"{"version":"0.2.0","page":"https://evil.example/o/r/releases/tag/v0.2.0"}"#,
            r#"{"version":"0.2.0","page":"https://github.com/o/r/releases/tag/v0.1.0"}"#,
            r#"{"version":"0.2.0","page":"https://github.com@evil.example/o/r/releases/tag/v0.2.0"}"#,
            r#"{"version":"0.2.0","page":"https://x/r"}"#,
            r#"{"version":"0.2.0"}"#,
        ];
        for cuerpo in casos {
            let mut m = mundo(Ok(cuerpo), None, None);
            m.pasos(5);
            assert_eq!(m.consultas(), 1, "{cuerpo}");
            assert_eq!(
                m.projects.toasts.items()[0].action,
                Some(ToastAction::Update { tag: "v0.2.0".to_string(), page: None, install: false }),
                "{cuerpo}"
            );
            assert!(m.projects.notices().is_empty(), "ni un error visible: {cuerpo}");
        }
    }

    // --- El flujo REAL de la consulta sobre una red falsa ----------------------------------

    #[test]
    fn la_consulta_real_lee_el_feed_una_vez_y_avisa_sin_pedir_el_paquete() {
        let manifiesto = manifiesto_con_paquete("nsis");
        let mut m = mundo_con_red(move |_| resp(200, None, &manifiesto), None, None);
        m.hasta_terminar();
        m.pasos(20); // pasa el tiempo sin que el usuario pulse nada
        assert_eq!(m.peticiones(), [UPDATE_FEED_URL.to_string()], "ni el paquete ni la API");
        assert_eq!(m.avisos_de_version(), 1);
        // Y no se escribio ningun archivo de actualizacion junto a la configuracion.
        assert!(!m.config_dir.join("origami-patterns-update").exists());
    }

    #[test]
    fn la_consulta_real_sigue_un_301_a_otro_https_y_avisa() {
        let mut m = mundo_con_red(
            |url| {
                if url == UPDATE_FEED_URL {
                    resp(301, Some("https://dominio-propio.example/updates/latest.json"), "")
                } else {
                    resp(200, None, NUEVA)
                }
            },
            None,
            None,
        );
        m.hasta_terminar();
        assert_eq!(m.peticiones().len(), 2);
        assert_eq!(m.avisos_de_version(), 1);
    }

    /// Spec «silencio»: 404 y 429 de Pages, JSON roto, salto a http, cadena infinita, cuerpo
    /// excesivo y falta de red: ni aviso, ni error visible, ni reintento.
    #[test]
    fn los_fallos_de_la_consulta_real_son_silencio_y_sin_reintento() {
        type Red = Box<dyn Fn(&str) -> Result<Resp, String> + Send + Sync>;
        let grande = "x".repeat(70 * 1024);
        let casos: Vec<(&str, Red)> = vec![
            ("404", Box::new(|_| resp(404, None, r#"{"message":"Not Found"}"#))),
            ("429", Box::new(|_| resp(429, None, "slow down"))),
            ("json roto", Box::new(|_| resp(200, None, "{"))),
            ("salto a http", Box::new(|_| resp(302, Some("http://defunkt.io/"), ""))),
            ("salto con credenciales", Box::new(|_| resp(302, Some("https://u@h.example/x"), ""))),
            ("salto con puerto", Box::new(|_| resp(302, Some("https://h.example:8443/x"), ""))),
            ("cadena infinita", Box::new(|_| resp(302, Some(UPDATE_FEED_URL), ""))),
            ("cuerpo excesivo", Box::new(move |_| resp(200, None, &grande))),
            ("sin red", Box::new(|_| Err("sin conexion".to_string()))),
        ];
        for (nombre, red) in casos {
            let mut m = mundo_con_red(red, None, None);
            m.hasta_terminar();
            let primeras = m.peticiones().len();
            m.pasos(20);
            assert_eq!(m.peticiones().len(), primeras, "{nombre}: sin reintento");
            assert_eq!(m.avisos_de_version(), 0, "{nombre}");
            assert!(m.projects.toasts.items().is_empty(), "{nombre}");
            assert!(m.projects.notices().is_empty(), "{nombre}: ni un error visible");
        }
    }

    #[test]
    fn un_limite_de_peticiones_no_avisa_ni_se_reintenta() {
        for status in [403u16, 429] {
            let mut m =
                mundo_con_red(move |_| resp(status, None, "API rate limit exceeded"), None, None);
            m.hasta_terminar();
            m.pasos(20);
            assert_eq!(m.peticiones().len(), 1, "{status}: una sola peticion, sin reintento");
            assert_eq!(m.avisos_de_version(), 0, "{status}");
            assert!(m.projects.notices().is_empty(), "{status}: ni un error visible");
        }
    }

    #[test]
    fn con_el_ajuste_apagado_la_consulta_real_no_toca_la_red() {
        let apagado = AppSettings { check_updates: false, ..Default::default() };
        let mut m = mundo_con_red(|_| resp(200, None, NUEVA), None, Some(&apagado));
        m.pasos(20);
        assert!(m.peticiones().is_empty());
        let mut m = mundo_con_red(|_| resp(200, None, NUEVA), Some("1"), None);
        m.pasos(20);
        assert!(m.peticiones().is_empty());
    }

    // --- El formato del paquete tiene que encajar con la instalacion (el resto, en `tests_instalar`)

    #[test]
    fn con_una_instalacion_que_lo_admite_el_aviso_ofrece_actualizar_ahora() {
        let casos = [(InstallKind::Nsis, "nsis"), (InstallKind::AppImage, "appimage")];
        for (tipo, formato) in casos {
            let cuerpo: &'static str = Box::leak(manifiesto_con_paquete(formato).into_boxed_str());
            let mut m = mundo(Ok(cuerpo), None, None);
            m.check.install_kind = tipo;
            m.pasos(3);
            assert!(
                matches!(
                    m.projects.toasts.items()[0].action,
                    Some(ToastAction::Update { install: true, .. })
                ),
                "{tipo:?}"
            );
        }
        // Formato incoherente con la instalacion: solo aviso.
        let cuerpo: &'static str = Box::leak(manifiesto_con_paquete("appimage").into_boxed_str());
        let mut m = mundo(Ok(cuerpo), None, None);
        m.check.install_kind = InstallKind::Nsis;
        m.pasos(3);
        assert!(matches!(
            m.projects.toasts.items()[0].action,
            Some(ToastAction::Update { install: false, .. })
        ));
    }
}

#[cfg(test)]
mod tests_instalar;
