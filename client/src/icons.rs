//! ICONOS de la interfaz y los botones que los llevan.
//!
//! Los dibujos son los de Phosphor (MIT), una fuente más de egui (ver `theme::fonts`). Aquí
//! tienen nombre por lo que HACEN, para que una misma acción lleve siempre el mismo.

use bevy_egui::egui;
use egui_phosphor::regular as ph;

use crate::theme;
use crate::ui_panel::UiAction;

pub const TREE: &str = ph::TREE_STRUCTURE;
pub const PATTERN: &str = ph::GRID_NINE;
pub const VIEW_3D: &str = ph::CUBE;
pub const SELECT: &str = ph::CURSOR;
pub const DRAW: &str = ph::PENCIL_SIMPLE;
pub const LINE: &str = ph::LINE_SEGMENT;
pub const AXIOM: &str = ph::COMPASS_TOOL;
pub const HAND: &str = ph::HAND;
pub const FIT: &str = ph::CORNERS_OUT;
pub const SYMMETRY: &str = ph::FLIP_HORIZONTAL;
pub const FLIP_VERTICAL: &str = ph::FLIP_VERTICAL;
pub const SNAP: &str = ph::MAGNET;
pub const LENGTHS: &str = ph::RULER;
pub const GRID: &str = ph::GRID_FOUR;
pub const MARKS: &str = ph::MAP_PIN;
pub const MOUNTAIN: &str = ph::CARET_UP;
pub const VALLEY: &str = ph::CARET_DOWN;
pub const CUT: &str = ph::SCISSORS;
pub const BACK: &str = ph::ARROW_LEFT;
pub const UNDO: &str = ph::ARROW_U_UP_LEFT;
pub const REDO: &str = ph::ARROW_U_UP_RIGHT;
pub const SETTINGS: &str = ph::GEAR_SIX;
pub const AGENTS: &str = ph::ROBOT;
pub const HELP: &str = ph::QUESTION;
pub const BUG: &str = ph::BUG;
pub const KEYBOARD: &str = ph::KEYBOARD;
pub const THEME: &str = ph::PALETTE;
pub const EDITOR: &str = ph::PENCIL_RULER;
pub const PROJECTS: &str = ph::FOLDER_SIMPLE;
pub const ABOUT: &str = ph::INFO;
pub const PHYSICS: &str = ph::WIND;
pub const PLAY: &str = ph::PLAY_PAUSE;
pub const RESTART: &str = ph::ARROW_COUNTER_CLOCKWISE;
pub const CANCEL: &str = ph::X_CIRCLE;
pub const GENERATE: &str = ph::SPARKLE;
pub const COPY: &str = ph::COPY;
pub const DUPLICATE: &str = ph::COPY_SIMPLE;
pub const PASTE: &str = ph::CLIPBOARD_TEXT;
pub const DELETE: &str = ph::TRASH;
pub const ROTATE_LEFT: &str = ph::ARROW_COUNTER_CLOCKWISE;
pub const ROTATE_RIGHT: &str = ph::ARROW_CLOCKWISE;
pub const REPEAT: &str = ph::CIRCLES_THREE;
pub const SPLIT: &str = ph::GIT_COMMIT;
pub const BODY: &str = ph::RECORD;
pub const GROUP: &str = ph::BOUNDING_BOX;
pub const UNGROUP: &str = ph::SELECTION_SLASH;
pub const VISIBLE: &str = ph::EYE;
pub const HIDDEN: &str = ph::EYE_SLASH;
pub const LOCKED: &str = ph::LOCK_SIMPLE;
pub const UNLOCKED: &str = ph::LOCK_SIMPLE_OPEN;
pub const ADD: &str = ph::PLUS;
pub const IMPORT: &str = ph::DOWNLOAD_SIMPLE;
pub const LAYERS: &str = ph::STACK;
pub const SHEET: &str = ph::SQUARE;
pub const RADIAL: &str = ph::ASTERISK;
pub const CURVE: &str = ph::BEZIER_CURVE;
pub const SHAPES: &str = ph::SHAPES;
pub const CONSTRAINTS: &str = ph::LINK_SIMPLE;
pub const LEGEND: &str = ph::LIST_BULLETS;
pub const CHECK: &str = ph::CHECK_CIRCLE;
pub const WARNING: &str = ph::WARNING;
pub const CHAT: &str = ph::CHAT_CIRCLE_DOTS;
pub const NEW_CHAT: &str = ph::NOTE_PENCIL;
pub const SEND: &str = ph::PAPER_PLANE_RIGHT;
pub const STOP: &str = ph::STOP;
pub const KEY: &str = ph::KEY;
pub const MODELS: &str = ph::CPU;
pub const ATTACH: &str = ph::PAPERCLIP;
pub const IMAGE: &str = ph::IMAGE;
pub const FILE: &str = ph::FILE_TEXT;
pub const MORE: &str = ph::CARET_DOWN;
pub const SEARCH: &str = ph::MAGNIFYING_GLASS;
pub const REMOVE: &str = ph::X;
pub const FOLDS: &str = ph::WAVE_TRIANGLE;
pub const CLEAR: &str = ph::BROOM;
pub const TURN: &str = ph::ARROWS_CLOCKWISE;
pub const PAPER_LOOK: &str = ph::PAINT_BRUSH;
pub const BOTH_SIDES: &str = ph::SQUARE_SPLIT_VERTICAL;
pub const STATUS: &str = ph::CHECK_CIRCLE;

