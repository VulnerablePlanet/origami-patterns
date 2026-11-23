# Apply progress: asignacion-automatica-y-reparacion

Modo: Strict TDD. Store: openspec.

## Lote 0 — Spike BatSat/wasm — COMPLETO (0.1–0.7)

### Veredicto: BatSat 0.6.0 SIRVE (plan B no activado)

| Criterio (0.6) | Resultado |
|---|---|
| Compila en `engine` | si (`cargo test -p engine`, `clippy -D warnings` workspace) |
| `cargo check --target wasm32-unknown-unknown -p client` | verde (con `batsat = "0.6"` en `engine/Cargo.toml`; tambien verde al final con `sat.rs` en uso) |
| Asunciones | `solve_limited(&[Lit])`: `Unsat` bajo asuncion NO envenena el solver (despues `Sat` sin asunciones). Probado |
| Presupuesto / interrupcion por conflictos | **Sin setter publico** (`conflict_budget` es privado en `core.rs:166`). Se implementa con el gancho `Callbacks::stop` (el bucle lo consulta tras cada decision, `within_budget`, `core.rs:980`) y un contador de clausulas aprendidas (`on_new_clause`, una por conflicto con nivel > 0) en `Arc<AtomicU64>`. Con tope 5 devuelve `Undef` con <= 7 conflictos; con tope 20 000 corta en exactamente 20 000. `Undef` != `Unsat`. Incremental (despues se prueba `Unsat` sin tope) |
| Polaridad inicial | `new_var(upol, dvar)`; `lbool::new(true)` = «probar verdadero primero». Probado con 6 variables libres alternando (no trivial) |
| Licencia | MIT (`Cargo.toml` del crate) |

Atencion de diseno: `Lit::new(var, true)` en BatSat es el literal POSITIVO (codificacion invertida respecto a MiniSat). Queda encapsulado en `sat.rs` (`Lit` propio; el resto del motor no ve tipos de BatSat → plan B aislado como pide el diseno).

### Evidencia TDD

| Tarea | RED | GREEN | Triangular | Refactor |
|---|---|---|---|---|
| 0.1 dependencia | n/a (config); check wasm es la prueba | `cargo check --target wasm32-unknown-unknown -p client` verde | omitida: puramente estructural | — |
| 0.2 `sat_asunciones_presupuesto_y_polaridad` | 15 errores E0425/E0433 (`SatSolver`, `Lit`, `SatResult` inexistentes) | `1 passed` | 3 comportamientos en un test (asuncion Unsat + reutilizacion, presupuesto con palomar 8, polaridad alternada) | clippy `needless_range_loop` en el palomar: extraido a `tests::palomar` compartido con el spike |
| 0.3 / 0.5 mediciones | `#[ignore]` (necesitan fixtures de terceros) | ejecutados con `ORIGAMI_FIXTURES`, cifras abajo | n/a (mediciones) | — |

### Mediciones (Windows 11, release, un solo hilo; `ORIGAMI_FIXTURES=<scratchpad>`)

**0.3 Nativo `--release`, dragon (`spike_medicion_dragon`)**
- 284 vertices interiores: 250 con tabla (3 332 tuplas permitidas en total), **34 rotos por geometria** (Kawasaki a 0,1° o grado impar; coincide EXACTO con el 34 del prototipo), 0 sin comprobar.
- Codificar (planarizado ya hecho; tablas por el oraculo del motor + selectores): 30 ms.
- Resolver el resto: **0 conflictos**, 0,22–0,28 ms, con TODAS las polaridades probadas (dibujada, invertida, 5 semillas al azar). Es decir: sin los 34 rotos el patron se resuelve por propagacion unitaria pura.
- Consecuencia: S1 sobre el dragon completo es `Infeasible` por CLAUSULA VACIA en 0 conflictos (un vertice con tabla vacia); coherente con el diseno (`lower` = rotos por geometria).
- **µs/conflicto del dragon: NO MEDIBLE** (0 conflictos). No se inventa cifra.

**Hu Tao nativo (`spike_medicion_hu_tao`)**: 962 interiores, 962 con tabla (4 810 tuplas), 0 rotos; codificar 41 ms; resolver 1–2 conflictos en 0,37–0,94 ms (190–470 µs/conflicto, pero es coste de la propagacion inicial repartido entre 1-2 conflictos, no un coste por conflicto).

**Carga sintetica densa en conflictos, nativo release (`spike_conflictos_palomar`)**, 3 ejecuciones: PHP(9,8) 3,46–3,49 µs/conflicto; PHP(10,9) 4,02–4,08 µs/conflicto (20 000 conflictos en 69–82 ms).

**0.4 wasm (arnes FUERA del repo: `scratchpad/wasm_harness`, cdylib `wasm32-unknown-unknown` ejecutado en Node 24 / V8, reloj `performance.now` de JS; sin navegador ni wasm-bindgen)**
- PHP(9,8): 3,61–4,51 µs/conflicto; PHP(10,9): 4,46–4,75 µs/conflicto. Relacion wasm/nativo: **~1,0–1,2x** (en esta maquina y V8).
- Dragon completo en wasm (cargar JSON + planarizar 3–11 ms) + tablas y codificar 25–33 ms (total acumulado) + resolver ~0 ms: **~25–30 ms de punta a punta, 0 conflictos**.
- Medicion hecha con `cargo +1.97.1 build --release` del arnes en el scratchpad (unica compilacion «build» del lote: es el instrumento de medida, no una verificacion; el repo solo se verifico con test/check/clippy).

