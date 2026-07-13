//! Tests de integración de `persist_generation` y `PgRecorder` contra un
//! PostgreSQL REAL (Fase 3.6).
//!
//! Requieren `DATABASE_URL` en el entorno (formato
//! `postgres://usuario:password@host:puerto/basededatos`). Sin ella, cada
//! test se marca como omitido con un mensaje y retorna en verde: así
//! `cargo test -p persistence` nunca falla en máquinas sin Postgres, pero
//! ejercita la persistencia real donde sí lo hay (desarrollo local, job de
//! CI con service de postgres).
//!
//! Aislamiento: cada test crea una BASE DE DATOS EFÍMERA con nombre único
//! (pid + contador), le aplica la migración real de `db/migrations/` (la
//! misma que producción — el test también verifica que los INSERTs del crate
//! cuadran con el DDL real, CHECKs incluidos) y la destruye al final. No se
//! toca la base de datos a la que apunta `DATABASE_URL`, solo se usa como
//! punto de entrada administrativo para CREATE/DROP DATABASE.

use persistence::{persist_generation, CandidateRecorder, PgRecorder};

use data::grammar::GrammarParams;
use sqlx::{PgPool, Row};
use std::sync::atomic::{AtomicU32, Ordering};

/// Migración real de producción: si este `include_str!` deja de compilar es
/// que alguien movió el esquema sin actualizar la persistencia.
const MIGRATION_UP: &str = include_str!("../../db/migrations/0001_init.up.sql");

static DB_COUNTER: AtomicU32 = AtomicU32::new(0);

/// Vector de params CONOCIDO-VÁLIDO: el preset "domo" del cliente (grilla
/// mínima 2×2, un solo vértice interior), curado en Fase 3.3 y garantizado
/// por los tests de `client/src/presets.rs` a pasar `validate_crease_pattern`.
fn known_valid_params() -> Vec<f64> {
    GrammarParams {
        n_cols_faces: 2,
        n_rows_faces: 2,
        beta_base: 1.2,
        beta_slope: 0.03,
        rho_drive: 1.1,
        scale: 1.0,
        width_ratio: 1.0,
        drive_sign: 1.0,
    }
    .to_vector()
}

/// Vector CONOCIDO-INVÁLIDO: malla densa 4×4 (3×3 vértices interiores). Las
/// mallas 2D densas fallan `rigid_foldability` sistemáticamente (límite del
/// detector 1-GDL, documentado en docs/grammar-three-units.md §6.3 y
/// reconfirmado en Fase 3.3); expande a un CP bien formado, así que SÍ se
/// inserta — con `valid = false`.
fn known_invalid_params() -> Vec<f64> {
    GrammarParams {
        n_cols_faces: 4,
        n_rows_faces: 4,
        beta_base: 1.2,
        beta_slope: 0.0,
        rho_drive: 0.8,
        scale: 1.0,
        width_ratio: 1.0,
        drive_sign: 1.0,
    }
    .to_vector()
}

/// Base de datos efímera: se crea al construir y el `Drop` NO la borra (no
/// hay async drop estable); el borrado es explícito vía `teardown`. Si un
/// test hace panic entre medias queda una BD `origami_pg_test_*` huérfana —
/// inofensiva y fácil de identificar/borrar a mano.
struct EphemeralDb {
    admin_pool: PgPool,
    name: String,
    pub pool: PgPool,
}

