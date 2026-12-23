//! «Calcular montes y valles» en el editor 2D.
//!
//! Muchos patrones publicados traen solo la ESTRUCTURA de pliegues (los de Lang en PDF colorean
//! crestas y bisagras, no montes y valles): abren, pero no pliegan. Esta accion calcula una
//! asignacion monte/valle con la que el patron pliega plano CON un orden de capas valido
//! (`engine::mv_assign`, por el protocolo `figure_protocol::AssignRun` en la numeracion canonica)
//! y la aplica al documento como UNA operacion deshacible.
//!
//! * Por defecto recalcula TODO el patron; con seleccion, solo los pliegues de los trazos
//!   seleccionados (el resto se conserva).
//! * «Conservar la asignacion actual donde sea compatible»: se recalculan solo los pliegues de los
//!   vertices que hoy no pliegan por si solos; si eso no tiene solucion, se calcula desde cero.
//!   Por defecto se conserva, salvo que la asignacion actual no parezca monte/valle (el mismo
//!   criterio con que avisa el import PDF): entonces se ignora.
//! * El calculo NO bloquea la ventana: [`figure_protocol::AssignRun`] es reanudable y se avanza a
//!   trozos de [`FRAME_BUDGET_MS`] por fotograma, igual en escritorio y en la web (sin hilos ni
//!   worker: el worker de la web es unico y lo usa la figura). «Cancelar» lo corta al instante.
//! * Si no hay asignacion posible, se dice por que y se marcan en el patron los vertices o caras
//!   culpables con el mismo pintado que el aviso de la figura.

use bevy::prelude::*;
use bevy_egui::egui;
use editor_core::assign_apply::{apply_assignment, crease_elements, AppliedAssignment};
use editor_core::assign_plan::{assign_plan, Recalc};
use editor_core::document::{EditorDocument, ElementId, ElementKind, FoldState, StrokeInfo};
use editor_core::proposals::{
    binding_hash, proposal_input, AcceptError, Accepted, ProposalInput, ProposalSet,
};
use engine::assignment::role::CreaseRole;
use engine::cp::CreasePattern;
use engine::proposals::{
    CompletionStatus, Proposal, ProposalJob, ProposalParams, ProposalPhase, ProposalStatus,
};
use figure_protocol::{
    AssignReport, AssignRequest, AssignRun, AssignStage, AssignStep, AssignVerdict, AssignedMv,
    FigureVerdict, PhaseTag,
};

use crate::editor::BuildFeedback;
use crate::editor_ui::{
    EditorDocumentRes, EditorFeedbackRes, EditorFocusRes, EditorHistoryRes, EditorModeRes,
    EditorSelectionRes,
};
use crate::final_figure::{failure_of_crash, failure_of_planar, failure_of_verdict, FailureItem};
use crate::final_figure_ui::{paint_marks, phase_label, Tone};
use crate::history::History;
use engine::flat_fold::local_flat_foldability_check;

/// Tiempo de calculo por fotograma (ms). Una unidad del motor cuesta de microsegundos a ~10 ms
/// (un barrido del solapamiento del patron mayor medido), asi que la ventana sigue fluida.
pub const FRAME_BUDGET_MS: f64 = 12.0;

/// Tope de propagaciones de «Insistir» (el de por defecto es 400).
pub const DEEP_WORK_CAP: u64 = 4_000;

/// Tras un tope agotado: repetir el calculo con [`DEEP_WORK_CAP`].
pub const INSIST: &str = "Insistir";

/// Detener el calculo (o la busqueda de propuestas) sin tocar el documento.
pub const CANCEL: &str = "Cancelar";

/// Que se pide: conservar o no la asignacion actual (`None` = automatico segun el patron).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssignOptions {
    pub keep_current: Option<bool>,
}

/// El ultimo resultado, para el panel y las marcas.
#[derive(Debug, Clone, PartialEq)]
pub enum MvMessage {
    /// Se aplico una asignacion: el texto del aviso.
    Applied(String),
    /// Nada que hacer o se descarto (sin marcas).
    Info(String),
    /// No hay asignacion: que paso, por que y los sitios culpables. `deeper`: se ofrece
    /// insistir con mas tope; `ignore_file`: se ofrece «Recalcular ignorando la asignacion del
    /// archivo» (habia montes y valles reales fijados).
    Failed {
        kind: FailureKind,
        summary: String,
        items: Vec<FailureItem>,
        deeper: bool,
        ignore_file: bool,
    },
}

/// Lo que se pide calcular.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request {
    /// Tope de trabajo (`None` = el de por defecto).
    pub cap: Option<u64>,
    /// Normal, o el boton explicito que ignora la asignacion del archivo.
    pub mode: Recalc,
}

impl Default for Request {
    fn default() -> Self {
        Request { cap: None, mode: Recalc::Normal }
    }
}

/// El boton EXPLICITO que recalcula sin fijar los montes y valles reales del archivo (`MvReal`):
/// nunca ocurre solo (decision del usuario, D3).
pub const IGNORE_FILE: &str = "Recalcular ignorando la asignación del archivo";

/// QUE paso cuando no hay asignacion: cada veredicto tiene su titulo y no se confunde con otro
/// (un error del dibujo no es un tope agotado).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FailureKind {
    /// El dibujo ni siquiera forma un patron (no planariza).
    Drawing,
    /// Algun vertice no pliega plano con ninguna asignacion (`NotFlat`).
    NotFlat,
    /// Cada vertice admite alguna eleccion, pero no todos a la vez (`LocallyUnsat`).
    LocallyUnsat,
    /// No hay orden de capas (`Unsatisfiable`).
    Unsatisfiable,
    /// Se agoto el tope antes de decidir (`TooExpensive`): NO es «sin solucion».
    TooExpensive,
    /// El calculo fallo (no es culpa del dibujo).
    Failed,
}

impl FailureKind {
    /// El titulo del informe.
    pub fn title(self) -> &'static str {
        match self {
            FailureKind::Drawing => "El dibujo no forma un patrón",
            FailureKind::NotFlat => "El dibujo no pliega plano",
            FailureKind::LocallyUnsat => "Los vértices no se ponen de acuerdo",
            FailureKind::Unsatisfiable => "Las capas no se pueden apilar",
            FailureKind::TooExpensive => "Límite del cálculo agotado",
            FailureKind::Failed => "El cálculo falló",
        }
    }
}

/// Con que se pidio el calculo (cambia el consejo del informe).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FailureContext {
    /// Se conservaba la asignacion actual.
    pub keep: bool,
    /// Se calculo solo sobre la seleccion.
    pub selected: bool,
    /// Calculo guiado por roles.
    pub structural: bool,
    /// Habia montes y valles REALES del archivo (`MvReal`) fijados en el calculo.
    pub ignore_file: bool,
    /// Ya se calculo con el tope grande ([`DEEP_WORK_CAP`]): no se ofrece insistir otra vez.
    pub deep: bool,
}

/// La linea de un sitio del informe: su motivo. La posicion en el papel no dice nada a quien
/// dibuja y va al tooltip ([`item_tooltip`]); el sitio se localiza pulsando la linea.
pub fn item_line(item: &FailureItem) -> String {
    item.text.clone()
}

/// El tooltip de un sitio: el detalle del motor y, si esta localizado, su posicion en el papel.
pub fn item_tooltip(item: &FailureItem) -> String {
    match item.focus_point() {
        Some((x, y)) => format!("{} (posición en el papel: {x:.2}, {y:.2})", item.detail),
        None => item.detail.clone(),
    }
}

/// La vista centrada en `point` del papel, conservando el zoom y el giro (`None` = la vista
/// inicial del papel).
pub fn center_view_on(
    view: Option<crate::editor_view::EditorView>,
    paper_extent: (f64, f64),
    point: (f64, f64),
) -> crate::editor_view::EditorView {
    let v = view.unwrap_or_else(|| crate::editor_view::EditorView::reset(paper_extent));
    v.pan((point.0 - v.center.0, point.1 - v.center.1), paper_extent)
}

/// Un calculo en marcha.
struct Running {
    run: AssignRun,
    /// Huella del documento al empezar: si cambia, el resultado se descarta.
    hash: u64,
    /// El patron sobre el que se calcula (el del documento al empezar).
    cp: CreasePattern,
    /// Con «conservar»: la peticion desde cero si la conservadora no tiene solucion.
    fallback: Option<AssignRequest>,
    /// Nota que acompana al aviso final (p. ej. «se calculo desde cero»).
    note: Option<String>,
    phase: Option<PhaseTag>,
    units: u64,
    /// Se calculo conservando la asignacion actual.
    keep: bool,
    /// Se calculo solo sobre la seleccion.
    selected: bool,
    /// Calculo guiado por roles.
    structural: bool,
    /// Habia `MvReal` fijados: si no hay solucion se ofrece el boton [`IGNORE_FILE`].
    pinned_file: bool,
    /// El tope de busqueda con que se calcula (para el progreso).
    cap: u64,
    /// Referencias grises sin promover: fuera del calculo (el informe las menciona).
    pending: usize,
}

impl Running {
    fn context(&self) -> FailureContext {
        FailureContext {
            keep: self.keep,
            selected: self.selected,
            structural: self.structural,
            ignore_file: self.pinned_file,
            deep: self.cap >= DEEP_WORK_CAP,
        }
    }
}

/// La busqueda de propuestas en marcha (tras un calculo sin solucion), a rebanadas como el
/// calculo. NO toca el documento.
struct Proposing {
    job: ProposalJob,
    input: ProposalInput,
    phase: Option<ProposalPhase>,
    done: u64,
    total: u64,
}

/// Las propuestas calculadas, atadas a la huella del documento del que salieron
/// ([`binding_hash`]): aceptar una las re-ata; otra edicion las deja obsoletas.
struct Proposals {
    set: ProposalSet,
    /// La entrada de la que salieron (para dibujar las referencias a promover).
    input: ProposalInput,
}

/// «Invertir todo»: el ESPEJO exacto, M↔V de TODO lo plegado a la vez (contornos, crestas,
/// bisagras plegadas, M/V reales). Lo «sin plegar» y los cortes no cambian. Lo que plegaba sigue
/// plegando sin recalcular: es el papel dado la vuelta.
pub const INVERT_ALL: &str = "Invertir todo";

/// Ver el rol de cada trazo en el lienzo, con un color por rol.
pub const SHOW_ROLES: &str = "Ver roles en el lienzo";

/// El nombre llano de un rol.
pub fn role_label(role: CreaseRole) -> String {
    match role {
        CreaseRole::MvReal => "monte/valle del archivo".to_string(),
        CreaseRole::Free => "libre".to_string(),
        CreaseRole::Border => "borde o corte".to_string(),
        CreaseRole::Ridge => "cresta".to_string(),
        CreaseRole::Hinge => "bisagra".to_string(),
        CreaseRole::Contour { parity } => format!("contorno (paridad {parity})"),
        CreaseRole::Reference => "referencia gris".to_string(),
        CreaseRole::Completion => "completación".to_string(),
    }
}

/// El estado de pliegue de un trazo, en llano.
pub fn fold_label(fold: FoldState) -> &'static str {
    match fold {
        FoldState::Assigned => "asignado",
        FoldState::Unassigned => "sin asignar",
        FoldState::Unfolded => "sin plegar",
    }
}

/// El color con que se ve un rol en el lienzo (`None`: se ve como siempre, por su M/V). Los de
/// la convencion de Lang: verde y marron los contornos, rojo la cresta, azul la bisagra, gris la
/// referencia.
pub fn role_color(role: CreaseRole) -> Option<Color> {
    match role {
        CreaseRole::MvReal | CreaseRole::Border => None,
        CreaseRole::Contour { parity: 0 } => Some(Color::srgb(0.15, 0.68, 0.3)),
        CreaseRole::Contour { .. } => Some(Color::srgb(0.55, 0.36, 0.16)),
        CreaseRole::Ridge => Some(Color::srgb(0.88, 0.2, 0.18)),
        CreaseRole::Hinge => Some(Color::srgb(0.2, 0.42, 0.92)),
        CreaseRole::Reference => Some(Color::srgb(0.6, 0.6, 0.6)),
        CreaseRole::Completion => Some(Color::srgb(0.62, 0.35, 0.95)),
        CreaseRole::Free => Some(Color::srgb(0.95, 0.6, 0.1)),
    }
}

/// Los trazos con su color de rol, si «ver roles» esta encendido.
pub fn role_overlay(mv: &MvAssignRes, doc: &EditorDocument) -> Vec<(Tramo, Color)> {
    if !mv.show_roles {
        return Vec::new();
    }
    doc.elements()
        .iter()
        .filter(|e| matches!(e.kind, ElementKind::Crease { .. } | ElementKind::Reference { .. }))
        .filter_map(|e| role_color(e.info.role).map(|c| (e.kind.endpoints(), c)))
        .collect()
}

/// «Roles: 2 contornos · 1 cresta …» (`None` si el patron no tiene roles que contar: todo es
/// monte/valle del archivo).
fn role_summary(doc: &EditorDocument) -> Option<String> {
    const NAMES: [(&str, &str); 7] = [
        ("contorno", "contornos"),
        ("cresta", "crestas"),
        ("bisagra", "bisagras"),
        ("referencia gris", "referencias grises"),
        ("completación", "completaciones"),
        ("trazo libre", "trazos libres"),
        ("línea gris pasada a pliegue", "líneas grises pasadas a pliegue"),
    ];
    // La referencia gris es una REFERENCIA (no pliega); al aceptar su promocion pasa a ser un
    // pliegue que conserva el rol `Reference` (de donde salio): ya no es «una referencia gris».
    let slot = |kind: &ElementKind, role: CreaseRole| match role {
        CreaseRole::Contour { .. } => Some(0),
        CreaseRole::Ridge => Some(1),
        CreaseRole::Hinge => Some(2),
        CreaseRole::Reference if matches!(kind, ElementKind::Reference { .. }) => Some(3),
        CreaseRole::Reference => Some(6),
        CreaseRole::Completion => Some(4),
        CreaseRole::Free => Some(5),
        CreaseRole::MvReal | CreaseRole::Border => None,
    };
    let mut counts = [0u32; 7];
    for e in doc.elements() {
        if matches!(e.kind, ElementKind::Crease { .. } | ElementKind::Reference { .. }) {
            if let Some(k) = slot(&e.kind, e.info.role) {
                counts[k] += 1;
            }
        }
    }
    let parts: Vec<String> = counts
        .iter()
        .zip(NAMES)
        .filter(|(n, _)| **n > 0)
        .map(|(n, (one, many))| plural(*n, one, many))
        .collect();
    (!parts.is_empty()).then(|| format!("Roles: {}", parts.join(" · ")))
}

