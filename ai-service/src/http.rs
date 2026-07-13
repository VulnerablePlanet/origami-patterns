// Endpoint HTTP de inferencia del VAE (Fase 3.2).
//
// FRONTERA DE CONFIANZA: este servicio es UNTRUSTED por diseño. Devuelve
// ÚNICAMENTE los vectores de parámetros crudos que produce el decoder del VAE
// (valores en [0, 1], sin más garantía que esa). NO expande los parámetros a
// crease pattern NI los valida contra la gramática o el motor de plegado: esa
// responsabilidad es EXCLUSIVA del cliente, que SIEMPRE debe re-validar contra
// el `engine` antes de confiar en un candidato. Por eso este crate no depende
// de `engine` ni de `data`: un modelo generativo puede alucinar combinaciones
// de parámetros que no correspondan a un patrón físicamente plegable, y solo
// el motor (determinista, verificado) puede decidir eso.
//
// Diseño testeable: la lógica de muestreo vive detrás del trait `ParamSampler`,
// desacoplada de axum. Los tests de integración (`tests/http_test.rs`) inyectan
// un sampler falso determinista y ejercitan el router completo con
// `tower::ServiceExt::oneshot`, sin checkpoint, sin red y sin ficheros.
//
// Persistencia (Fase 3.6): tras muestrear, el handler dispara
// `CandidateRecorder::record` como EFECTO SECUNDARIO best-effort — nunca
// bloquea ni puede hacer fallar la respuesta de `/infer`, y no cambia el
// contrato de red (sigue devolviendo solo params crudos). El expand+validate
// para persistir vive en el crate `persistence` (que sí depende de
// `engine`+`data`), no aquí: este archivo solo conoce el trait `CandidateRecorder`,
// nunca `engine`/`data` directamente.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use candle_core::Device;
use persistence::CandidateRecorder;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use tower_http::cors::CorsLayer;

use crate::vae::{load, Reparam, Vae};

/// Límite superior sano para `count`: evita que una petición pida al modelo
/// una cantidad de muestras desproporcionada (coste de CPU, tamaño de body).
pub const MAX_COUNT: usize = 1000;

/// Abstracción de "muestrear y decodificar" el VAE. Aísla la lógica de
/// inferencia del transporte HTTP para poder testearla con un doble de test.
pub trait ParamSampler: Send + Sync {
    /// Devuelve `count` vectores de parámetros (cada uno de dimensión D del
    /// modelo), muestreados de forma determinista a partir de `seed`.
    fn sample(&self, count: usize, seed: u64) -> Vec<Vec<f64>>;
}

/// Implementación real: envuelve el VAE cargado desde checkpoint. Misma
/// lógica que `src/bin/sample.rs` (muestreo del prior N(0, I) + decodificación).
pub struct VaeSampler {
    vae: Vae,
    latent_dim: usize,
    device: Device,
}

impl VaeSampler {
    /// Carga el checkpoint (`model.safetensors` + `metadata.json`) desde `dir`.
    pub fn load(dir: impl AsRef<Path>, device: Device) -> candle_core::Result<Self> {
        let (vae, metadata, _varmap) = load(dir, &device)?;
        let latent_dim = metadata.config.latent_dim;
        Ok(Self {
            vae,
            latent_dim,
            device,
        })
    }
}

impl ParamSampler for VaeSampler {
    fn sample(&self, count: usize, seed: u64) -> Vec<Vec<f64>> {
        let mut reparam = Reparam::new(seed);
        let z = reparam
            .standard_normal((count, self.latent_dim), &self.device)
            .expect("forma de latentes (count, latent_dim) válida");
        let params = self
            .vae
            .decode_latents(&z)
            .expect("la decodificación no debería fallar con latentes bien formados");
        let rows = params
            .to_vec2::<f32>()
            .expect("decode_latents devuelve un tensor 2D (count, D)");
        rows.into_iter()
            .map(|row| row.iter().map(|&v| v as f64).collect())
            .collect()
    }
}

/// Estado compartido del router: el sampler y el recorder son dinámicos para
/// poder sustituirlos por dobles de test (`FakeSampler` + `NoopRecorder`).
#[derive(Clone)]
pub struct AppState {
    sampler: Arc<dyn ParamSampler>,
    recorder: Arc<dyn CandidateRecorder>,
}

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
}

#[derive(Debug, Deserialize)]
pub struct InferRequest {
    pub count: usize,
    pub seed: u64,
}

#[derive(Debug, Serialize)]
pub struct Candidate {
    pub params: Vec<f64>,
}

#[derive(Debug, Serialize)]
pub struct InferResponse {
    pub candidates: Vec<Candidate>,
}

/// Errores de validación del endpoint `/infer` (no de transporte: los errores
/// de parseo del body los gestiona el propio extractor `Json` de axum).
#[derive(Debug)]
pub enum ApiError {
    CountTooLarge { requested: usize, max: usize },
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            ApiError::CountTooLarge { requested, max } => (
                StatusCode::BAD_REQUEST,
                format!("count {requested} excede el máximo permitido ({max})"),
            ),
        };
        (status, Json(serde_json::json!({ "error": message }))).into_response()
    }
}

async fn health_handler() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

async fn infer_handler(
    State(state): State<AppState>,
    Json(payload): Json<InferRequest>,
) -> Result<Json<InferResponse>, ApiError> {
    if payload.count > MAX_COUNT {
        return Err(ApiError::CountTooLarge {
            requested: payload.count,
            max: MAX_COUNT,
        });
    }

    let rows = state.sampler.sample(payload.count, payload.seed);

    // Efecto secundario best-effort (Fase 3.6): registra la corrida y sus
    // candidatos crudos para dataset futuro. NO se espera (`.await`) nada
    // aquí y ningún error de esta llamada puede alterar la respuesta HTTP —
    // ver contrato de `CandidateRecorder::record` en `persistence`.
    state.recorder.record(payload.seed, payload.count, rows.clone());

    let candidates = rows.into_iter().map(|params| Candidate { params }).collect();
    Ok(Json(InferResponse { candidates }))
}

/// Construye el router completo a partir de un `ParamSampler` y un
/// `CandidateRecorder` inyectados. En producción se pasa `Arc<VaeSampler>` +
/// `Arc<PgRecorder>` (o `Arc<NoopRecorder>` sin `DATABASE_URL`); en tests,
/// dobles deterministas (`FakeSampler` + `NoopRecorder`).
///
/// Lleva una capa CORS permisiva (Fase 3.5): el cliente WASM vive en otro
/// origen y el navegador bloquearía el `fetch` sin las cabeceras
/// `Access-Control-Allow-*`. El endpoint no expone datos sensibles ni
/// autenticación (solo params generados que el cliente RE-VALIDA localmente),
/// por lo que permitir cualquier origen es aceptable para este MVP.
pub fn router(sampler: Arc<dyn ParamSampler>, recorder: Arc<dyn CandidateRecorder>) -> Router {
    let state = AppState { sampler, recorder };
    Router::new()
        .route("/health", get(health_handler))
        .route("/infer", post(infer_handler))
        .with_state(state)
        .layer(CorsLayer::permissive())
}
