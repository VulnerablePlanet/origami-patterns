# Tareas: el sombreado por capas avanza pliegue a pliegue

TDD estricto: cada tarea de comportamiento es ROJO (pruebas nombradas, que fallan) → VERDE → REFACTOR. Una prueba por vez, filtrada por nombre. Todo el cambio es del crate `client`.

Prueba: `CARGO_TARGET_DIR='F:\cargo-target\origami-capas' CARGO_BUILD_JOBS=6 cargo test -p client --profile ci --lib <filtro> -- --test-threads=4`. Nunca `cargo build` ni el perfil de depuración.

Cierre de cada lote: `cargo fmt --all -- --check`; `cargo clippy -p client --profile ci --all-targets -- -D warnings`; `cargo test -p client --profile ci --lib -- --test-threads=4`; commit convencional en español; `git push`. Sin PR: lo decide el usuario.

Etiquetas: [P] puro, [I] integración con patrón real, [S] sistema ECS, [M] manual. Diseño: [design.md](design.md). Spec: [specs/fold-layer-shading/spec.md](specs/fold-layer-shading/spec.md).

## Lote 1: la política por escalones, pura (`client/src/layer_steps.rs`, nuevo)

- [x] 1.1 ROJO [P] en `layer_steps.rs` (módulo nuevo, registrado en `lib.rs`, con los tipos de design §4.1 y cuerpos `todo!()`):
  - `entre_hitos_se_ve_la_cuenta_del_hito_anterior` (hitos en 0 / 0,4 / 1 con 1, 2, 4 capas; barra en 0,6 → 2);
  - `en_el_hito_se_ve_su_cuenta_exacta` (barra en 0,4 → 2; en 1 → 4; en 0 → 1);
  - `la_cuenta_final_no_se_adelanta` (barrido de 0 a `1 − STEP_FADE·0,6`: nunca más de 2);
  - `la_ventana_va_al_final_del_tramo_y_es_continua_y_monotona` (barrido de 0,91 a 1 en pasos de 0,001);
  - `un_tramo_degenerado_no_da_nan` (dos `u` iguales);
  - `una_barra_no_finita_es_cero_y_una_fuera_de_rango_se_acota`;
  - `es_funcion_pura_de_la_barra` (hacia atrás y hacia delante, bit a bit);
  - `una_sola_etapa_no_tine_hasta_la_ventana_final` (escalones `[1…]` en 0 y finales en 1; barra en 0,8 → 1 capa);
  - `pair_da_las_dos_cuentas_y_el_peso` y `max_es_el_mayor_de_todos_los_escalones`.
- [x] 1.2 VERDE: `blend_at` (smoothstep en la ventana `STEP_FADE` al final del tramo), `LayerSteps::{new, blend, shown, pair, max}`.
- [x] 1.3 REFACTOR y cierre del lote 1.

## Lote 2: la cuenta exacta de cada hito (`client/src/layer_steps.rs`)

- [x] 2.1 ROJO [P] con pistas `FoldTrack` hechas a mano (campos públicos, `metrics` por defecto):
  - `el_papel_plano_cuenta_una_capa`;
  - `dos_caras_superpuestas_cuentan_dos` (un cuadrado doblado por la mitad: los dos triángulos de abajo y los dos de arriba dan 2);
  - `una_cara_volteada_no_tuerce_el_plano` (normales opuestas en el mismo plano);
  - `un_fotograma_a_mitad_de_pliegue_no_pasa_la_guarda` (`flat_frame_counts` → `None`);
  - `step_frames_lee_los_hitos_y_sintetiza_los_de_una_etapa` (con hitos: sus `(frame, arc[frame])`; completa sin hitos: `(0, 0)` y `(último, 1)`; parcial sin hitos: vacío; parcial con hitos: los suyos);
  - `un_hito_que_no_pasa_la_guarda_no_aporta_escalon` (`LayerSteps::new` con un `None` en medio: dos escalones; el color no se adelanta).
- [x] 2.2 ROJO [I] con el motor directo (`FinalFigureJob` + `FoldTrackJob::with_layers`, `StageMode::Always`; NO por el protocolo, que renumera caras):
  - `cada_hito_coincide_con_el_oraculo_del_estado_plano`: waterbomb 3 y 4 forzadas a etapas; oráculo de `MilestoneJob` → `Milestone::state.maps` (ver design §3); 0 distintos;
  - `el_ultimo_escalon_geometrico_es_la_cuenta_de_hoy`: Miura 4x4, waterbomb 3 y grulla (por el protocolo, `track_layers::tests::real`/`crane`): cuenta geométrica del último fotograma = `track_layers(..).counts`;
  - `el_fotograma_cero_de_una_completa_cuenta_una_capa` (mismas pistas).
