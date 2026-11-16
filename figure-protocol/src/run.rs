//! `run_job`: el UNICO bucle que ejecuta el job de la figura, y la traduccion de su resultado
//! a [`FigureReport`] con los culpables resueltos a geometria de papel.

use crate::canon::Canonical;
use crate::{
    Culprit, CulpritCause, CulpritGeom, FigureMesh, FigureReport, FigureRequest, FigureVerdict,
    MeshStats, PhaseTag, TrackRequest,
};
use engine::cp::CreasePattern;
use engine::flat_diagnosis::{FlatIssue, MalformedKind};
use engine::flat_figure::{
    figure_bar_strain, FinalFigure, FinalFigureJob, FinalFigureOutcome, FinalFigureParams,
    FinalPhase, FinalStatus, ZNote,
};
use engine::flat_fold::FlatFoldViolationKind;
use engine::flat_layers::job::{LayerParams, LayerPhase, Unsatisfiability};
use engine::fold_track::{FoldTrack, FoldTrackJob, TrackPhase, TrackStep};

/// Unidades de trabajo por paso del job. Fijo y en UNIDADES (nunca tiempo): asi el resultado y
/// la cadencia del progreso no dependen de la maquina. (El resultado ademas no depende del
/// troceo: `step(1)` == `step(inf)` bit a bit, garantizado por el motor.)
pub const CHUNK: u64 = 64;

fn tag(phase: FinalPhase) -> PhaseTag {
    match phase {
        FinalPhase::Layers(LayerPhase::Overlay) => PhaseTag::Overlay,
        FinalPhase::Layers(LayerPhase::Problem) => PhaseTag::Problem,
        FinalPhase::Layers(LayerPhase::Seed) => PhaseTag::Seed,
        FinalPhase::Layers(LayerPhase::InitialAssignment) => PhaseTag::InitialAssignment,
        FinalPhase::Layers(LayerPhase::Components) => PhaseTag::Components,
        FinalPhase::Layers(LayerPhase::Search) => PhaseTag::Search,
        FinalPhase::Figure => PhaseTag::Figure,
        FinalPhase::Verify => PhaseTag::Verify,
    }
}

/// Ejecuta el trabajo de `req` hasta el final.
///
/// * `progress(fase, unidades)` se llama tras cada paso (las unidades son monotonas).
/// * `keep_going()` se consulta ANTES de cada paso: si devuelve `false` se corta en esa frontera
///   y se devuelve `None` (la cancelacion nativa; en la web se cancela con `terminate()`).
///
/// Es el mismo codigo en el worker y en el hilo nativo, asi que el resultado es el mismo por
/// construccion. No consulta el reloj ni usa hilos. (`req.protocol` no se comprueba aqui: es
/// asunto de quien recibe el mensaje.)
pub fn run_job(
    req: &FigureRequest,
    progress: impl FnMut(PhaseTag, u64),
    keep_going: impl FnMut() -> bool,
) -> Option<FigureReport> {
    run_figure(req, progress, keep_going).map(|(report, _)| report)
}

/// La figura certificada con el patron convexificado sobre el que se hizo (los dos en la
/// numeracion CANONICA) y la traduccion de vuelta a la de entrada.
type CertifiedFigure = (CreasePattern, Box<FinalFigure>, Option<Canonical>);

/// La figura del patron de `req`, calculada sobre su numeracion CANONICA (ver [`crate::canon`]):
/// el informe sale con los indices traducidos al patron de entrada; la figura certificada, en
/// canonico (la pista se calcula sobre ella y se traduce al final).
fn run_figure(
    req: &FigureRequest,
    mut progress: impl FnMut(PhaseTag, u64),
    mut keep_going: impl FnMut() -> bool,
) -> Option<(FigureReport, Option<CertifiedFigure>)> {
    let defaults = LayerParams::default();
    let layers = LayerParams {
        work_cap: match req.work_cap {
            Some(n) => Some(n),
            None => defaults.work_cap,
        },
        ..defaults
    };
    let canon = Canonical::of(&req.cp, layers.rel_tolerance);
    let input = canon.as_ref().map_or(&req.cp, |c| &c.cp);
    let mut job =
        FinalFigureJob::new(input, FinalFigureParams { layers, thickness: req.thickness });
    loop {
        if !keep_going() {
            return None;
        }
        match job.step(CHUNK) {
            FinalStatus::Running { phase, units_done } => progress(tag(phase), units_done),
            FinalStatus::Done => break,
        }
    }
    let units = job.units_done();
    let convex = job.convex_input().cloned();
    let verdict = match (job.outcome(), &canon) {
        // El estirado de barra se mide contra el patron CANONICO: la figura traducida conserva
        // su `vertex_node` canonico. Los culpables, contra el convexificado de entrada.
        (Some(outcome), Some(c)) => {
            verdict_of(&c.outcome(outcome), &c.cp, c.convex().unwrap_or(&req.cp))
        }
        (Some(outcome), None) => verdict_of(outcome, &req.cp, convex.as_ref().unwrap_or(&req.cp)),
        (None, _) => {
            FigureVerdict::Failed { message: "el trabajo termino sin resultado".to_string() }
        }
    };
    let certified = match (job.into_outcome(), convex) {
        (Some(FinalFigureOutcome::Figure(f)), Some(convex)) => Some((convex, f, canon)),
        _ => None,
    };
    Some((FigureReport { job: req.job, units, verdict }, certified))
}

