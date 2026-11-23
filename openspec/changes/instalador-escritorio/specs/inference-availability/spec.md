# inference-availability Specification

## Purpose

«Generar con IA» solo aparece si hay endpoint disponible; la frontera es `cfg(debug_assertions)`. [P] puro, [M] manual.

## Requirements

### Requirement: resolución del endpoint

`inference_endpoint()` MUST devolver `ORIGAMI_INFERENCE_ENDPOINT` (compilado) si existe; si no, `Some("http://127.0.0.1:8080/infer")` con `debug_assertions` (debug y `--profile ci`) y `None` sin ellas. [P]

#### Scenario: variable definida
- GIVEN `ORIGAMI_INFERENCE_ENDPOINT` definida al compilar
- WHEN se resuelve
- THEN devuelve ese valor en cualquier perfil

#### Scenario: debug sin variable
- GIVEN build con `debug_assertions` y sin variable
- WHEN se resuelve
- THEN devuelve `http://127.0.0.1:8080/infer`

#### Scenario: release sin variable
- GIVEN build sin `debug_assertions` y sin variable
- WHEN se resuelve
- THEN devuelve `None`

### Requirement: interfaz oculta y sin peticiones

Con `None`, «Generar con IA» MUST NOT aparecer y MUST NOT lanzarse ninguna petición. [P/M]

#### Scenario: release instalado
- GIVEN el release sin endpoint
- WHEN se abre el editor
- THEN no hay botón ni tráfico a `127.0.0.1:8080`

#### Scenario: desarrollo
- GIVEN `cargo run -p client`
- WHEN se abre el editor
- THEN el botón aparece como hoy

### Requirement: la web no cambia

El bundle web MUST seguir usando `/infer` y producir el mismo `dist/`. [G]

#### Scenario: web
- GIVEN el build wasm
- WHEN se resuelve el endpoint
- THEN es `/infer`
