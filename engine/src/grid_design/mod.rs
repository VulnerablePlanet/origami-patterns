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
pub mod symmetry;
mod wide;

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
pub use symmetry::{Axis, Mirror};
use wide::WidePlan;
pub use wide::{PlacedRidge, Ridge};

/// Colocaciones por vuelta: muchas con pocas puntas, donde cada una son milisegundos, y menos
/// cuantas más haya. Buscar más ahorra papel; pasado este punto, medido, ya casi nada.
fn round(tips: usize) -> usize {
    (400 * 8 * 8 * 8 / tips.pow(3).max(1)).clamp(32, 400)
}

/// Cuántas veces menos colocaciones por vuelta se prueban con el cuerpo ancho.
const WIDE_HASTE: usize = 4;

/// Trabajo por paso al comprobar la figura entera: milisegundos.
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
    /// Colocaciones que se miran después de la primera que sale, para dar la que junte menos capas sin
    /// agrandar el papel.
    pub thinner_tries: usize,
}

impl Default for GridDesignOptions {
    fn default() -> Self {
        GridDesignOptions {
            extra_grid: 20,
            conflicts: 4_000,
            seed: 1,
            symmetric: true,
            min_grid: 0,
            thinner_tries: 48,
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
    #[error("el ancho del cuerpo debe ser finito y mayor que cero ({0})")]
    InvalidWidth(f64),
    #[error(
        "un cuerpo ancho necesita una figura simétrica: los dos lados iguales, y en el centro solo el \
         tronco"
    )]
    WideNotSymmetric,
    #[error(
        "un cuerpo ancho necesita una punta en cada extremo del tronco, como una cabeza y una cola; \
         añade la que falte"
    )]
    WideWithoutEnds,
    #[error("una cresta va dentro de un hueso del tronco y tiene que sobresalir algo")]
    InvalidRidge,
    #[error("una cresta solo puede ir en el tronco, de la cabeza a la cola")]
    RidgeOffTrunk,
    #[error(
        "no caben tantas crestas en un hueso: en este caben {room}, a una unidad unas de otras y de sus \
         extremos; alárgalo o reparte las crestas"
    )]
    RidgesDontFit { room: i32 },
    /// No se llegó a comprobar la figura entera, así que no se da.
    #[error("no se pudo comprobar que la figura entera pliega")]
    Unchecked,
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
    /// Ancho del cuerpo en unidades de rejilla, si se pidió. Ver [`wide`].
    pub body_width: Option<i32>,
    /// Las puntas del tronco que ha habido que alargar para eso, y cuántas unidades.
    pub longer: Vec<(NodeId, i32)>,
    /// Las crestas del tronco, en el orden en que se pidieron.
    pub ridges: Vec<PlacedRidge>,
    /// Con el cuerpo ancho, lo que los lados asoman más allá de la espalda, en medias unidades.
    pub sides_past: i32,
    /// El plegado y sus capas. Con el cuerpo ancho, solo de la mitad izquierda: la otra es igual.
    pub folding: Folding,
    pub layers: Layers,
}

/// Una forma de buscar: las colocaciones simétricas o las libres.
#[derive(Debug, Clone)]
struct Plan {
    tree: GridTree,
    mirror: Option<Mirror>,
    /// Con el cuerpo ancho, sus colocaciones: `tree` es el de la última.
    wide: Option<WidePlan>,
    /// La rejilla más pequeña de cada estilo; se busca en el primer paso.
    smallest: Option<[i32; 2]>,
    tried: usize,
}

