//! Reconstrucción de un patrón en rejilla a partir de su imagen.
//!
//! Más tolerante que [`crate::raster_import`], que decide por el color de cada píxel: aquí una
//! línea es cualquier cosa que se distinga del papel, el color solo dice monte o valle, y lo que
//! el color no dice lo calcula el motor.
//!
//! Tres etapas, una por módulo: la rejilla (`grid`), qué tramos de ella tienen tinta
//! (`evidence`) y los montes y valles (`solve`). El trabajo avanza por pasos, sin hilos ni reloj
//! (wasm32): quien llama marca el ritmo y cancela dejando de llamar.
//!
//! Límites: imagen digital y derecha, sin nada alrededor del papel; celdas cuadradas; líneas
//! rectas y a 45 grados.

mod evidence;
mod grid;
mod solve;

use crate::raster_import::Image;
use engine::cp::CreasePattern;
use evidence::{Evidence, Ink, Segment};
use grid::Grid;
use solve::Solve;

#[derive(Debug, Clone, Copy, Default)]
pub struct ReconstructOptions {
    /// Celdas a lo ancho del papel. `None` = se deducen de la imagen.
    pub cells: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct Reconstruction {
    /// En píxeles de la imagen con la `y` hacia arriba, como el importador de rejilla.
    pub cp: CreasePattern,
    /// Celdas a lo ancho y a lo alto.
    pub cells: (u32, u32),
    /// Pliegues cuyo monte/valle no se leyó de la imagen, sino que lo puso el motor.
    pub computed: usize,
    /// ¿Pliega plano, con orden de capas? `None` = el motor no llegó a decidir.
    pub folds: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconstructError {
    /// No hay papel ni líneas.
    Empty,
    /// Las líneas no caen en una rejilla; se puede indicar [`ReconstructOptions::cells`].
    NoGrid,
}

impl std::fmt::Display for ReconstructError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ReconstructError::Empty => "la imagen no tiene líneas que reconstruir",
            ReconstructError::NoGrid => "las líneas no forman una rejilla reconocible",
        })
    }
}

impl std::error::Error for ReconstructError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconstructStatus {
    /// Leyendo tramos: `done` de `total`.
    Reading {
        done: usize,
        total: usize,
    },
    /// Buscando montes y valles.
    Solving,
    Done,
}

/// Parte de la tinta sin explicar a partir de la cual se sospecha de la rejilla.
const UNEXPLAINED: f64 = 0.003;
/// Celda mínima, en píxeles, que se intenta.
const MIN_STEP: f64 = 4.5;

pub struct ReconstructJob {
    ink: Ink,
    grid: Grid,
    evidence: Evidence,
    /// La lectura con la mitad de celdas, mientras se prueba si el doble explica más.
    coarse: Option<(Grid, Vec<Segment>, f64)>,
    /// Si las celdas se deducen, se pueden afinar.
    refine: bool,
    solve: Option<Solve>,
}

impl ReconstructJob {
    pub fn new(image: Image, options: ReconstructOptions) -> Result<Self, ReconstructError> {
        let ink = Ink::new(image);
        let grid = Grid::detect(&ink, options.cells)?;
        let evidence = Evidence::new(&grid);
        let refine = options.cells.is_none();
        Ok(ReconstructJob { ink, grid, evidence, coarse: None, refine, solve: None })
    }

    /// Celdas a lo ancho y a lo alto, y cuántos tramos hay que mirar.
    pub fn size(&self) -> ((u32, u32), usize) {
        ((self.grid.nx, self.grid.ny), self.evidence.progress().1)
    }

    /// Avanza como mucho `max_units` (tramos leídos o unidades del motor).
    pub fn step(&mut self, max_units: u64) -> ReconstructStatus {
        match &mut self.solve {
            None => {
                if self.evidence.step(&self.ink, &self.grid, max_units) {
                    self.finish_reading();
                }
                let (done, total) = self.evidence.progress();
                ReconstructStatus::Reading { done, total }
            }
            Some(solve) => {
                if solve.step(max_units) {
                    ReconstructStatus::Done
                } else {
                    ReconstructStatus::Solving
                }
            }
        }
    }

    /// Con todos los tramos leídos: si queda tinta sin explicar, la rejilla puede ser el doble
    /// de fina; se prueba, y se queda con ella solo si explica bastante más.
    fn finish_reading(&mut self) {
        let segments = self.evidence.segments();
        let sin_explicar = evidence::unexplained(&self.ink, &self.grid, &segments);
        if let Some((grid, previos, antes)) = self.coarse.take() {
            if sin_explicar < antes / 2.0 {
                self.solve = Some(Solve::new(&self.grid, segments));
            } else {
                self.solve = Some(Solve::new(&grid, previos));
                self.grid = grid;
            }
        } else if self.refine && sin_explicar > UNEXPLAINED && self.grid.step >= 2.0 * MIN_STEP {
            let fina = self.grid.halved();
            self.evidence = Evidence::new(&fina);
            let grid = std::mem::replace(&mut self.grid, fina);
            self.coarse = Some((grid, segments, sin_explicar));
        } else {
            self.solve = Some(Solve::new(&self.grid, segments));
        }
    }

    /// El resultado (`None` si no ha terminado).
    pub fn into_outcome(self) -> Option<Reconstruction> {
        self.solve?.into_outcome(&self.grid)
    }
}

/// La imagen de un archivo que se puede reconstruir: un PNG, o la mayor imagen de un PDF.
pub fn image_from_file(bytes: &[u8]) -> Option<Image> {
    if bytes.starts_with(b"%PDF") {
        crate::pdf_import::embedded_image(bytes)
    } else {
        crate::raster_import::decode_png(bytes).ok()
    }
}

/// Todo de una vez.
pub fn reconstruct(
    image: Image,
    options: ReconstructOptions,
) -> Result<Reconstruction, ReconstructError> {
    let mut job = ReconstructJob::new(image, options)?;
    while job.step(u64::MAX) != ReconstructStatus::Done {}
    Ok(job.into_outcome().expect("el trabajo ha terminado"))
}
