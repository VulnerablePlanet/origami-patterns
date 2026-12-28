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
mod rings;
pub mod symmetry;

use crate::cp::CreasePattern;
use crate::flat_diagnosis::{diagnose_flat, DiagnoseConfig, FlatVerdict};
use crate::flat_layers::job::{FlatLayerJob, FlatLayers, JobStatus, LayerParams};
use crate::planar::{planarize, PlanarError, Segment};
use crate::tree::{NodeId, Tree};
use nalgebra::Point2;

pub use folding::Folding;
pub use layers::{LayerFailure, Layers};
pub use lengths::GridTree;
pub use placement::{place, place_mirrored, Placement, Style};
use rings::Rings;
pub use rings::RingsAsked;
pub use symmetry::{Axis, Mirror};

/// Colocaciones por vuelta: muchas con pocas puntas, donde cada una son milisegundos, y menos
/// cuantas más haya. Buscar más ahorra papel; pasado este punto, medido, ya casi nada.
fn round(tips: usize) -> usize {
    (400 * 8 * 8 * 8 / tips.pow(3).max(1)).clamp(32, 400)
}

/// Anillos por hueso: más no se distinguen, y los dobleces quedarían más finos que el papel.
pub const MAX_RINGS: u32 = 6;

/// Trabajo por paso al comprobar los anillos: milisegundos.
const CHECK_UNITS: u64 = 200;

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
    /// Si el árbol es simétrico, se intenta primero que el patrón también lo sea.
    pub symmetric: bool,
    /// No usar una rejilla menor que esta. Cero = la más pequeña que salga.
    pub min_grid: i32,
}

impl Default for GridDesignOptions {
    fn default() -> Self {
        GridDesignOptions {
            extra_grid: 20,
            conflicts: 4_000,
            seed: 1,
            symmetric: true,
            min_grid: 0,
        }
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
    #[error("anillos imposibles: {0:?}")]
    InvalidRings(RingsAsked),
    #[error("no se pudo comprobar que la figura pliega con los anillos; prueba con menos")]
    RingsUnchecked,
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
    /// El árbol en unidades de rejilla, desde la raíz con la que se plegó.
    pub tree: GridTree,
    /// El eje en el que el patrón queda igual al reflejarlo, si lo hay.
    pub axis: Option<Axis>,
    /// El plegado y sus capas ANTES de doblar los anillos, si los hay.
    pub folding: Folding,
    pub layers: Layers,
    /// Las capas del montón más grueso que forman los anillos; 0 sin ellos.
    pub ring_layers: usize,
}

/// Una forma de buscar: las colocaciones simétricas o las libres.
#[derive(Debug, Clone)]
struct Plan {
    tree: GridTree,
    mirror: Option<Mirror>,
    /// La rejilla más pequeña de cada estilo; se busca en el primer paso.
    smallest: Option<[i32; 2]>,
    tried: usize,
}

impl Plan {
    fn new(tree: GridTree, mirror: Option<Mirror>) -> Plan {
        Plan { tree, mirror, smallest: None, tried: 0 }
    }

    fn place(
        &self,
        style: Style,
        from: i32,
        seed: u64,
        keep_going: &mut dyn FnMut() -> bool,
    ) -> Result<(Placement, Option<Axis>), GridDesignError> {
        match &self.mirror {
            Some(m) => place_mirrored(&self.tree, m, style, from, seed, keep_going)
                .map(|(p, axis)| (p, Some(axis))),
            None => place(&self.tree, style, from, seed, keep_going).map(|p| (p, None)),
        }
    }
}

/// El diseño como trabajo REANUDABLE: cada [`GridDesigner::step`] prueba una colocación, de
/// milisegundos a unas décimas de segundo. Lo usa quien no puede bloquear su hilo.
pub struct GridDesigner {
    plan: Plan,
    rings: Vec<Rings>,
    /// Con anillos: el patrón hecho, mientras se comprueba que la figura entera pliega.
    checking: Option<Box<(GridDesign, FlatLayerJob)>>,
    symmetric: bool,
    paper: f64,
    options: GridDesignOptions,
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
        GridDesigner::with_rings(tree, paper, options, &[])
    }

    /// Con anillos en algunos huesos, como mucho una vez cada uno. Ver [`rings`].
    pub fn with_rings(
        tree: &Tree,
        paper: f64,
        options: GridDesignOptions,
        rings: &[RingsAsked],
    ) -> Result<GridDesigner, GridDesignError> {
        if !paper.is_finite() || paper <= 0.0 {
            return Err(GridDesignError::InvalidPaper(paper));
        }
        let bones = tree.edges();
        let odd = |r: &RingsAsked| {
            r.bone >= bones.len()
                || !(1..=MAX_RINGS).contains(&r.count)
                || !(r.hidden > 0.0 && r.hidden <= 1.0)
        };
        if let Some(r) = rings.iter().find(|r| odd(r)) {
            return Err(GridDesignError::InvalidRings(*r));
        }
        let asked: Vec<_> = rings.iter().map(|r| (r.bone, r.hidden)).collect();
        let ends = |r: &RingsAsked| (bones[r.bone].a, bones[r.bone].b);
        let bones: Vec<_> = rings.iter().map(|r| (ends(r), r.count)).collect();
        let (tree, hidden) = GridTree::with_hidden(tree, &asked);
        let rings = bones.into_iter().zip(hidden);
        let mirror = Mirror::find(&tree).filter(|_| options.symmetric);
        Ok(GridDesigner {
            symmetric: mirror.is_some(),
            plan: match mirror {
                Some(m) => Plan::new(tree.rooted_at(m.spine[0]), Some(m)),
                None => Plan::new(tree, None),
            },
            rings: rings.map(|((bone, count), hidden)| Rings { bone, count, hidden }).collect(),
            checking: None,
            paper,
            options,
            tried: 0,
            conflicts: 0,
            last: LayerFailure::Budget,
        })
    }

