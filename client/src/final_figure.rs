//! La FIGURA FINAL plegada plana, conectada a la app (cambio `estado-plano-con-capas`, F3-C1/C2).
//!
//! El motor ya sabe calcular la figura plana certificada (`flat_diagnosis` → `flat_layers` →
//! `flat_figure`, con el protocolo y el bucle único de `figure-protocol`). Este módulo la
//! enchufa a la vista 3D del editor:
//!
//! * [`FinalFigureRes`] guarda el estado del cálculo ([`FigureState`]) y es un recurso de SESIÓN
//!   (se reinicia al cambiar de proyecto; ver `for_each_session_resource!`).
//! * El cálculo NUNCA corre en el hilo de la ventana. Nativo: tarea del `AsyncComputeTaskPool`
//!   con un `AtomicBool` de cancelación. Web: el Web Worker de `figure-worker`
//!   (`final_figure_web`). En los dos casos el cliente consume `WorkerMsg` por un canal.
//! * La figura se cachea por la HUELLA del patrón (`EditorDocument::validation_hash`): no se
//!   recalcula si no cambió, y deshacer hasta un patrón ya calculado la devuelve al instante.
//! * Si no hay figura, [`FigureFailure`] dice EN QUÉ PARTE del patrón está el error (culpa del
//!   dibujo) o, si el motor no pudo con él, que no es culpa de quien dibuja.
//!
//! La figura es de SOLO LECTURA: ningún sistema de aquí pide `ResMut` del documento ni de la
//! sesión (pedirlo la marcaría como modificada). Ver `final_figure_mesh` para el convenio de z.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use editor_core::document::EditorDocument;
use engine::cp::CreasePattern;
use engine::planar::PlanarError;
use figure_protocol::{
    Culprit, CulpritCause, CulpritGeom, FigureMesh, FigureRequest, FigureVerdict, PhaseTag,
    WorkerMsg, PROTOCOL,
};

use crate::editor_ui::{EditorDocumentRes, EditorModeRes};
use crate::final_figure_mesh::{figure_buffers, LayerMode};

#[cfg(not(target_arch = "wasm32"))]
mod backend {
    //! Backend NATIVO: una tarea del pool de Bevy con cancelación por `AtomicBool`.
    use super::*;
    use bevy::tasks::AsyncComputeTaskPool;
    use figure_protocol::FigureReport;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Lo que hay que guardar para cancelar el cálculo en vuelo.
    pub struct Handle(Arc<AtomicBool>);

    /// Unidades mínimas entre dos avisos de progreso (el motor avanza de 64 en 64).
    const PROGRESS_STEP: u64 = 256;

    /// Lanza `work` en el pool, con red de seguridad: si entra en pánico, el canal recibe
    /// `Crashed` (nunca queda el estado en «calculando» para siempre). `work` recibe el canal y
    /// el indicador de cancelación; devuelve `None` si se canceló.
    pub fn start_task<F>(job: u64, sender: Sender<WorkerMsg>, work: F) -> Handle
    where
        F: FnOnce(&Sender<WorkerMsg>, &AtomicBool) -> Option<FigureReport> + Send + 'static,
    {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        AsyncComputeTaskPool::get()
            .spawn(async move {
                let result = catch_unwind(AssertUnwindSafe(|| work(&sender, &flag)));
                // El receptor puede haber desaparecido (cambio de proyecto): no hay a quién avisar.
                let _ = match result {
                    Ok(Some(report)) => sender.send(WorkerMsg::Done { job, report }),
                    Ok(None) => Ok(()),
                    Err(payload) => sender.send(WorkerMsg::Crashed {
                        job: Some(job),
                        message: panic_text(payload.as_ref()),
                    }),
                };
            })
            .detach();
        Handle(cancel)
    }

    fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
        payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panico sin mensaje".to_string())
    }

    /// Lanza el cálculo de `req` con el bucle único del motor.
    pub fn start(req: FigureRequest, sender: Sender<WorkerMsg>) -> Handle {
        let job = req.job;
        start_task(job, sender, move |tx, cancel| {
            let mut last = 0u64;
            figure_protocol::run_job(
                &req,
                |phase, units| {
                    if units >= last + PROGRESS_STEP {
                        last = units;
                        let _ = tx.send(WorkerMsg::Progress { job, phase, units });
                    }
                },
                || !cancel.load(Ordering::Relaxed),
            )
        })
    }

    /// Corta el cálculo en la siguiente frontera de unidad (el resultado, si llega, se descarta
    /// por su número de `job`).
    pub fn cancel(handle: Handle) {
        handle.0.store(true, Ordering::Relaxed);
    }
}

#[cfg(target_arch = "wasm32")]
use crate::final_figure_web as backend;

/// Quién tiene la culpa de que no haya figura. Cambia el tono del aviso.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blame {
    /// El patrón tiene un error que quien dibuja puede corregir.
    Pattern,
    /// El motor no pudo calcularlo (límite, tiempo, fallo interno): NO es culpa del dibujo.
    Engine,
}

/// Un sitio concreto del patrón que el aviso señala.
#[derive(Debug, Clone, PartialEq)]
pub struct FailureItem {
    /// Frase en lenguaje llano.
    pub text: String,
    /// Detalle técnico del motor (para el hover).
    pub detail: String,
    /// Dónde está, en coordenadas de papel (`None` = el motor no da ubicación).
    pub geom: CulpritGeom,
}