**Que NO se pudo medir y como cerrarlo**
1. µs/conflicto sobre instancias REALES: los fixtures no generan conflictos con S1. Se cierra en el Lote 3 (S2 con totalizer y descenso por asunciones SI es denso en conflictos): `medir_dragon_s2_minimo` debe imprimir µs/conflicto real en nativo y repetir el arnes wasm con esa instancia.
2. Navegador real (Chrome/Firefox, `trunk serve`): solo V8 en Node. Un telefono/portatil lento puede ser 2–3x peor. Cerrarlo con una build web del cliente y `performance.now` alrededor de `step` en el Lote 2 (tarea 2.10).
3. La rebanada web de D5 NO queda fijada. Cifra orientativa con la unica medida firme (carga sintetica pequena, <= 4,75 µs/conflicto en wasm): 2 000 conflictos ≈ 9,5 ms (cabe en 16 ms), PERO las instancias reales tienen mas clausulas por propagacion (Hu Tao: ~0,4 ms por 1–2 conflictos), asi que la proporcion real puede ser peor. Recomendacion: mantener 2 000 como PUNTO DE PARTIDA y que `step` web se pueda ajustar por tiempo medido de fotograma; recalibrar con (1).

**Hallazgo que afecta al diseno (D5/Lote 2):** construir las tablas + codificar cuesta ~25–30 ms en wasm en el dragon (y ~40 ms nativo en Hu Tao) — MAS que un fotograma de 16 ms — y ocurre ANTES del primer conflicto. `AssignmentSearch::new` debe poder trocearse (p. ej. N vertices por `step`), o la web tendra un tiron unico de 1–3 fotogramas. Recomendado: fase de «construir» incremental dentro de `step`.

**0.5 Residuo de Kawasaki en (1e-9 rad, 0,1°] (cierra Open Question 2)** (`spike_residuo_kawasaki`, vertices interiores, `kawasaki_check(cp, 1e-9)`):

| Fixture | Interiores | <= 1e-9 | **(1e-9, 0,1°]** | > 0,1° | grado impar |
|---|---|---|---|---|---|
| dragon | 284 | 133 | **117** | 24 | 10 |
| Hu Tao | 962 | 962 | **0** | 0 | 0 |

Lectura: en el dragon, 117 de 250 vertices «arreglables» (47 %) tienen un residuo que el validador en vivo a 1e-9 marcaria como Kawasaki pero que el asignador certifica a 0,1° (los 24 + 10 = 34 restantes son los rotos por geometria). En Hu Tao no hay diferencia alguna. Decision pendiente para el Lote 1/2 (no tomada aqui): el aviso ADR-0009 seguira apareciendo en 117 vertices del dragon tras «Asignar M/V»; hay que decidir si el informe lo explica («certificado a 0,1°») o si el validador en vivo acepta la tolerancia del asignador. Cualquier cifra del dragon en un documento NO reimportado sale de la planarizacion de `engine::planar` sobre el `.origami` ya guardado (el mismo camino que `to_crease_pattern`).

### Archivos
| Archivo | Accion |
|---|---|
| `engine/Cargo.toml` | `batsat = "0.6"` |
| `Cargo.lock` | batsat 0.6.0 + bit-vec 0.5.1 (transitiva; coexiste con la 0.8.0 ya presente) |
| `engine/src/lib.rs` | `pub mod assignment;` |
| `engine/src/assignment/mod.rs` | nuevo (`pub mod sat`, `#[cfg(test)] mod spike`) |
| `engine/src/assignment/sat.rs` | nuevo: `SatSolver`, `Lit`, `SatResult`, presupuesto por `stop` |
| `engine/src/assignment/spike.rs` | nuevo, solo tests `#[ignore]`: mediciones 0.3/0.5 y palomar |

### Verificacion de cierre
`cargo fmt --all -- --check` OK · `cargo clippy --workspace -- -D warnings` OK (workspace completo, client incluido; `cargo clippy -p engine --all-targets` tambien) · `cargo check --target wasm32-unknown-unknown -p client` OK · `cargo test -p engine --lib assignment`: 1 test activo OK, 4 `#[ignore]`.

### Pendiente / siguiente
Lote 1 (S1 solo lectura). Tener en cuenta: tabla incremental en `step` (hallazgo arriba), tolerancia 0,1° vs validador a 1e-9, `sat.rs` ya expone `SatSolver::{new, new_var, add_clause, solve(asunciones, Option<conflictos>), value, conflicts}`.

## Prerrequisitos P1-P3 — CERRADOS (2026-11-22)

### P1.5 — prueba manual web (usuario)
Sobre `staging` b5da74d, carpeta `origami-patterns-integracion`. Checklist:
- [x] Versión web con `trunk serve`: el Web Worker de la figura calcula en el navegador.
- [x] Importar un patrón plegable y plegar: la barra llega al 100 % sin congelar la ventana.
- [x] Dragón de Lang: un único aviso de montaña/valle que nombra «Calcular montes y valles».
- [x] Abrir un proyecto desde el gestor: la rejilla no desaparece.
- [x] Escritorio: mismo recorrido.
Veredicto del usuario: «probé la web y todo funciona». PARADA P superada; arranca el Lote 1.