/// El rol de la seleccion: «Selección: cresta, sin asignar» o «roles distintos».
fn selection_roles(doc: &EditorDocument, ids: &[ElementId]) -> Option<String> {
    let infos: Vec<StrokeInfo> =
        ids.iter().filter_map(|&id| doc.element(id)).map(|e| e.info).collect();
    let first = *infos.first()?;
    if infos.iter().any(|i| *i != first) {
        return Some("Selección: roles distintos".to_string());
    }
    let computed = if first.computed { ", calculado" } else { "" };
    Some(format!("Selección: {}, {}{computed}", role_label(first.role), fold_label(first.fold)))
}

/// La referencia gris cuya promocion no se ha aceptado: no entra en el calculo.
pub const PENDING_ONE: &str =
    "1 referencia gris sin pasar a pliegue: no entra en el cálculo hasta que aceptes su propuesta.";

/// La nota de las referencias grises pendientes de promover (`None` si no hay).
pub fn pending_note(n: usize) -> Option<String> {
    match n {
        0 => None,
        1 => Some(PENDING_ONE.to_string()),
        n => Some(format!(
            "{n} referencias grises sin pasar a pliegue: no entran en el cálculo hasta que aceptes su propuesta."
        )),
    }
}

/// Un tramo del papel (extremos).
pub type Tramo = ((f64, f64), (f64, f64));

/// El boton de aceptar cada propuesta.
pub const ACCEPT: &str = "Aceptar";

/// Recurso de SESION del calculo de montes y valles.
#[derive(Resource, Default)]
pub struct MvAssignRes {
    /// Eleccion del usuario («conservar» / «ignorar»); `None` = automatica.
    pub keep_current: Option<bool>,
    /// Peticion pendiente del panel.
    requested: Option<Request>,
    running: Option<Running>,
    /// Buscando propuestas.
    proposing: Option<Proposing>,
    /// Las ultimas propuestas.
    proposals: Option<Proposals>,
    /// Propuesta que el panel pidio aceptar (la aplica `advance`, que tiene la historia).
    accept: Option<usize>,
    /// «Invertir todo» pedido.
    invert: bool,
    /// «Ver roles en el lienzo».
    pub show_roles: bool,
    next_job: u64,
    /// El ultimo resultado y la huella del documento a la que se refiere.
    pub message: Option<(u64, MvMessage)>,
    /// `(huella, la asignacion no parece monte/valle)`: el aviso del panel, por patron.
    hint: Option<(u64, bool)>,
    /// El editor pide que el panel baje hasta la sección «Montes y valles»
    /// (llega con el aviso «Faltan los montes y valles»); el panel lo consume.
    pub scroll_to_section: bool,
}

impl MvAssignRes {
    /// El panel pide calcular (con el tope de por defecto o, con «Buscar mas a fondo», el grande).
    pub fn request(&mut self, deep: bool) {
        self.requested = Some(Request { cap: deep.then_some(DEEP_WORK_CAP), mode: Recalc::Normal });
    }

    /// El boton [`IGNORE_FILE`]: recalcula desde cero sin fijar las `MvReal`.
    pub fn request_ignoring_file(&mut self) {
        self.requested = Some(Request { cap: None, mode: Recalc::IgnoreFileAssignment });
    }

    /// ¿Hay un calculo de montes y valles en marcha (o pedido)?
    pub fn calculating(&self) -> bool {
        self.running.is_some() || self.requested.is_some()
    }

    /// ¿Queda trabajo para `advance` (calculo, busqueda de propuestas o una propuesta que
    /// aceptar)?
    pub fn busy(&self) -> bool {
        self.calculating() || self.proposing.is_some() || self.accept.is_some() || self.invert
    }

    /// El panel pide «Invertir todo».
    pub fn request_invert(&mut self) {
        self.invert = true;
    }

    /// El panel pide aceptar la propuesta `index`.
    pub fn accept(&mut self, index: usize) {
        self.accept = Some(index);
    }

    /// Fase y unidades del calculo en marcha.
    /// El progreso del calculo en marcha, para el panel: la fase, las unidades de trabajo
    /// gastadas y el limite de busqueda. El limite es por zona y en propagaciones, no un total de
    /// unidades: por eso no se pinta como fraccion (no seria verdad).
    pub fn progress_text(&self) -> Option<String> {
        let r = self.running.as_ref()?;
        let what = match r.phase {
            Some(phase) => phase_label(phase),
            None => "preparando",
        };
        Some(format!(
            "Calculando: {what} — {} unidades de trabajo (límite de búsqueda: {})",
            r.units, r.cap
        ))
    }

    pub fn progress(&self) -> Option<(Option<PhaseTag>, u64)> {
        self.running.as_ref().map(|r| (r.phase, r.units))
    }

    /// «Cancelar»: corta el calculo y no aplica nada.
    pub fn cancel(&mut self) {
        self.requested = None;
        self.running = None;
        self.proposing = None;
    }

    /// Las propuestas que siguen valiendo para `doc` (atadas a su huella).
    fn live_proposals(&self, doc: &EditorDocument) -> Option<&Proposals> {
        self.proposals.as_ref().filter(|p| p.set.hash() == binding_hash(doc))
    }

    /// Recalcula el aviso «este patron no trae montes y valles» si el patron cambio (una vez por
    /// cambio: planarizar cuesta).
    pub fn refresh_hint(&mut self, doc: &EditorDocument) {
        let hash = doc.validation_hash();
        if self.hint.is_some_and(|(h, _)| h == hash) {
            return;
        }
        let unassigned = doc.to_crease_pattern().is_ok_and(|cp| looks_unassigned(&cp));
        self.hint = Some((hash, unassigned));
    }

    /// ¿El patron de `doc` parece no traer montes y valles? Con la MISMA deteccion del panel 2D
    /// (recalcula el aviso si el patron cambio), asi que sirve en cualquier vista: el panel
    /// «Plegado» del 3D la usa para no listar como errores lo que es solo «falta asignar».
    pub fn doc_looks_unassigned(&mut self, doc: &EditorDocument) -> bool {
        self.refresh_hint(doc);
        self.looks_unassigned(doc.validation_hash()) == Some(true)
    }

    /// ¿Parece que el patron de huella `hash` no trae montes y valles? (`None` si aun no se sabe.)
    pub fn looks_unassigned(&self, hash: u64) -> Option<bool> {
        self.hint.filter(|(h, _)| *h == hash).map(|(_, b)| b)
    }

    /// Los sitios a marcar en el patron de huella `hash`.
    pub fn marks(&self, hash: u64) -> Option<&[FailureItem]> {
        match &self.message {
            Some((h, MvMessage::Failed { items, .. })) if *h == hash && !items.is_empty() => {
                Some(items)
            }
            _ => None,
        }
    }
}

/// ¿La asignacion de `cp` no parece monte/valle? (el criterio del aviso del import PDF).
pub fn looks_unassigned(cp: &CreasePattern) -> bool {
    formats::pdf_import::assignment_not_mountain_valley(cp).is_some()
}

/// Que pliegues de `cp` (el patron de `doc`) se recalculan: los de los trazos editables y, con
/// seleccion, solo los de los seleccionados; con `keep` (y sin seleccion), solo los de los
/// vertices que hoy no pliegan por si solos.
pub fn free_mask(
    doc: &EditorDocument,
    cp: &CreasePattern,
    selected: &[ElementId],
    keep: bool,
) -> Vec<bool> {
    let owners = crease_elements(doc, cp);
    let editable = |id: ElementId| doc.element(id).is_some_and(|e| doc.element_editable(e));
    let mut free: Vec<bool> = cp
        .creases
        .iter()
        .zip(&owners)
        .map(|(c, owner)| {
            c.assignment.is_fold()
                && owner.is_some_and(|id| {
                    editable(id) && (selected.is_empty() || selected.contains(&id))
                })
        })
        .collect();
    if keep && selected.is_empty() {
        let bad: std::collections::BTreeSet<usize> =
            match local_flat_foldability_check(cp, engine::flat_diagnosis::LOCAL_ANGLE_TOLERANCE) {
                Ok(()) => Default::default(),
                Err(v) => v.into_iter().map(|x| x.vertex).collect(),
            };
        for (f, c) in free.iter_mut().zip(&cp.creases) {
            if !(bad.contains(&c.v0) || bad.contains(&c.v1)) {
                *f = false;
            }
        }
    }
    free
}