impl FailureItem {
    /// Un punto del papel al que llevar la vista: el punto, el medio del segmento o el
    /// centroide (media de vértices) del polígono.
    pub fn focus_point(&self) -> Option<(f64, f64)> {
        match &self.geom {
            CulpritGeom::Point(p) => Some((p[0], p[1])),
            CulpritGeom::Segment([a, b]) => Some(((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0)),
            CulpritGeom::Polygon(points) if !points.is_empty() => {
                let n = points.len() as f64;
                let (sx, sy) = points.iter().fold((0.0, 0.0), |(x, y), p| (x + p[0], y + p[1]));
                Some((sx / n, sy / n))
            }
            CulpritGeom::Polygon(_) | CulpritGeom::None => None,
        }
    }
}

/// Por qué no hay figura, listo para enseñar.
#[derive(Debug, Clone, PartialEq)]
pub struct FigureFailure {
    pub blame: Blame,
    pub summary: String,
    pub items: Vec<FailureItem>,
}

impl FigureFailure {
    /// Cuántos señalamientos NO traen ubicación.
    pub fn unlocated(&self) -> usize {
        self.items.iter().filter(|i| i.focus_point().is_none()).count()
    }
}

/// Traduce un veredicto SIN figura a un aviso. `None` si el veredicto es una figura.
pub fn failure_of_verdict(verdict: &FigureVerdict) -> Option<FigureFailure> {
    match verdict {
        FigureVerdict::Figure(_) => None,
        FigureVerdict::NotFlat { culprits } => Some(pattern_failure(
            culprits,
            "El patrón tiene un error: no se puede plegar plano.",
            "El motor no ha podido señalar dónde está el error (el patrón tiene cortes o una \
             estructura que no localiza).",
        )),
        FigureVerdict::Unsatisfiable { culprits, .. } => Some(pattern_failure(
            culprits,
            "El patrón tiene un error: las capas del papel se contradicen y no hay forma de \
             apilarlas sin atravesar el papel.",
            "El motor no ha podido señalar qué caras se contradicen.",
        )),
        FigureVerdict::Pinch { culprits } => Some(pattern_failure(
            culprits,
            "El patrón tiene un error: al apilar las capas el papel quedaría atravesado.",
            "El motor no ha podido señalar dónde se atraviesa el papel.",
        )),
        FigureVerdict::TooHard { size, .. } => Some(engine_failure(&format!(
            "el patrón es demasiado complejo para el límite del cálculo (una zona de {size} \
             caras)"
        ))),
        FigureVerdict::Failed { message } => {
            Some(engine_failure(&format!("fallo interno del cálculo ({message})")))
        }
    }
}

/// El cálculo murió (pánico, worker caído, protocolo viejo).
pub fn failure_of_crash(message: &str) -> FigureFailure {
    engine_failure(&format!("el cálculo se interrumpió ({message})"))
}

/// El dibujo ni siquiera se convierte en patrón (traza mal cerrada, colgante, …).
pub fn failure_of_planar(err: &PlanarError) -> FigureFailure {
    let info = crate::editor_ui::rejection_from_planar_error(err);
    let items = info
        .items
        .into_iter()
        .map(|(text, position)| FailureItem {
            text,
            detail: String::new(),
            geom: position.map_or(CulpritGeom::None, |(x, y)| CulpritGeom::Point([x, y])),
        })
        .collect();
    FigureFailure {
        blame: Blame::Pattern,
        summary: format!("El patrón tiene un error: el dibujo no forma un patrón ({err})."),
        items,
    }
}

/// Un aviso por culpa del patrón: el resumen y, si el motor no localizó nada, la nota que lo
/// explica en vez de un aviso mudo.
fn pattern_failure(culprits: &[Culprit], summary: &str, unlocated_note: &str) -> FigureFailure {
    let items: Vec<FailureItem> = culprits.iter().map(item_of).collect();
    let located = items.iter().filter(|i| i.focus_point().is_some()).count();
    let summary = match (items.len(), located) {
        (0, _) => format!("{summary} {unlocated_note}"),
        (n, 0) => format!("{summary} {n} señalamiento(s), pero el motor no da su ubicación."),
        (n, l) if l == n => format!("{summary} Marcado en el patrón: {n} sitio(s)."),
        (n, l) => format!("{summary} Marcado en el patrón: {l} de {n} sitio(s)."),
    };
    FigureFailure { blame: Blame::Pattern, summary, items }
}

fn engine_failure(why: &str) -> FigureFailure {
    FigureFailure {
        blame: Blame::Engine,
        summary: format!(
            "No hemos podido calcular la figura: {why}. Esto no es un error de tu dibujo."
        ),
        items: Vec::new(),
    }
}

/// La frase en lenguaje llano de cada causa; el texto técnico del motor va como detalle.
fn item_of(c: &Culprit) -> FailureItem {
    let text = match c.cause {
        CulpritCause::Malformed => "El patrón está mal formado en este punto.",
        CulpritCause::DegenerateCrease => "Un pliegue es demasiado corto o está degenerado.",
        CulpritCause::Holonomy => {
            "Los pliegues alrededor de este vértice no cierran al plegar plano: el papel no \
             vuelve a su sitio."
        }
        CulpritCause::LocalFlatFold => {
            "Este vértice no se puede aplanar: sus pliegues no cumplen las condiciones de \
             Kawasaki o Maekawa."
        }
        CulpritCause::CycleMismatch => "Un lazo de pliegues no cierra aquí.",
        CulpritCause::NotIsometric => {
            "El papel toca consigo mismo en este vértice sin un pliegue que lo una."
        }
        CulpritCause::NonConvexFace => "Esta cara no es convexa y no se ha podido partir.",
        CulpritCause::DisconnectedPaper => {
            "El papel está partido en varias piezas separadas, o no tiene caras."
        }
        CulpritCause::UnsatisfiableFace => {
            "Esta cara interviene en un conflicto de capas: no se puede apilar sin atravesar el \
             papel."
        }
        CulpritCause::PinchFace => "El papel se pellizca aquí: las capas se atravesarían.",
    };
    FailureItem { text: text.to_string(), detail: c.text.clone(), geom: c.geom.clone() }
}

/// Estado del cálculo de la figura (testeable sin visual).
#[derive(Debug, Clone)]
pub enum FigureState {
    Idle,
    Computing { job: u64, hash: u64, phase: Option<PhaseTag>, units: u64 },
    Ready { hash: u64, mesh: Arc<FigureMesh> },
    Failed { hash: u64, failure: FigureFailure },
}

impl FigureState {
    /// Huella del patrón al que se refiere el estado.
    pub fn hash(&self) -> Option<u64> {
        match self {
            FigureState::Idle => None,
            FigureState::Computing { hash, .. }
            | FigureState::Ready { hash, .. }
            | FigureState::Failed { hash, .. } => Some(*hash),
        }
    }
}

/// Qué hacer ante el patrón actual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// Lanzar un cálculo nuevo (cancelando antes el que vuela, si `cancel_first`).
    Start {
        cancel_first: bool,
    },
}

