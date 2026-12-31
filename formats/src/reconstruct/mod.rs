//! Reconstrucción de un patrón a partir de su imagen.
//!
//! Más tolerante que [`crate::raster_import`], que decide por el color de cada píxel: aquí una
//! línea es cualquier cosa que se distinga del papel, el color solo dice monte o valle, y lo que
//! el color no dice lo calcula el motor.
//!
//! Hay dos lectores, y se queda la lectura que menos tinta deja sin explicar y más vértices
//! cuadra:
//!
//! * con rejilla: la rejilla (`grid`) y qué tramos de ella tienen tinta (`evidence`);
//! * sin ella (`free`), para cualquier ángulo y papel: el contorno (`sheet`), los trazos rectos
//!   (`trace`) y curvos (`curve`), los vértices en que se juntan (`graph`) y su sitio exacto
//!   (`exact`, `folded`).
//!
//! Los montes y valles que falten los pone el motor (`solve`). El trabajo avanza por pasos, sin
//! hilos ni reloj (wasm32): quien llama marca el ritmo y cancela dejando de llamar.
//!
//! Límites: imagen digital y sin deformar (una foto en perspectiva no sirve), y una sola hoja.

mod curve;
mod evidence;
mod exact;
mod folded;
mod free;
mod graph;
mod grid;
mod picture;
mod sheet;
mod solve;
mod trace;

use crate::raster_import::Image;
use engine::cp::CreasePattern;
use evidence::{Evidence, Ink, Segment};
use free::FreeReader;
use grid::Grid;
use solve::{Line, Solve, Solved};

