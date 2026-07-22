//! Adaptador egui del workspace (Fase 6.0): barra de menú, panel de acciones,
//! barra de estado y ventana de ayuda.
//!
//! Misma regla que `app`: aquí NO vive lógica. El catálogo de botones, el
//! texto de la ayuda y el estado de visibilidad son de `ui_panel` (puro); el
//! system [`workspace_ui`] solo los PINTA con egui y traduce cada pulsación a
//! un mensaje [`UiActionMsg`] que consumen LOS MISMOS systems de teclado de
//! `app` — un botón jamás reimplementa una acción (contrato de 4.4, intacto).
//!
//! Diferencias operativas respecto al panel `bevy_ui` de la Fase 4.4:
//! - Los systems de egui corren en el schedule `EguiPrimaryContextPass` de
//!   bevy_egui (modo multipass), no en `Update`. Un [`UiActionMsg`] emitido
//!   por botón puede consumirse en el `Update` del frame siguiente (los
//!   mensajes de Bevy viven dos frames): a 60 fps son ≤16 ms, imperceptible
//!   para un click de ratón. El teclado sigue siendo mismo-frame.
//! - "¿El puntero está sobre la UI?" ya no se responde consultando nodos
//!   `bevy_ui` ([`pointer_over_ui`] desapareció): egui lo sabe de primera
//!   mano y [`workspace_ui`] lo publica en [`UiHoverRes`] al cerrar el frame
//!   de UI. Los systems de picking/gestos leen ese recurso (el valor es del
//!   último frame pintado — un frame de latencia en el borde de un panel,
//!   mismo orden de imprecisión que tenía `Interaction`).

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::app::{InferenceState, InferenceStateRes};
use crate::editor::BuildFeedback;
use crate::editor_ui::{EditorCursorRes, EditorFeedbackRes, EditorModeRes, EditorPenRes};
use crate::ui_panel::{self, HelpOverlay, UiAction};
use engine::planar::SegmentAssignment;

/// Fondo del botón "Construir 3D" cuando el último intento fue RECHAZADO
/// (4.1: feedback mínimo; el motivo textual se muestra en la barra de estado
/// y el diálogo fino llega en 6.3).
const BUTTON_ERROR_FILL: egui::Color32 = egui::Color32::from_rgb(115, 31, 26);

/// Mensaje "se pulsó un botón/ítem de menú que pide esta acción". Uno por
/// click. Los consumidores son los systems de `app` de cada acción (que
/// funden tecla O botón sobre el mismo predicado de `input_map`) y
/// [`toggle_help`].
#[derive(Message)]
pub struct UiActionMsg(pub UiAction);

/// Estado del overlay de ayuda (puro en `ui_panel`, wrapper para el ECS).
#[derive(Resource, Default)]
pub struct HelpOverlayRes(pub HelpOverlay);

/// `true` si el puntero está sobre la UI de egui (panel, menú, ventana) según
/// el último frame de UI pintado. Sustituye a `pointer_over_ui`: los systems
/// de gestos/picking de `app` y `editor_ui` lo leen para NO interpretar
/// contra la escena un click destinado a la UI.
#[derive(Resource, Default)]
pub struct UiHoverRes(pub bool);

/// Command palette (Ctrl+K, 6.4): estado de la ventana de comandos. Es otra
/// cara del MISMO catálogo (`ui_panel::palette_matches`): cada entrada emite
/// el mismo `UiActionMsg` que su botón/tecla.
#[derive(Resource, Default)]
pub struct CommandPaletteRes {
    pub open: bool,
    pub query: String,
}

/// Ctrl+K alterna el palette (abre limpio). Sin gates: los comandos deben
/// poder invocarse desde cualquier vista.
pub fn command_palette_toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mut palette: ResMut<CommandPaletteRes>,
) {
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    if ctrl && keys.just_pressed(KeyCode::KeyK) {
        palette.open = !palette.open;
        palette.query.clear();
    }
}

/// Pinta el workspace completo (menú, panel de acciones, barra de estado,
/// ayuda) y publica [`UiHoverRes`]. Corre en `EguiPrimaryContextPass`.
#[allow(clippy::too_many_arguments)]
pub fn workspace_ui(
    mut contexts: EguiContexts,
    inference: Res<InferenceStateRes>,
    editor_feedback: Res<EditorFeedbackRes>,
    editor_mode: Res<EditorModeRes>,
    pen: Res<EditorPenRes>,
    cursor: Res<EditorCursorRes>,
    file_status: Res<crate::file_io::FileStatusRes>,
    mut overlay: ResMut<HelpOverlayRes>,
    mut palette: ResMut<CommandPaletteRes>,
    mut file_action: ResMut<crate::file_io::FileActionRes>,
    mut generator: ResMut<crate::generators_ui::EditorGeneratorRes>,
    mut writer: MessageWriter<UiActionMsg>,
) -> Result {
    let ctx = contexts.ctx_mut()?;

    menu_bar(ctx, &mut writer, &mut file_action, &mut generator);
    actions_panel(ctx, &inference, &editor_feedback, &mut writer);
    status_bar(ctx, &inference, &editor_feedback, &editor_mode, &pen, &cursor, &file_status);
    help_window(ctx, &mut overlay.0);
    palette_window(ctx, &mut palette, &mut writer);
    crate::generators_ui::generator_dialog(ctx, &mut generator);
    Ok(())
}