/// Decide, con la huella del patrón de AHORA, si hay que (re)calcular.
pub fn decide(state: &FigureState, doc_hash: u64) -> Step {
    match state.hash() {
        Some(hash) if hash == doc_hash => Step::Nothing,
        _ => Step::Start { cancel_first: matches!(state, FigureState::Computing { .. }) },
    }
}

/// La malla que hay que PINTAR, o `None`. Invariante I8: sin figura certificada y vigente no hay
/// malla. Vigente = su huella es la del patrón de ahora; y solo se pinta en la vista 3D.
pub fn displayed_mesh(
    state: &FigureState,
    show: bool,
    in_editor_2d: bool,
    doc_hash: u64,
) -> Option<&Arc<FigureMesh>> {
    match state {
        FigureState::Ready { hash, mesh } if show && !in_editor_2d && *hash == doc_hash => {
            Some(mesh)
        }
        _ => None,
    }
}

/// Recurso de SESIÓN con el estado de la figura y el canal con el cálculo.
#[derive(Resource)]
pub struct FinalFigureRes {
    pub state: FigureState,
    /// ¿Se enseña la figura en lugar del plegado animado? (conmutador del panel).
    pub show: bool,
    pub layer_mode: LayerMode,
    /// Huella del patrón en el último fotograma (la fija `drive_final_figure`).
    pub current_hash: Option<u64>,
    /// Lo que pinta ahora el visor (lo fija `sync_final_figure_mesh`; lo lee quien tiene que
    /// esconder el plegado animado).
    pub displayed: bool,
    /// «Ver en el patrón»: al llegar al 2D, enfocar este punto (consumido por una vez).
    pub focus_on_enter: Option<(f64, f64)>,
    /// Última figura buena y la huella de su patrón (deshacer = instantáneo).
    last_ready: Option<(u64, Arc<FigureMesh>)>,
    built_key: Option<(u64, LayerMode)>,
    next_job: u64,
    sender: Sender<WorkerMsg>,
    receiver: Mutex<Receiver<WorkerMsg>>,
    handle: Option<backend::Handle>,
}

impl Default for FinalFigureRes {
    fn default() -> Self {
        let (sender, receiver) = channel();
        FinalFigureRes {
            state: FigureState::Idle,
            show: SHOW_FIGURE_BY_DEFAULT,
            layer_mode: LayerMode::default(),
            current_hash: None,
            displayed: false,
            focus_on_enter: None,
            last_ready: None,
            built_key: None,
            next_job: 0,
            sender,
            receiver: Mutex::new(receiver),
            handle: None,
        }
    }
}

/// ¿La vista 3D enseña la figura final por defecto? NO: la barra de plegado de siempre es lo que
/// se ve; la figura es OPCIONAL y se enciende con «Ver la figura final». Aunque se encienda, si no
/// hay figura vigente, o mientras calcula, se ve el plegado de siempre.
pub const SHOW_FIGURE_BY_DEFAULT: bool = false;

impl Drop for FinalFigureRes {
    fn drop(&mut self) {
        // Cambiar de proyecto sustituye el recurso: el cálculo en vuelo ya no sirve a nadie.
        if let Some(handle) = self.handle.take() {
            backend::cancel(handle);
        }
    }
}

impl FinalFigureRes {
    /// El emisor del canal (los tests inyectan eventos por él).
    pub fn event_sender(&self) -> Sender<WorkerMsg> {
        self.sender.clone()
    }

    /// Cancela el cálculo en vuelo (si lo hay) y deja el estado en reposo.
    pub fn cancel(&mut self) {
        if let Some(handle) = self.handle.take() {
            backend::cancel(handle);
        }
        if matches!(self.state, FigureState::Computing { .. }) {
            self.state = FigureState::Idle;
        }
    }

    /// Pide la figura de `cp`, que sale del patrón de huella `hash`. El estado pasa a
    /// «calculando» EN EL MISMO FOTOGRAMA. Si ya hay un cálculo en vuelo, se cancela.
    pub fn request(&mut self, hash: u64, cp: CreasePattern) {
        self.cancel();
        self.next_job += 1;
        let job = self.next_job;
        self.state = FigureState::Computing { job, hash, phase: None, units: 0 };
        let req = FigureRequest { protocol: PROTOCOL, job, cp, work_cap: None, thickness: None };
        self.handle = Some(backend::start(req, self.sender.clone()));
    }

