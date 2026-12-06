# Apply-progress: correcciones-v0-1-1

Modo: Strict TDD. Backend: openspec. Rama `fix/correcciones-v0-1-1`.

## Lote C (empaquetado y CI: P5, P6, P9), aplicado

Hechas: C.1, C.2, C.3, C.4, C.5, C.7, C.8. Pendiente por diseno: C.6 (REMOVED/ADDED de `ci-pipeline`, se aplica al archivar, no es codigo).

### Tabla TDD

| Tarea | Test | RED observado | GREEN | Mutacion |
|-------|------|---------------|-------|----------|
| C.1/C.2 P5a | `nsis_desasocia_sin_macro` | falla: «el desinstalador sigue usando la macro que envenena: `!insertmacro APP_UNASSOCIATE ...`» | pasa tras sustituir la macro por el cuerpo por extension | `mutacion_volver_a_la_macro_o_quitar_una_pieza_...`: macro de vuelta + quitar cada una de 5 piezas (con 2 `DeleteRegValue ""` exigidos) |
| C.1/C.2 P5b | `nsis_desinstalador_pasivo` | falla: «`un.onInit` no contiene `${GetOptions} $CMDLINE "/P" $PassiveMode`» | pasa tras `un.onInit` + `un.SkipIfPassive` + `!define ..._PRE` | `mutacion_quitar_una_pieza_del_modo_pasivo_...`: 6 mutaciones (otra opcion, sin StrCpy, sin define, sin funcion, define tras la pagina, funcion sin Abort) |
| C.4/C.5 P6 | `ci_declara_los_jobs_de_la_lista`, `ci_construye_la_web_con_trunk_fijado_y_comprueba_dist` | «falta el job `client-trunk-build` (hay [9 jobs])» / «el workflow no declara el job» | pasan con el job nuevo | `mutacion_cada_pieza_del_job_de_trunk_rompe_su_guarda` (9 mutaciones) y `mutacion_un_job_borrado_o_sobrante_...` (3) |
| C.7 P9 | `dependabot_solo_github_actions` | «no se pudo leer .github/dependabot.yml» | pasa con el archivo | `mutacion_otro_ecosistema_otra_frecuencia_u_otra_rama_...` (7 mutaciones) |

Los RED de C.4 y C.7 se observaron en UNA misma ejecucion (`packaging_guards`: 191 passed, 7 failed); el de C.1 en otra previa (4 failed). Los fallos de las mutaciones en RED eran «la mutacion no aplica» (esperado: aun no existe lo que se muta). Un fallo REAL descubierto en esa ejecucion: la mutacion que quitaba `DeleteRegValue ... ""` no rompia la guarda porque la linea sale dos veces; se endurecio la guarda (minimo 2 y `${ElseIf} $R7 == ""`) y la mutacion pasa a detectar.

### Comandos y resultados (CARGO_TARGET_DIR=F:\cargo-target\origami)

| Comando | Resultado | Tiempo |
|---------|-----------|--------|
| `cargo test -p client --profile ci nsis_desinstalador` (RED C.1) | 4 failed (esperado) | compilacion en frio 23m16s |
| `cargo test -p client --profile ci packaging_guards` (RED C.4/C.7) | 191 passed, 7 failed (esperado) | 2m10s |
| `cargo test -p client --profile ci packaging_guards` (GREEN) | 198 passed, 0 failed | 2m10s |
| `cargo fmt --all -- --check` | limpio | |
| `cargo clippy -p client --profile ci --all-targets -- -D warnings` | limpio | 2m26s |

No se ejecuto `cargo check --target wasm32` (el lote solo toca `#[cfg(test)]`/plantillas/YAML, nada de produccion). No se lanzo ningun instalador, ni makensis, ni workflow.

### Desviaciones

1. Diseno P5: el cuerpo del `DeleteRegKey` del diseno lleva UNA barra antes de `{{or association.name ext}}`; en Handlebars `\{{` ESCAPA la expresion (la plantilla original ya usa `\\{{`, y hay una guarda que lo vigila). Se uso `\\{{`, como el original. El diseno debe corregirse.
2. C.5: «incluirlo en la puerta que agrega jobs»: `ci.yml` no tiene job agregador; cada job es una comprobacion por si mismo. No hay nada que modificar. Queda a las reglas de proteccion de rama (fuera del repo).
3. Guardas nuevas en submodulos (`nsis_desinstalador.rs`, `dependabot.rs`) en vez de en el archivo principal de 3500 lineas (misma convencion de `nsis_tools.rs`).
4. Se endurecio la guarda de desasociar (ver arriba) mas alla de lo escrito en el diseno.

### Pendientes / riesgos

- Z.2/Z.3: la sintaxis NSIS real (`makensis`) y el guion manual de 5 pasos NO se han ejecutado; es la puerta de publicacion.
- Z.1: medir el coste de `client-trunk-build` (fria y caliente) en el primer CI.
- C.6 al archivar.
- El comentario de `ci.yml` y la ruta `client/dist` del job asumen la configuracion actual de trunk (`index.html` en `client/`, `dist` por defecto); se valida solo en CI.
- La caché fria de `F:\cargo-target\origami` ya esta caliente tras este lote (compilaciones incrementales de ~2 min).
