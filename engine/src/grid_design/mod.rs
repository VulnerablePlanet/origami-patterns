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

/// Colocaciones por vuelta: muchas con pocas puntas, donde cada una son milisegundos, y menos
/// cuantas más haya. Buscar más ahorra papel; pasado este punto, medido, ya casi nada.
fn round(tips: usize) -> usize {
    (400 * 8 * 8 * 8 / tips.pow(3).max(1)).clamp(32, 400)
}

/// Una de cada tantas colocaciones es compacta.
const COMPACT_EVERY: usize = 8;

/// Cuánto se insiste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridDesignOptions {
    /// Unidades de papel que se ceden como mucho sobre la rejilla más pequeña.
    pub extra_grid: usize,
    /// Conflictos del solucionador de capas por colocación. Cuenta trabajo, no tiempo: el
    /// resultado no depende de la máquina.
    pub conflicts: u64,
    pub seed: u64,
}

impl Default for GridDesignOptions {
    fn default() -> Self {
        GridDesignOptions { extra_grid: 20, conflicts: 4_000, seed: 1 }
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

/// El diseño como trabajo REANUDABLE: cada [`GridDesigner::step`] prueba una colocación, de
/// milisegundos a unas décimas de segundo. Lo usa quien no puede bloquear su hilo.
#[derive(Debug, Clone)]
pub struct GridDesigner {
    tree: GridTree,
    paper: f64,
    options: GridDesignOptions,
    /// La rejilla más pequeña de cada estilo; se busca en el primer paso.
    smallest: Option<[i32; 2]>,
    tried: usize,
    conflicts: u64,
    last: LayerFailure,
}

impl GridDesigner {
    pub fn new(
        tree: &Tree,
        paper: f64,
        options: GridDesignOptions,
    ) -> Result<GridDesigner, GridDesignError> {
        if !paper.is_finite() || paper <= 0.0 {
            return Err(GridDesignError::InvalidPaper(paper));
        }
        Ok(GridDesigner {
            tree: GridTree::new(tree),
            paper,
            options,
            smallest: None,
            tried: 0,
            conflicts: 0,
            last: LayerFailure::Budget,
        })
    }

    /// Un paso. `None` = hay que seguir. `keep_going` se consulta a menudo; si devuelve `false`,
    /// sale [`GridDesignError::Cancelled`].
    pub fn step(
        &mut self,
        keep_going: &mut dyn FnMut() -> bool,
    ) -> Option<Result<GridDesign, GridDesignError>> {
        self.advance(keep_going).transpose()
    }

    fn advance(
        &mut self,
        keep_going: &mut dyn FnMut() -> bool,
    ) -> Result<Option<GridDesign>, GridDesignError> {
        let seed = self.options.seed;
        let [compact, border] = match self.smallest {
            Some(s) => s,
            None => {
                let mut find =
                    |style| place(&self.tree, style, 0, seed, keep_going).map(|p| p.grid);
                *self.smallest.insert([find(Style::Compact)?, find(Style::Border)?])
            }
        };
        let k = self.tried;
        if k >= (self.options.extra_grid + 1) * round(self.tree.leaves.len()) {
            return Err(GridDesignError::NoLayers { tried: k, last: self.last });
        }
        // Por vueltas; en cada una se cede una unidad más de papel.
        let (style, grid) = if k.is_multiple_of(COMPACT_EVERY) {
            (Style::Compact, compact)
        } else {
            (Style::Border, border)
        };
        let grid = grid + (k / round(self.tree.leaves.len())) as i32;
        let placement = place(&self.tree, style, grid, seed.wrapping_add(k as u64), keep_going)?;
        let folding = Folding::new(&self.tree, &placement).map_err(GridDesignError::Internal)?;
        let result = layers::solve(&self.tree, &folding, self.options.conflicts, keep_going);
        self.tried += 1;
        let layers = match result {
            Ok((layers, spent)) => {
                self.conflicts += spent;
                layers
            }
            Err((LayerFailure::Cancelled, _)) => return Err(GridDesignError::Cancelled),
            Err((why, spent)) => {
                self.conflicts += spent;
                self.last = why;
                return Ok(None);
            }
        };
        layers.check(&self.tree, &folding).map_err(GridDesignError::Internal)?;
        let pattern = pattern(&folding, &layers, self.paper)?;
        let unit = self.paper / f64::from(placement.grid);
        let tips = self
            .tree
            .leaves
            .iter()
            .zip(&placement.tips)
            .map(|(&n, &[x, y])| (n, Point2::new(f64::from(x), f64::from(y)) * unit))
            .collect();
        Ok(Some(GridDesign {
            pattern,
            grid: placement.grid,
            tips,
            length_error: self.tree.length_error,
            tried: self.tried,
            conflicts: self.conflicts,
            folding,
            layers,
        }))
    }
}

/// Diseña el patrón de `tree` en un papel cuadrado de lado `paper`, de una vez.
pub fn design_on_grid(
    tree: &Tree,
    paper: f64,
    options: &GridDesignOptions,
    keep_going: &mut dyn FnMut() -> bool,
) -> Result<GridDesign, GridDesignError> {
    let mut designer = GridDesigner::new(tree, paper, *options)?;
    loop {
        if let Some(result) = designer.step(keep_going) {
            return result;
        }
    }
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