    /// Fija un fallo inmediato (el dibujo no se puede convertir en patrón).
    pub fn fail_now(&mut self, hash: u64, failure: FigureFailure) {
        self.state = FigureState::Failed { hash, failure };
    }

    /// Reutiliza la última figura buena si es la del patrón `hash`.
    pub fn reuse_cached(&mut self, hash: u64) -> bool {
        match &self.last_ready {
            Some((cached, mesh)) if *cached == hash => {
                self.state = FigureState::Ready { hash, mesh: Arc::clone(mesh) };
                true
            }
            _ => false,
        }
    }

    /// Drena el canal SIN bloquear. Descarta los eventos de otro `job`.
    pub fn poll(&mut self) {
        // Un candado envenenado solo significa que otro hilo cayó con él: el canal sigue vivo.
        let events: Vec<WorkerMsg> = {
            let receiver = self.receiver.lock().unwrap_or_else(|e| e.into_inner());
            receiver.try_iter().collect()
        };
        for event in events {
            let FigureState::Computing { job: current, hash, .. } = self.state else {
                continue; // nada en vuelo: lo que llegue es de un trabajo ya cancelado
            };
            match event {
                WorkerMsg::Progress { job, phase, units } if job == current => {
                    self.state = FigureState::Computing { job, hash, phase: Some(phase), units };
                }
                WorkerMsg::Done { job, report } if job == current => {
                    self.handle = None;
                    self.state = match failure_of_verdict(&report.verdict) {
                        Some(failure) => FigureState::Failed { hash, failure },
                        None => match report.verdict {
                            FigureVerdict::Figure(mesh) => {
                                let mesh = Arc::new(*mesh);
                                self.last_ready = Some((hash, Arc::clone(&mesh)));
                                FigureState::Ready { hash, mesh }
                            }
                            _ => unreachable!("sin aviso, el veredicto es una figura"),
                        },
                    };
                }
                // 'job: None' = el worker murió sin saber de qué trabajo: el en curso.
                WorkerMsg::Crashed { job, message } if job.is_none_or(|j| j == current) => {
                    self.handle = None;
                    self.state = FigureState::Failed { hash, failure: failure_of_crash(&message) };
                }
                // Otro job (descartado), 'Ready' (asunto del backend web) o lo ya tratado.
                _ => {}
            }
        }
    }
}

/// Sistema: decide si hay que calcular y lo lanza. Solo en la vista 3D se EMPIEZA un cálculo; en
/// el 2D solo se cancela uno cuyo patrón ya cambió. Lee el documento sin marcarlo.
pub fn drive_final_figure(
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    mut figure: ResMut<FinalFigureRes>,
) {
    drive_once(&document.0, mode.0, &mut figure);
}

/// El paso testeable de [`drive_final_figure`].
pub fn drive_once(document: &EditorDocument, in_editor_2d: bool, figure: &mut FinalFigureRes) {
    let hash = document.validation_hash();
    if figure.current_hash != Some(hash) {
        figure.current_hash = Some(hash);
    }
    match decide(&figure.state, hash) {
        Step::Nothing => {}
        // En el 2D se edita: un cálculo de un patrón que ya cambió no sirve, pero no se empieza
        // otro hasta volver a la vista 3D.
        Step::Start { cancel_first } if in_editor_2d => {
            if cancel_first {
                figure.cancel();
            }
        }
        Step::Start { cancel_first } => {
            if cancel_first {
                figure.cancel();
            }
            if figure.reuse_cached(hash) {
                return;
            }
            match document.to_crease_pattern() {
                Ok(cp) => figure.request(hash, cp),
                Err(err) => figure.fail_now(hash, failure_of_planar(&err)),
            }
        }
    }
}

/// Sistema: recoge lo que el cálculo publicó.
pub fn poll_final_figure(mut figure: ResMut<FinalFigureRes>) {
    figure.poll();
}

/// La entidad que pinta la figura final.
#[derive(Component)]
pub struct FinalFigureSurface;

/// Malla de la entidad [`FinalFigureSurface`].
#[derive(Resource)]
pub struct FinalFigureMeshRes(pub Handle<Mesh>);

/// Arranque: la entidad (oculta) y su material (color de papel × color por vértice).
pub fn setup_final_figure(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::PrimitiveTopology;
    let handle =
        meshes.add(Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()));
    commands.spawn((
        FinalFigureSurface,
        Mesh3d(handle.clone()),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.93, 0.91, 0.86),
            perceptual_roughness: 0.9,
            cull_mode: None,
            double_sided: true,
            ..default()
        })),
        Visibility::Hidden,
    ));
    commands.insert_resource(FinalFigureMeshRes(handle));
}