fn plural(n: u32, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// El texto del aviso tras aplicar.
pub fn applied_text(a: &AssignedMv, applied: &AppliedAssignment, note: Option<&str>) -> String {
    let head = if a.free == 1 { "Asignado" } else { "Asignados" };
    let mut text = format!(
        "{head} {}: {}, {}.",
        plural(a.free, "pliegue", "pliegues"),
        plural(a.mountains, "monte", "montes"),
        plural(a.valleys, "valle", "valles")
    );
    let several = "Hay más de una solución: esta es una de ellas.";
    let solutions = if a.pinned == 0 {
        if a.exact && a.distinct <= 2 {
            "Es la única solución (salvo darle la vuelta al papel)."
        } else {
            several
        }
    } else if a.exact && a.distinct == 1 {
        "Es la única compatible con los pliegues que se conservan."
    } else {
        several
    };
    text.push(' ');
    text.push_str(solutions);
    match applied.split {
        0 => {}
        1 => text.push_str(" 1 trazo se ha partido donde cambia de monte a valle."),
        n => text.push_str(&format!(" {n} trazos se han partido donde cambian de monte a valle.")),
    }
    match applied.locked {
        0 => {}
        1 => text.push_str(" 1 trazo está en una capa bloqueada y no se ha cambiado."),
        n => {
            text.push_str(&format!(" {n} trazos están en una capa bloqueada y no se han cambiado."))
        }
    }
    let unfolded = a.structural.as_ref().map_or(0, |s| s.unfolded.len());
    match unfolded {
        0 => {}
        1 => text.push_str(" 1 pliegue queda sin plegar."),
        n => text.push_str(&format!(" {n} pliegues quedan sin plegar.")),
    }
    if let Some(note) = note {
        text.push(' ');
        text.push_str(note);
    }
    text
}

const NO_SE_PUEDE: &str = "No se pueden calcular montes y valles:";

/// La UNICA accion de asignar del editor.
pub const CALCULATE: &str = "Calcular montes y valles";

/// Con selección y SIN roles estructurales: la selección acota el cálculo (`free`).
pub const SELECTION_LIMITS: &str = "Con selección: solo se recalculan sus pliegues.";

/// Con selección y CON roles estructurales: el cálculo por roles es del patrón entero (el
/// protocolo ignora `free`), así que la selección no acota nada (11.8b).
pub const SELECTION_IGNORED_BY_ROLES: &str =
    "Con roles, el cálculo es del patrón entero: la selección no lo acota.";

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

/// El aviso de un calculo sin asignacion.
pub fn failure_message(verdict: &AssignVerdict, ctx: &FailureContext) -> MvMessage {
    let FailureContext { keep, selected, structural, ignore_file, deep } = *ctx;
    // Con `MvReal` fijados, los veredictos «sin solucion» ofrecen el boton explicito.
    let file_hint = if ignore_file {
        " Se han respetado los montes y valles del archivo: puedes recalcular ignorándolos."
    } else {
        ""
    };
    let located = |kind: FailureKind, figure: FigureVerdict, lead: &str, hint: &str| {
        let f = failure_of_verdict(&figure).unwrap_or_else(|| failure_of_crash(""));
        MvMessage::Failed {
            kind,
            // El encabezado acaba en punto: la frase del motivo empieza con su mayúscula.
            summary: format!("{NO_SE_PUEDE} {lead}{}{hint}{file_hint}", f.summary),
            items: f.items,
            deeper: false,
            ignore_file,
        }
    };
    let failed = |kind: FailureKind, summary: String, deeper: bool| MvMessage::Failed {
        kind,
        summary,
        items: Vec::new(),
        deeper,
        ignore_file: false,
    };
    match verdict {
        AssignVerdict::NotFlat { culprits } => located(
            FailureKind::NotFlat,
            FigureVerdict::NotFlat { culprits: culprits.clone() },
            "ninguna asignación lo pliega plano tal como está dibujado: corrige el dibujo o \
             acepta una propuesta. ",
            "",
        ),
        // Los vertices, con el mismo pintado que los que no pliegan.
        AssignVerdict::LocallyUnsat { culprits } => located(
            FailureKind::LocallyUnsat,
            FigureVerdict::NotFlat { culprits: culprits.clone() },
            "cada vértice admite alguna elección, pero no todos a la vez. ",
            "",
        ),
        AssignVerdict::Unsatisfiable { culprits } => {
            let hint = if selected {
                " Prueba a seleccionar más trazos, o ninguno para calcularlo entero."
            } else if keep && !ignore_file {
                " Prueba a ignorar la asignación actual."
            } else {
                ""
            };
            let lead = if structural {
                "ninguna elección de qué se pliega admite un orden de capas. "
            } else {
                "los pliegues que se conservan no admiten ninguna asignación del resto. "
            };
            located(
                FailureKind::Unsatisfiable,
                FigureVerdict::Unsatisfiable {
                    culprits: culprits.clone(),
                    constraint: String::new(),
                },
                lead,
                hint,
            )
        }
        AssignVerdict::TooExpensive { size, explored, stage } => {
            let not_yours = "No es un error de tu dibujo.";
            let deeper = "Puedes insistir (tardará más).";
            let (summary, offer) = match stage {
                None => (
                    format!(
                        "{NO_SE_PUEDE} el patrón es demasiado grande para el límite del cálculo \
                         (se probaron {explored} combinaciones en una zona de {size} pares de \
                         capas sin terminar). {not_yours} Puedes insistir (tardará más) \
                         o seleccionar una parte del patrón."
                    ),
                    true,
                ),
                Some(AssignStage::Local) => (
                    format!(
                        "{NO_SE_PUEDE} la búsqueda de qué se pliega agotó su límite (tras \
                         {explored} intentos) sin decidir. {not_yours}"
                    ),
                    false,
                ),
                Some(AssignStage::Global) => (
                    format!(
                        "{NO_SE_PUEDE} el orden de las capas agotó su límite (tras {explored} \
                         intentos) sin decidir. {not_yours} {deeper}"
                    ),
                    true,
                ),
                Some(AssignStage::Rounds) => (
                    format!(
                        "{NO_SE_PUEDE} se agotaron las vueltas entre qué se pliega y el orden de \
                         las capas (tras {explored} intentos) sin decidir. {not_yours}"
                    ),
                    false,
                ),
            };
            failed(FailureKind::TooExpensive, summary, offer && !deep)
        }
        AssignVerdict::NothingFree => MvMessage::Info(if selected {
            "La selección no tiene pliegues que se puedan recalcular (o están en una capa \
             bloqueada)."
                .to_string()
        } else if keep {
            "La asignación actual ya cumple en cada vértice: no hay pliegues que recalcular. Para \
             recalcularla entera, marca «Ignorar la asignación actual»."
                .to_string()
        } else {
            "No hay pliegues que calcular.".to_string()
        }),
        AssignVerdict::Failed { message } => failed(
            FailureKind::Failed,
            format!("{NO_SE_PUEDE} el cálculo falló ({message}). No es un error de tu dibujo."),
            false,
        ),
        AssignVerdict::Assigned(_) => MvMessage::Info(String::new()),
    }
}

/// Un paso del calculo: arranca lo pedido y avanza mientras `more()` lo permita; al terminar
/// aplica (una entrada de deshacer) o deja el aviso. Devuelve `true` si cambio el documento.
pub fn advance(
    mv: &mut MvAssignRes,
    doc: &mut EditorDocument,
    selected: &[ElementId],
    history: &mut History<EditorDocument>,
    mut more: impl FnMut() -> bool,
) -> bool {
    let mut changed = false;
    if let Some(index) = mv.accept.take() {
        changed |= accept_proposal(mv, doc, history, index);
    }
    if std::mem::take(&mut mv.invert) {
        changed |= invert_mirror(mv, doc, history);
    }
    if let Some(request) = mv.requested.take() {
        start(mv, doc, selected, request);
    }
    loop {
        if let Some(running) = mv.running.as_mut() {
            if !more() {
                return changed;
            }
            match running.run.step(1) {
                AssignStep::Running { phase, units } => {
                    running.phase = Some(phase);
                    running.units = units;
                }
                AssignStep::Done(report) => {
                    let Some(running) = mv.running.take() else { return changed };
                    changed |= finish(mv, doc, history, running, *report);
                }
            }
        } else if let Some(proposing) = mv.proposing.as_mut() {
            if !more() {
                return changed;
            }
            match proposing.job.step(1) {
                ProposalStatus::Running { phase, done, total } => {
                    proposing.phase = Some(phase);
                    proposing.done = done;
                    proposing.total = total;
                }
                ProposalStatus::Done(outcome) => {
                    let Some(p) = mv.proposing.take() else { return changed };
                    let set = ProposalSet::new(&p.input, outcome);
                    mv.proposals = Some(Proposals { set, input: p.input });
                }
            }
        } else {
            return changed;
        }
    }
}

/// «Invertir todo» (el espejo): UNA entrada de deshacer, o ninguna con el motivo.
fn invert_mirror(
    mv: &mut MvAssignRes,
    doc: &mut EditorDocument,
    history: &mut History<EditorDocument>,
) -> bool {
    let (text, changed) = match doc.invert_all() {
        Ok(0) => ("No hay montes ni valles que invertir.".to_string(), false),
        Ok(n) => (
            format!(
                "Invertidos {}: el espejo exacto, todos los montes y valles a la vez (Ctrl+Z lo \
                 deshace).",
                plural(n as u32, "pliegue", "pliegues")
            ),
            history.push_if_changed(doc.clone()),
        ),
        Err(_) => {
            ("Hay pliegues en una capa bloqueada: no se ha invertido nada.".to_string(), false)
        }
    };
    mv.message = Some((doc.validation_hash(), MvMessage::Info(text)));
    changed
}

/// Arranca la busqueda de propuestas del documento (sin tocarlo). Si el dibujo no se puede
/// preparar, no hay propuestas.
fn start_proposals(mv: &mut MvAssignRes, doc: &EditorDocument) {
    mv.proposals = None;
    mv.proposing = None;
    let Ok(input) = proposal_input(doc) else { return };
    let Ok(job) =
        ProposalJob::new(&input.cp, &input.roles, input.lattice, ProposalParams::default())
    else {
        return;
    };
    mv.proposing = Some(Proposing { job, input, phase: None, done: 0, total: 0 });
}

/// Acepta la propuesta `index`: UNA entrada de deshacer, o ninguna con el motivo. Al aceptar la
/// ULTIMA pendiente arranca SOLA el calculo de montes y valles (el mismo camino que el boton, con
/// sus opciones): el calculo es otra entrada de deshacer, asi que Ctrl+Z lo quita y deja el
/// documento tal como estaba tras aceptar (nunca a medias).
fn accept_proposal(
    mv: &mut MvAssignRes,
    doc: &mut EditorDocument,
    history: &mut History<EditorDocument>,
    index: usize,
) -> bool {
    let Some(p) = mv.proposals.as_mut() else { return false };
    let mut recalculate = false;
    let (text, changed) = match p.set.accept(doc, index) {
        Ok(accepted) => {
            let remaining = p.set.proposals().len();
            let changed = history.push_if_changed(doc.clone());
            recalculate = changed && remaining == 0;
            (accepted_text(&accepted, remaining), changed)
        }
        Err(err) => {
            if err == AcceptError::Stale {
                mv.proposals = None;
            }
            (accept_error_text(&err), false)
        }
    };
    mv.message = Some((doc.validation_hash(), MvMessage::Info(text)));
    if recalculate {
        mv.request(false);
    }
    changed
}

/// El aviso tras aceptar una propuesta: si quedan `remaining`, dice cuando se calcularan los
/// montes y valles; si era la ultima, que ya se estan calculando.
pub fn accepted_text(a: &Accepted, remaining: usize) -> String {
    let what = match a {
        Accepted::Snap { moved } => {
            format!(
                "Ajuste a la rejilla aceptado: {}.",
                plural(*moved as u32, "trazo movido", "trazos movidos")
            )
        }
        Accepted::Promoted { elements } => format!(
            "Línea gris pasada a pliegue: {}.",
            plural(elements.len() as u32, "trazo", "trazos")
        ),
        Accepted::Completed { elements } => format!(
            "Completación aceptada: {}.",
            plural(elements.len() as u32, "tramo añadido", "tramos añadidos")
        ),
    };
    if remaining == 0 {
        format!("{what} Calculando montes y valles… (Ctrl+Z la deshace).")
    } else {
        format!(
            concat!(
                "{} Quedan {}: los montes y valles se calcularán solos al aceptar la última ",
                "(o pulsa «{}»). Ctrl+Z la deshace."
            ),
            what,
            plural(remaining as u32, "propuesta", "propuestas"),
            CALCULATE
        )
    }
}

/// Por que no se acepto una propuesta (el documento no cambio).
pub fn accept_error_text(e: &AcceptError) -> String {
    match e {
        AcceptError::Stale => {
            "El patrón cambió: las propuestas ya no valen. Vuelve a calcular.".to_string()
        }
        AcceptError::NoSuchProposal => "Esa propuesta ya no está.".to_string(),
        AcceptError::RequiresSnap => {
            "Acepta antes el ajuste a la rejilla: esta propuesta se calculó sobre él.".to_string()
        }
        AcceptError::Promote(err) => {
            format!("No se pudo pasar a pliegue la línea gris ({err:?}): no se ha cambiado nada.")
        }
        AcceptError::LayerLocked => {
            "Hay trazos en una capa bloqueada: no se ha cambiado nada.".to_string()
        }
        AcceptError::DoesNotPlanarize(m) => {
            format!("Con esa propuesta el dibujo no forma un patrón ({m}): no se ha cambiado nada.")
        }
    }
}

/// La frase de una propuesta.
pub fn proposal_text(p: &Proposal) -> String {
    let needs = |requires_snap: bool| if requires_snap { " (tras el ajuste)" } else { "" };
    match p {
        Proposal::Snap { moves, kawasaki_before, kawasaki_after } => {
            let max = moves
                .iter()
                .map(|m| (m.to.0 - m.from.0).hypot(m.to.1 - m.from.1))
                .fold(0.0, f64::max);
            format!(
                "Ajustar {} a la rejilla (como mucho {max:.3}): vértices con ángulos que no \
                 cierran, de {kawasaki_before} a {kawasaki_after}.",
                plural(moves.len() as u32, "vértice", "vértices")
            )
        }
        Proposal::PromoteReference { creases, requires_snap } => format!(
            "Pasar a pliegue la línea gris ({}){}.",
            plural(creases.len() as u32, "tramo", "tramos"),
            needs(*requires_snap)
        ),
        Proposal::Completion { segments, requires_snap } => format!(
            "Añadir {} que falta{} para cerrar los vértices impares{}.",
            plural(segments.len() as u32, "tramo", "tramos"),
            if segments.len() == 1 { "" } else { "n" },
            needs(*requires_snap)
        ),
    }
}

/// Que paso con las completaciones, si hay algo que decir.
fn completion_note(c: &CompletionStatus) -> Option<String> {
    match c {
        CompletionStatus::NotNeeded | CompletionStatus::Minimal { .. } => None,
        CompletionStatus::NotFound { vertices } => Some(format!(
            "No hay tramos por la rejilla que cierren {}.",
            plural(vertices.len() as u32, "vértice", "vértices")
        )),
        CompletionStatus::TooExpensive { .. } => {
            Some("La búsqueda de tramos que faltan agotó su límite.".to_string())
        }
        CompletionStatus::Unavailable(m) => {
            Some(format!("No se pudieron buscar tramos que falten ({m})."))
        }
    }
}

/// Nombre llano de cada fase de la busqueda de propuestas.
pub fn proposal_phase_label(p: ProposalPhase) -> &'static str {
    match p {
        ProposalPhase::Snap => "probando el ajuste a la rejilla",
        ProposalPhase::Tables => "estudiando cada vértice",
        ProposalPhase::LocalSat => "buscando qué se pliega",
        ProposalPhase::Candidates => "buscando tramos que falten",
        ProposalPhase::CandidateTables => "estudiando los tramos nuevos",
        ProposalPhase::Minimize => "buscando la completación mínima",
    }
}

/// Los tramos que se dibujan en el lienzo por las propuestas vigentes de `doc`: los añadidos de
/// cada completación, las referencias a promover y el movimiento de cada vértice del ajuste.
pub fn proposal_segments(mv: &MvAssignRes, doc: &EditorDocument) -> Vec<Tramo> {
    let Some(p) = mv.live_proposals(doc) else { return Vec::new() };
    let at = |v: usize| {
        let q = p.input.cp.vertices[v].position;
        (q.x, q.y)
    };
    let mut out = Vec::new();
    for prop in p.set.proposals() {
        match prop {
            Proposal::Snap { moves, .. } => out.extend(moves.iter().map(|m| (m.from, m.to))),
            Proposal::PromoteReference { creases, .. } => out.extend(
                creases
                    .iter()
                    .filter_map(|&c| p.input.cp.creases.get(c).map(|c| (at(c.v0), at(c.v1)))),
            ),
            Proposal::Completion { segments, .. } => out.extend(segments.iter().copied()),
        }
    }
    out
}

/// Prepara el calculo de lo pedido (o deja el aviso si el dibujo ni siquiera es un patron).
fn start(mv: &mut MvAssignRes, doc: &EditorDocument, selected: &[ElementId], request: Request) {
    mv.running = None;
    mv.proposing = None;
    mv.proposals = None;
    let hash = doc.validation_hash();
    // El plan lo decide el DOCUMENTO (roles de cada trazo): con roles estructurales el calculo
    // va guiado por roles; sin ellos, el de siempre (`free`).
    let plan = match assign_plan(doc, request.mode) {
        Ok(plan) => plan,
        Err(err) => {
            let f = failure_of_planar(&err);
            mv.message = Some((
                hash,
                MvMessage::Failed {
                    kind: FailureKind::Drawing,
                    summary: format!("{NO_SE_PUEDE} {}", lower_first(&f.summary)),
                    items: f.items,
                    deeper: false,
                    ignore_file: false,
                },
            ));
            return;
        }
    };
    let structural = engine::assignment::domain::structural_mode(Some(&plan.roles));
    let cp = plan.cp;
    // «Recalcular ignorando la asignacion del archivo» parte de cero.
    let keep =
        request.mode == Recalc::Normal && mv.keep_current.unwrap_or_else(|| !looks_unassigned(&cp));
    mv.next_job += 1;
    let free = free_mask(doc, &cp, selected, keep);
    // ¿Quedan montes y valles REALES del archivo fijados? Por roles se fijan siempre; por el
    // camino de siempre, los que `free` no libera.
    let pinned_file = plan.offer_ignore_file
        && plan.roles.iter().zip(&cp.creases).zip(&free).any(|((r, c), f)| {
            *r == CreaseRole::MvReal && c.assignment.is_fold() && (structural || !f)
        });
    let mut req = AssignRequest::new(mv.next_job, cp.clone(), free);
    req.work_cap = request.cap;
    req.roles = Some(plan.roles);
    req.promote_references = plan.promote_references;
    // Conservando sin seleccion: si no hay solucion, se repite desde cero. Con montes y valles
    // REALES del archivo no (`retry_from_scratch` lo niega): queda el boton explicito.
    let fallback = (keep && selected.is_empty()).then(|| req.retry_from_scratch()).flatten();
    mv.running = Some(Running {
        run: AssignRun::new(req),
        hash,
        cp,
        fallback,
        note: None,
        phase: None,
        units: 0,
        keep,
        selected: !selected.is_empty(),
        structural,
        pinned_file,
        cap: request.cap.unwrap_or(engine::mv_assign::DEFAULT_ASSIGN_WORK_CAP),
        pending: plan.pending_references.len(),
    });
}

/// El calculo termino: aplica (una entrada de deshacer), repite desde cero o deja el aviso.
fn finish(
    mv: &mut MvAssignRes,
    doc: &mut EditorDocument,
    history: &mut History<EditorDocument>,
    running: Running,
    report: AssignReport,
) -> bool {
    let now = doc.validation_hash();
    if now != running.hash {
        mv.message = Some((
            now,
            MvMessage::Info(
                "El patrón cambió durante el cálculo: no se ha aplicado nada. Vuelve a calcular."
                    .to_string(),
            ),
        ));
        return false;
    }
    match report.verdict {
        AssignVerdict::Assigned(a) => {
            let applied = apply_assignment(doc, &running.cp, &a.assignment);
            let changed = history.push_if_changed(doc.clone());
            let mut text = applied_text(&a, &applied, running.note.as_deref());
            if let Some(note) = pending_note(running.pending) {
                text.push(' ');
                text.push_str(&note);
            }
            mv.message = Some((doc.validation_hash(), MvMessage::Applied(text)));
            changed
        }
        AssignVerdict::Unsatisfiable { .. } if running.fallback.is_some() => {
            let mut running = running;
            let Some(req) = running.fallback.take() else { return false };
            running.run = AssignRun::new(req);
            running.note = Some(
                "La asignación actual no era compatible: se ha calculado desde cero.".to_string(),
            );
            running.phase = None;
            running.units = 0;
            mv.running = Some(running);
            false
        }
        verdict => {
            // Sin solucion sobre lo dibujado: se buscan PROPUESTAS (no se aplica ninguna).
            if matches!(
                verdict,
                AssignVerdict::NotFlat { .. }
                    | AssignVerdict::LocallyUnsat { .. }
                    | AssignVerdict::Unsatisfiable { .. }
            ) {
                start_proposals(mv, doc);
            }
            let mut message = failure_message(&verdict, &running.context());
            if let (MvMessage::Failed { summary, .. }, Some(note)) =
                (&mut message, pending_note(running.pending))
            {
                summary.push(' ');
                summary.push_str(&note);
            }
            mv.message = Some((running.hash, message));
            false
        }
    }
}

