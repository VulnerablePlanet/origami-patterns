// Servidor HTTP de inferencia del VAE (Fase 3.2).
//
// Carga un checkpoint real y sirve `GET /health` y `POST /infer` sobre el
// router de `ai_service::http`. Recuerda: este servicio es UNTRUSTED por
// diseño (ver comentario de módulo en `http.rs`) — el cliente SIEMPRE debe
// re-validar los candidatos contra el motor antes de usarlos.

use ai_service::http::{router, VaeSampler};
use candle_core::Device;
use clap::Parser;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Parser, Debug)]
#[command(about = "Sirve inferencia HTTP del VAE entrenado (ai-service)")]
struct Args {
    /// Directorio del checkpoint (model.safetensors + metadata.json).
    #[arg(long)]
    checkpoint: PathBuf,

    /// Puerto de escucha.
    #[arg(long, default_value_t = 8080)]
    port: u16,

    /// Interfaz de escucha.
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
}

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let device = Device::Cpu;

    let sampler = VaeSampler::load(&args.checkpoint, device)
        .expect("no se pudo cargar el checkpoint del VAE");
    let app = router(Arc::new(sampler));

    let addr: SocketAddr = format!("{}:{}", args.host, args.port)
        .parse()
        .expect("host:port inválidos");

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("no se pudo abrir el socket de escucha");
    println!("ai-service escuchando en http://{addr}");

    axum::serve(listener, app)
        .await
        .expect("error sirviendo peticiones HTTP");
}