/// Ventana del command palette (Ctrl+K): buscador + catálogo filtrado.
/// `Enter` ejecuta la primera coincidencia; `Esc` cierra.
fn palette_window(
    ctx: &egui::Context,
    palette: &mut CommandPaletteRes,
    writer: &mut MessageWriter<UiActionMsg>,
) {
    if !palette.open {
        return;
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        palette.open = false;
        return;
    }
    let mut close = false;
    egui::Window::new("Comandos")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 60.0))
        .show(ctx, |ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut palette.query)
                    .hint_text("escribe un comando…")
                    .desired_width(280.0),
            );
            response.request_focus();
            let matches = ui_panel::palette_matches(&palette.query);
            let run_first = ctx.input(|i| i.key_pressed(egui::Key::Enter));
            for (i, spec) in matches.iter().enumerate() {
                let hit = ui.selectable_label(false, spec.label).clicked()
                    || (run_first && i == 0);
                if hit {
                    writer.write(UiActionMsg(spec.action));
                    close = true;
                }
            }
            if matches.is_empty() {
                ui.weak("sin coincidencias");
            }
        });
    if close {
        palette.open = false;
    }
}

/// Publica [`UiHoverRes`] al FINAL del pass de egui (encadenado tras TODOS
/// los systems que declaran paneles/ventanas — `workspace_ui` y
/// `editor_panels::editor_panels` —, porque egui solo conoce sus áreas una
/// vez declaradas). `wants_pointer_input` cubre además el arrastre de una
/// ventana/scrollbar que sale del área.
pub fn publish_hover(mut contexts: EguiContexts, mut hover: ResMut<UiHoverRes>) -> Result {
    let ctx = contexts.ctx_mut()?;
    hover.0 = ctx.is_pointer_over_area() || ctx.wants_pointer_input();
    Ok(())
}

/// Barra de menú superior. Solo menús con contenido REAL hoy: "Vista" (las
/// acciones de modo/plegado existentes) y "Ayuda". "Archivo" llega con los
/// proyectos (6.5) e "Insertar" con los generadores (6.8) — no se montan
/// menús muertos.
fn menu_bar(
    ctx: &egui::Context,
    writer: &mut MessageWriter<UiActionMsg>,
    file_action: &mut crate::file_io::FileActionRes,
    generator: &mut crate::generators_ui::EditorGeneratorRes,
) {
    use crate::file_io::FileAction;
    egui::TopBottomPanel::top("menu_bar").show(ctx, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            // Archivo (6.5): las entradas dejan la acción pendiente; el I/O
            // real lo ejecuta `file_io::handle_file_actions` en Update.
            ui.menu_button("Archivo", |ui| {
                let mut item = |ui: &mut egui::Ui, label: &str, action: FileAction| {
                    if ui.button(label).clicked() {
                        file_action.0 = Some(action);
                        ui.close();
                    }
                };
                item(ui, "Nuevo proyecto", FileAction::NewProject);
                item(ui, "Abrir proyecto…", FileAction::OpenProject);
                item(ui, "Guardar proyecto…", FileAction::SaveProject);
                ui.separator();
                item(ui, "Importar FOLD…", FileAction::ImportFold);
                item(ui, "Exportar FOLD…", FileAction::ExportFold);
                item(ui, "Exportar SVG…", FileAction::ExportSvg);
            });
            // Insertar (6.8): generadores paramétricos. Cada entrada abre su
            // diálogo; la generación real la ejecuta `handle_generator`.
            crate::generators_ui::insert_menu(ui, generator);
            ui.menu_button("Vista", |ui| {
                if ui.button("Editor 2D (E)").clicked() {
                    writer.write(UiActionMsg(UiAction::ToggleEditor));
                    ui.close();
                }
                if ui.button("Plegar/Pausar (Espacio)").clicked() {
                    writer.write(UiActionMsg(UiAction::ToggleFoldPlayback));
                    ui.close();
                }
            });
            ui.menu_button("Ayuda", |ui| {
                if ui.button("Atajos de teclado (H)").clicked() {
                    writer.write(UiActionMsg(UiAction::ToggleHelp));
                    ui.close();
                }
            });
        });
    });
}

