# Tareas: secuencia de plegado 3D para patrones complejos

TDD estricto: cada tarea de comportamiento es ROJO (prueba nombrada) → VERDE → REFACTOR. Una prueba por vez, filtrada por nombre. Prueba: `CARGO_TARGET_DIR='F:\cargo-target\origami' cargo test -p <crate> --profile ci <filtro>` (client: `--lib`). Nunca `cargo build`. No relinkear `F:\cargo-target\origami\ci\origami-patterns.exe` si `tasklist` lo muestra.
Cierre de cada lote: `cargo fmt --all -- --check`; `cargo clippy -p <crates tocados> --profile ci --all-targets -- -D warnings`; tests de los crates tocados; push; `graphify update .`.

# PR 1 (Fase 1)

## Lote 1: medir, afinar solo si aporta, ritmo (commits 1-5)

- [x] 1.1 Commit 1 `test`: `engine/tests/build_cost_bench_test.rs` (`#[ignore]`) mide Hu Tao nativo: validación, SVD, Newton, montaje de sesión y una muestra.
- [x] 1.2 Medida web de tareas largas (`PerformanceObserver` `longtask`) con Hu Tao; anotar el reparto de los ~200 s.
- [x] 1.3 **PARADA:** si el build no domina el bloqueo, apply se detiene y reporta antes de tocar D3 (tareas 3.x).
- [x] 1.4 Commit 2 ROJO en `engine/src/physics.rs`: `can_refine_false_sin_ancla`, `refinement_estimate_escala_lineal`, `refinement_estimate_none_sin_recorrido`, `stop_refinement_adopta_candidata`, `stop_refinement_sin_candidata_deja_recorrido`, `release_refinement_libera`.
- [x] 1.5 VERDE: `can_refine`, `refinement_estimate` (`REFINE_STEP_RATIO`=2), `stop_refinement`, `release_refinement`; REFACTOR; `refinement_test.rs` sigue en 0,00 %.
- [x] 1.6 Commit 3 ROJO `client/src/refinement_policy.rs`: tabla de `gate(..)` completa (Wait/Never/Allowed, con mutación Wait→Allowed) y `decide(..)`: sin ancla `SkipSilently`, 121 s `SkipCost`, 119 s `Start`.
- [x] 1.7 VERDE: `Gate`, `Decision`, tope 120 s, mirando `playable_track()`.
- [x] 1.8 ROJO `client/src/app.rs`: `sync_physics_mesh_pista_computing_no_afina`; con `Complete`, `!is_refining()`; 2D pausa y huella cambiada libera. VERDE: `PhysicsView` (trabajo, huella, decisión), `sync_physics_mesh` a 7 parámetros; red de seguridad `stop_refinement` al superar el tope real.
- [x] 1.9 ROJO/VERDE `final_figure_ui.rs`: aviso «Se muestra el plegado sin afinar…» en el panel «Plegado» (`fold_panel` a 15 parámetros); sin aviso si gobierna la pista.
- [x] 1.10 Commit 4 `test(engine)`: calibración `#[ignore]` de `REFINE_STEP_RATIO` en waterbomb 2×2 a 6×6; error ≤ 2×; ajustar la constante.
- [x] 1.11 Commit 5 ROJO `engine/src/physics.rs`: `recorrido_por_step_igual_precompute_trajectory`, `un_paso_no_completa_una_muestra`. VERDE: paso = una integración.
- [x] 1.12 ROJO `client/src/physics_pacing.rs`: `keep_stepping` da 64 con trabajo barato, corta a 12 ms, 8 al animar. VERDE.
- [x] 1.13 Cierre del Lote 1.

## Lote 2: gancho de cancelación y defectos de borde (commits 6-7)

