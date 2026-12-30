//! Montes y valles: lo que dice la imagen, comprobado y completado por el motor.

use super::evidence::Segment;
use super::grid::Grid;
use super::Reconstruction;
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Vertex};
use engine::flat_fold::local_flat_foldability_check;
use engine::flat_layers::job::{FlatLayerJob, FlatLayers, JobStatus, LayerParams};
use engine::mv_assign::{AssignOutcome, AssignParams, AssignStatus, MvAssignJob};
use engine::planar::{self, planarize_with_border};

enum State {
    /// Comprobando que lo leído pliega tal cual.
    Check(Box<FlatLayerJob>),
    /// Calculando los pliegues libres.
    Assign(Box<MvAssignJob>),
    Done,
}

pub(super) struct Solve {
    /// El patrón en medias celdas.
    cp: CreasePattern,
    /// Pliegues sin color (no tienen más remedio que calcularse) y de color dudoso.
    unknown: Vec<bool>,
    weak: Vec<bool>,
    free: Vec<bool>,
    computed: usize,
    folds: Option<bool>,
    state: State,
}

impl Solve {
    pub fn new(grid: &Grid, segments: Vec<Segment>) -> Solve {
        let punto = |p: (i32, i32)| (p.0 as f64, p.1 as f64);
        let (w, h) = (2.0 * grid.nx as f64, 2.0 * grid.ny as f64);
        let trazos: Vec<planar::Segment> = segments
            .iter()
            .map(|s| match s.kind {
                Some(CreaseAssignment::Mountain) => {
                    planar::Segment::mountain(punto(s.a), punto(s.b))
                }
                _ => planar::Segment::valley(punto(s.a), punto(s.b)),
            })
            .collect();
        let borde = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)];
        let (cp, plano) = match planarize_with_border(&borde, &trazos) {
            Ok(cp) => (cp, true),
            // Lo leído no forma un patrón (un pliegue colgante, por ejemplo): se entrega suelto.
            Err(_) => (suelto(&segments), false),
        };
        // Cada pliegue del patrón hereda la duda del trazo del que sale.
        let origen: Vec<Option<&Segment>> = cp
            .creases
            .iter()
            .map(|c| {
                let (p, q) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
                let medio = ((p.x + q.x) / 2.0, (p.y + q.y) / 2.0);
                segments.iter().find(|s| c.assignment.is_fold() && holds(s, medio))
            })
            .collect();
        let unknown: Vec<bool> =
            origen.iter().map(|s| s.is_some_and(|s| s.kind.is_none())).collect();
        let weak = origen.iter().map(|s| s.is_some_and(|s| s.weak)).collect();
        let mut solve = Solve {
            free: unknown.clone(),
            cp,
            unknown,
            weak,
            computed: 0,
            folds: None,
            state: State::Done,
        };
        if plano {
            solve.free_bad_vertices();
        }
        solve.computed = solve.free.iter().filter(|&&f| f).count();
        if !plano {
            solve.folds = Some(false);
        } else if solve.computed > 0 {
            solve.assign();
        } else {
            match FlatLayerJob::new(&solve.cp, LayerParams::default()) {
                Ok(job) => solve.state = State::Check(Box::new(job)),
                Err(_) => solve.retry(),
            }
        }
        solve
    }

    /// Donde los colores leídos no cuadran en un vértice, alguno está mal: se sueltan todos los
    /// suyos. Solo se miran los vértices sin ningún pliegue ya libre.
    fn free_bad_vertices(&mut self) {
        let Err(malos) = local_flat_foldability_check(&self.cp, 1e-6) else { return };
        for malo in malos {
            let suyos: Vec<usize> = (0..self.cp.creases.len())
                .filter(|&i| {
                    let c = &self.cp.creases[i];
                    c.assignment.is_fold() && (c.v0 == malo.vertex || c.v1 == malo.vertex)
                })
                .collect();
            if suyos.iter().all(|&i| !self.unknown[i]) {
                for i in suyos {
                    self.free[i] = true;
                }
            }
        }
    }

    fn assign(&mut self) {
        let job = MvAssignJob::new(&self.cp, &self.free, AssignParams::default());
        self.state = State::Assign(Box::new(job));
    }

    /// Lo leído no pliega: se sueltan los colores dudosos y que decida el motor. Sin más que
    /// soltar, no pliega.
    fn retry(&mut self) {
        let nuevos = self.free.iter().zip(&self.weak).any(|(&f, &w)| w && !f);
        if nuevos {
            self.free = self.free.iter().zip(&self.weak).map(|(&f, &w)| f || w).collect();
            self.assign();
        } else {
            self.folds = Some(false);
            self.state = State::Done;
        }
    }

    /// Avanza como mucho `max_units`; `true` al terminar.
    pub fn step(&mut self, max_units: u64) -> bool {
        match std::mem::replace(&mut self.state, State::Done) {
            State::Check(mut job) => {
                if job.step(max_units) != JobStatus::Done {
                    self.state = State::Check(job);
                } else {
                    match job.into_result() {
                        Some(Ok(FlatLayers::Solved(_))) => self.folds = Some(true),
                        Some(Ok(FlatLayers::TooHard { .. })) => self.folds = None,
                        _ => self.retry(),
                    }
                }
            }
            State::Assign(mut job) => {
                if job.step(max_units) != AssignStatus::Done {
                    self.state = State::Assign(job);
                } else {
                    match job.into_outcome() {
                        Some(AssignOutcome::Assigned(a)) => {
                            for (c, kind) in self.cp.creases.iter_mut().zip(a.assignment) {
                                c.assignment = kind;
                            }
                            self.computed = a.free;
                            self.folds = Some(true);
                        }
                        Some(AssignOutcome::TooExpensive { .. }) => self.folds = None,
                        _ => self.retry(),
                    }
                }
            }
            State::Done => {}
        }
        matches!(self.state, State::Done)
    }

    pub fn into_outcome(self, grid: &Grid) -> Option<Reconstruction> {
        if !matches!(self.state, State::Done) {
            return None;
        }
        let mut cp = self.cp;
        cp.faces.clear();
        for v in &mut cp.vertices {
            v.position.x = grid.left + v.position.x * grid.step / 2.0;
            v.position.y = v.position.y * grid.step / 2.0 - grid.bottom;
        }
        Some(Reconstruction {
            cp,
            cells: (grid.nx, grid.ny),
            computed: self.computed,
            folds: self.folds,
        })
    }
}

/// `p` cae dentro del trazo (rectas y diagonales: la suma de distancias es exacta).
fn holds(s: &Segment, p: (f64, f64)) -> bool {
    let d = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
    let a = (s.a.0 as f64, s.a.1 as f64);
    let b = (s.b.0 as f64, s.b.1 as f64);
    d(a, p) + d(p, b) - d(a, b) < 1e-9
}

/// Los trazos tal cual, sin partir en los cruces ni añadir contorno.
fn suelto(segments: &[Segment]) -> CreasePattern {
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices = std::collections::BTreeMap::new();
    let mut creases = Vec::new();
    for s in segments {
        let [v0, v1] = [s.a, s.b].map(|p| {
            *indices.entry(p).or_insert_with(|| {
                let position = nalgebra::Point2::new(p.0 as f64, p.1 as f64);
                vertices.push(Vertex { position, is_boundary: false });
                vertices.len() - 1
            })
        });
        let assignment = s.kind.unwrap_or(CreaseAssignment::Valley);
        creases.push(Crease { v0, v1, assignment, target_fold_angle: 0.0 });
    }
    CreasePattern { vertices, creases, faces: Vec::new() }
}
