//! Montes y valles: lo que dice la imagen, comprobado y completado por el motor.

use engine::cp::{Crease, CreaseAssignment, CreasePattern, Vertex};
use engine::flat_fold::{local_flat_foldability_check, FlatFoldViolationKind};
use engine::flat_layers::job::{FlatLayerJob, FlatLayers, JobStatus, LayerParams};
use engine::islands::island_links;
use engine::mv_assign::{AssignOutcome, AssignParams, AssignStatus, MvAssignJob};
use engine::planar::{self, planarize_with_border, PlanarError};

enum State {
    /// Comprobando que lo leído pliega tal cual.
    Check(Box<FlatLayerJob>),
    /// Calculando los pliegues libres.
    Assign(Box<MvAssignJob>),
    Done,
}

/// Una línea leída, en las unidades de quien la lee.
#[derive(Clone, Copy)]
pub(super) struct Line {
    pub a: (f64, f64),
    pub b: (f64, f64),
    /// `None` = el color no dice si es monte o valle.
    pub kind: Option<CreaseAssignment>,
    pub weak: bool,
    /// Es un trozo de un pliegue curvo.
    pub curved: bool,
}

/// El patrón terminado, en las unidades en que se leyó.
pub(super) struct Solved {
    pub cp: CreasePattern,
    pub computed: usize,
    pub folds: Option<bool>,
    pub curved: bool,
}

pub(super) struct Solve {
    cp: CreasePattern,
    /// Pliegues sin color (no tienen más remedio que calcularse) y de color dudoso.
    unknown: Vec<bool>,
    weak: Vec<bool>,
    free: Vec<bool>,
    computed: usize,
    folds: Option<bool>,
    curved: bool,
    state: State,
}

impl Solve {
    /// `border` es el contorno del papel, en sentido antihorario.
    pub fn new(border: &[(f64, f64)], lines: &[Line]) -> Solve {
        let mut trazos: Vec<planar::Segment> = lines
            .iter()
            .map(|s| match s.kind {
                Some(CreaseAssignment::Mountain) => planar::Segment::mountain(s.a, s.b),
                _ => planar::Segment::valley(s.a, s.b),
            })
            .collect();
        let mut leido = planarize_with_border(border, &trazos);
        if let Err(PlanarError::Disconnected) = leido {
            trazos.extend(island_links(border, &trazos));
            leido = planarize_with_border(border, &trazos);
        }
        let (cp, plano) = match leido {
            Ok(cp) => (cp, true),
            // Lo leído no forma un patrón (un pliegue colgante, por ejemplo): se entrega suelto.
            Err(_) => (suelto(border, lines), false),
        };
        // Cada pliegue del patrón hereda la duda del trazo del que sale.
        let origen: Vec<Option<&Line>> = cp
            .creases
            .iter()
            .map(|c| {
                let (p, q) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
                let medio = ((p.x + q.x) / 2.0, (p.y + q.y) / 2.0);
                if !c.assignment.is_fold() {
                    return None;
                }
                lines.iter().min_by(|s, t| detour(s, medio).total_cmp(&detour(t, medio)))
            })
            .collect();
        // Un pliegue curvo no pliega plano, y Maekawa no dice nada de sus colores.
        let curved = lines.iter().any(|l| l.curved);
        let unknown: Vec<bool> = if plano && !curved && colors_mean_nothing(&cp) {
            origen.iter().map(Option::is_some).collect()
        } else {
            origen.iter().map(|s| s.is_some_and(|s| s.kind.is_none())).collect()
        };
        let weak = origen.iter().map(|s| s.is_some_and(|s| s.weak)).collect();
        let mut solve = Solve {
            free: unknown.clone(),
            cp,
            unknown,
            weak,
            computed: 0,
            folds: None,
            curved,
            state: State::Done,
        };
        let plano = plano && solve.free_bad_vertices();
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
    ///
    /// `false` = en alguno el fallo es de la geometría: ningún color lo arregla, y buscarlos por
    /// todo el patrón sería perder el tiempo.
    fn free_bad_vertices(&mut self) -> bool {
        use FlatFoldViolationKind::{DegreeNotFoldable, Kawasaki};
        let Err(malos) = local_flat_foldability_check(&self.cp, 1e-6) else { return true };
        if malos.iter().any(|m| matches!(m.kind, DegreeNotFoldable { .. } | Kawasaki { .. })) {
            return false;
        }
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
        true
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

    /// El resultado (`None` si no ha terminado).
    pub fn into_solved(self) -> Option<Solved> {
        if !matches!(self.state, State::Done) {
            return None;
        }
        let mut cp = self.cp;
        cp.faces.clear();
        let Solve { computed, folds, curved, .. } = self;
        Some(Solved { cp, computed, folds, curved })
    }
}

/// Lo que alarga el camino de punta a punta pasar por `p`: nada, si está en la línea.
fn detour(s: &Line, p: (f64, f64)) -> f64 {
    let d = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1);
    d(s.a, p) + d(p, s.b) - d(s.a, s.b)
}

/// ¿Dicen algo los colores? Si en la mayoría de los vértices no hay dos montes más que valles, o al
/// revés (Maekawa), el dibujo los usa para otra cosa, o es todo de un color.
fn colors_mean_nothing(cp: &CreasePattern) -> bool {
    let mut around = vec![(0i32, 0i32); cp.vertices.len()];
    for c in cp.creases.iter().filter(|c| c.assignment.is_fold()) {
        let up = if c.assignment == CreaseAssignment::Mountain { 1 } else { -1 };
        for v in [c.v0, c.v1] {
            around[v].0 += 1;
            around[v].1 += up;
        }
    }
    let inside = cp.vertices.iter().zip(around).filter(|(v, _)| !v.is_boundary);
    let even: Vec<i32> =
        inside.filter(|(_, (n, _))| *n >= 4 && n % 2 == 0).map(|(_, (_, up))| up.abs()).collect();
    2 * even.iter().filter(|&&up| up != 2).count() > even.len()
}

/// El contorno y los trazos tal cual, sin partir en los cruces.
fn suelto(border: &[(f64, f64)], lines: &[Line]) -> CreasePattern {
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices = std::collections::BTreeMap::new();
    let mut creases = Vec::new();
    let sides = (0..border.len())
        .map(|i| (border[i], border[(i + 1) % border.len()], CreaseAssignment::Border));
    let folds = lines.iter().map(|s| (s.a, s.b, s.kind.unwrap_or(CreaseAssignment::Valley)));
    for (a, b, assignment) in sides.chain(folds) {
        let [v0, v1] = [a, b].map(|p| {
            *indices.entry([p.0, p.1].map(f64::to_bits)).or_insert_with(|| {
                let position = nalgebra::Point2::new(p.0, p.1);
                let is_boundary = assignment == CreaseAssignment::Border;
                vertices.push(Vertex { position, is_boundary });
                vertices.len() - 1
            })
        });
        creases.push(Crease { v0, v1, assignment, target_fold_angle: 0.0 });
    }
    CreasePattern { vertices, creases, faces: Vec::new() }
}