impl Plan {
    fn new(tree: GridTree, mirror: Option<Mirror>) -> Plan {
        Plan { tree, mirror, wide: None, smallest: None, tried: 0 }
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
    /// Lo que se han alargado las puntas del tronco para un cuerpo ancho.
    longer: Vec<(NodeId, i32)>,
    ridges: Vec<PlacedRidge>,
    /// Con el cuerpo ancho: el patrón hecho, mientras se comprueba que la figura entera pliega.
    checking: Option<Box<(GridDesign, FlatLayerJob)>>,
    /// La más fina hasta ahora, cuántas colocaciones quedan por mirar y cuánto papel cedió la primera.
    best: Option<Best>,
    symmetric: bool,
    paper: f64,
    options: GridDesignOptions,
    tried: usize,
    conflicts: u64,
    last: LayerFailure,
}

struct Best {
    design: Box<GridDesign>,
    left: usize,
    extra: usize,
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
        let tree = GridTree::new(tree);
        let mirror = Mirror::find(&tree).filter(|_| options.symmetric);
        Ok(GridDesigner {
            symmetric: mirror.is_some(),
            plan: match mirror {
                Some(m) => Plan::new(tree.rooted_at(m.spine[0]), Some(m)),
                None => Plan::new(tree, None),
            },
            longer: Vec::new(),
            ridges: Vec::new(),
            checking: None,
            best: None,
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

    /// Con el cuerpo de `width` de ancho, en las unidades de longitud de `tree`, que es el mismo árbol
    /// con el que se creó, después de [`GridDesigner::with_twins`]. Se redondea a unidades de rejilla,
    /// al menos una. Ver [`wide`].
    pub fn with_body_width(self, tree: &Tree, width: f64) -> Result<GridDesigner, GridDesignError> {
        self.with_body(tree, width, &[])
    }

    /// Como [`GridDesigner::with_body_width`], y con crestas a lo largo de la espalda.
    pub fn with_body(
        mut self,
        tree: &Tree,
        width: f64,
        ridges: &[Ridge],
    ) -> Result<GridDesigner, GridDesignError> {
        if !width.is_finite() || width <= 0.0 {
            return Err(GridDesignError::InvalidWidth(width));
        }
        let mut mirror = self.plan.mirror.take().ok_or(GridDesignError::WideNotSymmetric)?;
        let scale = lengths::scale(tree);
        self.ridges = wide::add_ridges(&mut self.plan.tree, &mut mirror, ridges, scale)?;
        let roots =
            wide::roots(&self.plan.tree, &mirror).ok_or(GridDesignError::WideWithoutEnds)?;
        let cut = wide::cut(lengths::in_units(tree, width));
        self.plan = Plan::new(self.plan.tree.clone(), Some(mirror));
        self.plan.wide = Some(WidePlan::new(cut, roots));
        Ok(self)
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
        let made = match self.advance(keep_going) {
            // Buscar otra más fina no puede costar la que ya hay.
            Err(GridDesignError::TooLarge { .. }) if self.best.is_some() => self.finish(),
            made => made,
        };
        made.transpose()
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
                _ => Err(GridDesignError::Unchecked),
            };
        }
        let seed = self.options.seed;
        let plan = &mut self.plan;
        let k = plan.tried;
        let round = round(plan.tree.leaves.len());
        // Con el cuerpo ancho, donde no sale pronto no suele salir.
        let round = if plan.wide.is_some() { round / WIDE_HASTE } else { round };
        if let Some(best) = &mut self.best {
            if best.left == 0 {
                return self.finish();
            }
            best.left -= 1;
        }
        // Lo que se cede de papel. Buscando otra más fina, lo mismo que la primera.
        let extra = self.best.as_ref().map_or(k / round, |b| b.extra);
        if extra > self.options.extra_grid {
            if plan.mirror.is_none() || plan.wide.is_some() {
                return Err(GridDesignError::NoLayers { tried: self.tried, last: self.last });
            }
            // Sin simetría siempre es mejor que nada.
            let center = plan.tree.center();
            self.plan = Plan::new(plan.tree.clone().rooted_at(center), None);
            return Ok(None);
        }
        let cut = plan.wide.as_ref().map(|w| w.cut);
        let nth = seed.wrapping_add(k as u64);
        let (placement, axis) = match (&mut plan.wide, &plan.mirror) {
            (Some(wide), Some(mirror)) => {
                let at = (k, extra);
                let (root, placement) =
                    wide.place(mirror, at, self.options.min_grid, nth, keep_going)?;
                plan.tree.clone_from(&root.tree);
                self.longer.clone_from(&root.longer);
                (placement, Some(Axis::Middle))
            }
            _ => {
                let [compact, border] = match plan.smallest {
                    Some(s) => s,
                    None => {
                        let mut find =
                            |style| plan.place(style, 0, seed, keep_going).map(|(p, _)| p.grid);
                        *plan.smallest.insert([find(Style::Compact)?, find(Style::Border)?])
                    }
                };
                // Por vueltas; en cada una se cede una unidad más de papel.
                let (style, grid) = if k.is_multiple_of(COMPACT_EVERY) && compact <= border {
                    (Style::Compact, compact)
                } else {
                    (Style::Border, border)
                };
                let grid = grid.max(self.options.min_grid) + extra as i32;
                plan.place(style, grid, nth, keep_going)?
            }
        };
        let folding = match cut {
            Some(cut) => Folding::half(&plan.tree, &placement, cut),
            None => Folding::new(&plan.tree, &placement),
        }
        .map_err(GridDesignError::Internal)?;
        if let Some(Best { design, .. }) = &self.best {
            let longer = |l: &[(NodeId, i32)]| l.iter().map(|l| l.1).sum::<i32>();
            if placement.grid > design.grid
                || longer(&self.longer) > longer(&design.longer)
                || folding.thickness() >= design.folding.thickness()
            {
                plan.tried += 1;
                self.tried += 1;
                return Ok(None);
            }
        }
        // Con la mitad no hay reflejo que buscar: se hace al final.
        let mirrored = axis.filter(|_| cut.is_none());
        let twin = mirrored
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
        if let Some(axis) = mirrored {
            symmetry::check(&folding, &layers, axis).map_err(GridDesignError::Internal)?;
        }
        let mut lines = folding.strokes(Some(&layers));
        if let Some(cut) = cut {
            lines = wide::widen(&lines, folding.side, cut).map_err(GridDesignError::Internal)?;
        }
        let pattern = pattern(folding.side, &lines, self.paper)?;
        let unit = self.paper / f64::from(placement.grid);
        let tips = tree
            .leaves
            .iter()
            .zip(&placement.tips)
            .map(|(&n, &[x, y])| {
                // Al recortar los lados, cada mitad se arrima al suyo.
                let moved = f64::from((2 * x - placement.grid).signum() * cut.unwrap_or(0)) / 2.0;
                (n, Point2::new(f64::from(x) + moved, f64::from(y)) * unit)
            })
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
            body_width: cut.map(|c| c + 1),
            longer: self.longer.clone(),
            ridges: self.ridges.clone(),
            sides_past: cut.map_or(0, |_| wide::sides_past(&folding)),
            folding,
            layers,
        };
        let (left, extra) = match &self.best {
            Some(best) => (best.left, best.extra),
            None => (self.options.thinner_tries, extra),
        };
        self.best = Some(Best { design: Box::new(design), left, extra });
        Ok(None)
    }

    /// Da la mejor. Con el cuerpo ancho, falta comprobar la figura entera.
    fn finish(&mut self) -> Result<Option<GridDesign>, GridDesignError> {
        let Some(Best { design, .. }) = self.best.take() else { return Ok(None) };
        let design = GridDesign { tried: self.tried, conflicts: self.conflicts, ..*design };
        if design.body_width.is_none() {
            return Ok(Some(design));
        }
        let job = FlatLayerJob::new(&design.pattern, LayerParams::default())
            .map_err(|_| GridDesignError::Unchecked)?;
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
fn pattern(side: i32, lines: &[Segment], paper: f64) -> Result<CreasePattern, GridDesignError> {
    // Se planariza en enteros y se escala después: así ningún cruce se recalcula con ruido.
    let mut cp = planarize(f64::from(side), lines)?;
    let diagnosis = diagnose_flat(&cp, &DiagnoseConfig::default());
    if diagnosis.verdict != FlatVerdict::Flat {
        return Err(GridDesignError::Internal(format!(
            "el patrón no pliega plano: {:?}",
            diagnosis.issues.first()
        )));
    }
    let unit = paper / f64::from(side);
    for v in &mut cp.vertices {
        v.position *= unit;
    }
    Ok(cp)
}
