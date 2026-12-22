//! Del ÁRBOL al patrón por plegado global en rejilla (OpenSpec `arbol-a-patron-rejilla`).
//!
//! A diferencia de [`crate::design`], que rellena por separado cada región del papel y luego
//! tiene que hacer coincidir los bordes, aquí se define de una vez cómo se pliega TODO el papel:
//!
//! 1. [`lengths`]: las longitudes del árbol pasan a unidades enteras de rejilla.
//! 2. [`placement`]: cada punta va a un nodo de la rejilla, a una distancia `max(|dx|,|dy|)` de
//!    las demás no menor que la que tienen en el árbol. Se prueban varias, cediendo papel poco
//!    a poco.
//! 3. [`folding`]: el plegado de cada celda sale de una fórmula cerrada; los pliegues son las
//!    líneas donde la fórmula cambia.
//! 4. [`layers`]: montes, valles y orden de capas a la vez, EXIGIENDO que cada punta se pueda
//!    mover sin arrastrar a otra.
//!
//! Todo es aritmética entera hasta el patrón final: la misma entrada da el mismo patrón en
//! cualquier plataforma. Módulo puro, sin reloj ni hilos: quien llama decide cuándo parar.
//!
//! Nada se entrega sin certificado: el orden de capas se vuelve a comprobar con
//! [`layers::Layers::check`], que no comparte código con la búsqueda, y el patrón pasa
//! [`diagnose_flat`]. Si no se consigue, sale un [`GridDesignError`] con la causa.

pub mod folding;
pub mod layers;
pub mod lengths;
pub mod placement;

use crate::cp::CreasePattern;
use crate::flat_diagnosis::{diagnose_flat, DiagnoseConfig, FlatVerdict};
use crate::planar::{planarize, PlanarError};
use crate::tree::{NodeId, Tree};
use nalgebra::Point2;

pub use folding::Folding;
pub use layers::{LayerFailure, Layers};
pub use lengths::GridTree;
pub use placement::{place, Placement, Style};

/// Colocaciones por vuelta, y cuántas de ellas son compactas.
const ROUND: usize = 32;
const COMPACT: usize = 6;

/// Cuánto se insiste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridDesignOptions {
    /// Colocaciones distintas que se prueban como mucho.
    pub placements: usize,
    /// Conflictos del solucionador de capas por colocación. Cuenta trabajo, no tiempo: el
    /// resultado no depende de la máquina.
    pub conflicts: u64,
    pub seed: u64,
}

impl Default for GridDesignOptions {
    fn default() -> Self {
        GridDesignOptions { placements: 640, conflicts: 4_000, seed: 1 }
    }
}

/// Por qué no hay patrón.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum GridDesignError {
    #[error("el lado del papel debe ser finito y mayor que cero ({0})")]
    InvalidPaper(f64),
    #[error("el árbol necesita una rejilla de más de {max} unidades de lado")]
    TooLarge { max: i32 },
    #[error(
        "ninguna de las {tried} colocaciones probadas tiene un orden de capas; la última: {last}"
    )]
    NoLayers { tried: usize, last: LayerFailure },
    #[error("cancelado")]
    Cancelled,
    /// Un fallo NUESTRO, no del árbol: la construcción garantiza que no ocurre.
    #[error("error interno del diseño en rejilla: {0}")]
    Internal(String),
}

impl From<PlanarError> for GridDesignError {
    fn from(e: PlanarError) -> Self {
        GridDesignError::Internal(format!("{e:?}"))
    }
}

/// Un patrón terminado y certificado.
#[derive(Debug, Clone)]
pub struct GridDesign {
    /// El patrón, con montes y valles, en un papel del lado pedido.
    pub pattern: CreasePattern,
    /// Lado del papel en unidades de rejilla.
    pub grid: i32,
    /// Las puntas del árbol y dónde cae cada una en el papel.
    pub tips: Vec<(NodeId, Point2<f64>)>,
    /// Mayor error relativo de longitud de un hueso al pasar a unidades enteras.
    pub length_error: f64,
    /// Colocaciones que hicieron falta.
    pub tried: usize,
    /// Conflictos del solucionador en total.
    pub conflicts: u64,
    pub folding: Folding,
    pub layers: Layers,
}

/// Diseña el patrón de `tree` en un papel cuadrado de lado `paper`.
///
/// `keep_going` se consulta a menudo; si devuelve `false`, sale [`GridDesignError::Cancelled`].
pub fn design_on_grid(
    tree: &Tree,
    paper: f64,
    options: &GridDesignOptions,
    keep_going: &mut dyn FnMut() -> bool,
) -> Result<GridDesign, GridDesignError> {
    if !paper.is_finite() || paper <= 0.0 {
        return Err(GridDesignError::InvalidPaper(paper));
    }
    let grid_tree = GridTree::new(tree);
    let mut conflicts = 0;
    let mut last = LayerFailure::Budget;
    let mut smallest =
        |style| place(&grid_tree, style, 0, options.seed, keep_going).map(|p| p.grid);
    let (compact, border) = (smallest(Style::Compact)?, smallest(Style::Border)?);
    for k in 0..options.placements.max(1) {
        let seed = options.seed.wrapping_add(k as u64);
        // Vueltas de `ROUND` colocaciones; en cada una se cede una unidad más de papel.
        let (style, grid) =
            if k % ROUND < COMPACT { (Style::Compact, compact) } else { (Style::Border, border) };
        let placement = place(&grid_tree, style, grid + (k / ROUND) as i32, seed, keep_going)?;
        let folding = Folding::new(&grid_tree, &placement).map_err(GridDesignError::Internal)?;
        match layers::solve(&grid_tree, &folding, options.conflicts, keep_going) {
            Ok((layers, spent)) => {
                conflicts += spent;
                layers.check(&grid_tree, &folding).map_err(GridDesignError::Internal)?;
                let pattern = pattern(&folding, &layers, paper)?;
                let unit = paper / f64::from(placement.grid);
                let tips = grid_tree
                    .leaves
                    .iter()
                    .zip(&placement.tips)
                    .map(|(&n, &[x, y])| (n, Point2::new(f64::from(x), f64::from(y)) * unit))
                    .collect();
                return Ok(GridDesign {
                    pattern,
                    grid: placement.grid,
                    tips,
                    length_error: grid_tree.length_error,
                    tried: k + 1,
                    conflicts,
                    folding,
                    layers,
                });
            }
            Err((LayerFailure::Cancelled, _)) => return Err(GridDesignError::Cancelled),
            Err((why, spent)) => {
                conflicts += spent;
                last = why;
            }
        }
    }
    Err(GridDesignError::NoLayers { tried: options.placements.max(1), last })
}

/// El patrón con sus montes y valles, comprobado.
fn pattern(
    folding: &Folding,
    layers: &Layers,
    paper: f64,
) -> Result<CreasePattern, GridDesignError> {
    // Se planariza en enteros y se escala después: así ningún cruce se recalcula con ruido.
    let mut cp = planarize(f64::from(folding.side), &folding.strokes(Some(layers)))?;
    let diagnosis = diagnose_flat(&cp, &DiagnoseConfig::default());
    if diagnosis.verdict != FlatVerdict::Flat {
        return Err(GridDesignError::Internal(format!(
            "el patrón no pliega plano: {:?}",
            diagnosis.issues.first()
        )));
    }
    let unit = paper / f64::from(folding.side);
    for v in &mut cp.vertices {
        v.position *= unit;
    }
    Ok(cp)
}