impl EphemeralDb {
    /// `None` si `DATABASE_URL` no está configurada (el test debe omitirse).
    async fn create() -> Option<Self> {
        let admin_url = match std::env::var("DATABASE_URL") {
            Ok(url) => url,
            Err(_) => {
                eprintln!("pg_test: DATABASE_URL no configurada; test omitido");
                return None;
            }
        };

        let admin_pool = PgPool::connect(&admin_url)
            .await
            .expect("conexión administrativa a DATABASE_URL");

        let name = format!(
            "origami_pg_test_{}_{}",
            std::process::id(),
            DB_COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        // CREATE DATABASE no admite parámetros bind ni transacción; el nombre
        // es interno (pid + contador), no entrada de usuario.
        sqlx::raw_sql(&format!("CREATE DATABASE {name}"))
            .execute(&admin_pool)
            .await
            .expect("CREATE DATABASE efímera");

        // Reescribe el path de la URL administrativa hacia la BD efímera.
        let base = admin_url
            .rsplit_once('/')
            .map(|(base, _db)| base.to_string())
            .expect("DATABASE_URL con path de base de datos");
        let pool = PgPool::connect(&format!("{base}/{name}"))
            .await
            .expect("conexión a la BD efímera");

        sqlx::raw_sql(MIGRATION_UP)
            .execute(&pool)
            .await
            .expect("aplicar db/migrations/0001_init.up.sql");

        Some(Self {
            admin_pool,
            name,
            pool,
        })
    }

    async fn teardown(self) {
        self.pool.close().await;
        sqlx::raw_sql(&format!("DROP DATABASE {} WITH (FORCE)", self.name))
            .execute(&self.admin_pool)
            .await
            .expect("DROP DATABASE efímera");
    }
}

/// GARANTIZA: una corrida con candidato válido + inválido + malformado
/// produce exactamente una fila en `generation_sessions` y dos en
/// `crease_patterns` (el malformado se omite ANTES de tocar la BD), con
/// `valid` fiel al veredicto de `engine::validate_crease_pattern` y los
/// candidatos inválidos PERSISTIDOS igualmente (docs/plan.md Fase 1:
/// alimentan datasets futuros).
#[tokio::test(flavor = "multi_thread")]
async fn persist_generation_records_valid_and_invalid_skips_malformed() {
    let Some(db) = EphemeralDb::create().await else {
        return;
    };

    let params = vec![
        known_valid_params(),
        known_invalid_params(),
        vec![0.5, 0.5, 0.5], // dimensión 3 ≠ PARAM_DIM: se omite, nunca se inserta
    ];

    let outcome = persist_generation(&db.pool, 42, 3, Some("checkpoint-test"), &params)
        .await
        .expect("persist_generation contra la BD efímera");

    assert_eq!(outcome.inserted, 2, "válido + inválido se insertan ambos");
    assert_eq!(outcome.valid, 1);
    assert_eq!(outcome.invalid, 1);
    assert_eq!(outcome.skipped, 1, "el vector de dimensión 3 se omite");

    // La sesión quedó registrada con sus metadatos.
    let session = sqlx::query(
        "SELECT seed, checkpoint_label, count FROM generation_sessions WHERE id = $1",
    )
    .bind(outcome.session_id)
    .fetch_one(&db.pool)
    .await
    .expect("fila de generation_sessions");
    assert_eq!(session.get::<i64, _>("seed"), 42);
    assert_eq!(
        session.get::<Option<String>, _>("checkpoint_label").as_deref(),
        Some("checkpoint-test")
    );
    assert_eq!(session.get::<i32, _>("count"), 3);

    // Exactamente dos CPs, ambos ligados a la sesión y con source = 'vae'
    // (el CHECK crease_patterns_session_requires_vae lo exige); el flag
    // `valid` de cada fila coincide con el `is_valid` serializado en stages.
    let rows = sqlx::query(
        "SELECT valid, source, params, stages FROM crease_patterns \
         WHERE session_id = $1 ORDER BY id",
    )
    .bind(outcome.session_id)
    .fetch_all(&db.pool)
    .await
    .expect("filas de crease_patterns");
    assert_eq!(rows.len(), 2);

    let valids: Vec<bool> = rows.iter().map(|r| r.get("valid")).collect();
    assert_eq!(valids, vec![true, false], "domo válido, malla densa inválida");

    for row in &rows {
        assert_eq!(row.get::<String, _>("source"), "vae");
        let params_json: serde_json::Value = row.get("params");
        assert_eq!(
            params_json.as_array().map(Vec::len),
            Some(8),
            "params persiste el vector de dimensión 8 de la gramática"
        );
        let stages: serde_json::Value = row.get("stages");
        assert_eq!(
            stages["is_valid"].as_bool(),
            Some(row.get::<bool, _>("valid")),
            "stages.is_valid debe ser coherente con la columna valid"
        );
    }

    db.teardown().await;
}

/// GARANTIZA: el camino de PRODUCCIÓN (`PgRecorder::record`, fire-and-forget
/// vía `tokio::spawn`) termina persistiendo las filas — es decir, el spawn
/// realmente corre y no se pierde. Se sondea con timeout porque `record`
/// retorna ANTES de que la escritura ocurra (ese es su contrato).
#[tokio::test(flavor = "multi_thread")]
async fn pg_recorder_record_persists_in_background() {
    let Some(db) = EphemeralDb::create().await else {
        return;
    };

    let recorder = PgRecorder::from_pool(db.pool.clone(), Some("bg-test".into()));
    recorder.record(7, 1, vec![known_valid_params()]);

    let mut persisted = 0i64;
    for _ in 0..50 {
        persisted = sqlx::query_scalar("SELECT count(*) FROM crease_patterns")
            .fetch_one(&db.pool)
            .await
            .expect("conteo de crease_patterns");
        if persisted == 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(
        persisted, 1,
        "la tarea en segundo plano de PgRecorder debe insertar el candidato en ≤5s"
    );

    db.teardown().await;
}

/// GARANTIZA: un fallo de BD en `persist_generation` se reporta como error
/// (para quien SÍ espera el resultado: tests, backfill) en vez de hacer
/// panic — la degradación a "loguear y descartar" es responsabilidad del
/// spawn de `PgRecorder`, no de esta función.
#[tokio::test(flavor = "multi_thread")]
async fn persist_generation_surfaces_db_errors() {
    let Some(db) = EphemeralDb::create().await else {
        return;
    };

    // Sabotaje deliberado: sin la tabla, el primer INSERT debe fallar.
    sqlx::raw_sql("DROP TABLE crease_patterns")
        .execute(&db.pool)
        .await
        .expect("drop de sabotaje");

    let result = persist_generation(&db.pool, 1, 1, None, &[known_valid_params()]).await;
    assert!(
        matches!(result, Err(persistence::PersistError::Db(_))),
        "sin la tabla, persist_generation debe devolver PersistError::Db"
    );

    db.teardown().await;
}
