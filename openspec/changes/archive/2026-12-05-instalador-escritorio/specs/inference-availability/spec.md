# inference-availability Specification

## Purpose

«Generar con IA» solo aparece si hay endpoint disponible; la frontera es `cfg(debug_assertions)`. [P] puro, [M] manual.

## Requirements

### Requirement: resolución del endpoint

`inference_endpoint()` MUST devolver `ORIGAMI_INFERENCE_ENDPOINT` (compilado, recortado) si existe y no está vacía; si no, `Some("http://127.0.0.1:8080/infer")` con `debug_assertions` (debug y `--profile ci`), `Some("/infer")` en wasm sin ellas, y `None` en nativo sin ellas. [P]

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

Con `ORIGAMI_INFERENCE_ENDPOINT=/infer` fijada (como hace el despliegue), el bundle web MUST seguir usando `/infer` y producir el mismo `dist/`. Sin la variable, el wasm release usa `/infer` mismo origen en vez del antiguo `127.0.0.1:8080`, que en la web apuntaba al equipo del visitante (decisión del usuario, lote 4). [G]

#### Scenario: web
- GIVEN el build wasm
- WHEN se resuelve el endpoint
- THEN es `/infer`

#### Scenario: web release sin variable
- GIVEN el build wasm sin `debug_assertions` y sin variable
- WHEN se resuelve el endpoint
- THEN es `/infer` (mismo origen), no `127.0.0.1:8080`

#### Scenario: variable vacía
- GIVEN `ORIGAMI_INFERENCE_ENDPOINT` vacía o solo espacios
- WHEN se resuelve
- THEN cuenta como no definida
