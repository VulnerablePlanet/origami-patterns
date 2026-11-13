//! Figura final calculada: z por punto del overlay (cambio `estado-plano-con-capas`, F2).
//!
//! Es ADITIVO: no toca `layer_order`, `LayerCertificate`, `box_pleating`, `design` ni la
//! física. Solo `+ − × ÷ √` y orden determinista (invariante I7: sin trascendentes ni
//! `HashMap`), vigilado por `engine/tests/flat_portability_test.rs`.
//!
//! # Qué calcula
//!
//! El estado plano con capas de F1 dice, en cada celda del overlay, qué cara está encima de
//! cuál. La figura final da a cada punto del papel una altura `z = k·grosor` con `k` ENTERO,
//! de modo que las caras apiladas no se atraviesen y el papel siga continuo:
//!
//! * un NODO es un punto del overlay más un punto de PAPEL (un vértice del patrón, un punto de
//!   un pliegue compartido por dos caras, o un punto interior de una cara): las caras que
//!   comparten el punto de papel comparten nodo y, por tanto, altura;
//! * en cada punto del overlay, los pares CONSECUTIVOS de la pila de cada celda incidente dan
//!   aristas «abajo → arriba» entre nodos; las componentes fuertemente conexas (un pellizco: el
//!   papel toca otra capa en un pliegue) se colapsan a igualdad y el camino más largo del
//!   grafo condensado da `k` (sin LP ni Bellman-Ford);
//! * cada celda se triangula una vez, de forma conforme, y todas sus caras la comparten; donde
//!   un par consecutivo de la pila queda sin separación en las tres esquinas de un triángulo,
//!   se añade un punto de Steiner (el centroide) con pila estricta, para que las capas no
//!   queden coplanares y solapadas.
//!
//! Las posiciones `(x, y)` son las del overlay (las del estado plano plegado); solo cambia `z`.

pub mod job;
pub mod thickness;
pub mod triangulate;
pub mod verify;
pub mod zfield;

pub use job::{
    FinalFigure, FinalFigureFailure, FinalFigureJob, FinalFigureOutcome, FinalFigureParams,
    FinalPhase, FinalStatus,
};
pub use thickness::{figure_bar_strain, paper_thickness};
pub use verify::{
    certify_figure, figure_self_intersects, verify_strata, StrataViolation, StrataViolationKind,
};
pub use zfield::{
    build_flat_figure, build_flat_figure_split, build_flat_figure_with, FigureNode, FigureOptions,
    FigureStats,
    FigureTriangle, FlatFigure, PaperRef, ZFieldError, ZNote,
};
