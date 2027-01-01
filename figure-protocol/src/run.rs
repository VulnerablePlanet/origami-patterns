//! `run_job`: el UNICO bucle que ejecuta el job de la figura, y la traduccion de su resultado
//! a [`FigureReport`] con los culpables resueltos a geometria de papel.

use crate::canon::Canonical;
use crate::{
    Culprit, CulpritCause, CulpritGeom, FigureMesh, FigureReport, FigureRequest, FigureVerdict,
    MeshStats, PhaseTag, TrackRequest,
};
use engine::cp::CreasePattern;
use engine::curved_fold::curved_track;
use engine::curves::curve_points;
use engine::flat_diagnosis::{
    diagnose_flat, DiagnoseConfig, FlatDiagnosis, FlatIssue, MalformedKind,
};
use engine::flat_figure::{
    figure_bar_strain, FinalFigure, FinalFigureJob, FinalFigureOutcome, FinalFigureParams,
    FinalPhase, FinalStatus, ZNote,
};
use engine::flat_fold::FlatFoldViolationKind;
use engine::flat_layers::job::{LayerParams, LayerPhase, Unsatisfiability};
use engine::fold_track::{
    default_threads, quick_track, FoldTrack, FoldTrackJob, KeepGoing, TrackPhase, TrackStatus,
    TrackStep, QUICK_GOOD_STRAIN,
};
use std::sync::Arc;

/// Unidades de trabajo por paso del job. Fijo y en UNIDADES (nunca tiempo): asi el resultado y
/// la cadencia del progreso no dependen de la maquina. (El resultado ademas no depende del
/// troceo: `step(1)` == `step(inf)` bit a bit, garantizado por el motor.)
pub const CHUNK: u64 = 64;

pub(crate) fn tag(phase: FinalPhase) -> PhaseTag {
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
    let mut verdict =
        report_verdict(req, canon.as_ref(), convex.as_ref(), job.outcome(), layers.rel_tolerance);
    if let FigureVerdict::NotFlat { culprits } = &verdict {
        if folds_in_space(culprits, &req.cp) {
            verdict = FigureVerdict::Curved;
        }
    }
    let certified = match (job.into_outcome(), convex) {
        (Some(FinalFigureOutcome::Figure(f)), Some(convex)) => Some((convex, f, canon)),
        _ => None,
    };
    Some((FigureReport { job: req.job, units, verdict }, certified))
}

/// ¿Es un patron curvo al que solo le fallan los angulos? Donde acaba una curva (el aro de un
/// cuenco) o un pliegue unido a ella hace un pico, el papel no queda plano ni tiene por que. Si son
/// errores del dibujo un nudo sin curvas, un quiebro que cambia de color o una cara rota.
fn folds_in_space(culprits: &[Culprit], cp: &CreasePattern) -> bool {
    if !culprits.iter().any(|c| c.cause == CulpritCause::Curve) {
        return false;
    }
    let mut folds = vec![Vec::new(); cp.vertices.len()];
    for c in cp.creases.iter().filter(|c| c.assignment.is_fold()) {
        folds[c.v0].push((c.v1, c.assignment));
        folds[c.v1].push((c.v0, c.assignment));
    }
    // Lo unido a una curva por pliegues, sin pasar por el borde del papel.
    let mut joined = curve_points(cp);
    let mut pending: Vec<usize> = (0..joined.len()).filter(|&v| joined[v]).collect();
    while let Some(v) = pending.pop() {
        if !cp.vertices[v].is_boundary {
            for &(next, _) in &folds[v] {
                if !std::mem::replace(&mut joined[next], true) {
                    pending.push(next);
                }
            }
        }
    }
    let is_knot = |at: [f64; 2]| {
        let far = |v: usize| {
            let p = cp.vertices[v].position;
            (p.x - at[0]).hypot(p.y - at[1])
        };
        let nearest = (0..folds.len()).min_by(|&a, &b| far(a).total_cmp(&far(b)));
        nearest.is_some_and(|v| {
            let bend = matches!(folds[v][..], [(_, a), (_, b)] if a == b);
            joined[v] && (bend || folds[v].len() >= 3 || cp.vertices[v].is_boundary)
        })
    };
    culprits.iter().all(|c| match (c.cause, &c.geom) {
        (CulpritCause::Curve, _) => true,
        (
            CulpritCause::Kawasaki
            | CulpritCause::OddDegree
            | CulpritCause::Holonomy
            | CulpritCause::BorderFan,
            CulpritGeom::Point(at),
        ) => is_knot(*at),
        _ => false,
    })
}

