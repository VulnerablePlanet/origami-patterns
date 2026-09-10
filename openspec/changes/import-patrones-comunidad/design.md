# Design: Importar patrones de la comunidad (.cp y FOLD)

## Technical Approach

Cinco frentes ADITIVOS. `formats` sigue puro (string ↔ tipos, sin filesystem);
`editor-core` gana el fallback de papel y un módulo de inferencia de rejilla;
`client` cablea una entrada única. Todo compila a `wasm32` — cero dependencias
nuevas, fracciones continuas y m.c.m. con aritmética entera propia.

## Architecture Decisions

### Decisión 1 (BLOQUEANTE): cómo se expresa «rejilla apagada»

| Opción | Compatibilidad | Veredicto |
|---|---|---|
| `enum` en la clave `grid` | Cambia el TIPO de una clave YA escrita en disco: los proyectos ≥7.1 llevan `grid:{v,h,d}` y no deserializan como enum | Rechazada |
| `Option<GridFamilies>` en `grid` | El campo NO tiene `skip_serializing_if`: todo proyecto guardado desde 7.1 escribe la clave, y uno intacto lleva `{0,0,0}` — hoy HEREDAR, pasaría a APAGADA. Rompe en SILENCIO | Rechazada |
| Rebasear el 0 + migración | SÍ hay de qué colgarla — `ProjectFile.version: u32` existe (`formats/src/project.rs:53`, `PROJECT_VERSION = 1`) y `load_project` la comprueba (`:79`). Se rechaza por OTRA razón: rebasear el 0 a «apagada» deja a «heredar» sin codificación, así que el tercer estado sigue haciendo falta — la migración añade un salto de versión y código de compatibilidad sin eliminar el problema | Rechazada |
| **Campo nuevo `grid_off: bool`, `#[serde(default)]`** | Ausente → `false` → comportamiento BIT A BIT idéntico | **Elegida** |

**Choice**: almacenamiento en DOS campos (`grid_families` intacto en la clave
`grid` + `grid_off` nuevo); API pública en UN tipo honesto.

```rust
pub enum GridSpec { Inherit, Off, Explicit(GridFamilies) }
pub fn grid_spec(&self) -> GridSpec;
pub fn set_grid_spec(&mut self, spec: GridSpec);
```

**Rationale**: el par de campos es un DETALLE DE CODIFICACIÓN, no el modelo —
el estado ilegal (`grid_off && !families.is_empty()`) es inalcanzable por la
API y `check_integrity` lo RECHAZA para el archivo editado a mano. `Off` hace
que `grid_families()` devuelva ceros → `grid_steps()` da tres `None` → el
render no pinta y el snap no engancha, sin tocar a los llamadores
(`snapping.rs:196,285` ya contemplan `None`). `set_grid_divisions(0)` sigue
siendo `Err`: 0 no es una BASE válida para heredar, y el test `:1541` queda
verde sin tocarlo. Apagar es una decisión del `GridSpec`, no una cuenta.

### Decisión 2: papel por caja envolvente — ESTRICTO por defecto

`document_from_crease_pattern` conserva su firma y su error
`UnsupportedPaperShape`. La caja envolvente entra por una función nueva
`document_from_crease_pattern_with(cp, &ImportOptions)` con
`paper_fallback: PaperFallback::{Strict, BoundingBox}`. Presets
(`presets.rs:181`) y candidatos del VAE (`editor_ui.rs:1067`) no cambian ni de
comportamiento ni de línea: ahí un CP sin borde es un BUG del generador, no un
archivo ajeno. `ImportOutcome { document, notes: Vec<ImportNote> }` devuelve
`PaperInferred { from_bbox: true }` y la UI lo DICE: la caja no es el papel si
el patrón no llega al borde.

### Decisión 3: inferencia de rejilla

| Punto | Resolución |
|---|---|
| Tolerancia | `GRID_TOLERANCE = 1e-6` RELATIVA a la extensión. NO reusar `import::RELATIVE_TOLERANCE` (1e-9): esa decide «es el mismo papel»; ésta absorbe el redondeo decimal de ficheros ajenos (`0.333333`) |
| Tope | Denominador ≤ 512 por coordenada; m.c.m. con `checked_mul` y corte al pasar 512 |
| Desbordamiento / 22.5° | No se inventa: la familia queda en 0 y sale `GridNote::NoGridDetected { axis, reason }`. `GridSpec::Off` si ninguna familia sobrevive — POR ESO la Decisión 1 es bloqueante |

