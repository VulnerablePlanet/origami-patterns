//! Del árbol al patrón SIN congelar la ventana, y cancelable.
//!
//! Con pocas puntas son centésimas; con catorce, varios segundos. El cálculo
//! ([`TreePatternJob`]) va a pasos y se reparte así:
//!
//! * **Escritorio**: una tarea del `AsyncComputeTaskPool`; se cancela con una bandera que el
//!   motor consulta a menudo.
//! * **Web**: ahí ese pool es el hilo de la página, así que se da UN paso por fotograma (de
//!   milisegundos a unas décimas) y la página sigue respondiendo.
//!
//! El resultado solo se adopta si el árbol y el papel siguen siendo los que se pidieron.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use bevy::prelude::*;
use bevy::tasks::{futures::check_ready, AsyncComputeTaskPool, Task};
use editor_core::generators::{GeneratorError, TreePattern, TreePatternJob};
use editor_core::tree_sketch::TreeSketch;

use crate::editor::BuildFeedback;
use crate::editor_ui::{
    view_after_history, EditorDocumentRes, EditorFeedbackRes, EditorHistoryRes, EditorModeRes,
    EditorSelectionRes, EditorStageRes, EditorViewRes,
};
use crate::tree_view::EditorTreeRes;
use crate::ui::UiActionMsg;
use crate::ui_panel::UiAction;
use editor_core::stage::DesignStage;

type Outcome = Result<TreePattern, GeneratorError>;

enum Work {
    Background(Task<Outcome>),
    PerFrame(Box<TreePatternJob>),
}

struct Running {
    work: Work,
    tree: TreeSketch,
    paper: f64,
    stop: Arc<AtomicBool>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// El diseño en curso. Es de la sesión: al cambiar de proyecto se suelta, y soltarlo lo cancela.
#[derive(Resource, Default)]
pub struct TreeDesignRes(Option<Running>);

impl TreeDesignRes {
    pub fn is_running(&self) -> bool {
        self.0.is_some()
    }

    pub fn cancel(&mut self) {
        self.0 = None;
    }

    fn start(
        &mut self,
        tree: &TreeSketch,
        paper: f64,
        symmetric: bool,
        per_frame: bool,
    ) -> Result<(), String> {
        let mut job = TreePatternJob::new(tree, paper, symmetric).map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let work = if per_frame {
            Work::PerFrame(Box::new(job))
        } else {
            let stop = stop.clone();
            Work::Background(AsyncComputeTaskPool::get().spawn(async move {
                loop {
                    if let Some(outcome) = job.step(&mut || !stop.load(Ordering::Relaxed)) {
                        return outcome;
                    }
                }
            }))
        };
        self.0 = Some(Running { work, tree: tree.clone(), paper, stop });
        Ok(())
    }