    /// Con la simetría que ya se conoce (la pareja de cada nodo) en vez de la que se encuentre:
    /// en una figura con ramas iguales puede haber varias. Si no vale, se queda la encontrada.
    pub fn with_twins(mut self, twin: Vec<NodeId>) -> GridDesigner {
        if let Some(m) = Mirror::new(&self.plan.tree, twin).filter(|_| self.options.symmetric) {
            self.plan = Plan::new(self.plan.tree.rooted_at(m.spine[0]), Some(m));
            self.symmetric = true;
        }
        self
    }

    /// Ver [`GridDesignOptions::min_grid`].
    pub fn set_min_grid(&mut self, grid: i32) {
        self.options.min_grid = grid;
    }

    /// ¿Se ha pedido, y admite el árbol, un patrón simétrico?
    pub fn is_symmetric(&self) -> bool {
        self.symmetric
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
        if let Some(work) = &mut self.checking {
            if work.1.step(CHECK_UNITS) != JobStatus::Done {
                return if keep_going() { Ok(None) } else { Err(GridDesignError::Cancelled) };
            }
            let Some(work) = self.checking.take() else { return Ok(None) };
            let (design, job) = *work;
            return match job.into_result() {
                Some(Ok(FlatLayers::Solved(_))) => Ok(Some(design)),
                _ => Err(GridDesignError::RingsUnchecked),
            };
        }
        let seed = self.options.seed;
        let plan = &mut self.plan;
        let [compact, border] = match plan.smallest {
            Some(s) => s,
            None => {
                let mut find = |style| plan.place(style, 0, seed, keep_going).map(|(p, _)| p.grid);
                *plan.smallest.insert([find(Style::Compact)?, find(Style::Border)?])
            }
        };
        let k = plan.tried;
        let round = round(plan.tree.leaves.len());
        if k >= (self.options.extra_grid + 1) * round {
            if plan.mirror.is_none() {
                return Err(GridDesignError::NoLayers { tried: self.tried, last: self.last });
            }
            // Sin simetría siempre es mejor que nada.
            let center = plan.tree.center();
            self.plan = Plan::new(plan.tree.clone().rooted_at(center), None);
            return Ok(None);
        }
        // Por vueltas; en cada una se cede una unidad más de papel.
        let (style, grid) = if k.is_multiple_of(COMPACT_EVERY) && compact <= border {
            (Style::Compact, compact)
        } else {
            (Style::Border, border)
        };
        let grid = grid.max(self.options.min_grid) + (k / round) as i32;
        let (placement, axis) = plan.place(style, grid, seed.wrapping_add(k as u64), keep_going)?;
        let folding = Folding::new(&plan.tree, &placement).map_err(GridDesignError::Internal)?;
        let twin = axis
            .map(|a| symmetry::twin_faces(&folding, a))
            .transpose()
            .map_err(GridDesignError::Internal)?;
        let conflicts = self.options.conflicts;
        let result = layers::solve(&plan.tree, &folding, twin.as_deref(), conflicts, keep_going);
        plan.tried += 1;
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
        let tree = &self.plan.tree;
        layers.check(tree, &folding).map_err(GridDesignError::Internal)?;
        if let Some(axis) = axis {
            symmetry::check(&folding, &layers, axis).map_err(GridDesignError::Internal)?;
        }
        let (extra, ring_layers) =
            rings::creases(tree, &placement, &folding, &layers, axis, &self.rings);
        let pattern = pattern(&folding, &layers, &extra, self.paper)?;
        let unit = self.paper / f64::from(placement.grid);
        let tips = tree
            .leaves
            .iter()
            .zip(&placement.tips)
            .map(|(&n, &[x, y])| (n, Point2::new(f64::from(x), f64::from(y)) * unit))
            .collect();
        let design = GridDesign {
            pattern,
            grid: placement.grid,
            tips,
            length_error: tree.length_error,
            tried: self.tried,
            conflicts: self.conflicts,
            tree: tree.clone(),
            axis,
            folding,
            layers,
            ring_layers,
        };
        if self.rings.is_empty() {
            return Ok(Some(design));
        }
        let job = FlatLayerJob::new(&design.pattern, LayerParams::default())
            .map_err(|_| GridDesignError::RingsUnchecked)?;
        self.checking = Some(Box::new((design, job)));
        Ok(None)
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
    rings: &[Segment],
    paper: f64,
) -> Result<CreasePattern, GridDesignError> {
    // Se planariza en enteros y se escala después: así ningún cruce se recalcula con ruido.
    let lines = rings::join(folding.strokes(Some(layers)), rings);
    let mut cp = planarize(f64::from(folding.side), &lines)?;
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