/// Avance de [`run_job_and_track`]: primero la figura, despues la pista.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RunProgress {
    Figure { phase: PhaseTag, units: u64 },
    Track { phase: TrackPhase, units: u64, fold_t: f64 },
}

/// Lo que sale de [`run_job_and_track`]: el informe de la figura y, si hubo figura certificada,
/// su pista (con el veredicto que sea: completa, parcial o no disponible).
#[derive(Debug, Clone)]
pub struct TrackOutcome {
    pub report: FigureReport,
    pub track: Option<FoldTrack>,
}

/// Unidades de trabajo de la pista por paso (fijo y en UNIDADES, como [`CHUNK`]).
pub const TRACK_CHUNK: u64 = 64;

/// La figura y, tras certificarla, su pista de plegado. El mismo bucle en el worker y en el hilo
/// nativo.
///
/// * `on_figure` recibe el informe de la figura en cuanto esta (antes de calcular la pista): es
///   el `Done` que la ventana espera.
/// * `keep_going()` se consulta antes de cada paso de las dos etapas; `false` corta y devuelve
///   `None` (cancelacion nativa).
pub fn run_job_and_track(
    req: &TrackRequest,
    on_figure: impl FnMut(&FigureReport),
    progress: impl FnMut(RunProgress),
    keep_going: impl FnMut() -> bool,
) -> Option<TrackOutcome> {
    run_job_and_track_staged(req, on_figure, progress, |_, _| {}, keep_going)
}

/// Como [`run_job_and_track`], y `on_stage(etapa, etapas)` avisa cada vez que la pista por
/// etapas empieza a calcular otra («etapa 3 de 6», en el orden de CALCULO: la primera es la de la
/// figura). Una pista de una sola etapa no lo llama nunca.
pub fn run_job_and_track_staged(
    req: &TrackRequest,
    mut on_figure: impl FnMut(&FigureReport),
    mut progress: impl FnMut(RunProgress),
    mut on_stage: impl FnMut(u32, u32),
    mut keep_going: impl FnMut() -> bool,
) -> Option<TrackOutcome> {
    let (report, certified) = run_figure(
        &req.figure,
        |phase, units| progress(RunProgress::Figure { phase, units }),
        &mut keep_going,
    )?;
    on_figure(&report);
    let Some((convex, figure, canon)) = certified else {
        return Some(TrackOutcome { report, track: None });
    };
    let mut job = FoldTrackJob::with_layers(&convex, &figure, req.track);
    let mut stage = None;
    loop {
        if !keep_going() {
            return None;
        }
        match job.step(TRACK_CHUNK) {
            TrackStep::Running { phase, units_done, fold_t } => {
                progress(RunProgress::Track { phase, units: units_done, fold_t });
                let now = job.stage_progress();
                if now != stage {
                    stage = now;
                    if let Some((n, of)) = now {
                        on_stage(n, of);
                    }
                }
            }
            TrackStep::Done => break,
        }
    }
    let mut track = job.into_outcome();
    if let (Some(t), Some(c)) = (track.as_mut(), canon.as_ref()) {
        c.track(t);
    }
    Some(TrackOutcome { report, track })
}