/// Sistema: vuelca la figura vigente a la malla y la enseña; si no hay, la esconde y no deja
/// malla (I8). Solo reconstruye los buffers cuando cambia la figura o el modo de capas.
pub fn sync_final_figure_mesh(
    mode: Res<EditorModeRes>,
    mesh_res: Res<FinalFigureMeshRes>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut figure: ResMut<FinalFigureRes>,
    appearance: Res<crate::appearance::RenderAppearance>,
    mut surfaces: Query<&mut Visibility, With<FinalFigureSurface>>,
    mut sides: Query<
        &mut Visibility,
        (With<crate::appearance_render::FigureSide>, Without<FinalFigureSurface>),
    >,
) {
    let hash = figure.current_hash.unwrap_or(0);
    let shown = displayed_mesh(&figure.state, figure.show, mode.0, hash).cloned();
    let displayed = shown.is_some();
    if figure.displayed != displayed {
        figure.displayed = displayed;
    }
    let (natural, own) =
        crate::appearance_render::side_visibility(displayed, appearance.effective_mode(displayed));
    for mut visibility in &mut surfaces {
        if *visibility != natural {
            *visibility = natural;
        }
    }
    for mut visibility in &mut sides {
        if *visibility != own {
            *visibility = own;
        }
    }
    let Some(mesh) = shown else {
        figure.built_key = None;
        return;
    };
    let key = (hash, figure.layer_mode);
    if figure.built_key == Some(key) {
        return;
    }
    let buffers = figure_buffers(&mesh, figure.layer_mode);
    if let Some(target) = meshes.get_mut(&mesh_res.0) {
        use bevy::mesh::Indices;
        target.insert_attribute(Mesh::ATTRIBUTE_POSITION, buffers.positions);
        target.insert_attribute(Mesh::ATTRIBUTE_NORMAL, buffers.normals);
        target.insert_attribute(Mesh::ATTRIBUTE_COLOR, buffers.colors);
        target.insert_indices(Indices::U32(buffers.indices));
        figure.built_key = Some(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::tasks::{AsyncComputeTaskPool, TaskPool};
    use editor_core::generators;
    use figure_protocol::{fingerprint, FigureReport};
    use std::time::{Duration, Instant};

    const WB3_GOLDEN: u64 = 0x17601f13e136bcbc;
    const MIURA_GOLDEN: u64 = 0x0786855d5c2e6679;

    fn pool() {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
    }

    fn wb3_doc() -> EditorDocument {
        generators::waterbomb(3, 1.0).unwrap()
    }

    fn miura_doc() -> EditorDocument {
        generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap()
    }

    fn cp_of(doc: &EditorDocument) -> CreasePattern {
        doc.to_crease_pattern().unwrap()
    }

    /// Espera a que el estado deje de ser «calculando».
    fn settle(res: &mut FinalFigureRes) {
        let deadline = Instant::now() + Duration::from_secs(120);
        while matches!(res.state, FigureState::Computing { .. }) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
            res.poll();
        }
    }

    fn mesh_hash(res: &FinalFigureRes) -> u64 {
        match &res.state {
            FigureState::Ready { mesh, .. } => fingerprint(mesh),
            other => panic!("debia haber figura: {other:?}"),
        }
    }

    /// Un patrón NO plegable plano: el waterbomb con un vértice interior movido.
    fn broken_cp() -> CreasePattern {
        let mut cp = cp_of(&wb3_doc());
        let v = cp.vertices.iter().position(|v| !v.is_boundary).expect("hay un vertice interior");
        cp.vertices[v].position.x += 0.037;
        cp
    }

    fn failed_verdict() -> FigureVerdict {
        let req = FigureRequest {
            protocol: PROTOCOL,
            job: 1,
            cp: broken_cp(),
            work_cap: None,
            thickness: None,
        };
        figure_protocol::run_job(&req, |_, _| {}, || true).unwrap().verdict
    }

    // ------------------------------------------------------------ aviso: lenguaje y ubicación

    /// GARANTIZA: un patrón con un vértice roto da un aviso de culpa del DIBUJO, con al menos un
    /// sitio localizado y en lenguaje llano (sin volcar la estructura de Rust).
    #[test]
    fn a_broken_pattern_blames_the_pattern_and_locates_the_error() {
        let verdict = failed_verdict();
        let failure = failure_of_verdict(&verdict).expect("sin figura hay aviso");
        assert_eq!(failure.blame, Blame::Pattern, "{verdict:?}");
        assert!(!failure.items.is_empty());
        assert!(failure.items.iter().any(|i| i.focus_point().is_some()), "algun sitio localizado");
        assert!(failure.summary.contains("error"), "dice que hay un error: {}", failure.summary);
        assert!(failure.items.iter().all(|i| !i.text.contains("Kawasaki {")), "sin volcado crudo");
    }

    /// GARANTIZA: una figura no genera aviso.
    #[test]
    fn a_figure_is_not_a_failure() {
        let req = FigureRequest {
            protocol: PROTOCOL,
            job: 1,
            cp: cp_of(&wb3_doc()),
            work_cap: None,
            thickness: None,
        };
        let verdict = figure_protocol::run_job(&req, |_, _| {}, || true).unwrap().verdict;
        assert!(matches!(verdict, FigureVerdict::Figure(_)));
        assert!(failure_of_verdict(&verdict).is_none());
    }

    /// GARANTIZA: los fallos del MOTOR (tope de trabajo, fallo interno, caída) NO culpan al
    /// dibujo y lo dicen.
    #[test]
    fn engine_limits_do_not_blame_the_user() {
        let too_hard = FigureVerdict::TooHard { component: 0, size: 400, explored: 1000, found: 2 };
        let a = failure_of_verdict(&too_hard).unwrap();
        let b = failure_of_verdict(&FigureVerdict::Failed { message: "x".into() }).unwrap();
        let c = failure_of_crash("worker caido");
        for f in [&a, &b, &c] {
            assert_eq!(f.blame, Blame::Engine);
            assert!(f.summary.contains("No hemos podido calcular"), "{}", f.summary);
            assert!(f.summary.contains("no es un error"), "{}", f.summary);
            assert!(f.items.is_empty(), "el motor no da ubicacion en estos casos");
        }
    }

    /// GARANTIZA: un error de planarizado culpa al dibujo y se localiza si trae coordenadas.
    #[test]
    fn a_planar_error_blames_the_drawing_and_keeps_its_location() {
        let located = failure_of_planar(&PlanarError::DanglingCrease { x: 0.25, y: 0.5 });
        assert_eq!(located.blame, Blame::Pattern);
        assert_eq!(located.items[0].focus_point(), Some((0.25, 0.5)));
        let unlocated = failure_of_planar(&PlanarError::Disconnected);
        assert_eq!(unlocated.blame, Blame::Pattern);
        assert_eq!(unlocated.unlocated(), 1);
    }

    /// GARANTIZA: el foco de un segmento es su medio y el de un polígono su centroide.
    #[test]
    fn the_focus_point_of_each_geometry() {
        let item = |geom| FailureItem { text: String::new(), detail: String::new(), geom };
        assert_eq!(item(CulpritGeom::Point([1.0, 2.0])).focus_point(), Some((1.0, 2.0)));
        assert_eq!(
            item(CulpritGeom::Segment([[0.0, 0.0], [2.0, 4.0]])).focus_point(),
            Some((1.0, 2.0))
        );
        assert_eq!(
            item(CulpritGeom::Polygon(vec![[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]]))
                .focus_point(),
            Some((1.0, 1.0))
        );
        assert_eq!(item(CulpritGeom::Polygon(vec![])).focus_point(), None);
        assert_eq!(item(CulpritGeom::None).focus_point(), None);
    }

    // ------------------------------------------------------------ decidir y cachear

    fn ready(hash: u64) -> FigureState {
        let mesh = match figure_protocol::run_job(
            &FigureRequest {
                protocol: PROTOCOL,
                job: 1,
                cp: cp_of(&wb3_doc()),
                work_cap: None,
                thickness: None,
            },
            |_, _| {},
            || true,
        )
        .unwrap()
        .verdict
        {
            FigureVerdict::Figure(m) => Arc::new(*m),
            other => panic!("{other:?}"),
        };
        FigureState::Ready { hash, mesh }
    }

    /// GARANTIZA la tabla de decisión: reposo calcula; mismo patrón no recalcula; otro patrón
    /// recalcula (cancelando si volaba).
    #[test]
    fn decide_only_recalculates_when_the_pattern_changed() {
        let computing = |hash| FigureState::Computing { job: 1, hash, phase: None, units: 0 };
        assert_eq!(decide(&FigureState::Idle, 7), Step::Start { cancel_first: false });
        assert_eq!(decide(&computing(7), 7), Step::Nothing);
        assert_eq!(decide(&computing(6), 7), Step::Start { cancel_first: true });
        assert_eq!(decide(&ready(7), 7), Step::Nothing);
        assert_eq!(decide(&ready(6), 7), Step::Start { cancel_first: false });
        let failed = |hash| FigureState::Failed { hash, failure: failure_of_crash("x") };
        assert_eq!(decide(&failed(7), 7), Step::Nothing, "un fallo no se reintenta en bucle");
        assert_eq!(decide(&failed(6), 7), Step::Start { cancel_first: false });
    }

    /// GARANTIZA (I8): sin figura vigente no hay malla; con ella, solo en 3D y con el conmutador.
    #[test]
    fn a_mesh_is_displayed_only_for_a_current_figure_in_3d() {
        let state = ready(7);
        assert!(displayed_mesh(&state, true, false, 7).is_some());
        assert!(displayed_mesh(&state, true, false, 8).is_none(), "patron cambiado: obsoleta");
        assert!(displayed_mesh(&state, true, true, 7).is_none(), "en el editor 2D no se pinta");
        assert!(displayed_mesh(&state, false, false, 7).is_none(), "conmutador apagado");
        assert!(displayed_mesh(&FigureState::Idle, true, false, 0).is_none());
        let failed = FigureState::Failed { hash: 7, failure: failure_of_crash("x") };
        assert!(displayed_mesh(&failed, true, false, 7).is_none());
        let computing = FigureState::Computing { job: 1, hash: 7, phase: None, units: 0 };
        assert!(displayed_mesh(&computing, true, false, 7).is_none());
    }

    fn tiny_ready(hash: u64) -> FigureState {
        let mesh = figure_protocol::FigureMesh {
            thickness: 0.01,
            points: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            nodes: vec![[0, 0], [1, 0], [2, 0]],
            triangles: vec![[0, 0, 1, 2]],
            face_flipped: vec![false],
            notes: vec![],
            stats: figure_protocol::MeshStats::default(),
            bar_strain: None,
        };
        FigureState::Ready { hash, mesh: Arc::new(mesh) }
    }

    /// GARANTIZA: la barra de plegado de siempre es lo que se ve por defecto. Una figura vigente
    /// NO sustituye al plegado animado (ni lo oculta) hasta que el usuario enciende el conmutador,
    /// y al apagarlo todo vuelve al estado anterior.
    #[test]
    fn a_current_figure_does_not_replace_the_animated_fold_until_toggled_on() {
        use crate::app::PaperSurface;
        use crate::editor_ui::editor_visibility;
        use bevy::ecs::system::RunSystemOnce;
        use bevy::mesh::PrimitiveTopology;

        let mut world = World::new();
        world.insert_resource(crate::appearance::RenderAppearance::default());
        world.insert_resource(EditorModeRes(false));
        let mut meshes = Assets::<Mesh>::default();
        let handle = meshes.add(Mesh::new(
            PrimitiveTopology::TriangleList,
            bevy::asset::RenderAssetUsages::default(),
        ));
        world.insert_resource(meshes);
        world.insert_resource(FinalFigureMeshRes(handle));
        let mut res = FinalFigureRes::default();
        res.state = tiny_ready(7);
        res.current_hash = Some(7);
        world.insert_resource(res);
        let surface = world.spawn((FinalFigureSurface, Visibility::Hidden)).id();
        let paper = world.spawn((PaperSurface, Visibility::Inherited)).id();

        let step = |world: &mut World| {
            world.run_system_once(sync_final_figure_mesh).unwrap();
            world.run_system_once(editor_visibility).unwrap();
        };
        step(&mut world);
        assert!(!world.resource::<FinalFigureRes>().displayed, "apagada por defecto");
        assert_eq!(*world.get::<Visibility>(paper).unwrap(), Visibility::Inherited);
        assert_eq!(*world.get::<Visibility>(surface).unwrap(), Visibility::Hidden);

        world.resource_mut::<FinalFigureRes>().show = true;
        step(&mut world);
        assert!(world.resource::<FinalFigureRes>().displayed);
        assert_eq!(*world.get::<Visibility>(paper).unwrap(), Visibility::Hidden);
        assert_eq!(*world.get::<Visibility>(surface).unwrap(), Visibility::Inherited);

        world.resource_mut::<FinalFigureRes>().show = false;
        step(&mut world);
        assert!(!world.resource::<FinalFigureRes>().displayed);
        assert_eq!(*world.get::<Visibility>(paper).unwrap(), Visibility::Inherited);
        assert_eq!(*world.get::<Visibility>(surface).unwrap(), Visibility::Hidden);
    }

    // ------------------------------------------------------------ el canal y el backend

    /// GARANTIZA: pedir una figura la deja «calculando» YA, el resultado llega por el canal y es
    /// la huella dorada del motor (el cliente consume el mismo bucle que el worker).
    #[test]
    fn requesting_computes_in_the_background_and_gives_the_golden_figure() {
        pool();
        let mut res = FinalFigureRes::default();
        res.request(1, cp_of(&wb3_doc()));
        assert!(matches!(res.state, FigureState::Computing { hash: 1, .. }), "calculando ya");
        settle(&mut res);
        assert_eq!(mesh_hash(&res), WB3_GOLDEN);
    }

    /// GARANTIZA: cancelar y pedir otro patrón NUNCA deja pasar el resultado del primero.
    #[test]
    fn a_cancelled_job_never_delivers_its_result() {
        pool();
        let mut res = FinalFigureRes::default();
        res.request(1, cp_of(&wb3_doc()));
        res.cancel();
        assert!(matches!(res.state, FigureState::Idle));
        res.request(2, cp_of(&miura_doc()));
        settle(&mut res);
        assert!(matches!(res.state, FigureState::Ready { hash: 2, .. }));
        assert_eq!(mesh_hash(&res), MIURA_GOLDEN, "es la figura del Miura, no la del waterbomb");
    }

    /// GARANTIZA: un evento de otro `job` se descarta sin tocar el estado.
    #[test]
    fn events_from_another_job_are_discarded() {
        pool();
        let mut res = FinalFigureRes::default();
        res.state = FigureState::Computing { job: 5, hash: 1, phase: None, units: 0 };
        let tx = res.event_sender();
        tx.send(WorkerMsg::Progress { job: 4, phase: PhaseTag::Search, units: 99 }).unwrap();
        tx.send(WorkerMsg::Crashed { job: Some(4), message: "viejo".into() }).unwrap();
        res.poll();
        match &res.state {
            FigureState::Computing { units: 0, phase: None, .. } => {}
            other => panic!("el evento viejo no debe cambiar nada: {other:?}"),
        }
        tx.send(WorkerMsg::Progress { job: 5, phase: PhaseTag::Search, units: 99 }).unwrap();
        res.poll();
        assert!(matches!(
            res.state,
            FigureState::Computing { phase: Some(PhaseTag::Search), units: 99, .. }
        ));
    }

    /// GARANTIZA: `Crashed` del job en curso lleva a un fallo del MOTOR (no culpa del dibujo).
    #[test]
    fn a_crash_becomes_an_engine_failure() {
        let mut res = FinalFigureRes::default();
        res.state = FigureState::Computing { job: 3, hash: 1, phase: None, units: 0 };
        res.event_sender()
            .send(WorkerMsg::Crashed { job: Some(3), message: "boom".into() })
            .unwrap();
        res.poll();
        match &res.state {
            FigureState::Failed { failure, hash: 1 } => assert_eq!(failure.blame, Blame::Engine),
            other => panic!("{other:?}"),
        }
    }

    /// GARANTIZA: un `Done` con otro veredicto que figura pasa a fallo localizado del dibujo.
    #[test]
    fn done_without_a_figure_becomes_a_located_failure() {
        let mut res = FinalFigureRes::default();
        res.state = FigureState::Computing { job: 3, hash: 9, phase: None, units: 0 };
        let report = FigureReport { job: 3, units: 1, verdict: failed_verdict() };
        res.event_sender().send(WorkerMsg::Done { job: 3, report }).unwrap();
        res.poll();
        match &res.state {
            FigureState::Failed { failure, hash: 9 } => {
                assert_eq!(failure.blame, Blame::Pattern);
                assert!(failure.unlocated() < failure.items.len());
            }
            other => panic!("{other:?}"),
        }
    }

    /// GARANTIZA: una tarea que entra en pánico NO deja el estado «calculando» para siempre: llega
    /// `Crashed` y queda un fallo.
    #[test]
    fn a_panicking_task_ends_in_a_failure() {
        pool();
        let mut res = FinalFigureRes::default();
        res.state = FigureState::Computing { job: 1, hash: 1, phase: None, units: 0 };
        let handle = backend::start_task(1, res.event_sender(), |_, _| panic!("boom del test"));
        res.handle = Some(handle);
        settle(&mut res);
        match &res.state {
            FigureState::Failed { failure, .. } => {
                assert_eq!(failure.blame, Blame::Engine);
                assert!(failure.items.is_empty());
            }
            other => panic!("debia quedar fallido: {other:?}"),
        }
    }

    /// GARANTIZA: volver a un patrón ya calculado reutiliza la figura (cache por huella) sin
    /// lanzar nada.
    #[test]
    fn the_cache_returns_a_known_pattern_instantly() {
        pool();
        let mut res = FinalFigureRes::default();
        res.request(1, cp_of(&wb3_doc()));
        settle(&mut res);
        res.state = FigureState::Idle;
        assert!(!res.reuse_cached(2), "otro patron: no hay cache");
        assert!(res.reuse_cached(1));
        assert_eq!(mesh_hash(&res), WB3_GOLDEN);
    }

    // ------------------------------------------------------------ el sistema

    /// GARANTIZA: en 3D un patrón nuevo lanza el cálculo; el mismo patrón no lo repite; editarlo
    /// lanza otro (job nuevo); en el 2D no se empieza nada.
    #[test]
    fn drive_starts_in_3d_only_and_only_when_the_pattern_changes() {
        pool();
        let mut res = FinalFigureRes::default();
        let doc = wb3_doc();
        drive_once(&doc, true, &mut res);
        assert!(matches!(res.state, FigureState::Idle), "en el 2D no se calcula");
        drive_once(&doc, false, &mut res);
        let first = match res.state {
            FigureState::Computing { job, .. } => job,
            ref other => panic!("{other:?}"),
        };
        drive_once(&doc, false, &mut res);
        assert!(matches!(res.state, FigureState::Computing { job, .. } if job == first));
        settle(&mut res);
        assert!(matches!(res.state, FigureState::Ready { .. }));
        drive_once(&doc, false, &mut res);
        assert!(matches!(res.state, FigureState::Ready { .. }), "mismo patron: sin recalcular");
        drive_once(&miura_doc(), false, &mut res);
        assert!(matches!(res.state, FigureState::Computing { job, .. } if job != first));
        // Editar en el 2D mientras calcula lo cancela.
        drive_once(&wb3_doc(), true, &mut res);
        assert!(matches!(res.state, FigureState::Idle), "{:?}", res.state);
    }

    /// GARANTIZA: el sistema solo LEE el documento: ejecutarlo no lo marca como cambiado.
    #[test]
    fn the_drive_system_does_not_mark_the_document_as_changed() {
        use bevy::ecs::system::RunSystemOnce;
        pool();
        let mut world = World::new();
        world.insert_resource(EditorModeRes(false));
        world.insert_resource(EditorDocumentRes(wb3_doc()));
        world.insert_resource(FinalFigureRes::default());
        world.clear_trackers();
        world.run_system_once(drive_final_figure).unwrap();
        assert!(!world.resource_ref::<EditorDocumentRes>().is_changed());
        assert!(matches!(world.resource::<FinalFigureRes>().state, FigureState::Computing { .. }));
    }

    /// MEDIDA (#[ignore]): la grulla del usuario por el camino REAL de la app (FOLD → documento →
    /// `drive_once` en 3D → hilo del pool → `poll`). Ruta en `CRANE_FOLD` (por defecto, la de
    /// Descargas). Imprime el tiempo de pared y las cifras de la figura.
    #[test]
    #[ignore = "medida local: lee el FOLD de la grulla del usuario (CRANE_FOLD)"]
    fn crane_through_the_app_path() {
        pool();
        let path = std::env::var("CRANE_FOLD")
            .unwrap_or_else(|_| r"C:\Users\sergi\Downloads\crane.fold".to_string());
        let Ok(json) = std::fs::read_to_string(&path) else {
            eprintln!("sin {path}: se salta la medida");
            return;
        };
        let cp = formats::fold::from_fold(&json).expect("la grulla importa").cp;
        let doc = editor_core::import::document_from_crease_pattern(&cp, 4).expect("documento");
        let mut res = FinalFigureRes::default();
        let t0 = Instant::now();
        drive_once(&doc, false, &mut res);
        let started = t0.elapsed();
        settle(&mut res);
        let total = t0.elapsed();
        match &res.state {
            FigureState::Ready { mesh, .. } => eprintln!(
                "GRULLA: figura en {total:?} (pedir {started:?}); {} capas, {} triangulos, {} nodos, estirado {:?}",
                mesh.stats.max_k + 1,
                mesh.triangles.len(),
                mesh.nodes.len(),
                mesh.bar_strain
            ),
            FigureState::Failed { failure, .. } => {
                eprintln!("GRULLA: SIN figura en {total:?}: {}", failure.summary);
                for item in &failure.items {
                    eprintln!("  - {} {:?}", item.text, item.focus_point());
                }
            }
            other => panic!("{other:?}"),
        }
        assert!(started < Duration::from_millis(250), "pedir no debe bloquear el fotograma");
    }
}
