//! Registro best-effort de candidatos del VAE en PostgreSQL.
//!
//! `CandidateRecorder::record` es el punto de entrada que usa `ai-service`
//! DESPUÉS de muestrear del VAE (ver `ai-service/src/http.rs`). Nunca debe
//! bloquear ni hacer fallar `/infer`: `PgRecorder` dispara la persistencia
//! real en una tarea `tokio::spawn` separada y solo loguea errores.
//!
//! La lógica de persistencia en sí (`persist_generation`) es una función
//! `async` libre, independiente del `spawn`, para poder testearla
//! directamente (esperando el resultado) en `tests/pg_test.rs` sin depender
//! de temporización de tareas en segundo plano.

use data::grammar::{expand, GrammarParams, PARAM_DIM};
use engine::validate::{validate_crease_pattern, ValidationConfig};
use sqlx::PgPool;

use crate::report_json::report_to_json;

/// Errores de la capa de persistencia. Deliberadamente NO se propagan hasta
/// `/infer`: `PgRecorder::record` los captura dentro del `tokio::spawn` y
/// solo los loguea (best-effort). Público para que `persist_generation`
/// pueda devolverlos a quien SÍ quiera manejarlos explícitamente (tests,
/// herramientas de backfill).
#[derive(Debug, thiserror::Error)]
pub enum PersistError {
    #[error("error de base de datos: {0}")]
    Db(#[from] sqlx::Error),
    #[error("error serializando a JSON: {0}")]
    Json(#[from] serde_json::Error),
}

/// Conteo de resultado de una corrida de `persist_generation`, para logging
/// y aserciones en tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenerationOutcome {
    /// `id` de la fila creada en `generation_sessions`.
    pub session_id: i64,
    /// Candidatos con vector de dimensión inválida u error de expansión de
    /// la gramática: NUNCA llegan a insertarse en `crease_patterns` (no hay
    /// CP que persistir).
    pub skipped: usize,
    /// Filas insertadas en `crease_patterns` (válidas + inválidas).
    pub inserted: usize,
    /// De las insertadas, cuántas pasaron `validate_crease_pattern`.
    pub valid: usize,
    /// De las insertadas, cuántas fallaron la validación (se persisten
    /// igual: docs/plan.md Fase 1, alimentan datasets futuros).
    pub invalid: usize,
}

/// Registra una sesión de generación del VAE (`generation_sessions`) y, para
/// cada vector de parámetros, su crease pattern expandido + validado
/// (`crease_patterns`, `source = 'vae'`).
///
/// Reglas de omisión (no abortan la corrida completa, solo esa fila):
/// - `params[i].len() != PARAM_DIM` → se omite (dimensión inválida).
/// - `GrammarParams::from_vector` falla → se omite.
/// - `expand` falla (geometría degenerada) → se omite.
///
/// Los candidatos que SÍ expanden se insertan siempre, sean válidos o no
/// (`valid = report.is_valid`), junto con el desglose por etapa en `stages`.
pub async fn persist_generation(
    pool: &PgPool,
    seed: u64,
    count: usize,
    checkpoint_label: Option<&str>,
    params: &[Vec<f64>],
) -> Result<GenerationOutcome, PersistError> {
    let seed_i64 = i64::try_from(seed).unwrap_or(i64::MAX);
    let count_i32 = i32::try_from(count).unwrap_or(i32::MAX);

    let session_id: i64 = sqlx::query_scalar(
        "INSERT INTO generation_sessions (seed, checkpoint_label, count) \
         VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(seed_i64)
    .bind(checkpoint_label)
    .bind(count_i32)
    .fetch_one(pool)
    .await?;

    let mut outcome = GenerationOutcome {
        session_id,
        skipped: 0,
        inserted: 0,
        valid: 0,
        invalid: 0,
    };
    let config = ValidationConfig::default();

    for row in params {
        if row.len() != PARAM_DIM {
            eprintln!(
                "persistence: candidato omitido, dimensión {} != PARAM_DIM {} (session_id={session_id})",
                row.len(),
                PARAM_DIM
            );
            outcome.skipped += 1;
            continue;
        }

        let grammar_params = match GrammarParams::from_vector(row) {
            Ok(p) => p,
            Err(err) => {
                eprintln!(
                    "persistence: candidato omitido, from_vector falló: {err} (session_id={session_id})"
                );
                outcome.skipped += 1;
                continue;
            }
        };

        let cp = match expand(&grammar_params) {
            Ok(cp) => cp,
            Err(err) => {
                eprintln!(
                    "persistence: candidato omitido, expand falló: {err} (session_id={session_id})"
                );
                outcome.skipped += 1;
                continue;
            }
        };

        let report = validate_crease_pattern(&cp, &config);
        let is_valid = report.is_valid;

        let cp_json = serde_json::to_value(&cp)?;
        let params_json = serde_json::to_value(row)?;
        let stages_json = report_to_json(&report);

        sqlx::query(
            "INSERT INTO crease_patterns (session_id, cp, params, source, valid, stages) \
             VALUES ($1, $2, $3, 'vae', $4, $5)",
        )
        .bind(session_id)
        .bind(cp_json)
        .bind(params_json)
        .bind(is_valid)
        .bind(stages_json)
        .execute(pool)
        .await?;

        outcome.inserted += 1;
        if is_valid {
            outcome.valid += 1;
        } else {
            outcome.invalid += 1;
        }
    }

    eprintln!(
        "persistence: session_id={session_id} inserted={} valid={} invalid={} skipped={}",
        outcome.inserted, outcome.valid, outcome.invalid, outcome.skipped
    );

    Ok(outcome)
}

/// Abstracción de "registrar una corrida de muestreo del VAE". `ai-service`
/// depende únicamente de este trait, nunca de `PgPool` directamente: así el
/// wiring HTTP no conoce sqlx y los tests de `http_test.rs` pueden inyectar
/// `NoopRecorder` sin levantar Postgres.
pub trait CandidateRecorder: Send + Sync {
    /// Registra una sesión de generación y sus candidatos. DEBE ser
    /// best-effort: nunca bloquea el hilo que llama (implementaciones reales
    /// delegan a una tarea en segundo plano) ni hace panic ante errores de
    /// BD — los loguea y descarta.
    fn record(&self, seed: u64, count: usize, params: Vec<Vec<f64>>);
}

/// Implementación nula: no persiste nada. Es el default en tests (`NoopRecorder`
/// en `ai-service/tests/http_test.rs`) y en `serve.rs` cuando no hay
/// `DATABASE_URL` configurada.
pub struct NoopRecorder;

impl CandidateRecorder for NoopRecorder {
    fn record(&self, _seed: u64, _count: usize, _params: Vec<Vec<f64>>) {}
}

/// Implementación real sobre PostgreSQL.
pub struct PgRecorder {
    pool: PgPool,
    checkpoint_label: Option<String>,
}

impl PgRecorder {
    /// Crea el pool de conexiones contra `database_url`. No aplica
    /// migraciones (eso es responsabilidad de `db/migrations`, aplicadas
    /// fuera de este crate); solo abre la conexión.
    pub async fn connect(
        database_url: &str,
        checkpoint_label: Option<String>,
    ) -> Result<Self, sqlx::Error> {
        let pool = PgPool::connect(database_url).await?;
        Ok(Self {
            pool,
            checkpoint_label,
        })
    }

    /// Constructor directo a partir de un pool ya abierto (útil en tests que
    /// ya gestionan su propio pool efímero).
    pub fn from_pool(pool: PgPool, checkpoint_label: Option<String>) -> Self {
        Self {
            pool,
            checkpoint_label,
        }
    }
}

impl CandidateRecorder for PgRecorder {
    fn record(&self, seed: u64, count: usize, params: Vec<Vec<f64>>) {
        let pool = self.pool.clone();
        let checkpoint_label = self.checkpoint_label.clone();
        // Best-effort: se dispara y se olvida. `/infer` ya respondió (o va a
        // responder) al cliente independientemente de que esta tarea
        // termine, falle, o tarde. NUNCA se propaga un error hacia el
        // handler HTTP.
        tokio::spawn(async move {
            let result = persist_generation(
                &pool,
                seed,
                count,
                checkpoint_label.as_deref(),
                &params,
            )
            .await;

            if let Err(err) = result {
                eprintln!("persistence: fallo registrando sesión de generación (seed={seed}, count={count}): {err}");
            }
        });
    }
}