    fn poll(&mut self) -> Option<Outcome> {
        match &mut self.0.as_mut()?.work {
            Work::Background(task) => check_ready(task),
            Work::PerFrame(job) => job.step(&mut || true),
        }
    }
}

/// «Generar patrón 2D» (`Shift+T`) y su «Cancelar» (el mismo del cálculo del 3D).
#[allow(clippy::too_many_arguments)]
pub fn start_tree_design(
    mut actions: MessageReader<UiActionMsg>,
    keys: Res<ButtonInput<KeyCode>>,
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    mut design: ResMut<TreeDesignRes>,
    mut tree_view: ResMut<EditorTreeRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
) {
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let mut requested = shift && keys.just_pressed(KeyCode::KeyT);
    for msg in actions.read() {
        match msg.0 {
            UiAction::DesignFromTree => requested = true,
            UiAction::CancelBuild if design.is_running() => design.cancel(),
            _ => {}
        }
    }
    if !requested || !mode.0 || design.is_running() {
        return;
    }
    let (tree, paper) = (document.0.tree(), document.0.paper_size());
    let started =
        design.start(tree, paper, tree_view.symmetric_pattern, cfg!(target_arch = "wasm32"));
    tree_view.last_error = started.as_ref().err().cloned();
    if let Err(why) = started {
        feedback.0 = BuildFeedback::EditNote(format!("No se pudo diseñar: {why}"));
    }
}

/// Recoge el patrón. Entra al historial como UN cambio más y conserva el árbol: `Ctrl+Z`
/// devuelve los pliegues de antes, y se puede volver al árbol, retocarlo y generar otra vez.
#[allow(clippy::too_many_arguments)]
pub fn finish_tree_design(
    mut design: ResMut<TreeDesignRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut selection: ResMut<EditorSelectionRes>,
    mut view: ResMut<EditorViewRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    mut stage: ResMut<EditorStageRes>,
    mut tree_view: ResMut<EditorTreeRes>,
) {
    if !design.is_running() {
        return;
    }
    let Some(outcome) = design.poll() else { return };
    let Some(running) = design.0.take() else { return };
    if running.tree != *document.0.tree() || running.paper != document.0.paper_size() {
        let why = "El árbol cambió mientras se calculaba: vuelve a generar el patrón.";
        tree_view.last_error = Some(why.to_string());
        return;
    }
    match outcome {
        Ok(made) => {
            let note = result_note(&made);
            let mut doc = made.document;
            crate::file_io::ensure_usable_grid(&mut doc);
            doc.set_tree(document.0.tree().clone());
            view.0 = view_after_history(view.0, document.0.paper_extent(), doc.paper_extent());
            document.0 = doc;
            history.0.push_if_changed(document.0.clone());
            selection.0.clear();
            selection.0.set_hover(None);
            feedback.0 = note.map_or(BuildFeedback::Idle, BuildFeedback::EditNote);
            // Traer un patrón al editor es ir a ajustarlo: se pasa a su pestaña.
            stage.0.go(DesignStage::Pattern);
        }
        Err(why) => {
            tree_view.last_error = Some(format!("No se pudo diseñar: {why}"));
            feedback.0 = BuildFeedback::EditNote(format!("No se pudo diseñar: {why}"));
        }
    }
}

/// Lo que el patrón no cumple de lo que se pidió, si hay algo que decir.
fn result_note(made: &TreePattern) -> Option<String> {
    let uneven = (made.symmetric == Some(false)).then(|| {
        "No se encontró un patrón simétrico para esta figura: este es asimétrico.".to_string()
    });
    let longer = made.longer.iter().map(|(part, units)| {
        let part = if part.starts_with('#') { "una punta del tronco" } else { part };
        let units = if *units == 1 { "1 unidad".into() } else { format!("{units} unidades") };
        format!(
            "Para que quepan las patas a los lados del cuerpo, {part} sale {units} de rejilla más \
             larga: dobla lo que sobre hacia dentro."
        )
    });
    let notes: Vec<String> = uneven
        .into_iter()
        .chain(rounding_note(made.grid, made.length_error))
        .chain(longer)
        .chain(sides_note(made))
        .collect();
    (!notes.is_empty()).then(|| notes.join(" "))
}

/// Con crestas, los lados quedan más largos que la espalda.
fn sides_note(made: &TreePattern) -> Option<String> {
    (!made.ridges.is_empty() && made.sides_past > 0.0).then(|| {
        format!(
            "Las crestas acortan la espalda y los lados asoman {} unidades de rejilla en total: puedes \
             dejarlos a la vista o doblarlos hacia dentro.",
            made.sides_past.to_string().replace('.', ",")
        )
    })
}

/// Qué se le dice al usuario si el patrón no respeta sus longitudes al pie de la letra.
fn rounding_note(grid: u32, error: f64) -> Option<String> {
    (error >= 0.005).then(|| {
        format!(
            "Las longitudes se ajustaron a una rejilla de {grid} por {grid}: la que más cambia, un \
             {:.0} %. Con longitudes enteras no cambian.",
            100.0 * error
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::generators::RidgeMade;
    use editor_core::tree_templates::TreeTemplate;

    #[test]
    fn the_note_only_appears_when_lengths_change() {
        assert_eq!(rounding_note(12, 0.0), None);
        let note = rounding_note(24, 0.083).unwrap();
        assert!(note.contains("24 por 24") && note.contains("8 %"), "{note}");
    }

    #[test]
    fn an_uneven_pattern_is_announced_only_when_symmetry_was_possible() {
        let made = |symmetric| TreePattern {
            document: Default::default(),
            grid: 12,
            length_error: 0.0,
            symmetric,
            longer: Vec::new(),
            ridges: Vec::new(),
            sides_past: 0.0,
        };
        assert_eq!(result_note(&made(None)), None);
        assert_eq!(result_note(&made(Some(true))), None);
        assert!(result_note(&made(Some(false))).unwrap().contains("asimétrico"));
        let longer = vec![("cola".to_string(), 1)];
        let wide = TreePattern { longer, ..made(None) };
        assert!(result_note(&wide).unwrap().contains("cola sale 1 unidad de rejilla"));
        // Que los lados asomen solo se cuenta si es por las crestas.
        let past = TreePattern { sides_past: 2.5, ..made(None) };
        assert_eq!(result_note(&past), None);
        let ridge = RidgeMade { name: "ridge 1".into(), at: 0.5, height: 0.25 };
        let note = result_note(&TreePattern { ridges: vec![ridge], ..past }).unwrap();
        assert!(note.contains("asoman 2,5 unidades"), "{note}");
    }

    /// Los dos modos (hilo aparte y un paso por fotograma) dan el mismo patrón.
    #[test]
    fn both_ways_of_working_agree() {
        AsyncComputeTaskPool::get_or_init(bevy::tasks::TaskPool::new);
        let tree = TreeTemplate::Bird.build();
        let run = |per_frame| {
            let mut design = TreeDesignRes::default();
            design.start(&tree, 1.0, true, per_frame).unwrap();
            loop {
                if let Some(outcome) = design.poll() {
                    return outcome.unwrap().document;
                }
                std::thread::yield_now();
            }
        };
        assert_eq!(run(true), run(false));
    }

    #[test]
    fn cancelling_stops_the_work() {
        AsyncComputeTaskPool::get_or_init(bevy::tasks::TaskPool::new);
        let mut design = TreeDesignRes::default();
        design.start(&TreeTemplate::Star(8).build(), 1.0, true, false).unwrap();
        let stop = design.0.as_ref().unwrap().stop.clone();
        design.cancel();
        assert!(!design.is_running());
        assert!(stop.load(Ordering::Relaxed));
    }
}