/// Avance de [`run_job_and_track`]: primero la figura, despues la pista.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RunProgress {
    Figure { phase: PhaseTag, units: u64 },
    Track { phase: TrackPhase, units: u64, fold_t: f64 },
}

/// Lo que sale de [`run_job_and_track`]: el informe de la figura y, si hubo figura certificada o
/// los pliegues son curvos, su pista (con el veredicto que sea: completa, parcial o no disponible).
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
    on_figure: impl FnMut(&FigureReport),
    progress: impl FnMut(RunProgress),
    on_stage: impl FnMut(u32, u32),
    keep_going: impl FnMut() -> bool,
) -> Option<TrackOutcome> {
    track_loop(req, on_figure, |_| {}, progress, on_stage, keep_going, None)
}

/// Como [`run_job_and_track_staged`], con una consulta de cancelación que la pista mira también
/// DENTRO de sus pasos largos (las etapas de una ronda, que corren en paralelo, y cada fotograma
/// del tramo aproximado): ver [`FoldTrackJob::with_keep_going`]. Es el camino del escritorio, que
/// cancela con un `AtomicBool`; la web cancela con `terminate()` del worker.
///
/// MEDIDO (proyecto 5x5 de la comunidad, v0.2.0): consultando solo entre pasos, un paso del tramo
/// aproximado tuvo la CPU ~114 s después de «Cancelar». Sin cancelar, el resultado es el mismo.
pub fn run_job_and_track_cancellable(
    req: &TrackRequest,
    on_figure: impl FnMut(&FigureReport),
    progress: impl FnMut(RunProgress),
    on_stage: impl FnMut(u32, u32),
    keep_going: KeepGoing,
) -> Option<TrackOutcome> {
    run_job_and_fold(req, on_figure, |_| {}, progress, on_stage, keep_going)
}

/// Caras hasta las que la fisica afina una pista rapida que estira el papel, o la sustituye si no
/// salio.
///
/// El coste de la fisica crece mucho mas deprisa que el patron: MEDIDO, 14 s con las 59 caras de
/// la grulla y mas de 80 s, sin acabar, con 425. Por encima de esto serian muchos minutos de
/// procesador por un movimiento que ya se ve, asi que se queda la rapida, con su aviso. Si la
/// rapida no salio, tampoco se intenta: MEDIDO, con 1.742 caras la fisica no acaba ni un paso en
/// 50 s; se dice por que no hay movimiento y queda la figura.
pub const REFINE_MAX_FACES: usize = 800;

/// La figura y su plegado, lo antes posible. Es el camino de la ventana.
///
/// Con `req.track.quick` la pista rapida se calcula primero. Si no estira el papel, es la
/// definitiva y no hay mas trabajo. Si lo estira y el patron no pasa de [`REFINE_MAX_FACES`],
/// `on_preview` la entrega para que la barra ya se mueva y la fisica calcula la suya; al final
/// queda la que menos estire. Si la rapida no sale, la fisica la sustituye con ese mismo limite de
/// caras; por encima, la pista es la rapida, [`TrackStatus::Unavailable`]. Sin `quick`, igual que
/// [`run_job_and_track_cancellable`].
pub fn run_job_and_fold(
    req: &TrackRequest,
    on_figure: impl FnMut(&FigureReport),
    on_preview: impl FnMut(&FoldTrack),
    progress: impl FnMut(RunProgress),
    on_stage: impl FnMut(u32, u32),
    keep_going: KeepGoing,
) -> Option<TrackOutcome> {
    let outer = Arc::clone(&keep_going);
    track_loop(req, on_figure, on_preview, progress, on_stage, move || outer(), Some(keep_going))
}

/// ¿Es la pista rapida la definitiva, sin pasar por la fisica?
fn settles(quick: &FoldTrack, faces: usize) -> bool {
    faces > REFINE_MAX_FACES
        || quick.status == TrackStatus::Complete
            && quick.metrics.strain_motion_p99_max <= QUICK_GOOD_STRAIN
}

