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
use editor_core::document::{EditorDocument, ElementId};
use engine::cp::CreasePattern;
use figure_protocol::{
    AssignReport, AssignRequest, AssignRun, AssignStep, AssignVerdict, AssignedMv, FigureVerdict,
    PhaseTag,
};

use crate::editor::BuildFeedback;
use crate::editor_ui::{
    EditorDocumentRes, EditorFeedbackRes, EditorHistoryRes, EditorModeRes, EditorSelectionRes,
};
use crate::final_figure::{failure_of_crash, failure_of_planar, failure_of_verdict, FailureItem};
use crate::final_figure_ui::{paint_marks, phase_label, Tone};
use crate::history::History;
use engine::flat_fold::local_flat_foldability_check;

/// Tiempo de calculo por fotograma (ms). Una unidad del motor cuesta de microsegundos a ~10 ms
/// (un barrido del solapamiento del patron mayor medido), asi que la ventana sigue fluida.
pub const FRAME_BUDGET_MS: f64 = 12.0;

/// Tope de propagaciones de «Buscar mas a fondo» (el de por defecto es 400).
pub const DEEP_WORK_CAP: u64 = 4_000;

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
    /// No hay asignacion: por que y los sitios culpables.
    Failed { summary: String, items: Vec<FailureItem>, deeper: bool },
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
}

/// Recurso de SESION del calculo de montes y valles.
#[derive(Resource, Default)]
pub struct MvAssignRes {
    /// Eleccion del usuario («conservar» / «ignorar»); `None` = automatica.
    pub keep_current: Option<bool>,
    /// Peticion pendiente del panel (`Some(tope)`; el tope `None` = el de por defecto).
    requested: Option<Option<u64>>,
    running: Option<Running>,
    next_job: u64,
    /// El ultimo resultado y la huella del documento a la que se refiere.
    pub message: Option<(u64, MvMessage)>,
    /// `(huella, la asignacion no parece monte/valle)`: el aviso del panel, por patron.
    hint: Option<(u64, bool)>,
}

impl MvAssignRes {
    /// El panel pide calcular (con el tope de por defecto o, con «Buscar mas a fondo», el grande).
    pub fn request(&mut self, deep: bool) {
        self.requested = Some(deep.then_some(DEEP_WORK_CAP));
    }

    /// ¿Hay un calculo en marcha (o pedido)?
    pub fn busy(&self) -> bool {
        self.running.is_some() || self.requested.is_some()
    }

    /// Fase y unidades del calculo en marcha.
    pub fn progress(&self) -> Option<(Option<PhaseTag>, u64)> {
        self.running.as_ref().map(|r| (r.phase, r.units))
    }