- [x] 2.0 Medida (`#[ignore]`, sin cambiar comportamiento): repartir los ~236 s de `bar_hinge_solve` en Hu Tao entre proyección de la semilla (Newton: Jacobiano por diferencias, QR, SVD de reserva y número de iteraciones) y SVD del Gram. Si una sola pieza domina y admite un sustituto con el MISMO resultado (rango y núcleo), proponerlo al orquestador antes de seguir con 2.1. Descartado ya, medido con un script aparte: el atajo por `rigid_blocking_vertices` y su propagación dan 0 bloqueantes y 0 pliegues obligados en Hu Tao, GM16, Bookman y los tableros.
- [x] 2.0a (D5) ROJO en `bar_hinge.rs`: `cholesky_da_el_mismo_paso_que_la_qr_en_rango_completo`, `cholesky_no_certifica_rango_deficiente`, `por_debajo_de_300_no_se_usa_la_ruta_rapida`, y mismo veredicto y GDL en un patrón propio de >= 300 pliegues. VERDE: `sparse-linalg` en producción, ruta rápida en semilla y rango.
- [x] 2.0b (D5) ROJO: `demasiado_grande_sin_certificar_devuelve_error_propio` y el informe no dice «0 GDL» ni «rígido». VERDE: error nuevo en `RigidFoldError`, `validate.rs` y textos del cliente.
- [x] 2.0c Repetir la comparación de 556 casos contra el solver anterior y medir Hu Tao, GM16, Bookman, 6×6, 5×5, 12×12 y 15×15 de extremo a extremo.
- [x] 2.1 Commit 6 ROJO `engine/src/bar_hinge.rs`: `bar_hinge_solve_with_keep_going_falso_devuelve_none` (consulta antes de cada SVD, iteración y fotograma Möller). VERDE `_with(keep_going)` en `bar_hinge.rs` y `validate.rs`; las firmas actuales delegan.
- [x] 2.2 Commit 7 ROJO `engine/src/border_fold.rs`: `fan_60_30_30_60_mmm_falla`, `fan_45x4_mmm_pliega`, `strip_5_1_3_vv_falla`, `strip_vm_pliega`, `strip_3_3_5_vv_no_se_acusa`. VERDE: `Fan` (grado ≤ 16, `LOCAL_ANGLE_TOLERANCE`) y `Strip`; `lib.rs`. NO conectar en `flat_fold.rs:424` ni `diagnose_flat`.
- [x] 2.3 ROJO `#[ignore]`: GM16 y Bookman 0 avisos; Hu Tao 4 tiras y v3 ausente.
- [x] 2.4 Cierre del Lote 2.

## Lote 3: protocolo 8, build fuera del hilo, cancelar, textos (commits 8-11)

- [x] 3.1 Commit 8 ROJO `figure-protocol/src/build.rs`: `run_build_miura_ready`, `run_build_non_rigid_physics`, `run_build_keep_going_falso_none`. VERDE `run_build` (mudar `compute_build`).
- [x] 3.2 ROJO ida y vuelta de `BuildOutcome` (la sesión decodificada da los mismos pasos); VERDE serde en `physics.rs`, `ccd`, `fold_state`, `flat_fold`, `kawasaki`, `maekawa`, `validate`; afinado `#[serde(skip)]`.
- [x] 3.3 ROJO `serve.rs`: petición de build → un solo `Built`; petición de figura igual. VERDE `BuildWireRequest`, `WorkerMsg::Built`, `PROTOCOL` 7→8 (una sola vez).
- [x] 3.4 ROJO `run.rs`: patrón con tira rota → `BorderStrip` tras locales y antes de caras; abanico → `BorderFan`. VERDE `report_verdict`; causas al final del enum.
- [x] 3.5 Commit 9 ROJO `client/src/build_task.rs`: `cancel_libera_hueco`, `built_con_job_viejo_no_cambia_modelo`; botón solo calculando. VERDE canal + `job` + `AtomicBool`/`catch_unwind`; `UiAction::CancelBuild` en `ui.rs`, `ui_panel.rs`, `editor_ui.rs`; corregir doc de `build_task.rs`.
- [x] 3.6 ROJO `app.rs`: `f5_con_sesion_viva_usa_solve_failed`. VERDE F5 reutiliza el `RigidHint` de `PhysicsView`.
- [x] 3.7 Commit 10 VERDE `client/src/worker_slot.rs` (`Slot::Figure`/`Slot::Build`, extraído de `final_figure_web.rs`); build web con `terminate()` al cancelar y al entregar.
- [x] 3.8 Commit 11 ROJO/VERDE `final_figure.rs`, `editor_validation.rs`: textos propios de borde y marcadores solo de los que fallan.
- [x] 3.9 Cierre del Lote 3.