#[derive(Debug, Clone, Copy, Default)]
pub struct ReconstructOptions {
    /// Celdas a lo ancho del papel. `None` = se deducen de la imagen.
    pub cells: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct Reconstruction {
    /// En píxeles de la imagen con la `y` hacia arriba, como el importador de rejilla.
    pub cp: CreasePattern,
    /// Celdas a lo ancho y a lo alto. `None` = se leyó sin rejilla.
    pub cells: Option<(u32, u32)>,
    /// Pliegues cuyo monte/valle no se leyó de la imagen. Lo puso el motor si el patrón pliega; si
    /// no, está sin decidir.
    pub computed: usize,
    /// ¿Pliega plano, con orden de capas? `None` = el motor no llegó a decidir.
    pub folds: Option<bool>,
    /// Hay pliegues curvos: se simulan, pero ninguno pliega plano.
    pub curved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconstructError {
    /// No hay papel ni líneas.
    Empty,
    /// Las líneas no caen en la rejilla pedida.
    NoGrid,
    /// Hay tinta, pero no se distinguen líneas de pliegue.
    Unreadable,
}

impl std::fmt::Display for ReconstructError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ReconstructError::Empty => "la imagen no tiene líneas que reconstruir",
            ReconstructError::NoGrid => "las líneas no forman una rejilla reconocible",
            ReconstructError::Unreadable => "no se distinguen líneas de pliegue",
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
/// Duda (tinta sin explicar más vértices que no pliegan) con la que se busca otra lectura, sin
/// rejilla.
const POOR: f64 = 0.05;
/// Con más tinta sin explicar que esta, lo leído no es un patrón de pliegues.
const HOPELESS: f64 = 0.5;
/// Celda mínima, en píxeles, que se intenta.
const MIN_STEP: f64 = 4.5;

/// Una lectura con rejilla terminada.
struct GridReading {
    grid: Grid,
    segments: Vec<Segment>,
    unexplained: f64,
}

impl GridReading {
    /// El contorno y las líneas, en medias celdas.
    fn pattern(&self) -> ([(f64, f64); 4], Vec<Line>) {
        let at = |p: (i32, i32)| (f64::from(p.0), f64::from(p.1));
        let lines = (self.segments.iter())
            .map(|s| Line { a: at(s.a), b: at(s.b), kind: s.kind, weak: s.weak, curved: false })
            .collect();
        let (w, h) = (2.0 * f64::from(self.grid.nx), 2.0 * f64::from(self.grid.ny));
        ([(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)], lines)
    }

    fn doubt(&self) -> f64 {
        let (border, lines) = self.pattern();
        LEFT_OUT * self.unexplained + exact::crooked(&border, &lines)
    }
}

enum Stage {
    /// Mirando qué tramos de la rejilla tienen tinta.
    Grid(Grid, Evidence),
    /// Siguiendo las líneas por donde vayan.
    Free(FreeReader),
    /// Buscando montes y valles.
    Solve(Box<Solve>),
    Failed,
}

/// Peso de la tinta sin explicar al comparar dos lecturas: con una rejilla que no es, los vértices
/// que salen cuadran siempre, y lo que delata que no lo es son las líneas que se deja.
const LEFT_OUT: f64 = 3.0;

pub struct ReconstructJob {
    ink: Ink,
    stage: Stage,
    /// La mejor lectura con rejilla hasta ahora, mientras se prueba si otra explica más.
    best: Option<GridReading>,
    /// Si las celdas se deducen, se pueden afinar, o prescindir de ellas.
    refine: bool,
    /// La rejilla de la lectura elegida, si la tiene.
    grid: Option<Grid>,
}

impl ReconstructJob {
    pub fn new(image: Image, options: ReconstructOptions) -> Result<Self, ReconstructError> {
        let ink = Ink::new(image);
        let refine = options.cells.is_none();
        let stage = match Grid::detect(&ink, options.cells) {
            Ok(grid) => {
                let evidence = Evidence::new(&grid);
                Stage::Grid(grid, evidence)
            }
            Err(ReconstructError::NoGrid) if refine => Stage::Free(FreeReader::new(&ink)),
            Err(e) => return Err(e),
        };
        Ok(ReconstructJob { ink, stage, best: None, refine, grid: None })
    }

    /// Celdas a lo ancho y a lo alto, si las líneas parecen caer en una rejilla.
    pub fn cells(&self) -> Option<(u32, u32)> {
        match &self.stage {
            Stage::Grid(grid, _) => Some((grid.nx, grid.ny)),
            _ => None,
        }
    }

    /// Avanza como mucho `max_units` (tramos leídos o unidades del motor).
    pub fn step(&mut self, max_units: u64) -> ReconstructStatus {
        match &mut self.stage {
            Stage::Grid(grid, evidence) => {
                let read = evidence.step(&self.ink, grid, max_units);
                let (done, total) = evidence.progress();
                if read {
                    self.finish_grid();
                }
                ReconstructStatus::Reading { done, total }
            }
            Stage::Free(reader) => {
                let read = reader.step(&self.ink, max_units);
                let (done, total) = reader.progress();
                if read {
                    self.finish_free();
                }
                ReconstructStatus::Reading { done, total }
            }
            Stage::Solve(solve) => {
                if solve.step(max_units) {
                    ReconstructStatus::Done
                } else {
                    ReconstructStatus::Solving
                }
            }
            Stage::Failed => ReconstructStatus::Done,
        }
    }

    /// Con todos los tramos leídos: si queda tinta sin explicar, la rejilla puede ser el doble
    /// de fina; se prueba, y se queda con ella solo si explica bastante más. Si aun así queda
    /// mucha, puede que no haya rejilla: se leen las líneas por donde vayan.
    fn finish_grid(&mut self) {
        let Stage::Grid(grid, evidence) = std::mem::replace(&mut self.stage, Stage::Failed) else {
            return;
        };
        let segments = evidence.segments();
        let unexplained = evidence::unexplained(&self.ink, &grid, &segments);
        let reading = GridReading { grid, segments, unexplained };
        let halved = self.best.is_some();
        let reading = match self.best.take() {
            Some(coarse) if unexplained >= coarse.unexplained / 2.0 => coarse,
            _ => reading,
        };
        let fine = reading.grid.step < 2.0 * MIN_STEP;
        if self.refine && !halved && !fine && reading.unexplained > UNEXPLAINED {
            let grid = reading.grid.halved();
            let evidence = Evidence::new(&grid);
            self.stage = Stage::Grid(grid, evidence);
            self.best = Some(reading);
        } else if self.refine && reading.doubt() > POOR {
            self.stage = Stage::Free(FreeReader::new(&self.ink));
            self.best = Some(reading);
        } else {
            self.solve_grid(reading);
        }
    }

    fn finish_free(&mut self) {
        let Stage::Free(reader) = std::mem::replace(&mut self.stage, Stage::Failed) else {
            return;
        };
        let drawing = reader.finish(&self.ink).filter(|d| !d.lines.is_empty());
        match (drawing, self.best.take()) {
            (Some(d), Some(b)) if b.doubt() <= d.doubt => self.solve_grid(b),
            (Some(d), _) if d.unexplained <= HOPELESS => {
                self.stage = Stage::Solve(Box::new(Solve::new(&d.border, &d.lines)));
            }
            (None, Some(b)) if b.unexplained <= HOPELESS => self.solve_grid(b),
            _ => {}
        }
    }

    fn solve_grid(&mut self, reading: GridReading) {
        let (border, lines) = reading.pattern();
        self.stage = Stage::Solve(Box::new(Solve::new(&border, &lines)));
        self.grid = Some(reading.grid);
    }

    /// El resultado, terminado el trabajo.
    pub fn into_outcome(self) -> Result<Reconstruction, ReconstructError> {
        let Stage::Solve(solve) = self.stage else { return Err(ReconstructError::Unreadable) };
        let Solved { mut cp, computed, folds, curved } =
            solve.into_solved().ok_or(ReconstructError::Unreadable)?;
        if let Some(grid) = &self.grid {
            for v in &mut cp.vertices {
                v.position.x = grid.left + v.position.x * grid.step / 2.0;
                v.position.y = v.position.y * grid.step / 2.0 - grid.bottom;
            }
        }
        let cells = self.grid.map(|g| (g.nx, g.ny));
        Ok(Reconstruction { cp, cells, computed, folds, curved })
    }
}

/// La imagen de un archivo que se puede reconstruir: PNG, JPEG, WebP, o la mayor de un PDF.
pub fn image_from_file(bytes: &[u8]) -> Option<Image> {
    if bytes.starts_with(b"%PDF") {
        crate::pdf_import::embedded_image(bytes)
    } else if bytes.starts_with(&[0xff, 0xd8]) {
        picture::jpeg(bytes)
    } else if bytes.starts_with(b"RIFF") {
        picture::webp(bytes)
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
    job.into_outcome()
}
