# `/db` — Esquema PostgreSQL

Esquema de persistencia del MVP web (Fase 3, `docs/plan.md`): catálogo de
formas objetivo, crease patterns generados/almacenados, y sesiones de
generación del VAE (`ai-service`).

## Tablas

### `shapes`

Catálogo de formas objetivo predefinidas que el MVP puede aproximar. El
alcance del proyecto está deliberadamente acotado a **una** forma 3D simple
entre `dome` (domo) y `bridge` (puente) — no es diseño inverso genérico
(`docs/plan.md`, líneas 4-6). Una fila por forma soportada, no por CP
generado; el catálogo real hoy tiene exactamente dos filas (ver `seed.sql`).

`kind` está restringido por CHECK a `('dome', 'bridge')`. Ampliar el
catálogo (una tercera forma) requiere tocar esa constraint explícitamente:
es una decisión de producto, no algo que deba poder colarse con un INSERT
suelto.

### `generation_sessions`

Metadatos de una corrida de muestreo del VAE: semilla (`seed`), checkpoint
del modelo usado (`checkpoint_label`), cuántos candidatos se pidieron
(`count`) y notas libres. No contiene los CPs en sí — estos viven en
`crease_patterns` y se ligan de vuelta a la sesión que los produjo.

### `crease_patterns`

Los crease patterns propiamente dichos, serializados como JSONB en el
formato de `docs/cp-format.md` (`vertices` / `creases` / `faces`). Cada fila
registra:

- `cp`: el documento JSON del CP (fuente de verdad; nunca se reconstruye
  desde `params`).
- `params`: el vector de 8 floats en `[0,1]` de la gramática "principle of
  three units" (`docs/grammar-three-units.md` §8), en el orden
  `n_cols_faces, n_rows_faces, beta_base, beta_slope, rho_drive, scale,
  width_ratio, drive_sign`. `NULL` cuando el CP no proviene de la gramática.
- `source`: procedencia — `preset` (catálogo curado, normalmente con
  `shape_id`), `vae` (muestreo del modelo generativo, normalmente con
  `session_id`), o `user` (editado/creado a mano en el cliente).
- `valid` + `stages`: el resultado de `engine::validate_crease_pattern`
  (Fase 0). `valid` es el flag agregado; `stages` es el reporte completo por
  etapa (`kawasaki`, `maekawa`, `rigid_foldability`, `collision_free`), cada
  una con estado `Passed | Warning | Failed | Skipped` (`Skipped` cuando una
  etapa previa corta el pipeline; ver `engine/src/validate.rs`). Los
  candidatos inválidos también se persisten deliberadamente — alimentan
  datasets futuros (Fase 1) — por eso `valid` es `NOT NULL` pero no hay
  ningún CHECK que exija `valid = true`.

## Relación entre las tablas (ER en prosa)

`shapes` y `generation_sessions` son ambas tablas "padre" independientes
entre sí (no hay relación directa entre ellas); `crease_patterns` es la
tabla "hija" que referencia a ambas de forma **opcional**:

- `crease_patterns.shape_id → shapes.id` (uno-a-muchos, NULLABLE): una
  shape puede tener muchos CPs asociados (presets curados, o candidatos que
  el pipeline etiquetó como aproximación de esa forma); un CP puede no estar
  ligado a ninguna shape (p.ej. una exploración libre de usuario, o un
  candidato del VAE aún sin clasificar).
- `crease_patterns.session_id → generation_sessions.id` (uno-a-muchos,
  NULLABLE): una sesión de generación produce muchos candidatos; un CP no
  ligado a ninguna sesión (preset o edición de usuario) tiene `session_id
  NULL`.

Ambas FKs usan `ON DELETE SET NULL`: borrar una shape o una sesión no debe
arrastrar el borrado en cascada de los CPs que dependen de ellas — el CP
sigue siendo válido y usable como dato aislado, solo pierde la referencia a
su origen/clasificación.

### Por qué FK directa y no una tabla puente

El enunciado de la tarea deja abierto elegir entre una tabla puente
(`session_crease_patterns`) o una FK directa `session_id` en
`crease_patterns`. Se eligió la **FK directa** porque la relación real es
uno-a-muchos, no muchos-a-muchos: un CP nace en, como máximo, **una** corrida
de muestreo (no tiene sentido que el mismo candidato "pertenezca" a dos
sesiones distintas). Una tabla puente solo se justifica cuando la relación es
genuinamente muchos-a-muchos; aquí introduciría un JOIN adicional sin ganar
ninguna expresividad, y complicaría el CHECK de dominio
`crease_patterns_session_requires_vae` (ver abajo) al repartir la invariante
entre dos tablas.

## Decisiones de diseño

**Claves: `bigint GENERATED ALWAYS AS IDENTITY`, no UUID.** Se evaluaron
ambas. Se optó por bigint identity porque:

- Ninguna fila de estas tres tablas se expone hoy como recurso público
  direccionable por URL donde importe ocultar el volumen de filas o generar
  el id en el cliente antes del INSERT (el caso de uso clásico para UUID).
- Evita la dependencia de la extensión `pgcrypto` (`gen_random_uuid()`) en
  el motor de BD, lo cual simplifica el job de CI (una imagen
  `postgres:16` estándar sin extensiones adicionales).
- Los índices btree sobre bigint son más compactos y con mejor localidad que
  sobre UUID v4 (aleatorio), lo cual importa en `idx_crease_patterns_*` dado
  que `crease_patterns` es previsiblemente la tabla de mayor volumen (un CP
  por candidato del VAE, potencialmente miles por sesión).

