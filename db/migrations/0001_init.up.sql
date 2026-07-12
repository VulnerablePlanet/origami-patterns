-- Fase 3.1: esquema inicial (shapes, crease_patterns, generation_sessions).
--
-- Convención de claves: bigint GENERATED ALWAYS AS IDENTITY en las tres
-- tablas (ver decisión documentada en db/README.md). No se usa pgcrypto /
-- gen_random_uuid() porque ninguna de estas filas se expone como recurso
-- público direccionable por UUID; el orden de inserción es información útil
-- (p.ej. depurar sesiones de generación) y un bigint evita una dependencia de
-- extensión adicional en el CI.

BEGIN;

-- ============================================================================
-- shapes: catálogo de formas objetivo predefinidas (MVP: dome | bridge).
-- ============================================================================
CREATE TABLE shapes (
    id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name         text        NOT NULL,
    display_name text        NOT NULL,
    kind         text        NOT NULL,
    description  text,
    created_at   timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT shapes_name_unique UNIQUE (name),
    -- Slug: minúsculas, dígitos, guion y guion bajo. Evita nombres con
    -- espacios o mayúsculas que compliquen su uso como identificador estable
    -- en rutas de API o claves de caché.
    CONSTRAINT shapes_name_is_slug CHECK (name ~ '^[a-z0-9][a-z0-9_-]*$'),
    -- El MVP (docs/plan.md línea 4-6) acota el alcance a estas dos formas.
    -- Ampliar esta lista es una decisión de producto, no un bug: se agrega
    -- el valor al CHECK explícitamente para que el catálogo nunca crezca
    -- "por accidente" vía un INSERT suelto.
    CONSTRAINT shapes_kind_valid CHECK (kind IN ('dome', 'bridge'))
);

COMMENT ON TABLE shapes IS
    'Catálogo de formas objetivo predefinidas que el MVP puede aproximar '
    '(docs/plan.md: "aproximar UNA forma 3D simple predefinida"). Fila por '
    'forma soportada, no por instancia generada.';
COMMENT ON COLUMN shapes.name IS
    'Slug único y estable (p.ej. "dome", "bridge"); usado como referencia '
    'externa (API, seed.sql) en lugar del id numérico interno.';
COMMENT ON COLUMN shapes.kind IS
    'Discriminador de forma soportado por el motor de aproximación. '
    'Restringido a los dos casos del MVP (dome, bridge); ver docs/plan.md.';

-- ============================================================================
-- generation_sessions: una corrida del VAE que produjo N candidatos.
-- ============================================================================
CREATE TABLE generation_sessions (
    id               bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    seed             bigint,
    checkpoint_label text,
    count            integer,
    notes            text,
    created_at       timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT generation_sessions_count_non_negative
        CHECK (count IS NULL OR count >= 0)
);

COMMENT ON TABLE generation_sessions IS
    'Metadatos de una corrida de muestreo del VAE (ai-service): semilla, '
    'checkpoint usado y cuántos candidatos produjo. No contiene los CPs en '
    'sí; estos se ligan vía crease_patterns.session_id.';
COMMENT ON COLUMN generation_sessions.seed IS
    'Semilla de aleatoriedad de la corrida, para reproducibilidad '
    '(alineado con el pipeline determinista de docs/grammar-three-units.md '
    'y data/README.md).';
COMMENT ON COLUMN generation_sessions.checkpoint_label IS
    'Identificador del checkpoint .safetensors del VAE usado en la corrida '
    '(p.ej. nombre de archivo o tag de versión del modelo).';
COMMENT ON COLUMN generation_sessions.count IS
    'Cantidad de candidatos solicitados/generados en la corrida. Puede '
    'diferir del número real de filas en crease_patterns si la corrida '
    'se interrumpió; es un metadato declarativo, no una garantía referencial.';