/// Panel lateral derecho de acciones: el catálogo puro `PANEL_BUTTONS`, con
/// las mismas políticas visuales de 4.4 — "Generar" deshabilitado por el
/// predicado compartido con la tecla `G`, "Construir 3D" en rojo si el último
/// intento fue rechazado.
fn actions_panel(
    ctx: &egui::Context,
    inference: &InferenceStateRes,
    editor_feedback: &EditorFeedbackRes,
    writer: &mut MessageWriter<UiActionMsg>,
) {
    let generate_enabled =
        ui_panel::generate_button_enabled(matches!(inference.0, InferenceState::Loading));
    let build_rejected = editor_feedback.0.is_rejected();

    egui::SidePanel::right("actions_panel")
        .resizable(false)
        .default_width(190.0)
        .show(ctx, |ui| {
            ui.add_space(4.0);
            ui.heading("Acciones");
            ui.separator();
            for spec in ui_panel::PANEL_BUTTONS {
                let mut button = egui::Button::new(spec.label);
                if spec.action == UiAction::BuildFromSketch && build_rejected {
                    button = button.fill(BUTTON_ERROR_FILL);
                }
                let enabled = spec.action != UiAction::Generate || generate_enabled;
                let response = ui.add_enabled(enabled, button.min_size(egui::vec2(170.0, 24.0)));
                if response.clicked() {
                    writer.write(UiActionMsg(spec.action));
                }
            }
        });
}

/// Barra de estado inferior: modo activo, pluma del editor, estado de la
/// inferencia y veredicto del último build — la información que antes solo
/// vivía en el log pasa a estar siempre visible.
fn status_bar(
    ctx: &egui::Context,
    inference: &InferenceStateRes,
    editor_feedback: &EditorFeedbackRes,
    editor_mode: &EditorModeRes,
    pen: &EditorPenRes,
    cursor: &EditorCursorRes,
    file_status: &crate::file_io::FileStatusRes,
) {
    egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(if editor_mode.0 { "Editor 2D" } else { "Visor 3D" });
            if let Some(msg) = &file_status.0 {
                ui.separator();
                ui.label(msg);
            }
            if editor_mode.0 {
                // Lectura en vivo del cursor (6.4): la regla más útil.
                if let Some((x, y)) = cursor.0 {
                    ui.separator();
                    ui.monospace(format!("({x:.3}, {y:.3})"));
                }
                ui.separator();
                let (label, color) = match pen.0 {
                    SegmentAssignment::Mountain => ("Pluma: montaña", egui::Color32::from_rgb(217, 64, 51)),
                    SegmentAssignment::Valley => ("Pluma: valle", egui::Color32::from_rgb(51, 115, 230)),
                    SegmentAssignment::Cut => ("Pluma: corte", egui::Color32::from_rgb(204, 140, 38)),
                };
                ui.colored_label(color, label);
            }
            match &inference.0 {
                InferenceState::Idle | InferenceState::Loaded => {}
                InferenceState::Loading => {
                    ui.separator();
                    ui.spinner();
                    ui.label("Generando candidatos…");
                }
                InferenceState::Error(reason) => {
                    ui.separator();
                    ui.colored_label(egui::Color32::from_rgb(230, 130, 60), format!("IA: {reason}"));
                }
            }
            if let BuildFeedback::Rejected(reason) = &editor_feedback.0 {
                ui.separator();
                ui.colored_label(
                    egui::Color32::from_rgb(230, 90, 80),
                    format!("Construir 3D rechazado: {reason}"),
                );
            }
        });
    });
}

/// Ventana de ayuda: refleja el estado puro [`HelpOverlay`] y le devuelve el
/// cierre por la `X` de la ventana (única mutación local; `H` y el menú van
/// por [`toggle_help`], el camino común).
fn help_window(ctx: &egui::Context, overlay: &mut HelpOverlay) {
    let mut open = overlay.is_visible();
    egui::Window::new("Atajos de teclado")
        .open(&mut open)
        .resizable(true)
        .default_width(520.0)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                // Se salta la primera línea ("Atajos de teclado"): ya es el
                // título de la ventana.
                ui.monospace(ui_panel::HELP_LINES[1..].join("\n"));
            });
        });
    if open != overlay.is_visible() {
        overlay.toggle();
    }
}

/// `H` (o el ítem de menú / botón "?") alterna la ayuda. SIN gates de vista o
/// gesto: la ayuda debe poder consultarse en cualquier momento. El estado de
/// verdad es [`HelpOverlayRes`] (puro); la ventana egui solo lo refleja.
pub fn toggle_help(
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: MessageReader<UiActionMsg>,
    mut overlay: ResMut<HelpOverlayRes>,
) {
    let button = actions.read().any(|msg| msg.0 == UiAction::ToggleHelp);
    if keys.just_pressed(KeyCode::KeyH) || button {
        overlay.0.toggle();
    }
}
