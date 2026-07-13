// Tests de integración del endpoint HTTP de inferencia (Fase 3.2).
//
// Usa un `FakeSampler` determinista: SIN checkpoint, SIN red, SIN ficheros en
// disco. Ejercita el router completo con `tower::ServiceExt::oneshot`, que
// invoca el servicio directamente en memoria sin abrir ningún puerto TCP.

use ai_service::http::{router, ParamSampler};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use persistence::NoopRecorder;
use serde_json::Value;
use std::sync::Arc;
use tower::ServiceExt;

/// Dimensión del vector de parámetros del doble de test (independiente de la
/// D real del VAE: el router no conoce ni le importa la dimensión concreta).
const FAKE_DIM: usize = 4;

/// Sampler determinista: la salida depende solo de `seed`, `count` y del
/// índice de la muestra, sin ningún componente aleatorio real. Misma seed +
/// count ⇒ misma salida SIEMPRE.
struct FakeSampler;

impl ParamSampler for FakeSampler {
    fn sample(&self, count: usize, seed: u64) -> Vec<Vec<f64>> {
        (0..count)
            .map(|i| {
                (0..FAKE_DIM)
                    .map(|d| ((seed as usize + i * 31 + d * 7) % 100) as f64 / 100.0)
                    .collect()
            })
            .collect()
    }
}

fn test_app() -> axum::Router {
    // NoopRecorder: los 7 tests de este módulo ejercitan el router SIN
    // Postgres (ver `persistence/tests/pg_test.rs` para los tests reales de
    // persistencia contra una BD efímera).
    router(Arc::new(FakeSampler), Arc::new(NoopRecorder))
}

async fn body_json(response: axum::response::Response) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).expect("body de respuesta debe ser JSON válido")
}

fn infer_request(body: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/infer")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn health_returns_ok() {
    let response = test_app()
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json, serde_json::json!({ "status": "ok" }));
}

#[tokio::test]
async fn infer_returns_exactly_count_candidates_with_expected_dim() {
    let response = test_app()
        .oneshot(infer_request(r#"{"count":5,"seed":7}"#))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    let candidates = json["candidates"].as_array().expect("candidates debe ser array");
    assert_eq!(candidates.len(), 5);
    for c in candidates {
        let params = c["params"].as_array().expect("params debe ser array");
        assert_eq!(params.len(), FAKE_DIM);
    }
}

#[tokio::test]
async fn infer_is_deterministic_for_same_seed() {
    let r1 = test_app()
        .oneshot(infer_request(r#"{"count":5,"seed":7}"#))
        .await
        .unwrap();
    let j1 = body_json(r1).await;

    let r2 = test_app()
        .oneshot(infer_request(r#"{"count":5,"seed":7}"#))
        .await
        .unwrap();
    let j2 = body_json(r2).await;

    assert_eq!(j1, j2, "misma seed y count deben producir la misma salida");
}

#[tokio::test]
async fn infer_rejects_malformed_body() {
    // "count" debería ser un número, no una cadena: error de tipo en el JSON.
    let response = test_app()
        .oneshot(infer_request(r#"{"count":"x","seed":1}"#))
        .await
        .unwrap();

    assert!(
        response.status() == StatusCode::BAD_REQUEST
            || response.status() == StatusCode::UNPROCESSABLE_ENTITY,
        "esperaba 400 o 422 ante body malformado, obtuve {}",
        response.status()
    );
}

#[tokio::test]
async fn infer_rejects_excessive_count() {
    let response = test_app()
        .oneshot(infer_request(r#"{"count":100000,"seed":1}"#))
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn cors_allows_cross_origin_requests() {
    // Petición con `Origin`, como la haría el navegador desde la página WASM
    // servida en otro origen (Fase 3.5). La capa CORS permisiva debe devolver
    // `Access-Control-Allow-Origin: *`; sin ella el navegador bloquea el fetch.
    let response = test_app()
        .oneshot(
            Request::builder()
                .uri("/health")
                .header("origin", "http://localhost:1234")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("access-control-allow-origin")
            .expect("la respuesta debe llevar cabecera CORS de origen permitido"),
        "*",
    );
}

#[tokio::test]
async fn cors_preflight_is_allowed() {
    // El navegador envía un preflight OPTIONS antes del POST /infer real
    // (content-type application/json lo convierte en petición "no simple").
    let response = test_app()
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/infer")
                .header("origin", "http://localhost:1234")
                .header("access-control-request-method", "POST")
                .header("access-control-request-headers", "content-type")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .contains_key("access-control-allow-origin"),
        "el preflight debe responder con las cabeceras Access-Control-Allow-*"
    );
}