/// Todos, para comprobar que la fuente los tiene.
#[cfg(test)]
const ALL: &[&str] = &[
    TREE,
    PATTERN,
    VIEW_3D,
    SELECT,
    DRAW,
    LINE,
    AXIOM,
    HAND,
    FIT,
    SYMMETRY,
    FLIP_VERTICAL,
    SNAP,
    LENGTHS,
    GRID,
    MARKS,
    MOUNTAIN,
    VALLEY,
    BACK,
    CUT,
    UNDO,
    REDO,
    SETTINGS,
    AGENTS,
    HELP,
    KEYBOARD,
    THEME,
    EDITOR,
    PROJECTS,
    ABOUT,
    PHYSICS,
    PLAY,
    RESTART,
    CANCEL,
    GENERATE,
    COPY,
    DUPLICATE,
    PASTE,
    DELETE,
    ROTATE_LEFT,
    ROTATE_RIGHT,
    REPEAT,
    SPLIT,
    BODY,
    GROUP,
    UNGROUP,
    VISIBLE,
    HIDDEN,
    LOCKED,
    UNLOCKED,
    ADD,
    IMPORT,
    LAYERS,
    SHEET,
    RADIAL,
    CURVE,
    SHAPES,
    CONSTRAINTS,
    LEGEND,
    CHECK,
    WARNING,
    BUG,
    CHAT,
    NEW_CHAT,
    SEND,
    STOP,
    KEY,
    MODELS,
    ATTACH,
    IMAGE,
    FILE,
    MORE,
    SEARCH,
    REMOVE,
    FOLDS,
    TURN,
    PAPER_LOOK,
    STATUS,
    CLEAR,
];

/// El icono de una acción del catálogo.
pub fn of(action: UiAction) -> &'static str {
    match action {
        UiAction::StageTree => TREE,
        UiAction::StagePattern | UiAction::EditCurrentPattern => PATTERN,
        UiAction::ToggleEditor | UiAction::BuildFromSketch => VIEW_3D,
        UiAction::Undo => UNDO,
        UiAction::Redo => REDO,
        UiAction::ToolSelect => SELECT,
        UiAction::ToolDraw => DRAW,
        UiAction::ToolAxiom => AXIOM,
        UiAction::ToolHand => HAND,
        UiAction::ToolCurve => CURVE,
        UiAction::ToolShape => SHAPES,
        UiAction::DesignFromTree | UiAction::Generate => GENERATE,
        UiAction::FoldPhysics => PHYSICS,
        UiAction::CancelBuild => CANCEL,
        UiAction::ToggleFoldPlayback => PLAY,
        UiAction::SimulatePhysics => RESTART,
        UiAction::CandidatePrev => ph::CARET_LEFT,
        UiAction::CandidateNext => ph::CARET_RIGHT,
        UiAction::LoadDome | UiAction::LoadBridge => VIEW_3D,
        UiAction::OpenSettings => SETTINGS,
        UiAction::ToggleHelp => HELP,
        UiAction::ReportProblem => BUG,
    }
}