fn verdict_of(
    outcome: &FinalFigureOutcome,
    original: &CreasePattern,
    base: &CreasePattern,
) -> FigureVerdict {
    match outcome {
        FinalFigureOutcome::Figure(f) => FigureVerdict::Figure(Box::new(mesh_of(f, original))),
        FinalFigureOutcome::NotFlat(d) => {
            FigureVerdict::NotFlat { culprits: issues_culprits(&d.issues, base) }
        }
        FinalFigureOutcome::Unsatisfiable(u) => {
            let (faces, constraint): (Vec<u32>, String) = match u {
                Unsatisfiability::Constraint(c) => (
                    c.conflict_faces.clone(),
                    format!("restriccion {:?} entre las caras {:?}", c.constraint, c.faces),
                ),
                Unsatisfiability::Component { component, faces } => {
                    (faces.clone(), format!("la componente {component} no tiene solucion"))
                }
            };
            FigureVerdict::Unsatisfiable {
                culprits: face_culprits(
                    faces.iter().map(|&f| f as usize),
                    base,
                    CulpritCause::UnsatisfiableFace,
                    "cara implicada en un conflicto de capas",
                ),
                constraint,
            }
        }
        FinalFigureOutcome::TooHard { component, size, explored, found } => {
            FigureVerdict::TooHard {
                component: clamp_u32(*component),
                size: clamp_u32(*size),
                explored: *explored,
                found: clamp_u32(*found),
            }
        }
        FinalFigureOutcome::Pinch { faces, .. } => FigureVerdict::Pinch {
            culprits: face_culprits(
                faces.iter().copied(),
                base,
                CulpritCause::PinchFace,
                "cara de un pellizco que atraviesa la figura",
            ),
        },
        FinalFigureOutcome::Failed(e) => FigureVerdict::Failed { message: format!("{e:?}") },
    }
}

fn clamp_u32(x: usize) -> u32 {
    u32::try_from(x).unwrap_or(u32::MAX)
}

fn mesh_of(f: &FinalFigure, original: &CreasePattern) -> FigureMesh {
    let fig = &f.figure;
    let s = &fig.stats;
    FigureMesh {
        thickness: fig.thickness,
        points: fig.points.iter().map(|p| [p[0], p[1]]).collect(),
        nodes: fig.nodes.iter().map(|n| [n.point, n.k]).collect(),
        triangles: fig
            .triangles
            .iter()
            .map(|t| [t.face, t.nodes[0], t.nodes[1], t.nodes[2]])
            .collect(),
        face_flipped: f.face_flipped.clone(),
        notes: fig
            .notes
            .iter()
            .map(|n| match n {
                ZNote::InteriorContact { point, faces } => format!(
                    "contacto interior en el punto {point}: una cara toca una capa ajena (caras {faces:?})"
                ),
            })
            .collect(),
        stats: MeshStats {
            points: s.points as u64,
            cells: s.cells as u64,
            nodes: s.nodes as u64,
            triangles: s.triangles as u64,
            steiner: s.steiner as u64,
            pinch_points: s.pinch_points as u64,
            merged_nodes: s.merged_nodes as u64,
            max_faces_at_point: s.max_faces_at_point,
            max_stack: s.max_stack,
            max_k: s.max_k,
            max_vertex_k: s.max_vertex_k,
            vertex_points_added: s.vertex_points_added as u64,
            empty_cells: s.empty_cells as u64,
            max_vertex_offset: s.max_vertex_offset,
            overlay_eps: s.overlay_eps,
        },
        bar_strain: figure_bar_strain(original, fig),
    }
}

// ------------------------------------------------------------ culpables en el papel

fn point_of(cp: &CreasePattern, v: usize) -> Option<[f64; 2]> {
    let p = cp.vertices.get(v)?.position;
    (p.x.is_finite() && p.y.is_finite()).then_some([p.x, p.y])
}

fn vertex_geom(cp: &CreasePattern, v: usize) -> CulpritGeom {
    point_of(cp, v).map_or(CulpritGeom::None, CulpritGeom::Point)
}

fn segment_geom(cp: &CreasePattern, a: usize, b: usize) -> CulpritGeom {
    match (point_of(cp, a), point_of(cp, b)) {
        (Some(p), Some(q)) => CulpritGeom::Segment([p, q]),
        _ => CulpritGeom::None,
    }
}

fn crease_geom(cp: &CreasePattern, crease: usize) -> CulpritGeom {
    cp.creases.get(crease).map_or(CulpritGeom::None, |c| segment_geom(cp, c.v0, c.v1))
}

fn face_geom(cp: &CreasePattern, face: usize) -> CulpritGeom {
    let Some(f) = cp.faces.get(face) else { return CulpritGeom::None };
    let pts: Option<Vec<[f64; 2]>> = f.vertices.iter().map(|&v| point_of(cp, v)).collect();
    pts.map_or(CulpritGeom::None, CulpritGeom::Polygon)
}

fn face_culprits(
    faces: impl Iterator<Item = usize>,
    cp: &CreasePattern,
    cause: CulpritCause,
    what: &str,
) -> Vec<Culprit> {
    faces
        .map(|f| Culprit { cause, text: format!("cara {f}: {what}"), geom: face_geom(cp, f) })
        .collect()
}

