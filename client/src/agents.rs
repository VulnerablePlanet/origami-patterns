//! AGENTES externos (ADR-0017): encender, apagar y recordar el servidor MCP del editor.
//!
//! Solo escritorio: un navegador no puede escuchar en un puerto. Está APAGADO hasta que el
//! usuario lo enciende en «Agentes», y el token se crea en ese momento.
//!
//! - [`bridge`]: atiende las peticiones en el hilo de la ventana.
//! - [`window`]: la ventana «Agentes», con las órdenes de conexión listas para copiar.

pub mod bridge;
pub mod window;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use bevy::prelude::*;
use bevy::winit::{EventLoopProxyWrapper, WinitUserEvent};
use bevy_egui::EguiPrimaryContextPass;
use mcp_server::{Config, Jobs, McpServer};

use crate::app_screen::ScreenSet;

/// Puerto por defecto: fijo, para que la configuración de cada agente siga valiendo al reiniciar.
pub const DEFAULT_PORT: u16 = 47_821;
const FILE: &str = "agents.json";

/// Lo que se recuerda entre arranques, en `agents.json` junto a `config.json`.
#[derive(Clone, PartialEq, Eq)]
pub struct AgentSettings {
    pub enabled: bool,
    pub port: u16,
    /// Vacío hasta el primer encendido.
    pub token: String,
}

/// A mano para que el token no acabe en el registro por un `{:?}`.
impl std::fmt::Debug for AgentSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AgentSettings {{ enabled: {}, port: {} }}", self.enabled, self.port)
    }
}

impl Default for AgentSettings {
    fn default() -> Self {
        AgentSettings { enabled: false, port: DEFAULT_PORT, token: String::new() }
    }
}

impl AgentSettings {
    /// Un archivo ausente o ilegible da los valores por defecto: apagado.
    fn load(path: &Path) -> Self {
        let read = || {
            let v: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
            Some(AgentSettings {
                enabled: v["enabled"].as_bool()?,
                port: u16::try_from(v["port"].as_u64()?).ok()?,
                token: v["token"].as_str()?.to_string(),
            })
        };
        read().unwrap_or_default()
    }

    fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::json!({
            "enabled": self.enabled, "port": self.port, "token": self.token,
        });
        let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
        write_private(&tmp, json.to_string().as_bytes())?;
        std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }
}

/// Solo lo lee su dueño: en Unix con permisos `0600` desde que nace; en Windows la carpeta de
/// configuración del usuario ya excluye a las demás cuentas.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(bytes)
}

struct Running {
    server: McpServer,
    /// `Receiver` no es `Sync` y un recurso de Bevy debe serlo.
    jobs: Mutex<Jobs>,
}

/// El servidor y sus ajustes.
#[derive(Resource, Default)]
pub struct AgentsRes {
    settings: AgentSettings,
    /// `None` = el sistema no dice dónde guardar: funciona, pero no se recuerda.
    path: Option<PathBuf>,
    running: Option<Running>,
    problem: Option<String>,
}

impl AgentsRes {
    pub fn load(config_dir: Option<PathBuf>) -> Self {
        let path = config_dir.map(|d| d.join(FILE));
        let settings = path.as_deref().map(AgentSettings::load).unwrap_or_default();
        AgentsRes { settings, path, ..default() }
    }

    pub fn settings(&self) -> &AgentSettings {
        &self.settings
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Por qué no está en marcha, si se quiso encender y no se pudo.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn url(&self) -> Option<String> {
        self.running.as_ref().map(|r| r.server.url())
    }

    /// Cambia los ajustes, los guarda y deja el servidor como digan.
    fn apply(&mut self, settings: AgentSettings, wake: impl Fn() + Send + Sync + 'static) {
        self.settings = settings;
        if self.settings.enabled && self.settings.token.is_empty() {
            self.settings.token = new_token();
        }
        self.restart(wake);
        if let Some(Err(why)) = self.path.as_deref().map(|p| self.settings.save(p)) {
            warn!("no se pudieron guardar los ajustes de los agentes: {why}");
            self.problem = Some(format!("Los ajustes no se han podido guardar: {why}"));
        }
    }

    fn restart(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        // Primero se suelta el anterior: libera el puerto.
        self.running = None;
        self.problem = None;
        if !self.settings.enabled {
            return;
        }
        let config = Config::new(self.settings.port, self.settings.token.clone());
        match McpServer::start(config, wake) {
            Ok((server, jobs)) => {
                info!("servidor de agentes en marcha en {}", server.url());
                self.running = Some(Running { server, jobs: Mutex::new(jobs) });
            }
            Err(why) => {
                warn!("servidor de agentes: {why}");
                self.problem = Some(why.to_string());
            }
        }
    }
}

/// 122 bits de azar del sistema.
fn new_token() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

/// Despierta el bucle de la ventana: con el foco en la terminal del agente, dormita.
fn waker(proxy: Option<&EventLoopProxyWrapper>) -> impl Fn() + Send + Sync + 'static {
    let proxy = proxy.map(|p| (**p).clone());
    move || {
        if let Some(proxy) = &proxy {
            // Falla solo si el bucle ya terminó: no queda nadie a quien despertar.
            let _ = proxy.send_event(WinitUserEvent::WakeUp);
        }
    }
}