- [x] 2.3 VERDE: `flat_frame_counts` (normal alineada por signo, guarda `MILESTONE_FLAT_MAX`, rejilla `⌈√T⌉²`, centroide estricto a `1e-7`·D) y `step_frames`.
- [x] 2.4 Medida [I] `#[ignore]`: ampliar `track_layers::measure_layer_work` con el coste de `flat_frame_counts` por hito (máximo y total) en la grulla y GenericMan16 (`ORIGAMI_FOLD_DIR`). Anotar las cifras en `design.md` §3. **PARADA:** si un hito pasa de 16 ms en perfil ci nativo, apply se detiene y propone trocear la cuenta por rangos de triángulos (varias tareas por hito) antes del lote 3.
- [x] 2.5 REFACTOR y cierre del lote 2.

## Lote 3: pintar con los escalones (`client`)

- [x] 3.1 ROJO [P] en `layer_shading.rs`: `la_densidad_entre_hitos_usa_la_cuenta_del_hito_anterior`, `la_densidad_sin_escalones_es_una_capa`; quitar `shown_layers_is_exact_at_the_ends_and_a_ramp_in_between` (garantizaba la rampa que se elimina) y adaptar `each_region_takes_its_tone_from_its_real_layer_count` y `a_new_base_color_changes_only_the_colors` a la firma nueva.
- [x] 3.2 VERDE: `density_colors_into(.., steps: Option<&LayerSteps>, bar)`; eliminar `shown_layers`; reescribir la doc del módulo («Qué es exacto…»: exacto en cada estado plano; cambia al completarse cada pliegue).
- [x] 3.3 ROJO [P] en `appearance.rs`: `capas_por_color_con_el_papel_plano_es_una_capa`, `capas_por_color_mezcla_los_dos_colores_en_la_ventana`, `capas_por_color_fuera_de_la_ventana_es_el_color_de_la_leyenda`, `la_explicacion_de_la_densidad_no_dice_aproximacion`.
- [x] 3.4 VERDE: `paper_side_colors_into` con `Option<(&LayerSteps, StepBlend)>` y la mezcla en sRGB lineal; textos de `ViewMode::explanation` para «Densidad de capas» (y «Número de capas por color» si hace falta decir lo mismo).
- [x] 3.5 ROJO [S] en `appearance_render.rs`: reescribir `layer_density_paints_the_track_paper_in_motion_and_a_new_color_only_recolors` con escalones (barra en 0,5 → cuenta del hito anterior; en el hito → la suya); nuevos `capas_por_color_se_recolorea_al_mover_la_barra` y `la_leyenda_publica_el_maximo_de_los_escalones`.
- [x] 3.6 VERDE: `sync_paper_appearance` con la `StepBlend` en la huella de repintado de los dos modos (sustituye a `paper_bar`), `layer_color_max = steps.max()`.
- [x] 3.7 ROJO [S] en `layers_job.rs`: `las_capas_estan_listas_solo_con_todos_los_hitos`, `cada_tarea_calcula_un_solo_hito`, `una_tarea_de_otra_huella_no_guarda_escalones`; adaptar los tests de hoy (`world_with` con Miura) a la secuencia.
- [x] 3.8 VERDE: `LayersJob` con la secuencia Final → Step(1..n) (design §4.5); `TrackLayers` gana `steps` (`track_layers.rs`).
- [x] 3.9 REFACTOR y cierre del lote 3.

## Lote 4: pistas parciales por etapas (`client`)

- [x] 4.1 ROJO [P] en `final_figure.rs`: `layer_support_admite_la_parcial_por_etapas`, `layer_support_rechaza_la_parcial_de_una_etapa` (la entrada pasa de «pista completa» a «pista con escalones»).
- [x] 4.2 ROJO [S] en `layers_job.rs` y `track_systems.rs`: `compute_track_layers_calcula_la_parcial_por_etapas` (primer escalón = cuenta geométrica de su primer hito, no 1), `la_parcial_sin_hitos_sigue_sin_capas`.
- [x] 4.3 VERDE: `compute_track_layers` sobre `playable_track()` cuando hay escalones; `sync_track_view` pasa «hay pista con escalones» a `layer_support`; `layers_figure()` sin cambios.
- [x] 4.4 REFACTOR y cierre del lote 4.

## Lote 5: revisión y cierre

- [x] 5.1 [M] Escritorio: Miura (una etapa), waterbomb 4 o grulla (por etapas), un patrón con tramos aproximados (5x5 o Bookman) y una parcial; barra adelante y atrás en «Sombrear por capas» y «Número de capas por color». Afinar `STEP_FADE` si la ventana se ve larga o brusca (anotar el valor en `design.md` §5). HECHO con el visto bueno general del usuario; la parcial no consta como vista (ver `verify-report.md`).
- [x] 5.2 [M] Web (wasm): la grulla con «Sombrear por capas»; sin tirones al calcular los escalones; mismos colores que en escritorio. HECHO el 2026-12-20 en el navegador de pruebas, sobre staging `3fef44a` (ver `verify-report.md`).
- [x] 5.3 `verify-report.md` con las cifras medidas, los triángulos partidos vistos en la grulla y la decisión sobre `STEP_FADE`.