Si en una fase posterior estas tablas se exponen vía API pública donde
importe no filtrar el conteo de filas, migrar a UUID es un cambio acotado
(no afecta la forma de las FKs, solo el tipo de columna).

**`shape_id` y `session_id` NULLABLE en `crease_patterns`.** Ninguna de las
dos relaciones es obligatoria en la práctica:

- Un CP puede no estar ligado a una shape (exploración libre, candidato aún
  no clasificado).
- Un CP puede no provenir de una sesión de generación (preset curado a mano,
  edición de usuario).

Forzar `NOT NULL` en cualquiera de las dos habría obligado a inventar filas
"dummy" de shape o sesión para los casos legítimos donde no aplica — un
antipatrón peor que la nulidad explícita aquí.

**`params` NULLABLE con CHECK de longitud 8.** Solo los CPs que salen de la
gramática (`preset` construidos con ella, o `vae`, cuyo decoder es la misma
gramática) tienen vector de parámetros. Un CP `user` editado a mano en el
cliente (Fase 2.7, drag constraint-based) no tiene un vector de 8 floats que
lo describa — se persiste `NULL`. El CHECK
`jsonb_typeof(params) = 'array' AND jsonb_array_length(params) = 8` solo se
evalúa cuando `params IS NOT NULL`, así que no bloquea ese caso.

**CHECK `crease_patterns_session_requires_vae`.** Documenta en el propio
esquema la invariante de dominio "solo los candidatos del VAE se ligan a una
sesión de generación" (`session_id IS NULL OR source = 'vae'`), en vez de
dejarla como una convención implícita que solo vive en la capa de
aplicación y que un INSERT manual podría violar sin que nadie se entere.

**CHECK `crease_patterns_cp_shape`.** Un chequeo estructural mínimo
(`cp` es un objeto JSON con las claves `vertices`, `creases`, `faces`) para
descartar basura obviamente mal formada a nivel de BD. Esto **no** reemplaza
la validación semántica real: esa vive en Rust
(`engine::validate_crease_pattern`, Fase 0) y es la única fuente de verdad
para Kawasaki/Maekawa/rigid-foldability/colisiones. La BD solo evita que un
valor que ni siquiera tiene la forma de un CP llegue a `cp`.

**`stages` como JSONB, no columnas por etapa.** El reporte de validación
(`engine::validate::ValidationReport`) es un struct de Rust con 4 etapas y
sus violaciones detalladas por etapa; modelarlo como columnas separadas
acoplaría el esquema de BD a la forma exacta de ese struct y forzaría una
migración cada vez que cambie (p.ej. si se añade una quinta etapa). JSONB
permite que la capa de aplicación serialice el struct completo sin fricción
de esquema, a costa de no poder poner un CHECK fuerte sobre su contenido
interno (se documenta en comentarios en vez de imponerse en DDL).

**Nombres de tabla en plural, snake_case** (`shapes`, `crease_patterns`,
`generation_sessions`) siguiendo la convención más común en PostgreSQL y
la que ya usa `docs/plan.md` para nombrarlas.

## Cómo aplicar las migraciones

Requiere una instancia de PostgreSQL (16+ recomendado; no se usan features
específicas de una versión reciente, pero es la versión objetivo del job de
CI propuesto abajo).

```bash
# Aplicar el esquema
psql "$DATABASE_URL" -f db/migrations/0001_init.up.sql

# Cargar las shapes predefinidas (idempotente)
psql "$DATABASE_URL" -f db/seed.sql

# Revertir (orden inverso, respeta FKs)
psql "$DATABASE_URL" -f db/migrations/0001_init.down.sql
```

`DATABASE_URL` con el formato estándar
`postgres://usuario:password@host:puerto/basededatos`. No hay dependencia de
ninguna extensión de PostgreSQL (no se usa `pgcrypto` ni `uuid-ossp`; ver
decisión de claves arriba).

## CI (propuesta)

Snippet de referencia en sintaxis de GitLab CI (la forma original del job). El CI
actual es GitHub Actions: el job `db-migrate` de `.github/workflows/ci.yml` hace lo
mismo (`container: postgres:16` con un `services.postgres`), y es el que vale. Aplica
las migraciones y el seed contra un servicio `postgres:16` efímero y falla el job si
algún `psql` retorna código de error distinto de cero.

```yaml
db:migrate:
  stage: test
  image: postgres:16
  services:
    - postgres:16
  variables:
    POSTGRES_DB: origami_ci
    POSTGRES_USER: origami
    POSTGRES_PASSWORD: origami
    # En un job con `image:`/`container:`, el hostname del service es el
    # nombre del servicio ("postgres"), no "localhost".
    PGHOST: postgres
    PGUSER: origami
    PGPASSWORD: origami
    PGDATABASE: origami_ci
  script:
    - until pg_isready -h "$PGHOST" -U "$PGUSER"; do sleep 1; done
    - psql -v ON_ERROR_STOP=1 -f db/migrations/0001_init.up.sql
    - psql -v ON_ERROR_STOP=1 -f db/seed.sql
    - psql -v ON_ERROR_STOP=1 -f db/migrations/0001_init.down.sql
  rules:
    - changes:
        - db/**/*
```

`ON_ERROR_STOP=1` es lo que convierte cualquier error de SQL en fallo de
job (por defecto `psql` continúa tras un error y devuelve éxito). El job
también ejecuta la migración `down` al final, como prueba de que la reversa
es simétrica y no deja al esquema en un estado roto.
