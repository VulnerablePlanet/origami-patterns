//! Núcleo PURO del editor profesional de crease patterns (Fase 6.1).
//!
//! Este crate es la generalización del `EditorSketch` de la Fase 4.1 a un
//! documento CAD completo, siguiendo la especificación de
//! `research/Next-Generation Computational Origami Platform – Research
//! Study.md` y el patrón arquitectónico del repo: la lógica vive en módulos
//! puros sin ventana ni ECS (testeables headless); `client` solo adapta.
//!
//! - [`document`] — el [`EditorDocument`](document::EditorDocument): capas,
//!   grupos, guías, elementos con ID estable (creases M/V y líneas de
//!   referencia), y la conversión a `CreasePattern` delegada ÍNTEGRA en
//!   `engine::planar::planarize` (los vértices interiores y las caras son
//!   EMERGENTES — base de la edición no destructiva).
//! - [`selection`] — modelo de selección 2D multi-elemento con semántica DCC
//!   (la misma de `client/src/selection.rs` para el 3D: click reemplaza,
//!   modificador alterna, click en vacío limpia, rubber-band añade).
//! - [`snapping`] — motor de snapping de HERRAMIENTA: rejilla, extremos,
//!   puntos medios, intersecciones, guías y ángulos. Decisión arquitectónica
//!   (cambio deliberado respecto a 4.1, documentada en `document`): el snap
//!   se aplica en la herramienta al capturar input, NUNCA al insertar en el
//!   documento — un documento que cuantizara destruiría geometría importada
//!   fuera de rejilla (p. ej. un Miura de la gramática).
//! - [`import`] — importador `CreasePattern → EditorDocument` (la dirección
//!   que NO existía): permite editar presets, candidatos del VAE y archivos
//!   FOLD (6.5) como documentos.
//! - [`paper_cut`] — corte DESTRUCTIVO del contorno: partir la hoja con una
//!   línea. Convive con el kirigami de ADR-0003 por GEOMETRÍA y sin modos: de
//!   borde a borde recorta el papel, interior sigue siendo ranura.
//! - [`round`] — papel REDONDO: un polígono regular de muchos lados, con su rejilla radial y la
//!   simetría alrededor del centro.
//! - [`axioms`] — los siete axiomas de Huzita-Justin (O1–O7) como resolvedores
//!   geométricos puros: las herramientas «plegar A sobre B» del editor generan
//!   con ellos líneas de REFERENCIA (nunca pliegues), al estilo de ORIPA.

pub mod assign_apply;
pub mod assign_plan;
pub mod axiom_tool;
pub mod axioms;
pub mod constraints;
pub mod curve;
pub mod document;
pub mod flaps;
pub mod generators;
pub mod grid_inference;
pub mod import;
pub mod paper_cut;
pub mod proposals;
pub mod round;
pub mod selection;
pub mod snapping;
pub mod stage;
pub mod tree_edit;
pub mod tree_lines;
pub mod tree_ops;
pub mod tree_parts;
pub mod tree_sketch;
pub mod tree_templates;
