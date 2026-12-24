//! Arranque, parada y puerta de entrada (token) del servidor.

use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use axum::extract::{Request as HttpRequest, State};
use axum::http::{header::AUTHORIZATION, StatusCode};
use axum::middleware::{from_fn_with_state, Next};
use axum::response::{IntoResponse, Response};
use axum::Router;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use tokio::sync::oneshot;

use crate::bridge::{Bridge, Jobs};
use crate::tools::Tools;

/// La ruta del servidor MCP.
pub const PATH: &str = "/mcp";

/// Por debajo de esto el token se adivina.
const MIN_TOKEN: usize = 16;

pub struct Config {
    /// Puerto en `127.0.0.1`; `0` = uno libre cualquiera.
    pub port: u16,
    /// El secreto que cada petición debe traer en `Authorization: Bearer …`.
    pub token: String,
    /// Cuánto se espera a que la ventana atienda una petición.
    pub app_timeout: Duration,
    /// Cuánto puede durar un cálculo. Menor que el plazo por defecto de los clientes (60 s en
    /// Codex): mejor nuestro error, que explica qué pasó, que el suyo.
    pub compute_timeout: Duration,
}

impl Config {
    pub fn new(port: u16, token: impl Into<String>) -> Self {
        Config {
            port,
            token: token.into(),
            app_timeout: Duration::from_secs(5),
            compute_timeout: Duration::from_secs(45),
        }
    }
}

#[derive(Debug)]
pub enum StartError {
    /// Otro programa (u otra ventana del editor) usa el puerto.
    PortInUse(u16),
    WeakToken,
    Io(std::io::Error),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::PortInUse(port) => write!(
                f,
                "el puerto {port} está ocupado, quizá por otra ventana de Origami Patterns"
            ),
            StartError::WeakToken => write!(f, "el token es demasiado corto"),
            StartError::Io(e) => write!(f, "no se pudo abrir el servidor: {e}"),
        }
    }
}

impl std::error::Error for StartError {}

/// El servidor en marcha. Al soltarlo se cierra y libera el puerto.
pub struct McpServer {
    addr: SocketAddr,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl McpServer {
    /// Abre el puerto y arranca en su propio hilo. `wake` despierta a la ventana cuando hay algo
    /// en la cola: con el foco en la terminal del agente, la ventana dormita.
    pub fn start(
        config: Config,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<(McpServer, Jobs), StartError> {
        if config.token.len() < MIN_TOKEN {
            return Err(StartError::WeakToken);
        }
        // Solo la interfaz local, siempre: no hay opción para escuchar en la red.
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, config.port)).map_err(|e| match e.kind() {
                std::io::ErrorKind::AddrInUse => StartError::PortInUse(config.port),
                _ => StartError::Io(e),
            })?;
        listener.set_nonblocking(true).map_err(StartError::Io)?;
        let addr = listener.local_addr().map_err(StartError::Io)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("mcp-server")
            .enable_all()
            .build()
            .map_err(StartError::Io)?;
        let (bridge, jobs) = Bridge::new(Box::new(wake), config.app_timeout);
        let app = router(Tools::new(bridge, config.compute_timeout), config.token);
        let (stop, stopped) = oneshot::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("mcp-server".to_string())
            .spawn(move || {
                runtime.block_on(async move {
                    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else { return };
                    tokio::select! {
                        _ = async { axum::serve(listener, app).await } => {}
                        _ = stopped => {}
                    }
                });
                // Sin esperar a un cálculo a medias: nadie va a recoger su resultado.
                runtime.shutdown_background();
            })
            .map_err(StartError::Io)?;
        Ok((McpServer { addr, stop: Some(stop), thread: Some(thread) }, jobs))
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn url(&self) -> String {
        format!("http://{}{PATH}", self.addr)
    }
}

impl Drop for McpServer {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        // Se espera al hilo para que el puerto esté libre si se vuelve a encender enseguida.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn router(tools: Tools, token: String) -> Router {
    // Sin sesiones y con respuesta JSON directa: cada llamada se basta sola, así que varios
    // agentes no comparten estado y reiniciar el editor no deja a nadie con una sesión muerta.
    // `Host` solo admite direcciones locales (por defecto) y cualquier `Origin` se rechaza: un
    // navegador no es un cliente válido, y así una página web no llega aquí (DNS rebinding).
    let http = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .enforce_origin_validation();
    let service: StreamableHttpService<Tools, LocalSessionManager> =
        StreamableHttpService::new(move || Ok(tools.clone()), Default::default(), http);
    // El token solo en `/mcp`; el resto da 404. Un 401 en `/.well-known/…` haría creer al cliente
    // que hay OAuth, y dejaría de enviar la cabecera fija.
    let guard = from_fn_with_state(Arc::<str>::from(token), require_token);
    Router::new().route_service(PATH, service).route_layer(guard)
}

async fn require_token(State(token): State<Arc<str>>, req: HttpRequest, next: Next) -> Response {
    let sent = req.headers().get(AUTHORIZATION).map(|v| v.as_bytes());
    let ok = sent
        .and_then(|v| v.split_at_checked(7))
        .is_some_and(|(s, t)| s.eq_ignore_ascii_case(b"bearer ") && same(t, token.as_bytes()));
    if ok {
        return next.run(req).await;
    }
    (StatusCode::UNAUTHORIZED, "Token ausente o incorrecto: cópialo de la ventana «Agentes».")
        .into_response()
}

/// Comparación que tarda lo mismo acierte o no (salvo por la longitud, que es pública).
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
