# ADR-0004 — Persistencia por archivos (no SQLite), FOLD como intercambio

- **Estado:** aceptada (Fase 6.5, 2026-07-22; decisión de producto tomada en
  la planificación de Fase 6). **Los puntos 3 y 4 quedan ENMENDADOS por el
  [ADR-0013](0013-almacen-local-de-proyectos.md)** (almacén local de proyectos);
  los puntos 1 y 2 siguen vigentes.
- **Contexto:** la investigación (§4, §10) propone **SQLite** (`rusqlite`)
  para el almacenamiento de proyectos. El flujo diario del proyecto es el
  visor WEB (`trunk serve` → navegador), y `rusqlite` **no compila a
  `wasm32-unknown-unknown`** (enlaza C nativo). La investigación (§1, §4)
  también identifica el formato **FOLD** (Demaine/Ku/Lang) como el estándar
  de intercambio de facto — ORIPA, Rabbit Ear, Origami Simulator lo hablan.

## Decisión

1. **Proyectos = archivos** `.origami` (JSON versionado con el documento
   completo del editor + metadatos + preferencias de vista), no SQLite.
2. **FOLD 1.2 como interoperabilidad**: import tolerante / export bien
   formado. **SVG** para el patrón como imagen.
3. **Persistencia por plataforma** *(enmendado por el ADR-0013: en escritorio ya no
   hay un diálogo y un autosave global, sino un almacén de proyectos; la web
   conserva lo siguiente hasta su propio almacén)*, sobre el mismo crate puro `formats`
   (string ↔ tipos):
   - **Nativo**: diálogos `rfd` bloqueantes + `std::fs`; autosave a
     `origami-autosave.origami`.
   - **WASM**: exportar = descarga del navegador (Blob + anchor);
     abrir/importar = ventana de PEGADO del JSON; autosave a `localStorage`.
4. **Autoguardado con recuperación explícita** *(enmendado por el ADR-0013: en
   escritorio el autoguardado es el de cada proyecto y el autosave global se migra
   a «Recuperado»; la web conserva este diálogo hasta su propio almacén)*: cada 20 s se persiste el
   documento si cambió; al arrancar, si hay un autosave con contenido, un
   diálogo ofrece recuperarlo o descartarlo — **nunca** se restaura en
   silencio.

## Justificación

- Un backend que solo funciona en el build nativo dejaría el flujo diario
  (navegador) sin persistencia; mantener dos backends desde el día uno es
  coste sin valor a esta escala.
- Los archivos son committeables, diffeables y compartibles sin servidor —
  el proyecto no tiene (ni el editor necesita) un backend con estado.
- El PEGADO en wasm evita el glue asíncrono frágil de `<input type=file>` +
  `FileReader` sin perder capacidad real (el usuario ya tiene el JSON).
- **La carga re-valida SIEMPRE** (`EditorDocument::check_integrity`): serde
  no garantiza invariantes y un archivo editado a mano no debe colar
  geometría rota — mismo principio que la puerta de validación del 3D.

## Consecuencias

- `SegmentAssignment` (engine) y los tipos del documento (editor-core)
  derivan serde. `Cut` (6.2) mapea a `"C"` en FOLD.
- `ViewPrefs` viaja con el proyecto: reabrir restaura zoom/paneo (6.4).
- Cargar un proyecto/FOLD resetea el historial con el documento cargado
  (mismo criterio de documento-nuevo que candidatos/presets).
- SQLite queda como posible capa FUTURA solo-nativa (multiproyecto pesado)
  si algún día se justifica; no bloquea nada hoy.
- El PostgreSQL existente (Fase 3) sigue siendo para las sesiones del VAE,
  no para los proyectos del editor — son cosas distintas.