/// Sistema: avanza el calculo a trozos de [`FRAME_BUDGET_MS`] y, al terminar, aplica la
/// asignacion como UNA entrada de deshacer. Solo con el editor escribible (`run_if`). El
/// documento y la historia solo se marcan modificados si de verdad cambian.
pub fn drive_mv_assign(
    mut mv: ResMut<MvAssignRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut selection: ResMut<EditorSelectionRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    mode: Res<EditorModeRes>,
) {
    if mode.0 {
        mv.refresh_hint(&document.0);
    }
    if !mv.busy() {
        return;
    }
    let started = bevy::platform::time::Instant::now();
    let selected = selection.0.selected().to_vec();
    let changed = advance(
        &mut mv,
        &mut document.bypass_change_detection().0,
        &selected,
        &mut history.bypass_change_detection().0,
        || started.elapsed().as_secs_f64() * 1e3 < FRAME_BUDGET_MS,
    );
    if changed {
        document.set_changed();
        history.set_changed();
        let doc = &document.0;
        selection.0.retain_existing(|id| doc.element(id).is_some());
        feedback.0 = BuildFeedback::Idle;
    }
}

/// Sistema: marca en el lienzo 2D los vertices o caras culpables del ultimo calculo fallido,
/// mientras el patron siga siendo aquel.
pub fn draw_mv_assign_marks_2d(
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    mv: Res<MvAssignRes>,
    focus: Res<EditorFocusRes>,
    visible: Res<crate::final_figure_ui::MarksVisibleRes>,
    time: Res<Time>,
    mut gizmos: Gizmos,
) {
    if !mode.0 || !visible.0 {
        return;
    }
    if let Some(items) = mv.marks(document.0.validation_hash()) {
        paint_marks(
            &mut gizmos,
            document.0.paper_size() as f32,
            time.elapsed_secs(),
            Tone::Error,
            items,
            focus.0,
        );
    }
}

/// El cálculo irá GUIADO POR ROLES (`structural_mode` sobre los roles de los PLIEGUES, los mismos
/// que [`assign_plan`] manda en la petición): entonces la selección no acota (11.8b).
fn by_roles(document: &EditorDocument) -> bool {
    let roles: Vec<CreaseRole> = document
        .elements()
        .iter()
        .filter(|e| matches!(e.kind, ElementKind::Crease { .. }))
        .map(|e| e.info.role)
        .collect();
    engine::assignment::domain::structural_mode(Some(&roles))
}

/// La seccion «Montes y valles» del panel del editor (la dibuja `editor_panels`, que ya
/// desactiva el panel en solo lectura). Devuelve el sitio del informe que se pulso: quien la
/// llama lo enfoca y centra el lienzo en el ([`center_view_on`]).
pub fn mv_assign_panel(
    ui: &mut egui::Ui,
    mv: &mut MvAssignRes,
    document: &EditorDocument,
    selected_ids: &[ElementId],
) -> Option<(f64, f64)> {
    let selected = selected_ids.len();
    let mut focus = None;
    let title = ui.strong(crate::icons::with_text(crate::icons::MOUNTAIN, "Montes y valles"));
    if mv.scroll_to_section {
        title.scroll_to_me(Some(egui::Align::TOP));
        mv.scroll_to_section = false;
    }
    let hash = document.validation_hash();
    let unassigned = mv.looks_unassigned(hash) == Some(true);
    if unassigned {
        ui.colored_label(
            crate::theme::of(ui.ctx()).warning,
            "Este patrón no trae montes y valles (sus colores no lo son): calcúlalos para que \
             pliegue.",
        );
    }
    roles_section(ui, mv, document, selected_ids);
    let mut keep = mv.keep_current.unwrap_or(!unassigned);
    let keep_box = ui
        .add_enabled(
            selected == 0,
            egui::Checkbox::new(&mut keep, "Conservar la asignación actual donde sea compatible"),
        )
        .on_hover_text(
            "marcado: solo se recalculan los pliegues de los vértices que hoy no pliegan; \
             desmarcado: se ignora la asignación actual y se calcula entera",
        )
        .on_disabled_hover_text("con selección se recalculan sus pliegues y se conserva el resto");
    if keep_box.changed() {
        mv.keep_current = Some(keep);
    }
    if mv.calculating() {
        progress_row(
            ui,
            mv.progress_text().unwrap_or_else(|| "Calculando: preparando…".to_string()),
        );
        if ui.button(CANCEL).on_hover_text("detiene el cálculo; el patrón no cambia").clicked() {
            mv.cancel();
            mv.message = None;
        }
        return None;
    }
    // UNA sola accion de asignar (spec): la seleccion acota lo que se recalcula, no es otra.
    if ui
        .button(CALCULATE)
        .on_hover_text("busca una asignación con la que el patrón pliega plano (Ctrl+Z la deshace)")
        .clicked()
    {
        mv.request(false);
    }
    if selected > 0 {
        ui.small(if by_roles(document) { SELECTION_IGNORED_BY_ROLES } else { SELECTION_LIMITS });
    }
    let mut deeper = false;
    let mut ignore = false;
    match &mv.message {
        Some((h, MvMessage::Applied(text))) | Some((h, MvMessage::Info(text))) if *h == hash => {
            ui.label(text);
        }
        Some((h, MvMessage::Failed { kind, summary, items, deeper: offer, ignore_file }))
            if *h == hash =>
        {
            ui.strong(kind.title());
            ui.colored_label(crate::theme::of(ui.ctx()).error, summary);
            egui::ScrollArea::vertical().id_salt("mv_assign_items").max_height(160.0).show(
                ui,
                |ui| {
                    for item in items {
                        let line = format!("• {}", item_line(item));
                        match item.focus_point() {
                            Some(p) => {
                                if ui.link(line).on_hover_text(item_tooltip(item)).clicked() {
                                    focus = Some(p);
                                }
                            }
                            None => {
                                ui.label(line);
                            }
                        }
                    }
                },
            );
            if *offer
                && ui
                    .button(INSIST)
                    .on_hover_text(format!(
                        "repite el cálculo con un límite de búsqueda de {DEEP_WORK_CAP} (tardará más; puedes cancelarlo)"
                    ))
                    .clicked()
            {
                deeper = true;
            }
            if *ignore_file
                && ui
                    .button(IGNORE_FILE)
                    .on_hover_text(
                        "parte de cero sin fijar los montes y valles que trae el archivo \
                         (Ctrl+Z lo deshace)",
                    )
                    .clicked()
            {
                ignore = true;
            }
        }
        _ => {}
    }
    if deeper {
        mv.request(true);
    }
    if ignore {
        mv.request_ignoring_file();
    }
    if let Some(p) = proposals_section(ui, mv, document) {
        focus = Some(p);
    }
    focus
}

/// Los roles: el resumen del patron, el de la seleccion y «ver roles» (solo con roles); e
/// «Invertir todo» si hay algun monte o valle plegado que invertir (el espejo no depende de los
/// roles: un patron de M/V reales tambien se puede dar la vuelta).
fn roles_section(
    ui: &mut egui::Ui,
    mv: &mut MvAssignRes,
    document: &EditorDocument,
    selected: &[ElementId],
) {
    let summary = role_summary(document);
    if let Some(summary) = &summary {
        ui.label(summary);
    }
    if let Some(sel) = selection_roles(document, selected) {
        ui.label(sel);
    }
    if summary.is_some() {
        ui.checkbox(&mut mv.show_roles, SHOW_ROLES).on_hover_text(
            "verde y marrón los contornos, rojo la cresta, azul la bisagra, gris la referencia",
        );
    }
    if document.invertible_folds() > 0
        && ui
            .button(INVERT_ALL)
            .on_hover_text(
                "el espejo: cambia monte por valle en TODOS los pliegues a la vez; lo que plegaba \
                 sigue plegando (Ctrl+Z lo deshace)",
            )
            .clicked()
    {
        mv.request_invert();
    }
}

/// Sistema: con «ver roles», pinta cada trazo con el color de su rol.
pub fn draw_roles_2d(
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    mv: Res<MvAssignRes>,
    mut gizmos: Gizmos,
) {
    if !mode.0 {
        return;
    }
    for ((a, b), color) in role_overlay(&mv, &document.0) {
        gizmos.line(
            crate::editor::paper_point_to_render(a),
            crate::editor::paper_point_to_render(b),
            color,
        );
    }
}

/// Una fila «rueda + texto» que se PARTE en lineas en vez de ensanchar el panel.
fn progress_row(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.horizontal_wrapped(|ui| {
        ui.spinner();
        ui.label(text);
    })
    .response
}

/// Las propuestas: buscandolas (con su fase y «Cancelar») o la lista, cada una con «Aceptar».
/// Ninguna se aplica sola. Devuelve el sitio de la que se pulso para verla.
fn proposals_section(
    ui: &mut egui::Ui,
    mv: &mut MvAssignRes,
    document: &EditorDocument,
) -> Option<(f64, f64)> {
    if let Some(p) = &mv.proposing {
        let what = match p.phase {
            Some(phase) => format!("{} ({}/{})", proposal_phase_label(phase), p.done, p.total),
            None => "preparando…".to_string(),
        };
        progress_row(ui, format!("Buscando propuestas: {what}"));
        if ui.button(CANCEL).clicked() {
            mv.proposing = None;
        }
        return None;
    }
    let p = mv.live_proposals(document)?;
    let mut accept = None;
    let mut focus = None;
    ui.add_space(4.0);
    ui.label("Propuestas (ninguna se aplica sola)");
    let items = p.set.proposals();
    if items.is_empty() {
        ui.small("No hay propuestas para este patrón.");
    }
    let snap_pending = items.iter().any(|x| matches!(x, Proposal::Snap { .. }));
    for (i, prop) in items.iter().enumerate() {
        let requires = matches!(
            prop,
            Proposal::PromoteReference { requires_snap: true, .. }
                | Proposal::Completion { requires_snap: true, .. }
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!(requires && snap_pending), egui::Button::new(ACCEPT))
                .on_hover_text("la aplica como un solo cambio (Ctrl+Z la deshace)")
                .on_disabled_hover_text("acepta antes el ajuste a la rejilla")
                .clicked()
            {
                accept = Some(i);
            }
            let text = proposal_text(prop);
            match proposal_point(prop, &p.input) {
                Some(point) => {
                    if ui.link(text).on_hover_text("verla en el patrón").clicked() {
                        focus = Some(point);
                    }
                }
                None => {
                    ui.label(text);
                }
            }
        });
    }
    if let Some(note) = completion_note(p.set.completion()) {
        ui.small(note);
    }
    if let Some(i) = accept {
        mv.accept(i);
    }
    focus
}

/// Un punto del papel donde ver la propuesta.
fn proposal_point(p: &Proposal, input: &ProposalInput) -> Option<(f64, f64)> {
    let mid = |a: (f64, f64), b: (f64, f64)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    match p {
        Proposal::Snap { moves, .. } => moves.first().map(|m| m.to),
        Proposal::PromoteReference { creases, .. } => creases.first().and_then(|&c| {
            let c = input.cp.creases.get(c)?;
            let (a, b) = (input.cp.vertices[c.v0].position, input.cp.vertices[c.v1].position);
            Some(mid((a.x, a.y), (b.x, b.y)))
        }),
        Proposal::Completion { segments, .. } => segments.first().map(|&(a, b)| mid(a, b)),
    }
}