/// Resuelve los hallazgos del diagnostico plano a geometria del papel. `cp` es el patron sobre
/// el que se hizo el diagnostico (el convexificado si se pudo convexificar; si no, el original).
fn issues_culprits(issues: &[FlatIssue], cp: &CreasePattern) -> Vec<Culprit> {
    issues
        .iter()
        .map(|issue| match issue {
            FlatIssue::MalformedCp(kind) => match *kind {
                MalformedKind::VertexOutOfRange { vertex } => Culprit {
                    cause: CulpritCause::Malformed,
                    text: format!("el vertice {vertex} no existe"),
                    geom: CulpritGeom::None,
                },
                MalformedKind::NonFinitePosition { vertex } => Culprit {
                    cause: CulpritCause::Malformed,
                    text: format!("el vertice {vertex} tiene una posicion no finita"),
                    geom: CulpritGeom::None,
                },
                MalformedKind::FaceEdgeWithoutCrease { face, v0, v1 } => Culprit {
                    cause: CulpritCause::Malformed,
                    text: format!("la cara {face} tiene una arista ({v0}, {v1}) sin crease"),
                    geom: segment_geom(cp, v0, v1),
                },
            },
            FlatIssue::DegenerateCrease { crease, length } => Culprit {
                cause: CulpritCause::DegenerateCrease,
                text: format!("crease {crease} degenerada (longitud {length:.3e})"),
                geom: crease_geom(cp, *crease),
            },
            FlatIssue::DisconnectedPaper { components } => Culprit {
                cause: CulpritCause::DisconnectedPaper,
                text: if *components == 0 {
                    "el patron no tiene caras".to_string()
                } else {
                    format!("el papel esta partido en {components} piezas")
                },
                geom: CulpritGeom::None,
            },
            FlatIssue::VertexHolonomy { vertex, displacement, .. } => Culprit {
                cause: CulpritCause::Holonomy,
                text: format!(
                    "vertice {vertex}: el plegado no cierra a su alrededor (desplazamiento {displacement:.3e})"
                ),
                geom: vertex_geom(cp, *vertex),
            },
            FlatIssue::LocalFlatFold { vertex, kind } => Culprit {
                cause: CulpritCause::LocalFlatFold,
                text: format!("vertice {vertex}: no es plano-plegable por si solo ({})", kind_text(kind)),
                geom: vertex_geom(cp, *vertex),
            },
            FlatIssue::CycleMismatch { crease, distance } => Culprit {
                cause: CulpritCause::CycleMismatch,
                text: format!("crease {crease}: un lazo no cierra (distancia {distance:.3e})"),
                geom: crease_geom(cp, *crease),
            },
            FlatIssue::NotIsometric { vertex, distance } => Culprit {
                cause: CulpritCause::NotIsometric,
                text: format!(
                    "vertice {vertex}: el papel toca consigo mismo (distancia {distance:.3e})"
                ),
                geom: vertex_geom(cp, *vertex),
            },
            FlatIssue::NonConvexFace { face } => Culprit {
                cause: CulpritCause::NonConvexFace,
                text: format!("cara {face}: no convexa y no se puede partir"),
                geom: face_geom(cp, *face),
            },
        })
        .collect()
}

/// Texto de un fallo local de vertice con los `f64` REDONDEADOS (`{:.3e}`).
///
/// `{:?}` imprimiria los floats enteros, y los que salen de `flat_fold` (residuo de Kawasaki,
/// sectores) dependen de `atan2`: medido en W.7, el motor da UN ULTIMO DIGITO distinto en wasm y
/// en nativo. Con el texto redondeado, el informe de un patron no plano es identico byte a byte
/// en las dos plataformas, y tres cifras bastan para que el usuario lea la magnitud.
fn kind_text(kind: &FlatFoldViolationKind) -> String {
    let list = |xs: &[f64]| xs.iter().map(|x| format!("{x:.3e}")).collect::<Vec<_>>().join(", ");
    match kind {
        FlatFoldViolationKind::Kawasaki { residual } => {
            format!("Kawasaki {{ residual: {residual:.3e} }}")
        }
        FlatFoldViolationKind::BigLittleBig { creases, little, neighbours, shared } => format!(
            "BigLittleBig {{ creases: {creases:?}, little: {little:.3e}, neighbours: ({:.3e}, {:.3e}), shared: {shared:?} }}",
            neighbours.0, neighbours.1
        ),
        FlatFoldViolationKind::GeneralizedBigLittleBig {
            creases,
            equal_sector,
            run_len,
            mountains,
            valleys,
        } => format!(
            "GeneralizedBigLittleBig {{ creases: {creases:?}, equal_sector: {equal_sector:.3e}, run_len: {run_len}, mountains: {mountains}, valleys: {valleys} }}"
        ),
        FlatFoldViolationKind::CrimpStuck { creases, sectors } => {
            format!("CrimpStuck {{ creases: {creases:?}, sectors: [{}] }}", list(sectors))
        }
        other => format!("{other:?}"),
    }
}