-- ============================================================================
-- crease_patterns: CPs almacenados (preset, salida del VAE, o edición de
-- usuario), con su vector de parámetros de origen (si aplica) y el reporte
-- de validación de Fase 0.
-- ============================================================================
CREATE TABLE crease_patterns (
    id         bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    shape_id   bigint REFERENCES shapes(id) ON DELETE SET NULL,
    session_id bigint REFERENCES generation_sessions(id) ON DELETE SET NULL,
    cp         jsonb       NOT NULL,
    params     jsonb,
    source     text        NOT NULL,
    valid      boolean     NOT NULL,
    stages     jsonb,
    created_at timestamptz NOT NULL DEFAULT now(),

    CONSTRAINT crease_patterns_source_valid
        CHECK (source IN ('preset', 'vae', 'user')),

    -- Sanity check estructural mínimo del contrato docs/cp-format.md: un CP
    -- serializado siempre tiene estas tres claves top-level. No valida el
    -- contenido interno (eso es responsabilidad de `engine::validate_crease_pattern`
    -- en Rust, la BD solo descarta basura obviamente mal formada).
    CONSTRAINT crease_patterns_cp_shape CHECK (
        jsonb_typeof(cp) = 'object'
        AND cp ? 'vertices'
        AND cp ? 'creases'
        AND cp ? 'faces'
    ),

    -- El vector de parámetros de la gramática (docs/grammar-three-units.md
    -- §8) tiene dimensión FIJA 8. NULL cuando el CP no proviene de la
    -- gramática (p.ej. source = 'user' editado a mano en el cliente).
    CONSTRAINT crease_patterns_params_shape CHECK (
        params IS NULL
        OR (jsonb_typeof(params) = 'array' AND jsonb_array_length(params) = 8)
    ),

    -- Una sesión de generación_sessions solo tiene sentido para candidatos
    -- del VAE: los presets y las ediciones de usuario nunca se ligan a una
    -- corrida de muestreo. Este CHECK documenta esa invariante de dominio en
    -- el propio esquema en vez de dejarla como convención implícita de la
    -- capa de aplicación.
    CONSTRAINT crease_patterns_session_requires_vae CHECK (
        session_id IS NULL OR source = 'vae'
    )
);

COMMENT ON TABLE crease_patterns IS
    'Crease patterns almacenados en formato docs/cp-format.md (JSONB), '
    'junto con su procedencia (preset de catálogo, salida cruda del VAE, o '
    'edición de usuario) y el resultado de la validación dura de Fase 0 '
    '(Kawasaki, Maekawa, rigid-foldability, colisiones).';
COMMENT ON COLUMN crease_patterns.shape_id IS
    'Forma objetivo que este CP aproxima, si aplica. NULLABLE: un candidato '
    'del VAE o una exploración libre de usuario puede no estar ligado a '
    'ninguna shape del catálogo.';
COMMENT ON COLUMN crease_patterns.session_id IS
    'Sesión de generación (generation_sessions) que produjo este candidato, '
    'si proviene del VAE. NULLABLE porque presets y ediciones de usuario no '
    'nacen de una corrida de muestreo (ver CHECK crease_patterns_session_requires_vae).';
COMMENT ON COLUMN crease_patterns.cp IS
    'Documento JSON completo del crease pattern (vertices/creases/faces), '
    'contrato en docs/cp-format.md. Fuente de verdad para render y '
    're-simulación; nunca se reconstruye desde params.';
COMMENT ON COLUMN crease_patterns.params IS
    'Vector de 8 floats en [0,1] de la gramática "principle of three units" '
    '(docs/grammar-three-units.md §8), en el orden: n_cols_faces, '
    'n_rows_faces, beta_base, beta_slope, rho_drive, scale, width_ratio, '
    'drive_sign. NULL si el CP no proviene de la gramática.';
COMMENT ON COLUMN crease_patterns.source IS
    'Procedencia del CP: "preset" (catálogo curado ligado a una shape), '
    '"vae" (muestreo del modelo generativo, típicamente con session_id), '
    '"user" (editado o creado a mano en el cliente).';
COMMENT ON COLUMN crease_patterns.valid IS
    'Resultado agregado de `engine::validate_crease_pattern`: true exige '
    'Passed en Kawasaki, rigid-foldability y colisiones (Maekawa admite '
    'Passed o Warning por diseño, ADR-0001). Se persiste el flag aunque sea '
    'false: los candidatos inválidos también alimentan datasets futuros '
    '(docs/plan.md, Fase 1).';
COMMENT ON COLUMN crease_patterns.stages IS
    'Reporte de validación por etapa (kawasaki, maekawa, rigid_foldability, '
    'collision_free), serializado desde engine::validate::ValidationReport. '
    'Cada etapa reporta uno de Passed | Warning | Failed | Skipped (Skipped '
    'ocurre cuando una etapa previa falla y corta el pipeline). No se '
    'modela como columnas separadas porque su estructura sigue al struct de '
    'Rust y evoluciona con él; JSONB evita migraciones por cada campo nuevo '
    'del reporte.';

-- ============================================================================
-- Índices
-- ============================================================================
CREATE INDEX idx_crease_patterns_shape_id   ON crease_patterns (shape_id);
CREATE INDEX idx_crease_patterns_session_id ON crease_patterns (session_id);
CREATE INDEX idx_crease_patterns_valid      ON crease_patterns (valid);
CREATE INDEX idx_crease_patterns_source     ON crease_patterns (source);

COMMIT;
