//! I/O del editor profesional (Fase 6.5), PURO (sin Bevy, sin filesystem:
//! este crate convierte ENTRE representaciones — string ↔ tipos; leer y
//! escribir archivos/localStorage es del adaptador de `client`).
//!
//! La comparativa de los cinco importadores —qué familia de patrón admite
//! cada uno, qué infiere y qué rechaza— está en `docs/import-formats.md`.
//!
//! - [`detect`] — clasifica unos bytes por su CONTENIDO (firmas y forma del
//!   texto) ANTES de elegir importador: soportado, reconocido-pero-no-soportado
//!   (con motivo y sugerencia concretos) o desconocido. Puro, sin pánico, wasm32.
//!   El orden de decisión está en su doc-comment.
//! - [`registry`] — el REGISTRO de importadores: el punto único por el que entra un
//!   archivo (`Registry::import`). Cada formato soportado es un `Importer` en
//!   [`importers`]; añadir uno es un módulo y una entrada. Ver su doc-comment.
//! - [`cp`] — el formato `.cp` de ORIPA: texto plano, un segmento por línea,
//!   sin cabecera. La trampa: `CUT` de ORIPA (código 1) es el CONTORNO del
//!   papel (`Border`), no el `Cut` (kirigami) de este proyecto — ver el
//!   doc-comment del módulo.
//! - [`fold`] — el formato FOLD (Demaine/Ku/Lang), el estándar de facto de
//!   intercambio (ORIPA, Rabbit Ear, Origami Simulator). Export siempre
//!   bien formado; import TOLERANTE con variantes laxas reales (coordenadas
//!   3D, `edges_assignment` en minúscula, sin caras, "U" de no-asignada).
//! - [`style`] — el convenio visual de los exports, en los dos medios en que
//!   la comunidad publica un CP: `Color` (la leyenda de ORIPA, calcada) y
//!   `Print` (todo negro, montaña sólida y valle discontinuo, que sobrevive a
//!   una impresora B/N). Lo comparten SVG, PDF e imagen.
//! - [`svg`] — export del patrón como SVG autocontenido.
//! - [`pdf_import`] — la vuelta del PDF: el formato en que la comunidad
//!   distribuye patrones de verdad (Lang publica SOLO PDF). Vectorial, asi que
//!   la geometria es exacta; el GUION distingue montana de valle cuando el
//!   color no cae en ninguna leyenda conocida.
//! - [`raster_import`] — patrones RASTERIZADOS EN REJILLA (PNG): la rejilla
//!   se detecta y cada arista se clasifica por el color de sus pixeles. NO es
//!   un importador de imagenes cualquiera — ver sus limites.
//! - [`reconstruct`] — reconstrucción por pasos de un patrón en rejilla desde su imagen,
//!   tolerante a trazo fino y color apagado. Todavía no la usa la app.
//! - [`svg_import`] — la vuelta: SVG → patrón, por color de trazo. Cierra el
//!   círculo de [`svg`] y abre la puerta a lo dibujado en Inkscape.
//! - [`raster`] — export a PNG para compartir y pegar (foro, mensaje,
//!   miniatura). Para imprimir está el PDF, que es vectorial.
//! - [`pdf`] — export imprimible: página, márgenes, leyenda y la ESCALA física
//!   declarada, sin la cual un patrón no se puede plegar. Escrito a mano, sin
//!   dependencias (ver el módulo).
//! - [`project`] — el archivo de proyecto `.origami`: documento completo
//!   (capas/grupos/guías/referencias) + metadatos + preferencias de vista.
//!   La carga re-valida SIEMPRE la integridad (`check_integrity`): un
//!   archivo editado a mano jamás cuela invariantes rotos.

pub mod conventions;
pub mod cp;
mod curves;
mod dashes;
pub mod detect;
mod exact_json;
pub mod fold;
pub mod importers;
mod paper_edge;
pub mod pdf;
pub mod pdf_import;
pub mod project;
pub mod raster;
pub mod raster_import;
pub mod reconstruct;
pub mod registry;
pub mod style;
pub mod svg;
pub mod svg_import;