/// ¿Sustituye la pista fisica a la rapida que ya se esta viendo?
fn improves(physical: &FoldTrack, quick: &FoldTrack) -> bool {
    physical.status == TrackStatus::Complete
        && physical.metrics.strain_p99_max <= quick.metrics.strain_p99_max
}

/// El avance de un plegado curvo, que no cuenta unidades, en unidades.
const CURVED_UNITS: f64 = 100_000.0;

fn track_loop(
    req: &TrackRequest,
    mut on_figure: impl FnMut(&FigureReport),
    mut on_preview: impl FnMut(&FoldTrack),
    mut progress: impl FnMut(RunProgress),
    mut on_stage: impl FnMut(u32, u32),
    mut keep_going: impl FnMut() -> bool,
    inner: Option<KeepGoing>,
) -> Option<TrackOutcome> {
    let (report, certified) = run_figure(
        &req.figure,
        |phase, units| progress(RunProgress::Figure { phase, units }),
        &mut keep_going,
    )?;
    on_figure(&report);
    if report.verdict == FigureVerdict::Curved {
        let keep_going = std::cell::RefCell::new(keep_going);
        let track = curved_track(&req.figure.cp, &|| (keep_going.borrow_mut())(), |done| {
            let units = (done * CURVED_UNITS) as u64;
            progress(RunProgress::Track { phase: TrackPhase::Unfold, units, fold_t: 1.0 - done });
        })?;
        return Some(TrackOutcome { report, track: Some(track) });
    }
    let Some((convex, figure, canon)) = certified else {
        return Some(TrackOutcome { report, track: None });
    };
    let translate = |track: &mut FoldTrack| {
        if let Some(c) = canon.as_ref() {
            c.track(track);
        }
    };
    let mut quick = None;
    if req.track.quick {
        let go = || inner.as_ref().is_none_or(|go| go());
        let mut track = quick_track(&convex, &figure, default_threads(), &go)?;
        translate(&mut track);
        if settles(&track, convex.faces.len()) {
            return Some(TrackOutcome { report, track: Some(track) });
        }
        if track.status == TrackStatus::Complete {
            on_preview(&track);
            quick = Some(track);
        }
    }
    let mut job = FoldTrackJob::with_layers(&convex, &figure, req.track);
    if let Some(inner) = inner {
        job = job.with_keep_going(inner);
    }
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
    // cancelada a mitad de un paso: no hay pista
    if job.interrupted() {
        return None;
    }
    let mut track = job.into_outcome();
    if let Some(t) = track.as_mut() {
        translate(t);
    }
    if let Some(quick) = quick {
        track = track.filter(|t| improves(t, &quick)).or(Some(quick));
    }
    Some(TrackOutcome { report, track })
}

/// El veredicto del informe. `convex` es el patron convexificado sobre el que trabajo el job (en
/// la numeracion CANONICA si hay `canon`).
fn report_verdict(
    req: &FigureRequest,
    canon: Option<&Canonical>,
    convex: Option<&CreasePattern>,
    outcome: Option<&FinalFigureOutcome>,
    rel_tolerance: f64,
) -> FigureVerdict {
    let Some(outcome) = outcome else {
        return FigureVerdict::Failed { message: "el trabajo termino sin resultado".to_string() };
    };
    // El estirado de barra se mide contra el patron CANONICO: la figura traducida conserva su
    // `vertex_node` canonico. Los culpables, contra el convexificado de entrada.
    // Los hallazgos se ordenan EN la numeracion en que se calcularon (la canonica, si la hay).
    let ranked;
    let outcome = match outcome {
        FinalFigureOutcome::NotFlat(d) => {
            let cp = convex.or(canon.map(|c| &c.cp)).unwrap_or(&req.cp);
            ranked = FinalFigureOutcome::NotFlat(Box::new(FlatDiagnosis {
                issues: prioritize(&d.issues, cp),
                ..(**d).clone()
            }));
            &ranked
        }
        other => other,
    };
    let mut verdict = match canon {
        Some(c) => verdict_of(&c.outcome(outcome), &c.cp, c.convex().unwrap_or(&req.cp)),
        None => verdict_of(outcome, &req.cp, convex.unwrap_or(&req.cp)),
    };
    // Un fallo de capas oculta los fallos LOCALES de vertice: el diagnostico los encontro, pero
    // el veredicto solo lleva las caras. Son lo primero que la persona puede corregir, asi que
    // se recuperan y viajan por delante. Solo se calcula si NO hay figura: los patrones que
    // pliegan no pagan nada.
    if let (
        Some(convex),
        FigureVerdict::Unsatisfiable { culprits, .. } | FigureVerdict::Pinch { culprits },
    ) = (convex, &mut verdict)
    {
        let issues = local_issues(convex, rel_tolerance);
        let (issues, base) = match canon {
            Some(c) => (c.issues(&issues), c.convex().unwrap_or(&req.cp)),
            None => (issues, convex),
        };
        let mut all = issues_culprits(&issues, base);
        all.append(culprits);
        *culprits = all;
    }
    // Sin figura: el borde. Se consulta SOLO aqui (nunca cambia un veredicto con figura; D4 y
    // ADR-0009: avisa, no veta), y va tras los fallos locales y delante de las caras del conflicto.
    match &mut verdict {
        FigureVerdict::NotFlat { culprits }
        | FigureVerdict::Unsatisfiable { culprits, .. }
        | FigureVerdict::Pinch { culprits } => insert_border_culprits(culprits, &req.cp),
        _ => {}
    }
    verdict
}