/// Botón cuadrado de solo icono. `label` es su nombre: sale al pasar el ratón y lo leen las
/// ayudas de accesibilidad, porque un icono solo no basta para saber qué hace.
pub fn button(ui: &mut egui::Ui, icon: &str, label: &str, active: bool) -> egui::Response {
    sized_button(ui, icon, label, active, ui.spacing().interact_size.y + 2.0, None)
}

/// [`button`] con el lado y el color del dibujo a medida.
pub fn sized_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    active: bool,
    side: f32,
    tint: Option<egui::Color32>,
) -> egui::Response {
    let p = theme::of(ui.ctx());
    let look = if active { Some((p.accent, p.on_accent)) } else { None };
    painted_button(ui, icon, label, look, side, tint)
        .on_hover_text(label)
        .on_disabled_hover_text(label)
}

/// Como [`sized_button`], sin aviso emergente (lo pone quien llama), y `on` dice de qué colores (fondo, dibujo) va si está encendido.
pub fn painted_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    on: Option<(egui::Color32, egui::Color32)>,
    side: f32,
    tint: Option<egui::Color32>,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), on.is_some(), label)
    });
    if ui.is_rect_visible(rect) {
        let p = theme::of(ui.ctx());
        let hot = response.hovered() || response.has_focus();
        let (fill, mut ink) = match (on, hot) {
            (Some(colors), _) => colors,
            (None, true) => (p.control_hover, tint.unwrap_or(p.text)),
            (None, false) => (egui::Color32::TRANSPARENT, tint.unwrap_or(p.text)),
        };
        if !ui.is_enabled() {
            ink = ink.gamma_multiply(0.45);
        }
        ui.painter().rect_filled(rect, 5.0, fill);
        if response.has_focus() {
            let stroke = egui::Stroke::new(1.5_f32, p.text);
            ui.painter().rect_stroke(rect, 5.0, stroke, egui::StrokeKind::Inside);
        }
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            icon,
            egui::FontId::proportional(side * 0.62),
            ink,
        );
    }
    response
}

/// Icono y texto juntos, para botones y títulos.
pub fn with_text(icon: &str, text: &str) -> String {
    format!("{icon} {text}")
}

/// La acción principal de una pantalla: rellena con el color de acento.
pub fn primary(ui: &egui::Ui, icon: &str, text: &str) -> egui::Button<'static> {
    let p = theme::of(ui.ctx());
    let text = egui::RichText::new(with_text(icon, text)).color(p.on_accent).strong();
    egui::Button::new(text).fill(p.accent)
}

/// Un apartado plegable del panel lateral, con su icono. Recuerda si estaba abierto.
pub fn section<R>(
    ui: &mut egui::Ui,
    icon: &str,
    title: &str,
    open: bool,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    egui::CollapsingHeader::new(egui::RichText::new(with_text(icon, title)).strong())
        .id_salt(title)
        .default_open(open)
        .show_unindented(ui, add)
        .body_returned
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA que ningún icono sale como un cuadro vacío.
    #[test]
    fn every_icon_has_a_glyph() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let icons = ALL.iter().copied().chain(UiAction::ALL.map(of));
            for c in icons.flat_map(str::chars) {
                let there = ctx.fonts_mut(|f| f.has_glyph(&egui::FontId::default(), c));
                assert!(there, "sin glifo: U+{:04X}", c as u32);
            }
        });
    }
}
