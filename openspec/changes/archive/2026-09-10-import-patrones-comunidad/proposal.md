# Proposal: Importar patrones de la comunidad (.cp y FOLD)

## Intent

Solo se abre FOLD, y solo si viene perfecto: se exige `edges_assignment`
(OPCIONAL en FOLD 1.2), se ignoran `file_frames` y `frame_unit`, y
`document_from_crease_pattern` exige UN lazo `Border`. Los `.cp` de ORIPA ni se
leen. Patrones VÁLIDOS se rechazan, y los que entran heredan la rejilla del
documento abierto (`file_io.rs:341`) — nadie la infiere.

## Scope

### In Scope
- Papel por CAJA ENVOLVENTE alineada a ejes cuando no hay lazo `Border`.
- Rejilla por fracciones continuas + m.c.m. por eje → `GridFamilies`.
- Los cuatro defectos FOLD: `edges_assignment` opcional, `file_frames`/
  `frame_inherit`/`frame_parent`, `frame_unit`, `vertices_coords` heredable.
- Parser `.cp` con la tabla `OriLine.Type`, tolerante como ORIPA.
- Una entrada «Importar patrón…»: despacho por extensión y por olfateo.

### Out of Scope
- `.opx` (fase futura: sin esquema publicado; ORIPA ya exporta `.cp` y FOLD).
- EXPORTAR a `.cp`/`.opx` — el export FOLD ya cubre el intercambio.
- Código 9 (`CUT_MODEL`): corta el MODELO plegado, no el papel.

## Capabilities

### New Capabilities
- `pattern-import`: importar FOLD/`.cp` a documento editable; despacho, tolerancia, errores explicables.
- `paper-inference`: deducir el contorno cuando el fichero no lo marca.
- `grid-inference`: deducir `GridFamilies`, o declarar que NO hay rejilla.

### Modified Capabilities
None — `openspec/specs/` está vacío; es el primer cambio.

## Approach

Cinco frentes. A y B son ~70 % del esfuerzo y el valor; D es casi gratis tras A.

| # | Frente | Crate |
|---|--------|-------|
| A | Papel por caja envolvente (fallback sin `Border`) | `editor-core` |
| B | Normalizar a [0,1] → fracciones continuas (tope 512) → m.c.m. por eje | `editor-core` |
| C | Los cuatro defectos FOLD | `formats` |
| D | Parser `.cp` | `formats` |
| E | Cableado de UI | `client` |

TRAMPA VERIFICADA: `CUT` (1) de ORIPA es el CONTORNO → nuestro `Border`, NO
nuestro `Cut` (kirigami). Mapear por el nombre da `CutAtInteriorVertex` o un
patrón que pliega mal en silencio. Mapeo: 0→Flat, 1→Border, 2→Mountain,
3→Valley, 4→Flat, 9→ignorado, resto→Flat.

## Affected Areas

| Area | Impact | Description |
|------|--------|-------------|
| `formats/src/fold.rs` | Modified | Frames, unidades, asignación opcional |
| `formats/src/cp.rs` | New | Parser `.cp` |
| `editor-core/src/import.rs` | Modified | Fallback de papel |
| `editor-core/src/grid_inference.rs` | New | Fracciones continuas → `GridFamilies` |
| `client/src/file_io.rs`, `ui.rs` | Modified | Entrada única multi-formato |

## Risks

| Risk | Likelihood | Mitigation |
|------|------------|------------|
| «Apagar la rejilla» NO se puede expresar hoy: `set_grid_divisions(0)` se RECHAZA (`document.rs:491`, test `:1541`) y `GridFamilies` a ceros significa HEREDAR, no apagar | High | Resolverlo en `design`. No falsear un valor |
| Patrones a 22.5° sin rejilla (ADR-0006) | High | LÍMITE DECLARADO con test; decirlo, nunca fingirla |
| La caja envolvente no es el papel si el patrón no llega al borde | Med | Elección deliberada por predecible; test y aviso en UI |
| `frame_unit` en mm + export PDF a escala física → escala FALSA | Med | Normalizar al importar; test por unidad |
| m.c.m. explota con coordenadas irracionales | Med | Tope 512; si se pasa, no hay rejilla |

## Rollback Plan

Un commit ADITIVO por frente. A/B/C no cambian firmas públicas: revertir basta.
D es un módulo nuevo (borrar `cp.rs` y su `mod`). E es la única puerta de
usuario: revertirlo deja los frentes inertes sin romper nada. Sin migración ni
cambio de formato de proyecto — no hay estado que deshacer.

## Dependencies

Ninguna nueva. RESTRICCIÓN DURA: `formats` y `editor-core` siguen Rust puro sin
C nativo (`client` compila a `wasm32-unknown-unknown`); fracciones continuas y
m.c.m. a mano, con aritmética entera.

## Success Criteria

- [ ] Un FOLD sin `edges_assignment` abre sin error.
- [ ] Un FOLD multi-frame abre leyendo el frame correcto.
- [ ] Un FOLD en mm importa a la misma escala física que uno en unidades.
- [ ] Un `.cp` sin contorno marcado abre con el papel inferido.
- [ ] Un `.cp` con líneas `CUT` produce `Border`, nunca `Cut`.
- [ ] Rejilla de 16 se infiere 16; a 22.5° se declara «sin rejilla» y se DICE.
- [ ] Cada límite declarado tiene un test nombrado por la garantía que protege.
- [ ] `cargo test --workspace --exclude client --profile ci` en verde.