/// Los defectos del borde de `cp` como culpables (geometria de papel: no necesitan traducir
/// indices).
fn border_culprits(cp: &CreasePattern) -> Vec<Culprit> {
    let defects = engine::border_fold::border_defects(cp);
    let fans = defects.fans.iter().map(|f| Culprit {
        cause: CulpritCause::BorderFan,
        text: format!(
            "vertice {} del borde: sus pliegues no se pueden aplanar por si solos",
            f.vertex
        ),
        geom: CulpritGeom::Point([f.position.0, f.position.1]),
    });
    let strips = defects.strips.iter().map(|s| Culprit {
        cause: CulpritCause::BorderStrip,
        text: format!(
            "tira del borde entre los vertices {} y {}: sus dos pliegues son iguales y el tramo \
             de en medio ({:.3}) es mas corto que los de al lado ({:.3} y {:.3})",
            s.vertices[0], s.vertices[1], s.lengths[1], s.lengths[0], s.lengths[2]
        ),
        geom: CulpritGeom::Segment([
            [s.positions[0].0, s.positions[0].1],
            [s.positions[1].0, s.positions[1].1],
        ]),
    });
    fans.chain(strips).collect()
}

/// Mete los culpables de borde de `cp` en `culprits`: detras de todo lo que no sea una cara del
/// conflicto y delante de la primera cara.
fn insert_border_culprits(culprits: &mut Vec<Culprit>, cp: &CreasePattern) {
    let border = border_culprits(cp);
    if border.is_empty() {
        return;
    }
    let at = culprits
        .iter()
        .position(|c| {
            matches!(
                c.cause,
                CulpritCause::UnsatisfiableFace
                    | CulpritCause::PinchFace
                    | CulpritCause::NonConvexFace
            )
        })
        .unwrap_or(culprits.len());
    culprits.splice(at..at, border);
}