### Decisión 4: frames y unidades FOLD

Resolución de frame: `file_frames[i]` con `frame_inherit` + `frame_parent`
resuelve campo a campo contra el padre (raíz = objeto de nivel superior), con
detección de ciclos. Se elige el primer frame cuyo `frame_classes` contenga
`creasePattern`, si no el frame 0, si no la raíz. `edges_assignment` pasa a
OPCIONAL: ausente → todo `"U"` → `Flat` (ya soportado en `:122`).
`frame_unit` NO se falsea: el documento no tiene campo físico y el PDF declara
el tamaño IMPRESO, no el del fichero. Se normaliza la geometría y la unidad
declarada sale como `ImportNote::DeclaredUnit(String)`. Límite declarado.

### Decisión 5: `.cp` — el mapa verificado

`0→Flat, 1→Border, 2→Mountain, 3→Valley, 4→Flat, 9→ignorado, resto→Flat`.
`CUT`(1) de ORIPA es el CONTORNO: mapearlo a nuestro `Cut` daría
`CutAtInteriorVertex` o un plegado mal en silencio. Tolerancia como el cargador
de ORIPA: código desconocido cae a AUX, no aborta. Solo abortan la línea con
≠5 tokens o número no parseable.

### Decisión 6: despacho de UI

`FileAction::ImportPattern` sustituye a `ImportFold` (menú: «Importar
patrón…»). Filtro nativo `["fold","cp"]`. El olfateo es AUTORIDAD por encima de
la extensión y resuelve también el pegado en wasm: primer carácter no blanco
`{` → FOLD; si no, primer token entero pequeño → `.cp`. `PasteImportRes.as_project`
pasa de `bool` a `IncomingKind { Project, Pattern }`.

## Data Flow

    .fold ─┐                     ┌─ frames+unit ─┐
           ├─ sniff ─→ formats ──┤               ├─→ CreasePattern
    .cp  ──┘                     └─ OriLine.Type ┘         │
                                                            ▼
          UI notes ←── ImportOutcome ←── editor_core::import ──→ grid_inference
                                              │                      │
                                              └──→ EditorDocument ←── GridSpec

## File Changes

| File | Action | Description |
|---|---|---|
| `editor-core/src/document.rs` | Modify | `GridSpec`, `grid_off`, `check_integrity` |
| `editor-core/src/import.rs` | Modify | `ImportOptions`, `ImportOutcome`, bbox |
| `editor-core/src/grid_inference.rs` | Create | Fracciones continuas → `GridFamilies` |
| `formats/src/fold.rs` | Modify | Frames, unidad, asignación opcional |
| `formats/src/cp.rs` | Create | Parser `.cp` |
| `client/src/file_io.rs`, `ui.rs`, `editor_panels.rs` | Modify | Despacho, olfateo, control «sin rejilla» |

## Testing Strategy

| Layer | Test (nombra la garantía) |
|---|---|
| Unit | `un_proyecto_sin_grid_off_hereda_como_siempre`, `apagar_la_rejilla_no_es_cero_divisiones`, `grid_off_con_familias_explicitas_es_integridad_rota`, `zero_divisions_turns_a_single_family_off` (intacto) |
| Unit | `sin_borde_estricto_sigue_fallando`, `la_caja_envolvente_avisa_de_que_es_inferida` |
| Unit | `rejilla_de_16_se_infiere_16`, `a_22_5_grados_se_declara_sin_rejilla`, `mcm_por_encima_del_tope_no_inventa_rejilla` |
| Unit | `fold_sin_edges_assignment_abre`, `frame_inherit_ciclico_no_cuelga`, `frame_unit_se_reporta_no_se_finge` |
| Unit | `cut_de_oripa_es_border_no_cut`, `codigo_desconocido_cae_a_flat` |
| Integration | `formats/tests/pattern_import_test.rs`: `.cp` real → documento plegable; round-trip FOLD sin regresión. NO en `editor-core/tests`: eso exigía un `dev-dependency` de `editor-core` sobre `formats` — un ciclo que invierte la capa (ver `3e50f76`) |

## Migration / Rollout

Sin migración. `grid_off` ausente es el estado de todos los archivos
existentes. Rollback por reversión de commit, uno por frente.

## Open Questions

- [ ] ¿El aviso de papel inferido es una nota de estado o un modal? (UX, no bloquea la implementación.)