/// Sistema: dibuja en el lienzo 2D las propuestas vigentes (en violeta: no son del dibujo).
pub fn draw_mv_proposals_2d(
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    mv: Res<MvAssignRes>,
    mut gizmos: Gizmos,
) {
    if !mode.0 || mv.proposals.is_none() {
        return;
    }
    let color = Color::srgb(0.62, 0.35, 0.95);
    for (a, b) in proposal_segments(&mv, &document.0) {
        gizmos.line(
            crate::editor::paper_point_to_render(a),
            crate::editor::paper_point_to_render(b),
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::generators;
    use engine::planar::SegmentAssignment;

    /// GARANTIZA (#7): la fila de progreso se PARTE en lugar de ensanchar el
    /// panel: con un texto de 200 caracteres no pasa del ancho disponible.
    #[test]
    fn progress_row_wraps_inside_the_available_width() {
        let ctx = egui::Context::default();
        let text = "Calculando: ".to_string() + &"palabra ".repeat(30);
        let mut width = f32::MAX;
        for _ in 0..3 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::SidePanel::left("t").exact_width(300.0).show(ctx, |ui| {
                    width = progress_row(ui, &text).rect.width();
                });
            });
        }
        assert!(width <= 300.0, "la fila mide {width}, mas que el panel");
    }

    fn erased(mut doc: EditorDocument) -> EditorDocument {
        let ids: Vec<ElementId> = doc.elements().iter().map(|e| e.id).collect();
        doc.set_assignment_bulk(&ids, SegmentAssignment::Mountain);
        doc
    }

    fn miura() -> EditorDocument {
        generators::miura(3, 3, 0.9, 0.6, 0.5).unwrap()
    }

    /// Corre el calculo hasta el final (sin presupuesto de tiempo).
    fn run_all(
        mv: &mut MvAssignRes,
        doc: &mut EditorDocument,
        history: &mut History<EditorDocument>,
    ) -> bool {
        let mut changed = false;
        for _ in 0..10_000 {
            changed |= advance(mv, doc, &[], history, || true);
            if !mv.busy() {
                return changed;
            }
        }
        panic!("no termino");
    }

    #[test]
    fn calcular_aplica_una_sola_entrada_de_deshacer_y_dice_cuantos_montes_y_valles() {
        let mut doc = erased(miura());
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes { keep_current: Some(false), ..Default::default() };
        mv.request(false);
        assert!(run_all(&mut mv, &mut doc, &mut history));
        assert_eq!(history.len(), 2, "UNA entrada nueva");
        let Some((hash, MvMessage::Applied(text))) = &mv.message else {
            panic!("debia aplicar: {:?}", mv.message)
        };
        assert_eq!(*hash, doc.validation_hash());
        assert!(text.starts_with("Asignados "), "{text}");
        assert!(text.contains(" montes, ") && text.contains(" valles."), "{text}");
        assert!(text.contains("Hay más de una solución: esta es una de ellas."), "{text}");
        // Deshacer vuelve al patron sin asignar.
        assert_eq!(history.undo(), Some(&erased(miura())));
        assert!(!crate::editor_validation::live_validation(&doc).markers().is_empty());
    }

    /// El sistema real: pedido desde el panel, avanza fotograma a fotograma y deja UNA entrada de
    /// deshacer; el documento solo se marca modificado al aplicar.
    #[test]
    fn el_sistema_aplica_una_sola_entrada_de_deshacer() {
        use bevy::ecs::system::RunSystemOnce;
        let doc = erased(miura());
        let mut world = World::new();
        world.insert_resource(EditorDocumentRes(doc.clone()));
        world.insert_resource(EditorHistoryRes(History::new(doc.clone(), 50)));
        world.insert_resource(EditorSelectionRes::default());
        world.insert_resource(EditorFeedbackRes::default());
        world.insert_resource(EditorModeRes(true));
        let mut mv = MvAssignRes { keep_current: Some(false), ..Default::default() };
        mv.request(false);
        world.insert_resource(mv);
        for _ in 0..1000 {
            world.run_system_once(drive_mv_assign).unwrap();
            if !world.resource::<MvAssignRes>().busy() {
                break;
            }
        }
        assert!(!world.resource::<MvAssignRes>().busy());
        assert_eq!(world.resource::<EditorHistoryRes>().0.len(), 2, "una sola entrada");
        assert_ne!(world.resource::<EditorDocumentRes>().0, doc);
        assert!(matches!(
            &world.resource::<MvAssignRes>().message,
            Some((_, MvMessage::Applied(t))) if t.starts_with("Asignados ")
        ));
        // El aviso del patron sin asignar se calculo.
        let hash = doc.validation_hash();
        let _ = world.resource::<MvAssignRes>().looks_unassigned(hash);
    }

    #[test]
    fn el_texto_del_aviso_es_el_literal() {
        let a = AssignedMv {
            assignment: vec![],
            free: 12,
            pinned: 0,
            mountains: 5,
            valleys: 7,
            distinct: 3,
            exact: false,
            structural: None,
        };
        let applied = AppliedAssignment { changed: 4, split: 0, locked: 0 };
        assert_eq!(
            applied_text(&a, &applied, None),
            "Asignados 12 pliegues: 5 montes, 7 valles. Hay más de una solución: esta es una de ellas."
        );
        let unica = AssignedMv { distinct: 2, exact: true, ..a.clone() };
        assert_eq!(
            applied_text(&unica, &applied, None),
            "Asignados 12 pliegues: 5 montes, 7 valles. Es la única solución (salvo darle la \
             vuelta al papel)."
        );
        let fijada = AssignedMv { pinned: 3, distinct: 1, exact: true, ..a.clone() };
        let partidos = AppliedAssignment { changed: 4, split: 2, locked: 1 };
        assert_eq!(
            applied_text(
                &fijada,
                &partidos,
                Some("La asignación actual no era compatible: se ha calculado desde cero.")
            ),
            "Asignados 12 pliegues: 5 montes, 7 valles. Es la única compatible con los pliegues \
             que se conservan. 2 trazos se han partido donde cambian de monte a valle. 1 trazo \
             está en una capa bloqueada y no se ha cambiado. La asignación actual no era \
             compatible: se ha calculado desde cero."
        );
    }

    #[test]
    fn con_seleccion_solo_se_recalculan_sus_pliegues() {
        let doc = miura();
        let cp = doc.to_crease_pattern().unwrap();
        let owners = crease_elements(&doc, &cp);
        let some = owners.iter().flatten().copied().next().expect("un trazo");
        let free = free_mask(&doc, &cp, &[some], true);
        assert_eq!(free.len(), cp.creases.len());
        for (i, f) in free.iter().enumerate() {
            assert_eq!(*f, owners[i] == Some(some), "pliegue {i}");
        }
        // Sin seleccion e ignorando la actual: todos los pliegues.
        let all = free_mask(&doc, &cp, &[], false);
        for (i, c) in cp.creases.iter().enumerate() {
            assert_eq!(all[i], c.assignment.is_fold(), "pliegue {i}");
        }
        // Conservando y con un patron que ya pliega: nada que recalcular.
        assert!(free_mask(&doc, &cp, &[], true).iter().all(|f| !f));
    }

    #[test]
    fn conservar_con_un_patron_que_ya_pliega_no_cambia_nada_y_lo_dice() {
        let mut doc = miura();
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes::default();
        mv.request(false);
        assert!(!run_all(&mut mv, &mut doc, &mut history));
        assert_eq!(history.len(), 1);
        assert!(
            matches!(&mv.message, Some((_, MvMessage::Info(t))) if t.contains("ya cumple")),
            "{:?}",
            mv.message
        );
    }

    /// Miura borrado con el extremo de un trazo interior movido: el trazo queda COLGANDO y el
    /// dibujo no planariza (no es un Kawasaki roto: ver [`kawasaki_roto`]).
    fn extremo_colgante() -> EditorDocument {
        let mut doc = erased(miura());
        let (w, h) = doc.paper_extent();
        let id = doc
            .elements()
            .iter()
            .find(|e| {
                let (a, b) = e.kind.endpoints();
                let dentro =
                    |p: &(f64, f64)| p.0 > 1e-6 && p.1 > 1e-6 && p.0 < w - 1e-6 && p.1 < h - 1e-6;
                dentro(&a) && dentro(&b)
            })
            .map(|e| e.id)
            .expect("un trazo interior");
        let (a, b) = doc.element(id).unwrap().kind.endpoints();
        doc.set_element_endpoints(id, (a.0 + 0.02, a.1), b).unwrap();
        doc
    }

    /// 11.8c — antes se llamaba `un_vertice_con_kawasaki_roto_falla_y_se_marca`, pero su dibujo
    /// no planariza: lo que prueba es que un fallo del DIBUJO se marca y no toca nada.
    #[test]
    fn un_dibujo_que_no_planariza_falla_y_se_marca() {
        let mut doc = extremo_colgante();
        assert!(doc.to_crease_pattern().is_err(), "el fixture no planariza");
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes { keep_current: Some(false), ..Default::default() };
        mv.request(false);
        assert!(!run_all(&mut mv, &mut doc, &mut history));
        assert_eq!(history.len(), 1, "nada que deshacer");
        let marks = mv.marks(doc.validation_hash()).expect("se marca");
        assert!(!marks.is_empty());
        let Some((_, MvMessage::Failed { kind, summary, .. })) = &mv.message else { panic!() };
        assert_eq!(*kind, FailureKind::Drawing);
        assert!(summary.starts_with("No se pueden calcular montes y valles:"), "{summary}");
    }

    /// Papel 2 × 2 con UN vértice interior de grado 4 en (1, 1) cuyos pliegues van al borde con
    /// ángulos que NO cumplen Kawasaki: 0°, 90°, ~158° y 270° (sectores 90, 68,2, 111,8 y 90;
    /// suma alterna 43,6°). Planariza (todo acaba en el borde) y el grado es PAR: lo único que
    /// falla es Kawasaki.
    fn kawasaki_roto() -> EditorDocument {
        let mut doc = EditorDocument::new(2.0, 2).unwrap();
        for b in [(2.0, 1.0), (1.0, 2.0), (0.0, 1.4), (1.0, 0.0)] {
            doc.add_crease((1.0, 1.0), b, SegmentAssignment::Mountain).unwrap().unwrap();
        }
        doc
    }

    /// 11.8c — GARANTIZA que un vértice con Kawasaki ROTO (en un dibujo que SÍ planariza) falla
    /// como «no pliega plano», se marca EN ese vértice y no toca nada.
    #[test]
    fn un_vertice_con_kawasaki_roto_falla_y_se_marca() {
        let mut doc = kawasaki_roto();
        let cp = doc.to_crease_pattern().expect("el fixture planariza");
        let v = cp
            .vertices
            .iter()
            .position(|x| (x.position.x - 1.0).abs() < 1e-9 && (x.position.y - 1.0).abs() < 1e-9)
            .expect("el vertice (1, 1)");
        assert_eq!(cp.vertex_star(v).len(), 4, "grado par: no es un impar");
        assert!(engine::kawasaki::kawasaki_check(&cp, 1e-6).is_err(), "Kawasaki roto");
        let antes = doc.clone();
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes { keep_current: Some(false), ..Default::default() };
        mv.request(false);
        assert!(!run_all(&mut mv, &mut doc, &mut history));
        assert_eq!(history.len(), 1, "nada que deshacer");
        assert_eq!(doc, antes);
        let Some((_, MvMessage::Failed { kind, items, .. })) = &mv.message else {
            panic!("{:?}", mv.message)
        };
        assert_eq!(*kind, FailureKind::NotFlat, "no es un fallo del dibujo");
        let en_el_vertice = |g: &figure_protocol::CulpritGeom| match g {
            figure_protocol::CulpritGeom::Point([x, y]) => {
                (x - 1.0).abs() < 1e-6 && (y - 1.0).abs() < 1e-6
            }
            _ => false,
        };
        assert!(items.iter().any(|i| en_el_vertice(&i.geom)), "se senala (1, 1): {items:?}");
        let marks = mv.marks(doc.validation_hash()).expect("se marca");
        assert!(!marks.is_empty());
    }

    #[test]
    fn cancelar_corta_y_no_aplica() {
        let mut doc = erased(generators::waterbomb(3, 1.0).unwrap());
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes { keep_current: Some(false), ..Default::default() };
        mv.request(false);
        let mut steps = 0;
        advance(&mut mv, &mut doc, &[], &mut history, || {
            steps += 1;
            steps <= 1
        });
        assert!(mv.busy(), "a medias");
        mv.cancel();
        assert!(!mv.busy());
        assert!(!run_all(&mut mv, &mut doc, &mut history));
        assert_eq!(history.len(), 1);
        assert_eq!(doc, erased(generators::waterbomb(3, 1.0).unwrap()));
    }

    // ---- Panel sin ventana (egui headless) ----

    /// Todo el texto que una pasada de egui dejó pintado (botones, avisos, enlaces).
    fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        shapes.iter().for_each(|s| walk(&s.shape, &mut out));
        out
    }

    /// Donde se pinto el primer texto que contiene `parte`.
    fn posicion_de(shapes: &[egui::epaint::ClippedShape], parte: &str) -> egui::Pos2 {
        fn walk(shape: &egui::Shape, parte: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text().contains(parte) => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, parte)),
                _ => None,
            }
        }
        shapes.iter().find_map(|s| walk(&s.shape, parte)).unwrap_or_else(|| panic!("sin «{parte}»"))
    }

    /// Un fotograma del panel con estos eventos: lo pintado y el sitio pulsado (si lo hay).
    fn frame(
        ctx: &egui::Context,
        mv: &mut MvAssignRes,
        doc: &EditorDocument,
        selected: &[ElementId],
        events: Vec<egui::Event>,
    ) -> (egui::FullOutput, Option<(f64, f64)>) {
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 900.0));
        let input = egui::RawInput { screen_rect: Some(pantalla), events, ..Default::default() };
        let mut clicked = None;
        let full = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                clicked = mv_assign_panel(ui, mv, doc, selected);
            });
        });
        (full, clicked)
    }

    /// Pinta el panel DOS veces (la primera no conoce los tamaños) y devuelve el texto.
    fn painted(mv: &mut MvAssignRes, doc: &EditorDocument, selected: &[ElementId]) -> Vec<String> {
        let ctx = egui::Context::default();
        frame(&ctx, mv, doc, selected, vec![]);
        texts(&frame(&ctx, mv, doc, selected, vec![]).0.shapes)
    }

    /// Pulsa el texto que contiene `parte` (pulsar y soltar) y devuelve el sitio pulsado.
    fn pulsa(
        mv: &mut MvAssignRes,
        doc: &EditorDocument,
        selected: &[ElementId],
        parte: &str,
    ) -> Option<(f64, f64)> {
        let ctx = egui::Context::default();
        frame(&ctx, mv, doc, selected, vec![]);
        let full = frame(&ctx, mv, doc, selected, vec![]).0;
        let pos = posicion_de(&full.shapes, parte);
        let ev = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let events = vec![egui::Event::PointerMoved(pos), ev(true), ev(false)];
        let a = frame(&ctx, mv, doc, selected, events).1;
        let b = frame(&ctx, mv, doc, selected, vec![]).1;
        a.or(b)
    }

    /// 10.1 — GARANTIZA (spec «una sola acción»): el editor tiene EXACTAMENTE una acción de
    /// asignar, «Calcular montes y valles», con o sin selección (la selección acota lo que se
    /// recalcula, no es otra acción).
    #[test]
    fn una_sola_accion_de_asignar() {
        let doc = erased(miura());
        let ids: Vec<ElementId> = doc.elements().iter().map(|e| e.id).collect();
        for selected in [0, 1, 3] {
            let mut mv = MvAssignRes::default();
            let t = painted(&mut mv, &doc, &ids[..selected]);
            let acciones: Vec<&String> = t
                .iter()
                .filter(|x| x.starts_with("Calcular") || x.starts_with("Asignar"))
                .collect();
            assert_eq!(acciones, ["Calcular montes y valles"], "con {selected} seleccionados");
        }
    }

    /// Papel 2 × 2: dos CRESTAS por el centro y una BISAGRA de la esquina al centro, como los
    /// importa un PDF de Lang (estructurales, «sin asignar»). El centro tiene 5 pliegues: la
    /// bisagra TIENE que quedar sin plegar.
    fn papel_con_bisagra() -> (EditorDocument, ElementId) {
        use editor_core::document::{FoldState, StrokeInfo};
        use engine::assignment::role::CreaseRole;
        let mut doc = EditorDocument::new(2.0, 2).unwrap();
        let info = |role| StrokeInfo { role, fold: FoldState::Unassigned, computed: false };
        for (a, b) in [((1.0, 0.0), (1.0, 2.0)), ((0.0, 1.0), (2.0, 1.0))] {
            let id = doc.add_crease(a, b, SegmentAssignment::Valley).unwrap().unwrap();
            doc.set_stroke_info(id, info(CreaseRole::Ridge)).unwrap();
        }
        let h = doc.add_crease((0.0, 0.0), (1.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
        doc.set_stroke_info(h, info(CreaseRole::Hinge)).unwrap();
        (doc, h)
    }

    /// 11.8b — GARANTIZA que el panel dice la VERDAD sobre la selección. Sin roles, la selección
    /// acota el cálculo (solo se recalculan sus pliegues); con roles estructurales el cálculo es
    /// del patrón ENTERO (el protocolo ignora `free` por roles) y el panel no puede prometer lo
    /// contrario.
    #[test]
    fn con_roles_la_seleccion_no_acota_y_lo_dice() {
        let mut sin_roles = erased(miura());
        let ids: Vec<ElementId> = sin_roles.elements().iter().map(|e| e.id).collect();
        // Una referencia GRIS sin promover no entra al cálculo: no lo vuelve «por roles».
        let gris = sin_roles.add_reference((0.0, 0.1), (0.2, 0.1)).unwrap().unwrap();
        let info =
            editor_core::document::StrokeInfo { role: CreaseRole::Reference, ..Default::default() };
        sin_roles.set_reference_info(gris, info).unwrap();
        let t = painted(&mut MvAssignRes::default(), &sin_roles, &ids[..1]);
        assert!(t.iter().any(|x| x == SELECTION_LIMITS), "sin roles la seleccion acota: {t:?}");

        let (con_roles, bisagra) = papel_con_bisagra();
        let t = painted(&mut MvAssignRes::default(), &con_roles, &[bisagra]);
        assert!(!t.iter().any(|x| x == SELECTION_LIMITS), "con roles NO acota: {t:?}");
        assert!(t.iter().any(|x| x == SELECTION_IGNORED_BY_ROLES), "y lo dice: {t:?}");
        // Sin selección no se dice nada de la selección.
        let t = painted(&mut MvAssignRes::default(), &con_roles, &[]);
        assert!(!t.iter().any(|x| x == SELECTION_IGNORED_BY_ROLES || x == SELECTION_LIMITS));
    }

    /// 10.1 — GARANTIZA: con roles estructurales el cálculo va GUIADO POR ROLES (las fases del
    /// cálculo por roles, la bisagra puede quedar sin plegar) y se aplica como UNA entrada de
    /// deshacer; el aviso dice cuántos quedan sin plegar. Por el camino de siempre (todo
    /// libre) el vértice de 5 pliegues no tendría solución.
    #[test]
    fn el_calculo_va_guiado_por_roles() {
        use editor_core::document::FoldState;
        let (mut doc, bisagra) = papel_con_bisagra();
        let antes = doc.clone();
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes::default();
        mv.request(false);
        let mut steps = 0;
        advance(&mut mv, &mut doc, &[], &mut history, || {
            steps += 1;
            steps <= 1
        });
        let roles_phase = |p: PhaseTag| {
            matches!(p, PhaseTag::Tables | PhaseTag::Encode | PhaseTag::Sat | PhaseTag::Global)
        };
        assert!(
            matches!(mv.progress(), Some((Some(p), _)) if roles_phase(p)),
            "fase del cálculo por roles: {:?}",
            mv.progress()
        );
        assert!(run_all(&mut mv, &mut doc, &mut history), "{:?}", mv.message);
        assert_eq!(history.len(), 2, "UNA entrada nueva");
        assert_eq!(doc.element(bisagra).unwrap().info.fold, FoldState::Unfolded);
        let Some((_, MvMessage::Applied(text))) = &mv.message else {
            panic!("debía aplicar: {:?}", mv.message)
        };
        assert!(text.contains("1 pliegue queda sin plegar."), "{text}");
        assert_eq!(history.undo(), Some(&antes), "un Ctrl+Z: idéntico");
    }

    /// Tira 9 × 1 con valles REALES del archivo (`MvReal`) en x = 2, 3, 6, 7 y una BISAGRA en
    /// x = 5: con los valles fijados no hay orden de capas (`Unsatisfiable` por roles); con
    /// ellos libres, si (la tira de `figure-protocol`, 9.4).
    fn tira_con_bisagra(otros: engine::assignment::role::CreaseRole) -> EditorDocument {
        use editor_core::document::{FoldState, StrokeInfo};
        use engine::assignment::role::CreaseRole;
        let mut doc = EditorDocument::with_rect_paper(9.0, 1.0, 1).unwrap();
        for x in [2.0, 3.0, 5.0, 6.0, 7.0] {
            let id =
                doc.add_crease((x, 0.0), (x, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
            let info = if x == 5.0 {
                StrokeInfo { role: CreaseRole::Hinge, fold: FoldState::Unassigned, computed: false }
            } else {
                StrokeInfo { role: otros, ..StrokeInfo::default() }
            };
            doc.set_stroke_info(id, info).unwrap();
        }
        doc
    }

    /// 10.2 — GARANTIZA (spec «informe honesto y localizable»): sin solución, el informe dice
    /// QUÉ pasó con un título distinto por veredicto (el dibujo no pliega, las capas no se
    /// apilan, el tope se agotó), cada sitio lleva su POSICIÓN y su MOTIVO, al pulsarlo el
    /// lienzo se CENTRA en él, y nada de eso toca el documento ni la pila de deshacer. El tope
    /// del cálculo por roles no habla de «pares de capas» (no los conoce).
    #[test]
    fn informe_localiza_impares_y_clic_centra() {
        use figure_protocol::AssignStage;
        // NotFlat: el vértice de grado impar (las crestas y la bisagra del papel con bisagra,
        // dibujadas a mano: monte/valle del autor, sin roles estructurales).
        let mut doc = EditorDocument::new(2.0, 2).unwrap();
        for (a, b) in [((1.0, 0.0), (1.0, 2.0)), ((0.0, 1.0), (2.0, 1.0)), ((0.0, 0.0), (1.0, 1.0))]
        {
            doc.add_crease(a, b, SegmentAssignment::Valley).unwrap();
        }
        let antes = doc.clone();
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes { keep_current: Some(false), ..Default::default() };
        mv.request(false);
        assert!(!run_all(&mut mv, &mut doc, &mut history));
        let Some((_, MvMessage::Failed { kind, items, .. })) = mv.message.clone() else {
            panic!("{:?}", mv.message)
        };
        assert_eq!(kind, FailureKind::NotFlat);
        let item = items.iter().find(|i| i.focus_point().is_some()).expect("un sitio localizado");
        let p = item.focus_point().unwrap();
        assert!((p.0 - 1.0).abs() < 1e-9 && (p.1 - 1.0).abs() < 1e-9, "el centro: {p:?}");
        assert!(item.text.contains("impar"), "{}", item.text);
        let line = item_line(item);
        assert!(line.contains(&item.text), "el motivo: {line}");
        assert!(!line.contains(&format!("({:.2}, {:.2})", p.0, p.1)), "sin coordenadas: {line}");
        let t = painted(&mut mv, &doc, &[]);
        assert!(t.iter().any(|x| x == kind.title()), "{t:?}");
        assert!(t.iter().any(|x| x.contains(&line)), "{t:?}");
        let pulsado = pulsa(&mut mv, &doc, &[], &line).expect("el clic da el sitio");
        assert_eq!(pulsado, p);
        let v = center_view_on(None, doc.paper_extent(), pulsado);
        assert!((v.center.0 - p.0).abs() < 1e-12 && (v.center.1 - p.1).abs() < 1e-12, "{v:?}");
        let lejos = crate::editor_view::EditorView::reset(doc.paper_extent())
            .pan((-0.3, 0.2), doc.paper_extent());
        let v = center_view_on(Some(lejos), doc.paper_extent(), pulsado);
        assert!((v.center.0 - p.0).abs() < 1e-12 && (v.center.1 - p.1).abs() < 1e-12, "{v:?}");
        assert_eq!(v.half_extent, lejos.half_extent, "centrar no cambia el zoom");
        assert_eq!(doc, antes, "el informe no toca el documento");
        assert_eq!(history.len(), 1, "ni la pila de deshacer");

        // Unsatisfiable por roles: las caras en conflicto, localizadas.
        let mut doc = tira_con_bisagra(engine::assignment::role::CreaseRole::MvReal);
        let antes = doc.clone();
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes::default();
        mv.request(false);
        assert!(!run_all(&mut mv, &mut doc, &mut history));
        let Some((_, MvMessage::Failed { kind, items, summary, .. })) = mv.message.clone() else {
            panic!("{:?}", mv.message)
        };
        assert_eq!(kind, FailureKind::Unsatisfiable);
        assert!(!summary.contains("se conservan"), "por roles no hay «conservar»: {summary}");
        assert!(!items.is_empty() && items.iter().all(|i| i.focus_point().is_some()));
        assert_eq!((doc == antes, history.len()), (true, 1));

        // El tope: por roles, con su etapa y sin «pares de capas».
        let ctx = FailureContext { structural: true, ..FailureContext::default() };
        let tope =
            AssignVerdict::TooExpensive { size: 0, explored: 12, stage: Some(AssignStage::Local) };
        let MvMessage::Failed { kind, summary, items, .. } = failure_message(&tope, &ctx) else {
            panic!()
        };
        assert_eq!(kind, FailureKind::TooExpensive);
        assert!(!summary.contains("pares de capas") && items.is_empty(), "{summary}");
        let hoy = AssignVerdict::TooExpensive { size: 30, explored: 400, stage: None };
        let MvMessage::Failed { summary, .. } = failure_message(&hoy, &ctx) else { panic!() };
        assert!(summary.contains("30 pares de capas"), "{summary}");
        let globales =
            AssignVerdict::TooExpensive { size: 0, explored: 12, stage: Some(AssignStage::Global) };
        let MvMessage::Failed { summary: global, .. } = failure_message(&globales, &ctx) else {
            panic!()
        };
        assert_ne!(global, failure_message_summary(&tope, &ctx), "cada etapa lo dice");

        // Títulos distintos: no se confunde un veredicto con otro.
        let todos = [
            FailureKind::Drawing,
            FailureKind::NotFlat,
            FailureKind::LocallyUnsat,
            FailureKind::Unsatisfiable,
            FailureKind::TooExpensive,
            FailureKind::Failed,
        ];
        let titulos: std::collections::HashSet<_> = todos.iter().map(|k| k.title()).collect();
        assert_eq!(titulos.len(), todos.len());
    }

    /// 10.3 — GARANTIZA (spec «reintento explícito con asignación del archivo»): con montes y
    /// valles REALES del archivo (`MvReal`) fijados y sin solución, el cálculo NO se repite solo
    /// ignorándolos: el documento no cambia, el informe lo dice y aparece el botón «Recalcular
    /// ignorando la asignación del archivo», que parte de cero y aplica UNA entrada de deshacer.
    /// Sin `MvReal` fijados (libres, o todo recalculado) el botón no aparece; y el reintento
    /// automático «desde cero» de siempre solo existe sin `MvReal`.
    #[test]
    fn boton_recalcular_ignorando_solo_con_mvreal() {
        use engine::assignment::role::CreaseRole;
        let mut doc = tira_con_bisagra(CreaseRole::MvReal);
        let antes = doc.clone();
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes::default();
        mv.request(false);
        assert!(!run_all(&mut mv, &mut doc, &mut history), "no se reintenta solo");
        assert_eq!((doc == antes, history.len()), (true, 1));
        let Some((_, MvMessage::Failed { kind, summary, .. })) = mv.message.clone() else {
            panic!("{:?}", mv.message)
        };
        assert_eq!(kind, FailureKind::Unsatisfiable);
        assert!(summary.contains("del archivo"), "el informe lo dice: {summary}");
        let t = painted(&mut mv, &doc, &[]);
        assert!(t.iter().any(|x| x == IGNORE_FILE), "{t:?}");
        pulsa(&mut mv, &doc, &[], IGNORE_FILE);
        assert!(mv.busy(), "pulsar el botón pide el cálculo");
        assert!(run_all(&mut mv, &mut doc, &mut history), "{:?}", mv.message);
        assert_eq!(history.len(), 2, "UNA entrada");
        assert!(matches!(&mv.message, Some((_, MvMessage::Applied(_)))), "{:?}", mv.message);
        assert_eq!(history.undo(), Some(&antes), "un Ctrl+Z: idéntico");

        // Sin MvReal fijados: ni botón.
        let sin_boton = |mut doc: EditorDocument, keep: Option<bool>| {
            let mut history = History::new(doc.clone(), 50);
            let mut mv = MvAssignRes { keep_current: keep, ..Default::default() };
            mv.request(false);
            run_all(&mut mv, &mut doc, &mut history);
            assert!(matches!(&mv.message, Some((_, MvMessage::Failed { .. }))), "{:?}", mv.message);
            let t = painted(&mut mv, &doc, &[]);
            assert!(!t.iter().any(|x| x == IGNORE_FILE), "{t:?}");
        };
        // El vértice impar dibujado a mano con todo recalculado: nada fijado.
        let mut impar = EditorDocument::new(2.0, 2).unwrap();
        for (a, b) in [((1.0, 0.0), (1.0, 2.0)), ((0.0, 1.0), (2.0, 1.0)), ((0.0, 0.0), (1.0, 1.0))]
        {
            impar.add_crease(a, b, SegmentAssignment::Valley).unwrap();
        }
        sin_boton(impar.clone(), Some(false));
        // El mismo con trazos libres (`Free`): no hay asignación del archivo que ignorar.
        let ids: Vec<ElementId> = impar.elements().iter().map(|e| e.id).collect();
        for id in ids {
            let libre = editor_core::document::StrokeInfo {
                role: CreaseRole::Free,
                ..editor_core::document::StrokeInfo::default()
            };
            let _ = impar.set_stroke_info(id, libre);
        }
        sin_boton(impar, Some(true));

        // El reintento automático «desde cero»: solo sin MvReal.
        let mut mv = MvAssignRes { keep_current: Some(true), ..Default::default() };
        let con_mv = erased(miura());
        start(&mut mv, &con_mv, &[], Request::default());
        assert!(mv.running.as_ref().unwrap().fallback.is_none(), "con MvReal no hay reintento");
        let mut libre = erased(miura());
        let ids: Vec<ElementId> = libre.elements().iter().map(|e| e.id).collect();
        for id in ids {
            let info = editor_core::document::StrokeInfo {
                role: CreaseRole::Free,
                ..editor_core::document::StrokeInfo::default()
            };
            let _ = libre.set_stroke_info(id, info);
        }
        start(&mut mv, &libre, &[], Request::default());
        assert!(mv.running.as_ref().unwrap().fallback.is_some(), "sin MvReal, el de siempre");
    }

    /// Plisado `n × n` (cada arista de celda un trazo libre, `Free`) sin los tramos de
    /// `quitar` (el de `editor-core/tests/proposals_test.rs`).
    fn plisado(n: u32, quitar: &[Tramo]) -> EditorDocument {
        use editor_core::document::{FoldState, StrokeInfo};
        use engine::assignment::role::CreaseRole;
        let cerca =
            |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9;
        let mut doc = EditorDocument::new(f64::from(n), n).unwrap();
        let libre =
            StrokeInfo { role: CreaseRole::Free, fold: FoldState::Assigned, computed: false };
        for k in 1..n {
            let k = f64::from(k);
            for j in 0..n {
                let (j0, j1) = (f64::from(j), f64::from(j) + 1.0);
                for (a, b) in [((k, j0), (k, j1)), ((j0, k), (j1, k))] {
                    if quitar
                        .iter()
                        .any(|&(p, q)| (cerca(p, a) && cerca(q, b)) || (cerca(p, b) && cerca(q, a)))
                    {
                        continue;
                    }
                    let id = doc.add_crease(a, b, SegmentAssignment::Valley).unwrap().unwrap();
                    doc.set_stroke_info(id, libre).unwrap();
                }
            }
        }
        doc
    }

    /// 10.4 — GARANTIZA (spec «aceptar una a una con deshacer» y regla de oro): un cálculo sin
    /// solución busca PROPUESTAS (a rebanadas, como el cálculo) sin tocar el documento; el
    /// panel las enseña con su «Aceptar»; aceptar una es UNA entrada de deshacer (lo añadido,
    /// marcado «calculado»), la otra sigue visible y aceptable, y Ctrl+Z vuelve a lo previo.
    #[test]
    fn aceptar_propuesta_una_entrada_de_historia() {
        use editor_core::document::{FoldState, StrokeInfo};
        use engine::assignment::role::CreaseRole;
        let huecos = [((1.0, 1.0), (1.0, 2.0)), ((3.0, 3.0), (4.0, 3.0))];
        let mut doc = plisado(5, &huecos);
        let antes = doc.clone();
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes { keep_current: Some(false), ..Default::default() };
        mv.request(false);
        assert!(!run_all(&mut mv, &mut doc, &mut history));
        assert_eq!((doc == antes, history.len()), (true, 1), "buscar propuestas no toca nada");
        let t = painted(&mut mv, &doc, &[]);
        let propuestas: Vec<&String> =
            t.iter().filter(|x| x.starts_with("Añadir 1 tramo")).collect();
        assert_eq!(propuestas.len(), 2, "{t:?}");
        assert_eq!(t.iter().filter(|x| *x == ACCEPT).count(), 2, "{t:?}");
        assert_eq!(proposal_segments(&mv, &doc).len(), 2, "se dibujan en el lienzo");

        // Aceptar la primera: UNA entrada; la otra sigue ahí y se puede aceptar.
        pulsa(&mut mv, &doc, &[], ACCEPT);
        assert!(run_all(&mut mv, &mut doc, &mut history), "{:?}", mv.message);
        assert_eq!(history.len(), 2, "UNA entrada por propuesta");
        let nuevos: Vec<_> = doc.elements().iter().filter(|e| e.info.computed).collect();
        assert_eq!(nuevos.len(), 1);
        assert_eq!(
            nuevos[0].info,
            StrokeInfo {
                role: CreaseRole::Completion,
                fold: FoldState::Unassigned,
                computed: true
            }
        );
        let t = painted(&mut mv, &doc, &[]);
        assert_eq!(t.iter().filter(|x| *x == ACCEPT).count(), 1, "la otra sigue: {t:?}");
        let una = doc.clone();
        pulsa(&mut mv, &doc, &[], ACCEPT);
        assert!(run_all(&mut mv, &mut doc, &mut history), "{:?}", mv.message);
        // Al aceptar la ULTIMA se calculan los montes y valles solos: otra entrada (10.8a).
        assert_eq!(history.len(), 4, "la ultima propuesta + el calculo automatico");
        assert!(!painted(&mut mv, &doc, &[]).iter().any(|x| x == ACCEPT));
        history.undo().expect("deshace el calculo automatico");
        assert_eq!(history.undo(), Some(&una), "otro Ctrl+Z deshace UNA propuesta");
        assert_eq!(history.undo(), Some(&antes));

        // Otra edición deja el conjunto obsoleto: se descarta y no se aplica nada.
        let mut doc = antes.clone();
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes { keep_current: Some(false), ..Default::default() };
        mv.request(false);
        run_all(&mut mv, &mut doc, &mut history);
        doc.add_crease((0.0, 0.5), (0.5, 0.5), SegmentAssignment::Valley).unwrap();
        let editado = doc.clone();
        assert!(!painted(&mut mv, &doc, &[]).iter().any(|x| x == ACCEPT), "obsoletas: fuera");
        mv.accept = Some(0);
        assert!(!run_all(&mut mv, &mut doc, &mut history));
        assert_eq!((doc == editado, history.len()), (true, 1));
    }

    /// 10.4/10.6 — GARANTIZA: la búsqueda de propuestas va a REBANADAS como el cálculo: entre
    /// fotogramas queda pendiente (el sistema sigue teniendo trabajo) y el sistema real la lleva
    /// hasta el final sin tocar el documento.
    #[test]
    fn las_propuestas_se_buscan_a_rebanadas() {
        use bevy::ecs::system::RunSystemOnce;
        let doc = plisado(5, &[((1.0, 1.0), (1.0, 2.0))]);
        let mut mv = MvAssignRes { keep_current: Some(false), ..Default::default() };
        mv.request(false);
        let (mut work, mut history) = (doc.clone(), History::new(doc.clone(), 50));
        let mut llamadas = 0;
        while mv.calculating() {
            let mut n = 0;
            advance(&mut mv, &mut work, &[], &mut history, || {
                n += 1;
                n <= 1
            });
            llamadas += 1;
            assert!(llamadas < 100_000);
        }
        assert!(mv.proposing.is_some(), "la búsqueda sigue en el siguiente fotograma");
        assert!(mv.busy(), "el sistema la sigue avanzando");
        let mut world = World::new();
        world.insert_resource(EditorDocumentRes(work));
        world.insert_resource(EditorHistoryRes(history));
        world.insert_resource(EditorSelectionRes::default());
        world.insert_resource(EditorFeedbackRes::default());
        world.insert_resource(EditorModeRes(true));
        world.insert_resource(mv);
        for _ in 0..10_000 {
            world.run_system_once(drive_mv_assign).unwrap();
            if !world.resource::<MvAssignRes>().busy() {
                break;
            }
        }
        let mv = world.resource::<MvAssignRes>();
        assert!(!mv.busy());
        assert_eq!(world.resource::<EditorDocumentRes>().0, doc, "no toca el documento");
        let vivas = mv.live_proposals(&doc).map(|p| p.set.proposals().len());
        assert_eq!(vivas, Some(1), "la completación del hueco");
    }

    /// 10.5 / 11.5 — GARANTIZA (specs «rol por trazo» y «paridad de contornos»): el ROL de cada
    /// trazo se VE en el editor (resumen del patrón, el de la selección y, a petición, en el
    /// lienzo con un color por rol), y «Invertir todo» es el ESPEJO: cambia M↔V de TODO lo
    /// plegado a la vez (contornos y crestas) como UNA entrada de deshacer. Se ofrece si hay algún
    /// monte o valle plegado, con roles o sin ellos; sin ninguno, no.
    #[test]
    fn ver_roles_e_invertir_todo() {
        use editor_core::document::{ElementKind, FoldState, StrokeInfo};
        use engine::assignment::role::CreaseRole;
        let mut doc = EditorDocument::new(2.0, 2).unwrap();
        let info = |role| StrokeInfo { role, fold: FoldState::Unassigned, computed: false };
        let vertical =
            doc.add_crease((1.0, 0.0), (1.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        doc.set_stroke_info(vertical, info(CreaseRole::Contour { parity: 0 })).unwrap();
        let horizontal =
            doc.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
        doc.set_stroke_info(horizontal, info(CreaseRole::Contour { parity: 1 })).unwrap();
        let cresta =
            doc.add_crease((0.0, 0.0), (1.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
        doc.set_stroke_info(cresta, info(CreaseRole::Ridge)).unwrap();
        let gris = doc.add_reference((1.0, 1.0), (2.0, 2.0)).unwrap().unwrap();
        doc.set_reference_info(gris, info(CreaseRole::Reference)).unwrap();
        let antes = doc.clone();

        // El rol se ve: resumen, selección y lienzo.
        let mut mv = MvAssignRes::default();
        let t = painted(&mut mv, &doc, &[vertical]);
        assert!(
            t.iter().any(|x| x == "Roles: 2 contornos · 1 cresta · 1 referencia gris"),
            "{t:?}"
        );
        assert!(t.iter().any(|x| x == "Selección: contorno (paridad 0), sin asignar"), "{t:?}");
        let t = painted(&mut mv, &doc, &[vertical, cresta]);
        assert!(t.iter().any(|x| x == "Selección: roles distintos"), "{t:?}");
        assert!(t.iter().any(|x| x == SHOW_ROLES), "{t:?}");
        assert!(role_overlay(&mv, &doc).is_empty(), "apagado no se pinta");
        pulsa(&mut mv, &doc, &[], SHOW_ROLES);
        assert!(mv.show_roles);
        let overlay = role_overlay(&mv, &doc);
        assert_eq!(overlay.len(), 4, "los cuatro trazos con rol: {overlay:?}");
        let colores: std::collections::HashSet<_> =
            overlay.iter().map(|(_, c)| format!("{c:?}")).collect();
        assert_eq!(colores.len(), 4, "un color por rol (y por paridad)");
        let estructurales = [
            CreaseRole::Contour { parity: 0 },
            CreaseRole::Contour { parity: 1 },
            CreaseRole::Ridge,
            CreaseRole::Hinge,
            CreaseRole::Reference,
            CreaseRole::Completion,
            CreaseRole::Free,
        ];
        let distintos: std::collections::HashSet<_> =
            estructurales.iter().map(|r| format!("{:?}", role_color(*r))).collect();
        assert_eq!(distintos.len(), estructurales.len());
        assert_eq!(role_color(CreaseRole::MvReal), None, "el M/V del archivo se ve como siempre");
        assert_eq!(role_color(CreaseRole::Border), None);

        // Invertir todo: el espejo, los dos contornos y la cresta a la vez, UNA entrada.
        let mut history = History::new(doc.clone(), 50);
        assert!(painted(&mut mv, &doc, &[]).iter().any(|x| x == INVERT_ALL));
        pulsa(&mut mv, &doc, &[], INVERT_ALL);
        assert!(run_all(&mut mv, &mut doc, &mut history));
        assert_eq!(history.len(), 2, "UNA entrada");
        let asignacion = |doc: &EditorDocument, id| match doc.element(id).unwrap().kind {
            ElementKind::Crease { assignment, .. } => assignment,
            _ => panic!(),
        };
        assert_eq!(asignacion(&doc, vertical), SegmentAssignment::Valley);
        assert_eq!(asignacion(&doc, horizontal), SegmentAssignment::Mountain);
        assert_eq!(asignacion(&doc, cresta), SegmentAssignment::Mountain, "también la cresta");
        assert!(
            matches!(&mv.message, Some((_, MvMessage::Info(t))) if t.contains("3 pliegues")),
            "{:?}",
            mv.message
        );
        assert_eq!(history.undo(), Some(&antes), "un Ctrl+Z: idéntico");

        // Sin roles pero con M/V (un Miura de M/V reales): el espejo se ofrece igual.
        let mut mv = MvAssignRes::default();
        let t = painted(&mut mv, &erased(miura()), &[]);
        assert!(t.iter().any(|x| x == INVERT_ALL), "{t:?}");
        assert!(!t.iter().any(|x| x.starts_with("Roles:")), "sin roles que contar: {t:?}");
        // Con roles sin contornos (crestas y bisagra plegada): también hay qué invertir.
        let (bisagras, _) = papel_con_bisagra();
        let t = painted(&mut mv, &bisagras, &[]);
        assert!(t.iter().any(|x| x == "Roles: 2 crestas · 1 bisagra"), "{t:?}");
        assert!(t.iter().any(|x| x == INVERT_ALL), "{t:?}");
        // Sin ningún monte ni valle plegado (una bisagra «sin plegar» y un corte): ni el botón.
        let mut nada = EditorDocument::new(2.0, 2).unwrap();
        let h =
            nada.add_crease((0.0, 0.0), (1.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
        nada.set_stroke_info(
            h,
            StrokeInfo { role: CreaseRole::Hinge, fold: FoldState::Unfolded, computed: true },
        )
        .unwrap();
        nada.add_crease((0.0, 2.0), (2.0, 0.0), SegmentAssignment::Cut).unwrap().unwrap();
        let t = painted(&mut mv, &nada, &[]);
        assert!(t.iter().any(|x| x == "Roles: 1 bisagra"), "los roles se ven: {t:?}");
        assert!(!t.iter().any(|x| x == INVERT_ALL), "nada que invertir: {t:?}");
    }

    /// 10.6b — GARANTIZA (decisión del usuario 2026-12-07): el tope en unidades no acota el
    /// tiempo (Hu Tao libre tarda segundos), así que mientras calcula el panel muestra el
    /// PROGRESO (fase, unidades de trabajo gastadas y el límite de búsqueda) y un «Cancelar» que
    /// detiene el cálculo SIN tocar el documento; si acaba en `TooExpensive` ofrece «Insistir»,
    /// que repite con el límite grande (4000), y con ese ya no se ofrece otra vez.
    #[test]
    fn calcular_muestra_progreso_y_se_puede_cancelar() {
        let mut doc = erased(generators::waterbomb(3, 1.0).unwrap());
        let antes = doc.clone();
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes { keep_current: Some(false), ..Default::default() };
        mv.request(false);
        let mut n = 0;
        advance(&mut mv, &mut doc, &[], &mut history, || {
            n += 1;
            n <= 2
        });
        assert!(mv.calculating(), "a medias");
        let texto = mv.progress_text().expect("progreso");
        assert!(texto.starts_with("Calculando: "), "{texto}");
        assert!(texto.contains(" unidades de trabajo"), "{texto}");
        assert!(texto.contains("límite de búsqueda: 400)"), "{texto}");
        let t = painted(&mut mv, &doc, &[]);
        assert!(t.contains(&texto), "{t:?}");
        pulsa(&mut mv, &doc, &[], CANCEL);
        assert!(!mv.busy(), "Cancelar lo detiene");
        assert!(!run_all(&mut mv, &mut doc, &mut history));
        assert_eq!((doc == antes, history.len()), (true, 1), "sin tocar el documento");

        // Acabó en el tope: «Insistir» repite con 4000.
        let tope = AssignVerdict::TooExpensive { size: 30, explored: 400, stage: None };
        mv.message =
            Some((doc.validation_hash(), failure_message(&tope, &FailureContext::default())));
        let t = painted(&mut mv, &doc, &[]);
        assert!(t.iter().any(|x| x == INSIST), "{t:?}");
        assert!(!t.iter().any(|x| x.contains("Buscar más a fondo")), "{t:?}");
        pulsa(&mut mv, &doc, &[], INSIST);
        assert!(mv.calculating(), "insistir pide el cálculo");
        let mut n = 0;
        advance(&mut mv, &mut doc, &[], &mut history, || {
            n += 1;
            n <= 1
        });
        let texto = mv.progress_text().expect("progreso");
        assert!(texto.contains("límite de búsqueda: 4000)"), "{texto}");
        mv.cancel();
        assert_eq!(doc, antes);
        // Con el límite grande ya no se ofrece insistir otra vez; por etapas que no dependen del
        // límite (las vueltas), tampoco.
        let hondo = FailureContext { deep: true, ..FailureContext::default() };
        assert!(matches!(failure_message(&tope, &hondo), MvMessage::Failed { deeper: false, .. }));
        let vueltas = AssignVerdict::TooExpensive {
            size: 0,
            explored: 3,
            stage: Some(figure_protocol::AssignStage::Rounds),
        };
        assert!(matches!(
            failure_message(&vueltas, &FailureContext::default()),
            MvMessage::Failed { deeper: false, .. }
        ));
        let MvMessage::Failed { summary, deeper: true, .. } =
            failure_message(&tope, &FailureContext::default())
        else {
            panic!()
        };
        assert!(summary.contains("Puedes insistir"), "{summary}");
    }

    /// 10.1 — GARANTIZA (spec «referencia sin aceptar»): una referencia gris cuya promoción
    /// NO se ha aceptado no participa (ni se pliega ni cambia) y el informe la menciona como
    /// propuesta pendiente, tanto si hay asignación como si no.
    #[test]
    fn la_referencia_sin_aceptar_no_participa_y_se_menciona() {
        use editor_core::document::{FoldState, StrokeInfo};
        use engine::assignment::role::CreaseRole;
        let gris_en = |doc: &mut EditorDocument, a, b| {
            let id = doc.add_reference(a, b).unwrap().unwrap();
            let info = StrokeInfo {
                role: CreaseRole::Reference,
                fold: FoldState::Unassigned,
                computed: false,
            };
            doc.set_reference_info(id, info).unwrap();
            id
        };
        let (mut doc, _) = papel_con_bisagra();
        let gris = gris_en(&mut doc, (1.0, 1.0), (2.0, 0.0));
        let antes = *doc.element(gris).unwrap();
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes::default();
        mv.request(false);
        assert!(run_all(&mut mv, &mut doc, &mut history), "{:?}", mv.message);
        assert_eq!(*doc.element(gris).unwrap(), antes, "la gris no se toca");
        let Some((_, MvMessage::Applied(text))) = &mv.message else { panic!("{:?}", mv.message) };
        assert!(text.contains(PENDING_ONE), "{text}");

        let mut doc = tira_con_bisagra(CreaseRole::MvReal);
        gris_en(&mut doc, (0.5, 0.0), (0.5, 1.0));
        gris_en(&mut doc, (8.5, 0.0), (8.5, 1.0));
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes::default();
        mv.request(false);
        assert!(!run_all(&mut mv, &mut doc, &mut history));
        let Some((_, MvMessage::Failed { summary, .. })) = &mv.message else {
            panic!("{:?}", mv.message)
        };
        assert!(summary.contains("2 referencias grises sin pasar a pliegue"), "{summary}");
        // Sin grises pendientes, nada que decir.
        let (mut doc, _) = papel_con_bisagra();
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes::default();
        mv.request(false);
        run_all(&mut mv, &mut doc, &mut history);
        let Some((_, MvMessage::Applied(text))) = &mv.message else { panic!() };
        assert!(!text.contains("sin pasar a pliegue"), "{text}");
    }

    /// 10.8a — GARANTIZA (prueba manual web, 2026-12-08): al aceptar la ULTIMA propuesta pendiente
    /// el calculo de montes y valles arranca SOLO (el mismo camino que el boton: a rebanadas,
    /// cancelable, con «Conservar la asignacion actual»); mientras queden propuestas NO, y el aviso
    /// dice que se calculara al aceptar la ultima o con el boton. El calculo es OTRA entrada de
    /// deshacer: Ctrl+Z lo quita y deja el documento tal y como estaba tras aceptar, sin estado a
    /// medias; otro Ctrl+Z deshace la propuesta.
    #[test]
    fn al_aceptar_la_ultima_propuesta_se_calculan_los_montes_y_valles_solos() {
        let huecos = [((1.0, 1.0), (1.0, 2.0)), ((3.0, 3.0), (4.0, 3.0))];
        let mut doc = plisado(5, &huecos);
        let antes = doc.clone();
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes { keep_current: Some(false), ..Default::default() };
        mv.request(false);
        run_all(&mut mv, &mut doc, &mut history);

        // La primera: quedan propuestas, no se calcula nada.
        mv.accept(0);
        assert!(run_all(&mut mv, &mut doc, &mut history));
        assert_eq!(history.len(), 2, "queda una propuesta: no se calcula");
        let Some((_, MvMessage::Info(texto))) = &mv.message else { panic!("{:?}", mv.message) };
        assert!(texto.contains("Quedan 1 propuesta"), "{texto}");
        assert!(texto.contains("al aceptar la última"), "{texto}");
        assert!(texto.contains(CALCULATE), "{texto}");
        let tras_una = doc.clone();

        // La ultima: el calculo queda PEDIDO en el mismo paso y avanza por rebanadas.
        mv.accept(0);
        advance(&mut mv, &mut doc, &[], &mut history, || false);
        assert!(mv.calculating(), "se calcula solo al aceptar la última");
        let tras_dos = doc.clone();
        assert_eq!(history.len(), 3);
        assert!(run_all(&mut mv, &mut doc, &mut history));
        assert_eq!(history.len(), 4, "el calculo es otra entrada de deshacer");
        let Some((_, MvMessage::Applied(texto))) = &mv.message else { panic!("{:?}", mv.message) };
        assert!(texto.starts_with("Asignados "), "{texto}");
        assert_ne!(doc, tras_dos, "ya hay montes y valles asignados");

        // Ctrl+Z: sin estado a medias.
        assert_eq!(history.undo(), Some(&tras_dos), "quita SOLO el calculo");
        assert_eq!(history.undo(), Some(&tras_una));
        assert_eq!(history.undo(), Some(&antes));
    }

    /// 10.8a — GARANTIZA: una propuesta que NO se acepta (patron cambiado) no dispara el calculo.
    #[test]
    fn una_propuesta_rechazada_no_dispara_el_calculo() {
        let mut doc = plisado(5, &[((1.0, 1.0), (1.0, 2.0))]);
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes { keep_current: Some(false), ..Default::default() };
        mv.request(false);
        run_all(&mut mv, &mut doc, &mut history);
        doc.add_crease((0.0, 0.5), (0.5, 0.5), SegmentAssignment::Valley).unwrap();
        mv.accept(0);
        advance(&mut mv, &mut doc, &[], &mut history, || false);
        assert!(!mv.calculating(), "una propuesta obsoleta no calcula");
    }

    /// 10.8b — GARANTIZA: el aviso de «sin montes y valles» se decide con la deteccion del panel
    /// 2D (la misma), tambien fuera del editor, y un patron con M/V no lo dispara.
    #[test]
    fn el_aviso_de_sin_montes_y_valles_sale_de_la_deteccion_del_panel_2d() {
        // Una rejilla 10x10 toda de valles: 81 vertices de grado 4 y ninguno cumple Maekawa.
        let sin = plisado(10, &[]);
        let mut mv = MvAssignRes::default();
        assert_eq!(mv.looks_unassigned(sin.validation_hash()), None, "aun no se sabe");
        assert!(mv.doc_looks_unassigned(&sin));
        assert_eq!(mv.looks_unassigned(sin.validation_hash()), Some(true));
        let con = generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap();
        assert!(!MvAssignRes::default().doc_looks_unassigned(&con));
    }

    /// 10.8c — GARANTIZA (prueba manual web): ningun texto del panel lleva un hueco de espacios
    /// (un salto de linea mal cortado dentro de la frase).
    #[test]
    fn los_textos_del_panel_no_llevan_huecos_de_espacios() {
        let hueco = |t: &str| assert!(!t.contains("  "), "hueco de espacios en «{t}»");
        for n in [1, 2, 7] {
            hueco(&pending_note(n).unwrap());
        }
        hueco(PENDING_ONE);
        let a = AssignedMv {
            assignment: vec![],
            free: 2,
            pinned: 1,
            mountains: 1,
            valleys: 1,
            distinct: 1,
            exact: true,
            structural: None,
        };
        let applied = AppliedAssignment { changed: 1, split: 2, locked: 3 };
        hueco(&applied_text(&a, &applied, Some(&pending_note(2).unwrap())));
        for v in [
            AssignVerdict::NothingFree,
            AssignVerdict::TooExpensive { size: 3, explored: 4, stage: None },
        ] {
            let ctx = FailureContext { keep: true, ..FailureContext::default() };
            match failure_message(&v, &ctx) {
                MvMessage::Failed { summary: t, .. } | MvMessage::Info(t) => hueco(&t),
                other => panic!("{other:?}"),
            }
        }
        for e in [AcceptError::Stale, AcceptError::NoSuchProposal, AcceptError::LayerLocked] {
            hueco(&accept_error_text(&e));
        }
        for n in [0, 1, 3] {
            hueco(&accepted_text(&Accepted::Snap { moved: 2 }, n));
        }
    }

    /// 10.8d — GARANTIZA (prueba manual web): al pasar una referencia gris a pliegue el resumen de
    /// roles deja de contarla como «referencia gris» (ya es un pliegue del dibujo); la cuenta
    /// refleja el documento de AHORA, no el de antes de aceptar.
    #[test]
    fn una_gris_promovida_deja_de_contarse_como_referencia_gris() {
        use editor_core::document::{FoldState, StrokeInfo};
        let (mut doc, _) = papel_con_bisagra();
        let gris = doc.add_reference((1.0, 1.0), (2.0, 2.0)).unwrap().unwrap();
        let info = StrokeInfo {
            role: CreaseRole::Reference,
            fold: FoldState::Unassigned,
            computed: false,
        };
        doc.set_reference_info(gris, info).unwrap();
        let roles = |doc: &EditorDocument| {
            painted(&mut MvAssignRes::default(), doc, &[])
                .into_iter()
                .find(|x| x.starts_with("Roles:"))
                .expect("hay roles que contar")
        };
        assert_eq!(roles(&doc), "Roles: 2 crestas · 1 bisagra · 1 referencia gris");
        editor_core::proposals::promote_reference(&mut doc, gris).unwrap();
        let tras = roles(&doc);
        assert!(
            !tras.contains("referencia gris") && !tras.contains("referencias grises"),
            "{tras}"
        );
        assert_eq!(tras, "Roles: 2 crestas · 1 bisagra · 1 línea gris pasada a pliegue");
    }

    /// #10 — GARANTIZA: ninguna salida de `failure_message` empieza una frase en minúscula tras un
    /// punto (el «. el patrón…» de pegar el motivo a un encabezado), y el aviso del dibujo ya no
    /// manda «corregir primero» a quien puede aceptar una propuesta.
    #[test]
    fn failure_message_has_no_lowercase_after_a_period() {
        use figure_protocol::{Culprit, CulpritCause, CulpritGeom};
        let culprit = Culprit {
            cause: CulpritCause::Kawasaki,
            text: "los ángulos no cierran".to_string(),
            geom: CulpritGeom::Point([1.0, 1.0]),
        };
        let verdicts = [
            AssignVerdict::NotFlat { culprits: vec![culprit.clone()] },
            AssignVerdict::NotFlat { culprits: vec![] },
            AssignVerdict::LocallyUnsat { culprits: vec![culprit.clone()] },
            AssignVerdict::Unsatisfiable { culprits: vec![culprit] },
            AssignVerdict::TooExpensive { size: 3, explored: 4, stage: None },
            AssignVerdict::TooExpensive { size: 3, explored: 4, stage: Some(AssignStage::Global) },
            AssignVerdict::Failed { message: "x".to_string() },
        ];
        for v in &verdicts {
            for bits in 0..16u8 {
                let ctx = FailureContext {
                    keep: bits & 1 != 0,
                    selected: bits & 2 != 0,
                    structural: bits & 4 != 0,
                    ignore_file: bits & 8 != 0,
                    deep: false,
                };
                let MvMessage::Failed { summary, items, .. } = failure_message(v, &ctx) else {
                    panic!("{v:?}")
                };
                for item in &items {
                    assert!(!item.text.contains("Kawasaki"), "jerga en «{}»", item.text);
                }
                let chars: Vec<char> = summary.chars().collect();
                for w in chars.windows(3) {
                    assert!(
                        !(w[0] == '.' && w[1] == ' ' && w[2].is_lowercase()),
                        "minúscula tras un punto en «{summary}»"
                    );
                }
            }
        }
        let ctx = FailureContext::default();
        let texto = failure_message_summary(&verdicts[0], &ctx);
        assert!(texto.contains("corrige el dibujo o acepta una propuesta"), "{texto}");
        assert!(!texto.contains("hay que corregir el dibujo primero"), "{texto}");
    }

    /// #10 — GARANTIZA: la línea de un sitio ya no lleva las coordenadas crudas (van al tooltip).
    #[test]
    fn item_line_has_no_raw_coordinates() {
        let item = FailureItem {
            text: "Este vértice tiene un número impar de pliegues.".to_string(),
            detail: "detalle".to_string(),
            geom: figure_protocol::CulpritGeom::Point([1.0, 1.25]),
        };
        let line = item_line(&item);
        assert_eq!(line, item.text);
        assert!(!line.contains("1.00") && !line.contains('('), "{line}");
    }

    fn failure_message_summary(v: &AssignVerdict, ctx: &FailureContext) -> String {
        match failure_message(v, ctx) {
            MvMessage::Failed { summary, .. } => summary,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn si_el_patron_cambia_durante_el_calculo_el_resultado_se_descarta() {
        let mut doc = erased(miura());
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes { keep_current: Some(false), ..Default::default() };
        mv.request(false);
        let mut steps = 0;
        advance(&mut mv, &mut doc, &[], &mut history, || {
            steps += 1;
            steps <= 1
        });
        doc.add_crease((0.0, 0.0), (0.01, 0.01), SegmentAssignment::Valley).unwrap();
        let before = doc.clone();
        assert!(!run_all(&mut mv, &mut doc, &mut history));
        assert_eq!(doc, before);
        assert!(
            matches!(&mv.message, Some((_, MvMessage::Info(t))) if t.contains("cambió")),
            "{:?}",
            mv.message
        );
    }
}