/// Al arrancar, si el usuario lo dejó encendido.
fn start_if_enabled(mut agents: ResMut<AgentsRes>, proxy: Option<Res<EventLoopProxyWrapper>>) {
    agents.restart(waker(proxy.as_deref()));
}

pub struct AgentsPlugin {
    config_dir: Option<PathBuf>,
}

impl AgentsPlugin {
    pub fn from_system() -> Self {
        let dirs = crate::project_store::startup::platform_dirs();
        AgentsPlugin { config_dir: project_store::root::config_dir_for_settings(&dirs) }
    }

    pub fn with_config_dir(config_dir: Option<PathBuf>) -> Self {
        AgentsPlugin { config_dir }
    }
}

impl Plugin for AgentsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(AgentsRes::load(self.config_dir.clone()))
            .init_resource::<bridge::SimulationRequestRes>()
            .init_resource::<crate::ui::AgentsWindowRes>()
            .add_systems(Startup, start_if_enabled)
            // En CUALQUIER pantalla: en la lista de proyectos se contesta que no hay ninguno
            // abierto en vez de dejar esperando. Antes del editor, para que lo que pida un agente
            // y lo que haga el usuario en el mismo fotograma vayan en un orden fijo.
            .add_systems(
                Update,
                bridge::serve_agents
                    .after(crate::project_store::poll_store_replies)
                    .before(ScreenSet::Editor),
            )
            .add_systems(
                EguiPrimaryContextPass,
                window::agents_window
                    .after(crate::ui::workspace_ui)
                    .before(crate::ui::publish_hover)
                    .in_set(ScreenSet::Editor),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("origami-agentes-{name}-{}", new_token()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// GARANTIZA que nadie abre un puerto sin pedirlo, y que un archivo roto no lo enciende.
    #[test]
    fn apagado_por_defecto_y_con_un_archivo_roto() {
        let dir = folder("defecto");
        for contents in [None, Some("{ roto"), Some(r#"{"enabled":true}"#)] {
            if let Some(c) = contents {
                std::fs::write(dir.join(FILE), c).unwrap();
            }
            let agents = AgentsRes::load(Some(dir.clone()));
            assert_eq!(agents.settings(), &AgentSettings::default(), "{contents:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// GARANTIZA que encender crea un token, se recuerda, y que apagar lo CONSERVA (las
    /// configuraciones de los agentes siguen valiendo) y cierra el puerto.
    #[test]
    fn encender_se_recuerda_y_apagar_conserva_el_token() {
        let dir = folder("ciclo");
        let mut agents = AgentsRes::load(Some(dir.clone()));
        let on = AgentSettings { enabled: true, port: 0, token: String::new() };
        agents.apply(on, || {});
        assert!(agents.is_running(), "{:?}", agents.problem());
        let token = agents.settings().token.clone();
        assert_eq!(token.len(), 32);
        assert_eq!(AgentsRes::load(Some(dir.clone())).settings(), agents.settings());

        agents.apply(AgentSettings { enabled: false, ..agents.settings().clone() }, || {});
        assert!(!agents.is_running() && agents.url().is_none());
        assert_eq!(AgentsRes::load(Some(dir.clone())).settings().token, token);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// GARANTIZA que el puerto ocupado (otra ventana del editor) se explica en vez de fallar mudo.
    #[test]
    fn un_puerto_ocupado_deja_el_motivo() {
        let taken = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        let mut agents = AgentsRes::default();
        agents.apply(AgentSettings { enabled: true, port, token: String::new() }, || {});
        assert!(!agents.is_running());
        assert!(agents.problem().unwrap().contains(&port.to_string()));
    }

    /// GARANTIZA que el token no llega al registro por un `{:?}`.
    #[test]
    fn el_token_no_sale_en_debug() {
        let s = AgentSettings { token: "secreto".into(), ..default() };
        assert!(!format!("{s:?}").contains("secreto"));
    }
}
