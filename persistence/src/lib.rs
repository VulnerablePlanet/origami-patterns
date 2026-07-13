//! Persistencia PostgreSQL de sesiones de generación del VAE (Fase 3.6).
//!
//! FRONTERA DE RESPONSABILIDAD: este crate es un EFECTO SECUNDARIO del lado
//! del servidor, no parte del contrato de red de `ai-service::http`. El
//! endpoint `/infer` sigue devolviendo ÚNICAMENTE los vectores de parámetros
//! crudos del VAE; el cliente SIEMPRE re-valida localmente antes de confiar
//! en un candidato (ver comentario de módulo en `ai-service/src/http.rs`).
//!
//! Lo que hace este crate, en el servidor, DESPUÉS de que `ParamSampler`
//! produce los vectores: expandirlos vía `data::grammar` a un crease pattern,
//! validarlos con `engine::validate`, y registrar TANTO los candidatos
//! válidos como los inválidos en PostgreSQL (docs/plan.md, Fase 1: los
//! inválidos también alimentan el dataset futuro). Es best-effort: un fallo
//! de BD nunca debe bloquear ni hacer fallar `/infer` — se loguea y se
//! descarta.

mod recorder;
mod report_json;

pub use recorder::{
    persist_generation, CandidateRecorder, GenerationOutcome, NoopRecorder, PersistError,
    PgRecorder,
};