## Lote 4: verificación de PR 1

- [x] 4.1 `trunk build --release --locked` en `client/`.
- [x] 4.2 Prueba headless con agent-browser y Hu Tao: la UI responde y «Cancelar» funciona; anotar `longtask`.
- [x] 4.3 Prueba manual del usuario (Hu Tao web, ver mover, cancelar, repetir). Web: navegador automatizado; escritorio: el usuario, 2026-12-15 (cámara mientras calcula y Esc en recorrido, plegado completo y construcción).
- [x] 4.4 `sdd-verify`, notas de versión (pistas recalculadas una vez) y PR a staging: PR #18 (notas en su descripción).

## Lote 5: arreglos de la verificacion del PR 1 (W1, S1, S2, S3, W3)

- [x] L5.A (W1) ROJO `app.rs`: `f5_sin_sesion_usa_la_trayectoria_del_modelo_rigido`, `f5_con_sesion_rigida_viva_reutiliza_su_trayectoria`, `una_sesion_de_fisica_anota_que_el_solver_rigido_ya_dijo_que_no`; `physics.rs`: `la_trayectoria_ya_resuelta_se_adopta_sin_preguntar_al_solver`. VERDE `folded_from_pattern_with_solved` / `_with_frames` (misma comprobacion `rigid_targets_match`, `better_side_up`, `rigid_trajectory_folds_it`).
- [x] L5.B (S2) ROJO `ui.rs::the_status_bar_offers_cancel_only_while_computing_and_it_clicks`. VERDE «Cancelar» en la barra de estado, misma accion y regla.
- [x] L5.C (S1) frase llana con el detalle tecnico en el hover (`failure_of_crash`, `split_detail`).
- [x] L5.D etiqueta del boton: se deja en ASCII (un test lo exige, ver apply-progress).
- [x] L5.E (W3) investigado: ver apply-progress.
- [x] L5.F (S3) investigado: ver apply-progress.

# PR 2 (Fase 2: banco)

- [x] 5.1 `figure-protocol/tests/fixtures/sequence_criteria.json` con los valores del diseño; **confirmación del usuario antes de commitear**; commit propio ANTES de medir.
- [x] 5.2 ROJO `evaluate(fila, criterios)` y test no ignorado que parsea el JSON (`serde_json` dev-dependency). VERDE.
- [x] 5.3 Producir el dragón asignado con el pipeline existente (ajustar a rejilla, aceptar líneas grises, calcular; ver `formats/tests/dragon_rejilla_test.rs`, `dragon_interpretar_test.rs`) y guardarlo FUERA del repo en `ORIGAMI_FOLD_DIR`. Los 11 checkerboards ya existen.
- [x] 5.4 `figure-protocol/tests/sequence_bench_test.rs` (`#[ignore]`): corpus desde `ORIGAMI_FOLD_DIR` (sin variable: «OMITIDO»); hash por archivo; nunca commitear patrones.
- [x] 5.5 Métricas: % aproximado, estirado p99, traspaso, tiempos/`work_units`, barra y veto rígido, operaciones por tramo; tabla Markdown y JSONL (`SECUENCIA_OUT`, `SECUENCIA_SOLO`).
- [x] 5.6 Informe de línea base y repetición dentro del 5 %.
- [x] 5.7 Cierre y PR 2: PR #19.

# PR 3 (Fase 3)

> **APLAZADA a la versión siguiente a la v0.2.0** (decisión del usuario, 2026-12-15: «podemos aparcar la fase 3 para la siguiente version despues de esta»). Las pruebas cortas de la puerta (partes B a G de `linea-base.md`) no dieron un candidato que mejore el movimiento sin empeorar otra cosa: subir topes solo rescata 4 invertidas pequeñas; M quita el estirado y los saltos pero arruga y sube el traspaso; ni la resistencia entre capas ni el orden quitan la arruga. Punto de partida al retomarla: posturas intermedias reales del papel (no interpoladas), ver la sección G. El código de las pruebas vive en `spike/tope-por-etapa`, sin fusionar.

- [ ] 6.1 Puerta de decisión: banco completo, criterios previos y causa clasificada de cada tramo; elegir candidato (≥ 50 %) o el que más estira; prueba corta en dos patrones. Nada se construye antes.
