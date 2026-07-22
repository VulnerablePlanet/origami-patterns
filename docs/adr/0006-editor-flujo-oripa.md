# ADR-0006 — Editor 2D con flujo y usabilidad tipo ORIPA (papel, rejilla, layout)

- **Estado:** aceptada (Fase 7, 2026-07-22).
- **Contexto:** el editor de la Fase 6 era completo pero su flujo no seguía el
  estándar de facto del diseño de crease patterns: **ORIPA** (manual en
  `context/oripa-UserManual.pdf`, repo `github.com/oripa/oripa`). El usuario
  pidió acercarlo a ese flujo — papel configurable, rejilla de construcción con
  diagonales cuyos cruces sean vértices snapeables, colores por tipo de
  pliegue, y una UI que priorice el papel — innovando donde mejore la
  productividad y **priorizando rendimiento y escalabilidad**.

## Decisiones

1. **Papel cuadrado Y rectangular** (`Paper::Rect`, 7.0). El cuadrado conserva
   su ruta rápida `planarize(size)`; el rectángulo planariza como polígono de
   cuatro esquinas. `set_paper` recorta la geometría al nuevo bounding box POR
   EJE (nunca la borra). Innovación deliberada sobre ORIPA (que solo es
   cuadrado), barata porque el modelo ya tenía polígono.
2. **Rejilla por FAMILIAS con snap analítico** (`GridFamilies { hv, diag45 }`,
   7.1). Cada familia activa aporta vértices virtuales snapeables calculados en
   **O(1)** — `hv` los nodos (`round(v/s)·s`), `diag45` los centros de celda
   (`(round(v/s−0.5)+0.5)·s`, donde se cruzan las diagonales). Nunca se itera
   sobre las líneas de rejilla. Modificador **Ctrl = cualquier punto sobre la
   línea más cercana** (proyección al elemento), como ORIPA.
   - **NO hay familia de 22.5°**: las líneas a 22.5° por los nodos de la
     rejilla son infinitas (pendiente irracional respecto al retículo), así que
     no forman un retículo limpio. El 22.5° se cubre con el snap ANGULAR al
     dibujar (que ya proyecta la dirección a múltiplos de 22.5°). Decisión
     matemática, no de alcance.
3. **Colores de ORIPA** (7.2) sobre el lienzo oscuro: montaña ROJO, valle AZUL
   (se conservan, ya coincidían con el 3D), auxiliar/referencia GRIS, selección
   VERDE, corte PÚRPURA (cross-line de ORIPA), borde a alto contraste.
4. **UI enfocada en el papel** (7.3): se retira el panel derecho de acciones;
   una barra COMPACTA superior lleva menús (Archivo/Insertar/IA/Ayuda) + los
   controles esenciales del flujo; la IA y los presets ceden pantalla al papel
   dentro del menú «IA». Cada acción tiene UNA superficie primaria (barra o
   menú), verificado por test; el command palette (Ctrl+K) sigue exponiendo
   todo.
5. **Herramientas de construcción de ORIPA** (7.4) sobre los axiomas: incentro
   de triángulo y entrada por valor (longitud+ángulo), más un modo de salida
   que permite que O1–O7/incentro/valor generen CREASES montaña/valle además de
   referencias. Se generaliza el resultado a `Construction { Line | Segment }`.

## Justificación

- El rendimiento es un requisito de primer orden: el snap de rejilla es O(1)
  analítico (independiente del nº de elementos) y el render de rejilla es O(nº
  de divisiones), no O(nº de elementos). La validación en vivo sigue cacheada
  por huella (ADR-0005 / 6.9). Un documento de cientos de líneas snapea y
  valida sin degradar (test de escala).
- Se toma de ORIPA lo que es estándar y funciona (colores, rejilla como
  vértices virtuales, Ctrl-sobre-línea, modos de construcción, foco en el
  papel) y se innova donde mejora la productividad (papel rectangular,
  diagonales como familia con snap a centros de celda, layout de barra
  compacta) — sin copiar su límite de papel cuadrado ni su stack.

## Consecuencias

- `GridFamilies` y `Paper::Rect` viajan con el proyecto (`serde(default)`: los
  proyectos previos cargan sin cambios).
- El catálogo de acciones (`ui_panel`) gana una `Surface` por acción; el
  contrato "un botón por acción" pasa a "una superficie primaria por acción".
- Límite conocido: en documentos de MILES de elementos, la validación en vivo
  durante un arrastre (que muta el documento cada frame) recomputa el
  planarizado — coste pre-existente, mitigado por el cache fuera del arrastre.
  Un presupuesto para ese caso extremo (validación incremental) queda como
  trabajo futuro.
