# Verificación: sombreado por capas pliegue a pliegue

**Cambio**: capas-por-pliegue · **Rama**: `feat/capas-por-pliegue` · **Fecha**: 2026-12-17

**Veredicto**: APTO. La revisión en la web (5.2) se hizo el 2026-12-20 y destapó dos textos desfasados, ya corregidos.

## Pruebas

| Lote | ROJO observado | VERDE |
|---|---|---|
| 1. Política por escalones | 10 pruebas fallan por `todo!()` | sí |
| 2. Cuenta por hito | 6 pruebas [P] fallan por `todo!()`; las 3 [I] se escribieron con la implementación ya hecha | sí |
| 3. Pintar | solo error de compilación (cambio de firmas) | sí, y comprobado por MUTACIÓN (abajo) |
| 4. Parciales por etapas | solo error de compilación (`layered_track` no existía) | sí |

Mutaciones del lote 3, para compensar un rojo débil:

| Mutación | Pruebas que fallan |
|---|---|
| `density_colors_into` pinta la cuenta final en cuanto la barra se mueve | `la_densidad_entre_hitos_usa_la_cuenta_del_hito_anterior` |
| `sync_paper_appearance` mezcla siempre con la barra al 100 % en «Número de capas por color» | `capas_por_color_se_recolorea_al_mover_la_barra` |

Las dos iban en la misma compilación. `layer_density_paints_the_track_paper_in_motion_and_a_new_color_only_recolors` también falló, sin separar por cuál de las dos. El lote 4 no se probó por mutación.

Suite completa de `client` al cerrar el lote 4 (perfil ci): 1 910 pasan, 0 fallan, 12 ignoradas. `cargo fmt` y `clippy -D warnings` limpios.

## Exactitud de la cuenta

- En la planificación, con una sonda no versionada: 0 triángulos distintos frente al estado plano del motor en 70 hitos de 5 patrones.
- En la prueba versionada `cada_hito_coincide_con_el_oraculo_del_estado_plano`: waterbomb 3 y 4, 0 distintos.

## Coste (perfil ci, nativo)

| Patrón | Triángulos | Hitos | Máximo por hito | Total | Recolorear, por fotograma |
|---|---:|---:|---:|---:|---:|
| Grulla | 1 692 | 10 | 3,95 ms | 28,4 ms | 0,031 ms |
| GenericMan16 | 2 520 | 5 | 5,92 ms | 20,9 ms | 0,049 ms |

Ningún hito pasa de 16 ms ni falla la guarda de planitud. En wasm no hay cifra por hito; en la revisión 5.2 no se notó ningún tirón.

## Revisión manual

- **5.1 Escritorio**: el usuario probó el ejecutable de la rama (`4a7496f`) y le dio el visto bueno general. No detalló el resultado patrón a patrón, así que la pista parcial no consta como vista.
- **5.2 Web** (2026-12-20, navegador de pruebas, `trunk build --release` de staging `3fef44a`, la grulla del repositorio):
  - La pista se calculó en menos de un minuto y las capas no frenaron la barra.
  - Barra al 0 %: un solo tono. A mitad del colapso de la base (8 %): un solo tono, sin capas adelantadas. En el hito de la etapa 2 (25 %): varios tonos.
  - A mitad de la etapa 4 (41 %), llegando por la izquierda y por la derecha: capturas IDÉNTICAS bit a bit (misma suma SHA-256).
  - «Número de capas por color» con el papel plano: un solo color.
  - **Fallo encontrado**: dos notas del panel seguían describiendo lo anterior («APROXIMACIÓN visual… hacia su cuenta final» y «cada zona conserva el color que tendrá al final»). Corregido en `client/src/final_figure_ui.rs` con la prueba `las_notas_de_capas_dicen_que_el_color_entra_pliegue_a_pliegue`, que falló primero por ese texto.
- **`STEP_FADE`**: se queda en 0,15; el usuario no pidió cambiarlo.

## Límites conocidos

- **Triángulos partidos**: en la grulla, entre 40 y 82 de 1 692 (2,4–4,8 %) tienen dentro una frontera de un hito intermedio y toman la cuenta de su centroide. El borde puede verse dentado durante esa etapa. Quitarlo exige refinar la malla en el motor, fuera de este cambio.
- **Una sola etapa** (Miura, waterbomb 3): el papel no se tiñe hasta el último 15 % de la barra. Es lo pedido, y cambia lo que se veía.

## Desviaciones del diseño

- `LayerSteps::new` recibe los escalones ya filtrados; los que no pasan la guarda los descarta `LayerSteps::from_optional`.
- `sync_track_view` no ofrece «Capas por transparencia» en una pista parcial: ese modo solo sabe pintar la figura certificada.
