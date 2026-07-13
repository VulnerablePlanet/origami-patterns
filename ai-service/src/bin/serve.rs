// Servidor HTTP de inferencia del VAE (Fase 3.2).
//
// Carga un checkpoint real y sirve `GET /health` y `POST /infer` sobre el
// router de `ai_service::http`. Recuerda: este servicio es UNTRUSTED por
// diseño (ver comentario de módulo en `http.rs`) — el cliente SIEMPRE debe
// re-validar los candidatos contra el motor antes de usarlos.
//
// Persistencia (Fase 3.6): si `DATABASE_URL` está presente en el entorno (o
// se pasa `--database-url`), cada corrida de `/infer` se registra en
// PostgreSQL vía `persistence::PgRecorder` (best-effort, no bloqueante). Sin
// ella, se usa `persistence::NoopRecorder` y el servicio funciona igual, solo
// que no queda registro de los candidatos.

use ai_service::http::{router, VaeSampler};
use candle_core::Device;
use clap::Parser;
use persistence::{CandidateRecorder, NoopRecorder, PgRecorder};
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

    /// Etiqueta del checkpoint del VAE que se registra en
    /// `generation_sessions.checkpoint_label` (Fase 3.6). Si se omite, se usa
    /// el nombre del directorio de `--checkpoint`.
    #[arg(long)]
    checkpoint_label: Option<String>,

    /// URL de conexión a PostgreSQL
    /// (`postgres://usuario:password@host:puerto/basededatos`). Si se omite,
    /// se usa la variable de entorno `DATABASE_URL`; si tampoco existe, la
    /// persistencia queda desactivada (`NoopRecorder`) y `/infer` sigue
    /// funcionando exactamente igual, solo que no se registra ningún
    /// candidato.
    #[arg(long)]
    database_url: Option<String>,
}

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let device = Device::Cpu;

    let sampler = VaeSampler::load(&args.checkpoint, device)
        .expect("no se pudo cargar el checkpoint del VAE");

    let checkpoint_label = args.checkpoint_label.clone().or_else(|| {
        args.checkpoint
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
    });

    let database_url = args
        .database_url
        .clone()
        .or_else(|| std::env::var("DATABASE_URL").ok());

    let recorder: Arc<dyn CandidateRecorder> = match database_url {
        Some(url) => match PgRecorder::connect(&url, checkpoint_label).await {
            Ok(recorder) => {
                println!("ai-service: persistencia activada contra PostgreSQL");
                Arc::new(recorder)
            }
            Err(err) => {
                eprintln!(
                    "ai-service: no se pudo conectar a PostgreSQL ({err}); persistencia desactivada"
                );
                Arc::new(NoopRecorder)
            }
        },
        None => {
            println!("ai-service: DATABASE_URL no configurada; persistencia desactivada");
            Arc::new(NoopRecorder)
        }
    };

    let app = router(Arc::new(sampler), recorder);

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