/// Los fallos locales de vertice del patron convexificado `convex`, tal como los vio el job.
fn local_issues(convex: &CreasePattern, rel_tolerance: f64) -> Vec<FlatIssue> {
    let cfg = DiagnoseConfig { rel_tolerance, ..Default::default() };
    let local: Vec<FlatIssue> = diagnose_flat(convex, &cfg)
        .issues
        .into_iter()
        .filter(|i| matches!(i, FlatIssue::LocalFlatFold { .. }))
        .collect();
    prioritize(&local, convex)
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

pub(crate) fn vertex_geom(cp: &CreasePattern, v: usize) -> CulpritGeom {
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

pub(crate) fn face_culprits(
    faces: impl Iterator<Item = usize>,
    cp: &CreasePattern,
    cause: CulpritCause,
    what: &str,
) -> Vec<Culprit> {
    faces
        .map(|f| Culprit { cause, text: format!("cara {f}: {what}"), geom: face_geom(cp, f) })
        .collect()
}

// ------------------------------------------------------------ orden por gravedad

/// Que hay que corregir en un vertice que falla por si solo, de lo mas accionable a lo menos.
#[derive(Debug, Clone, Copy, PartialEq)]
enum LocalClass {
    /// Un error de modelado del patron (no una asignacion).
    Structural,
    OddDegree,
    /// Montanas y valles descompensados (se arregla invirtiendo pliegues).
    Maekawa,
    /// Angulos que no cierran (residuo de Kawasaki, en radianes).
    Kawasaki(f64),
    /// Cumple los dos pero un sector pequeno entre dos mayores (o un crimp) lo impide.
    Other,
}

impl LocalClass {
    fn cause(self) -> CulpritCause {
        match self {
            LocalClass::Structural | LocalClass::Other => CulpritCause::LocalFlatFold,
            LocalClass::OddDegree => CulpritCause::OddDegree,
            LocalClass::Maekawa => CulpritCause::Maekawa,
            LocalClass::Kawasaki(_) => CulpritCause::Kawasaki,
        }
    }
}

/// `(montanas, valles)` incidentes en cada vertice.
fn mv_counts(cp: &CreasePattern) -> Vec<(u32, u32)> {
    let mut counts = vec![(0u32, 0u32); cp.vertices.len()];
    for c in &cp.creases {
        let add = match c.assignment {
            engine::cp::CreaseAssignment::Mountain => (1, 0),
            engine::cp::CreaseAssignment::Valley => (0, 1),
            _ => continue,
        };
        for v in [c.v0, c.v1] {
            if let Some(slot) = counts.get_mut(v) {
                slot.0 += add.0;
                slot.1 += add.1;
            }
        }
    }
    counts
}

/// ¿El hallazgo es de un punto de un pliegue curvo? `curve` sale de [`curve_points`].
fn on_curve(issue: &FlatIssue, curve: &[bool]) -> bool {
    match issue {
        FlatIssue::LocalFlatFold { vertex, .. } | FlatIssue::VertexHolonomy { vertex, .. } => {
            curve.get(*vertex) == Some(&true)
        }
        _ => false,
    }
}

/// Las cuentas de monte/valle solo si hay algun fallo local que clasificar.
fn mv_counts_if_local(issues: &[FlatIssue], cp: &CreasePattern) -> Vec<(u32, u32)> {
    if issues.iter().any(|i| matches!(i, FlatIssue::LocalFlatFold { .. })) {
        mv_counts(cp)
    } else {
        Vec::new()
    }
}

fn mv_at(counts: &[(u32, u32)], vertex: usize) -> (u32, u32) {
    counts.get(vertex).copied().unwrap_or((0, 0))
}

/// Clasifica un fallo local. El grado impar y Kawasaki van primero porque ninguna asignacion los
/// arregla (Kawasaki gana a Maekawa: invertir un pliegue no cierra los angulos); despues, un
/// vertice con la diferencia monte/valle distinta de 2 es de asignacion.
fn local_class(kind: &FlatFoldViolationKind, mv: (u32, u32)) -> LocalClass {
    match kind {
        FlatFoldViolationKind::VertexOutOfRange
        | FlatFoldViolationKind::DegenerateGeometry { .. }
        | FlatFoldViolationKind::BorderCreaseAtInteriorVertex { .. } => LocalClass::Structural,
        FlatFoldViolationKind::DegreeNotFoldable { .. } => LocalClass::OddDegree,
        FlatFoldViolationKind::Kawasaki { residual } => LocalClass::Kawasaki(*residual),
        _ if mv.0.abs_diff(mv.1) != 2 => LocalClass::Maekawa,
        _ => LocalClass::Other,
    }
}

/// Gravedad de un hallazgo (menor = antes) y su magnitud (a igualdad, el mayor primero): primero
/// lo estructural, despues el grado impar y Maekawa, luego Kawasaki por residuo descendente, los
/// demas fallos locales, la holonomia (que suele ser la consecuencia de lo anterior) y, al final,
/// los pliegues curvos, que no son un error.
fn severity(issue: &FlatIssue, mv: &[(u32, u32)], curve: &[bool]) -> (u8, f64) {
    match issue {
        _ if on_curve(issue, curve) => (6, 0.0),
        FlatIssue::LocalFlatFold { vertex, kind } => match local_class(kind, mv_at(mv, *vertex)) {
            LocalClass::Structural => (0, 0.0),
            LocalClass::OddDegree => (1, 0.0),
            LocalClass::Maekawa => (2, 0.0),
            LocalClass::Kawasaki(residual) => (3, residual),
            LocalClass::Other => (4, 0.0),
        },
        FlatIssue::VertexHolonomy { displacement, .. } => (5, *displacement),
        _ => (0, 0.0),
    }
}

/// Los hallazgos ordenados por gravedad y sin la holonomia de un vertice que ya sale por grado
/// impar o por Kawasaki (es la MISMA causa vista como desplazamiento: contarla dos veces solo
/// infla la lista). `cp` es el patron del diagnostico, en la numeracion de `issues`; el orden es
/// estable, asi que con la numeracion canonica el resultado no depende de la de entrada.
pub(crate) fn prioritize(issues: &[FlatIssue], cp: &CreasePattern) -> Vec<FlatIssue> {
    let mv = mv_counts_if_local(issues, cp);
    let curve = curve_points(cp);
    let explained: std::collections::BTreeSet<usize> = issues
        .iter()
        .filter_map(|i| match i {
            FlatIssue::LocalFlatFold { vertex, kind }
                if matches!(
                    local_class(kind, mv_at(&mv, *vertex)),
                    LocalClass::OddDegree | LocalClass::Kawasaki(_)
                ) =>
            {
                Some(*vertex)
            }
            _ => None,
        })
        .collect();
    let mut out: Vec<FlatIssue> = issues
        .iter()
        .filter(|i| !matches!(i, FlatIssue::VertexHolonomy { vertex, .. } if explained.contains(vertex)))
        .cloned()
        .collect();
    out.sort_by(|a, b| {
        let ((ra, ma), (rb, mb)) = (severity(a, &mv, &curve), severity(b, &mv, &curve));
        ra.cmp(&rb).then(mb.total_cmp(&ma))
    });
    out
}

/// Resuelve los hallazgos del diagnostico plano a geometria del papel. `cp` es el patron sobre
/// el que se hizo el diagnostico (el convexificado si se pudo convexificar; si no, el original).
pub(crate) fn issues_culprits(issues: &[FlatIssue], cp: &CreasePattern) -> Vec<Culprit> {
    let mv = mv_counts_if_local(issues, cp);
    let curve = curve_points(cp);
    issues
        .iter()
        .map(|issue| match issue {
            FlatIssue::LocalFlatFold { vertex, .. } | FlatIssue::VertexHolonomy { vertex, .. }
                if on_curve(issue, &curve) =>
            {
                Culprit {
                    cause: CulpritCause::Curve,
                    text: format!("vertice {vertex}: punto de un pliegue curvo"),
                    geom: vertex_geom(cp, *vertex),
                }
            }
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
                cause: local_class(kind, mv_at(&mv, *vertex)).cause(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use engine::fold_track::{TrackLimit, TrackMetrics};

    fn quick(status: TrackStatus, strain: f64) -> FoldTrack {
        FoldTrack {
            status,
            metrics: TrackMetrics { strain_motion_p99_max: strain, ..Default::default() },
            diagonal: 1.0,
            paper: vec![],
            triangles: vec![],
            tri_face: vec![],
            frames: vec![],
            fold_t: vec![],
            arc: vec![],
            pen_offsets: vec![],
            pen_tris: vec![],
        }
    }

    /// GARANTIZA (garras del Ryujin 3.5X, 1.742 caras): por encima del limite la fisica no arranca
    /// NUNCA, tampoco cuando la rapida no sale. Por debajo solo se ahorra si no estira el papel.
    #[test]
    fn un_patron_enorme_no_pasa_por_la_fisica_aunque_la_rapida_falle() {
        let jump = TrackLimit::Discontinuous { disp_max: 0.0434 };
        let failed = quick(TrackStatus::Unavailable { reason: jump }, 0.36);
        let (good, bent) = (quick(TrackStatus::Complete, 0.002), quick(TrackStatus::Complete, 0.1));
        for t in [&failed, &good, &bent] {
            assert!(settles(t, REFINE_MAX_FACES + 1));
        }
        assert!(settles(&good, REFINE_MAX_FACES));
        assert!(!settles(&bent, REFINE_MAX_FACES) && !settles(&failed, REFINE_MAX_FACES));
    }
}