    /// «Cancelar»: corta el calculo y no aplica nada.
    pub fn cancel(&mut self) {
        self.requested = None;
        self.running = None;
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

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

/// El aviso de un calculo sin asignacion.
pub fn failure_message(verdict: &AssignVerdict, keep: bool, selected: bool) -> MvMessage {
    let located = |figure: FigureVerdict, lead: &str, hint: &str| {
        let f = failure_of_verdict(&figure).unwrap_or_else(|| failure_of_crash(""));
        MvMessage::Failed {
            summary: format!("{NO_SE_PUEDE} {lead}{}{hint}", lower_first(&f.summary)),
            items: f.items,
            deeper: false,
        }
    };
    match verdict {
        AssignVerdict::NotFlat { culprits } => located(
            FigureVerdict::NotFlat { culprits: culprits.clone() },
            "ninguna asignación lo pliega plano, hay que corregir el dibujo primero. ",
            "",
        ),
        // El calculo por roles aun no se pide desde la interfaz (lote 10): mientras tanto, el
        // mismo aviso que los vertices que no pliegan.
        AssignVerdict::LocallyUnsat { culprits } => located(
            FigureVerdict::NotFlat { culprits: culprits.clone() },
            "los vértices no admiten una elección que pliegue a la vez. ",
            "",
        ),
        AssignVerdict::Unsatisfiable { culprits } => {
            let hint = if selected {
                " Prueba a seleccionar más trazos, o ninguno para calcularlo entero."
            } else if keep {
                " Prueba a ignorar la asignación actual."
            } else {
                ""
            };
            located(
                FigureVerdict::Unsatisfiable {
                    culprits: culprits.clone(),
                    constraint: String::new(),
                },
                "los pliegues que se conservan no admiten ninguna asignación del resto. ",
                hint,
            )
        }
        AssignVerdict::TooExpensive { size, explored, .. } => MvMessage::Failed {
            summary: format!(
                "{NO_SE_PUEDE} el patrón es demasiado grande para el límite del cálculo (se \
                 probaron {explored} combinaciones en una zona de {size} pares de capas sin \
                 terminar). No es un error de tu dibujo. Puedes buscar más a fondo (tardará más) \
                 o seleccionar una parte del patrón."
            ),
            items: Vec::new(),
            deeper: *explored < DEEP_WORK_CAP,
        },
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
        AssignVerdict::Failed { message } => MvMessage::Failed {
            summary: format!(
                "{NO_SE_PUEDE} el cálculo falló ({message}). No es un error de tu dibujo."
            ),
            items: Vec::new(),
            deeper: false,
        },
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
    if let Some(cap) = mv.requested.take() {
        start(mv, doc, selected, cap);
    }
    loop {
        let Some(running) = mv.running.as_mut() else { return false };
        if !more() {
            return false;
        }
        match running.run.step(1) {
            AssignStep::Running { phase, units } => {
                running.phase = Some(phase);
                running.units = units;
            }
            AssignStep::Done(report) => {
                let Some(running) = mv.running.take() else { return false };
                return finish(mv, doc, history, running, *report);
            }
        }
    }
}

/// Prepara el calculo de lo pedido (o deja el aviso si el dibujo ni siquiera es un patron).
fn start(mv: &mut MvAssignRes, doc: &EditorDocument, selected: &[ElementId], cap: Option<u64>) {
    mv.running = None;
    let hash = doc.validation_hash();
    // El plan lo decide el DOCUMENTO (roles de cada trazo): con roles estructurales el calculo
    // va guiado por roles; sin ellos, el de siempre (`free`).
    let plan = match assign_plan(doc, Recalc::Normal) {
        Ok(plan) => plan,
        Err(err) => {
            let f = failure_of_planar(&err);
            mv.message = Some((
                hash,
                MvMessage::Failed {
                    summary: format!("{NO_SE_PUEDE} {}", lower_first(&f.summary)),
                    items: f.items,
                    deeper: false,
                },
            ));
            return;
        }
    };
    let cp = plan.cp;
    let keep = mv.keep_current.unwrap_or_else(|| !looks_unassigned(&cp));
    mv.next_job += 1;
    let mut req = AssignRequest::new(mv.next_job, cp.clone(), free_mask(doc, &cp, selected, keep));
    req.work_cap = cap;
    req.roles = Some(plan.roles);
    req.promote_references = plan.promote_references;
    // Conservando sin seleccion: si no hay solucion, se repite desde cero.
    let fallback = (keep && selected.is_empty())
        .then(|| AssignRequest { free: free_mask(doc, &cp, &[], false), ..req.clone() });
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
            let text = applied_text(&a, &applied, running.note.as_deref());
            mv.message = Some((doc.validation_hash(), MvMessage::Applied(text)));
            changed
        }
        AssignVerdict::Unsatisfiable { .. } if running.fallback.is_some() => {
            let Running { fallback, hash, cp, keep, selected, .. } = running;
            let Some(req) = fallback else { return false };
            mv.running = Some(Running {
                run: AssignRun::new(req),
                hash,
                cp,
                fallback: None,
                note: Some(
                    "La asignación actual no era compatible: se ha calculado desde cero."
                        .to_string(),
                ),
                phase: None,
                units: 0,
                keep,
                selected,
            });
            false
        }
        verdict => {
            mv.message =
                Some((running.hash, failure_message(&verdict, running.keep, running.selected)));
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
    time: Res<Time>,
    mut gizmos: Gizmos,
) {
    if !mode.0 {
        return;
    }
    if let Some(items) = mv.marks(document.0.validation_hash()) {
        paint_marks(
            &mut gizmos,
            document.0.paper_size() as f32,
            time.elapsed_secs(),
            Tone::Error,
            items,
        );
    }
}

/// La seccion «Montes y valles» del panel del editor (la dibuja `editor_panels`, que ya
/// desactiva el panel en solo lectura).
pub fn mv_assign_panel(
    ui: &mut egui::Ui,
    mv: &mut MvAssignRes,
    document: &EditorDocument,
    selected: usize,
    focus: &mut Option<(f64, f64)>,
) {
    ui.label("Montes y valles");
    let hash = document.validation_hash();
    let unassigned = mv.looks_unassigned(hash) == Some(true);
    if unassigned {
        ui.colored_label(
            egui::Color32::from_rgb(255, 166, 26),
            "Este patrón no trae montes y valles (sus colores no lo son): calcúlalos para que \
             pliegue.",
        );
    }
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
    if mv.busy() {
        ui.horizontal(|ui| {
            ui.spinner();
            let what = match mv.progress() {
                Some((Some(phase), units)) => format!("{} ({units})", phase_label(phase)),
                _ => "Preparando…".to_string(),
            };
            ui.label(format!("Calculando: {what}"));
        });
        if ui.button("Cancelar").clicked() {
            mv.cancel();
            mv.message = None;
        }
        return;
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
        ui.small("Con selección: solo se recalculan sus pliegues.");
    }
    let mut deeper = false;
    match &mv.message {
        Some((h, MvMessage::Applied(text))) | Some((h, MvMessage::Info(text))) if *h == hash => {
            ui.label(text);
        }
        Some((h, MvMessage::Failed { summary, items, deeper: offer })) if *h == hash => {
            ui.colored_label(egui::Color32::from_rgb(235, 90, 80), summary);
            egui::ScrollArea::vertical().id_salt("mv_assign_items").max_height(160.0).show(
                ui,
                |ui| {
                    for item in items {
                        match item.focus_point() {
                            Some(p) => {
                                if ui
                                    .link(format!("• {}", item.text))
                                    .on_hover_text(&item.detail)
                                    .clicked()
                                {
                                    *focus = Some(p);
                                }
                            }
                            None => {
                                ui.label(format!("• {}", item.text));
                            }
                        }
                    }
                },
            );
            if *offer && ui.button("Buscar más a fondo").clicked() {
                deeper = true;
            }
        }
        _ => {}
    }
    if deeper {
        mv.request(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::generators;
    use engine::planar::SegmentAssignment;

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

    #[test]
    fn un_vertice_con_kawasaki_roto_falla_y_se_marca() {
        let mut doc = erased(miura());
        // Mueve el extremo de un trazo interior: el vertice deja de cumplir Kawasaki.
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
        let mut history = History::new(doc.clone(), 50);
        let mut mv = MvAssignRes { keep_current: Some(false), ..Default::default() };
        mv.request(false);
        assert!(!run_all(&mut mv, &mut doc, &mut history));
        assert_eq!(history.len(), 1, "nada que deshacer");
        let marks = mv.marks(doc.validation_hash()).expect("se marca");
        assert!(!marks.is_empty());
        let Some((_, MvMessage::Failed { summary, .. })) = &mv.message else { panic!() };
        assert!(summary.starts_with("No se pueden calcular montes y valles:"), "{summary}");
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

    /// Pinta el panel DOS veces (la primera no conoce los tamaños) y devuelve el texto.
    fn painted(mv: &mut MvAssignRes, doc: &EditorDocument, selected: usize) -> Vec<String> {
        let ctx = egui::Context::default();
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 900.0));
        let mut out = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(pantalla), ..Default::default() };
            let full = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    mv_assign_panel(ui, mv, doc, selected, &mut None);
                });
            });
            out = texts(&full.shapes);
        }
        out
    }

    /// 10.1 — GARANTIZA (spec «una sola acción»): el editor tiene EXACTAMENTE una acción de
    /// asignar, «Calcular montes y valles», con o sin selección (la selección acota lo que se
    /// recalcula, no es otra acción).
    #[test]
    fn una_sola_accion_de_asignar() {
        let doc = erased(miura());
        for selected in [0, 1, 3] {
            let mut mv = MvAssignRes::default();
            let t = painted(&mut mv, &doc, selected);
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
