//! Paneles egui del editor profesional (Fase 6.3): panel izquierdo
//! (herramienta, pluma, capas, inspector), menú contextual y diálogo de
//! violaciones de "Simular en 3D".
//!
//! Corren en `EguiPrimaryContextPass` (como `ui::workspace_ui`). Adaptadores
//! FINOS: cada widget delega en operaciones puras de `editor_core`; el
//! historial registra un snapshot por interacción efectiva (misma
//! granularidad de gesto que el resto del editor). Los botones de
//! HERRAMIENTA emiten `UiActionMsg` — el mismo camino que las teclas S/D
//! (contrato de 4.4 extendido a 6.3).

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::confirm;
use crate::editor::BuildFeedback;
use crate::editor_ui::{
    AxiomOutput, EditorAxiomToolRes, EditorClipboardRes, EditorConstraintStateRes,
    EditorContextMenuRes, EditorDocumentRes, EditorFeedbackRes, EditorFocusRes, EditorHistoryRes,
    EditorModeRes, EditorPenRes, EditorRejectionRes, EditorSelectionRes, EditorStageRes,
    EditorTool, EditorToolPanels, EditorToolRes,
};
use crate::icons;
use crate::round_ui::RoundToolsRes;
use crate::theme;
use crate::tool_palette::{self, entry, Entry, Look};
use crate::ui::UiActionMsg;
use crate::ui_panel::UiAction;
use editor_core::axiom_tool::{Axiom, AxiomTool};
use editor_core::constraints::{self, Constraint, ConstraintStatus, PointRef, SolverConfig};
use editor_core::document::{
    Clipboard, EditorDocument, ElementId, ElementKind, EndpointRef, FlipAxis, GridFamilies,
    GridSpec, GuideAxis, Paper,
};
use editor_core::round::PolarGrid;
use editor_core::selection::Selection2D;
use engine::planar::SegmentAssignment;

/// Operación pendiente sobre capas (recolectada durante el pintado para no
/// mutar el documento mientras se itera).
/// Rejillas predefinidas del diseño de patrones: 8 y sus múltiplos son las del
/// box-pleating, y son las que uno teclea una y otra vez.
const GRID_PRESETS: [u32; 5] = [8, 16, 24, 32, 64];

enum LayerOp {
    SetActive(u64),
    SetVisible(u64, bool),
    SetLocked(u64, bool),
    Add,
    /// Eliminar la capa y TODO lo dibujado en ella (`EditorDocument::remove_layer`
    /// ya poda además las restricciones que quedaran huérfanas). Nunca la última:
    /// el documento siempre conserva una capa donde dibujar.
    Remove(u64),
}

/// Iconos de la interfaz. Viven aquí, con nombre, para que un test compruebe
/// que las fuentes de egui TIENEN glifo para cada uno: un carácter sin glifo
/// no da error, se pinta como un cuadro vacío, y así estuvieron los botones de
/// voltear (⇄ U+21C4, ⇅ U+21C5) y el punto de estado de las restricciones
/// (● U+25CF). Ver `every_ui_icon_has_a_glyph`.
const STATUS_DOT: &str = "⏺";
/// «Más acciones» de las tarjetas del gestor de proyectos. Era «⋯» (U+22EF):
/// solo lo trae Hack, la fuente MONOESPACIADA, y un botón se pinta con la
/// proporcional (Ubuntu-Light → NotoEmoji → emoji-icon-font), así que el menú
/// salía como un cuadro vacío. «…» (U+2026) sí está en Ubuntu-Light.
pub(crate) const MORE_ACTIONS_ICON: &str = "…";
/// Cerrar un aviso, un toast o quitar una selección. Era «✕» (U+2715), que no
/// está en ninguna fuente de egui; «🗙» (U+1F5D9) es el que usa la propia egui.
pub(crate) const CLOSE_ICON: &str = "🗙";

/// Ancho minimo y maximo del panel del editor. Sin tope, una fila que no se
/// parte (un texto de progreso largo) ensanchaba el panel y se comia el lienzo.
pub(crate) const PANEL_MIN_WIDTH: f32 = 220.0;
pub(crate) const PANEL_MAX_WIDTH: f32 = 360.0;

/// El panel de propiedades, a la derecha (las herramientas flotan a la izquierda): ancho acotado y contenido desplazable. El
/// limite se sostiene aunque aparezca otro widget que no se parta.
pub(crate) fn editor_side_panel<R>(
    ctx: &egui::Context,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<egui::containers::scroll_area::ScrollAreaOutput<R>> {
    egui::SidePanel::right("editor_panel")
        .default_width(272.0)
        .frame(
            egui::Frame::side_top_panel(&ctx.style()).inner_margin(egui::Margin::symmetric(12, 10)),
        )
        .width_range(PANEL_MIN_WIDTH..=PANEL_MAX_WIDTH)
        .show(ctx, |ui| {
            // `ScrollArea::vertical` EXPANDE su ancho al del contenido que no se
            // parte (medido en egui 0.33.3: `(false, false) => max(content)`), y
            // el panel se ensancha con el. Se dibuja en un hijo recortado al
            // rectangulo disponible y al panel solo se le reserva ese rectangulo.
            let rect = ui.available_rect_before_wrap();
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            child.set_clip_rect(rect.intersect(ui.clip_rect()));
            let out = egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(&mut child, add_contents);
            ui.allocate_rect(rect, egui::Sense::hover());
            out
        })
}

/// Panel izquierdo + menú contextual + diálogo de violaciones.
#[allow(clippy::too_many_arguments)]
pub fn editor_panels(
    mut contexts: EguiContexts,
    mode: Res<EditorModeRes>,
    tool: Res<EditorToolRes>,
    stage: Res<EditorStageRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut selection: ResMut<EditorSelectionRes>,
    mut pen: ResMut<EditorPenRes>,
    mut clipboard: ResMut<EditorClipboardRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    mut context_menu: ResMut<EditorContextMenuRes>,
    mut rejection: ResMut<EditorRejectionRes>,
    mut focus: ResMut<EditorFocusRes>,
    mut panels: EditorToolPanels,
    session: Res<crate::project_session::ProjectSessionRes>,
    mut writer: MessageWriter<UiActionMsg>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    // La pestaña del árbol tiene su propio panel (`tree_view`).
    if !mode.0 || !stage.0.current().pattern_is_interactive() {
        context_menu.0 = None;
        return Ok(());
    }
    let mut mutated = false;

    let menus = &mut *panels.menus;
    menus.follow(&mut panels.mv);
    editor_side_panel(ctx, |ui| {
        // Solo lectura (T17.1): el resto del panel se ve pero no se puede tocar. La
        // barra de herramientas sigue viva (mirar no cambia el documento).
        if !session.allows_edits() {
            ui.disable();
        }
        // Empezar de cero: arriba y con su nombre. Antes estaba al final del apartado «Papel».
        let clear = confirm::danger(ui, icons::CLEAR, "Empezar de cero")
            .min_size(egui::vec2(ui.available_width(), 28.0));
        if ui
            .add_enabled(!document.0.is_blank_sheet(), clear)
            .on_hover_text("Deja una hoja cuadrada en blanco. Pregunta antes de borrar")
            .on_disabled_hover_text("La hoja ya está en blanco")
            .clicked()
        {
            menus.asking_clear = true;
        }
        ui.add_space(4.0);
        // Axiomas de Huzita-Justin (6.6): lo primero, y solo con la herramienta activa. Cambiar
        // de axioma reinicia los picks; el estado y la geometría son PUROS
        // (editor_core::axiom_tool).
        if tool.0 == EditorTool::Axiom {
            icons::section(ui, icons::AXIOM, "Axioma", true, |ui| {
                axiom_panel(ui, &mut panels.axiom)
            });
            ui.separator();
        }

        if tool.0 == EditorTool::Curve {
            icons::section(ui, icons::CURVE, "Curva", true, |ui| {
                mutated |= crate::curve_ui::panel(
                    ui,
                    &mut panels.curve,
                    &mut document.0,
                    &mut panels.view.0,
                    &mut pen.0,
                    &panels.round,
                );
            });
            ui.separator();
        }

        if tool.0 == EditorTool::Shape {
            icons::section(ui, icons::SHAPES, "Formas", true, |ui| {
                mutated |= crate::shape_ui::panel(
                    ui,
                    &mut panels.shape,
                    &mut document.0,
                    &mut panels.view.0,
                    &mut pen.0,
                );
            });
            ui.separator();
        }

        // Lo elegido: medidas y operaciones. Las restricciones paramétricas (6.7) se construyen
        // desde la selección, con la herramienta Seleccionar.
        icons::section(ui, icons::SELECT, "Selección", true, |ui| {
            let selected: Vec<ElementId> = selection.0.selected().to_vec();
            match selected[..] {
                [] => {
                    ui.weak("Elige un trazo para ver sus medidas.");
                    return;
                }
                [id] => mutated |= inspector_single(ui, &mut document.0, id),
                _ => {
                    // Una curva son muchos tramos, pero para quien la elige es una cosa.
                    let whole = document.0.curve_of(selected[0]);
                    let whole = whole.filter(|c| c.pieces().len() == selected.len());
                    if let Some(c) = whole {
                        let (name, icon, edit, action) = if c.is_shape() {
                            ("Una forma", icons::SHAPES, "Retocarla", UiAction::ToolShape)
                        } else {
                            ("Una curva", icons::CURVE, "Retocar sus puntos", UiAction::ToolCurve)
                        };
                        ui.label(name);
                        if ui.button(icons::with_text(icon, edit)).clicked() {
                            writer.write(UiActionMsg(action));
                        }
                    } else {
                        ui.label(format!("{} elementos", selected.len()));
                    }
                }
            }
            mutated |= bulk_actions(
                ui,
                &mut document.0,
                &mut selection.0,
                &mut clipboard.0,
                &panels.round,
                selected,
            );
        });
        if tool.0 == EditorTool::Select {
            icons::section(ui, icons::CONSTRAINTS, "Restricciones", false, |ui| {
                mutated |=
                    constraints_panel(ui, &mut document.0, &selection.0, &mut panels.constraints);
            });
        }

        ui.separator();
        icons::section(ui, icons::LAYERS, "Capas", true, |ui| {
            mutated |= layers_panel(ui, &mut document.0);
        });
    });

    if menus.asking_clear {
        let body = clear_warning(&document.0);
        if let Some(yes) = confirm::ask(ctx, "¿Empezar de cero?", &body, "Borrar todo") {
            menus.asking_clear = false;
            if yes && session.allows_edits() && document.0.reset_to_blank_sheet().is_ok() {
                mutated = true;
                forget_the_old_drawing(
                    &mut rejection.0,
                    &mut feedback.0,
                    &mut focus.0,
                    &mut panels.view.0,
                );
            }
        }
    }

    let canvas = ctx.available_rect();
    let switches = Switches {
        grid: panels.grid_view.show,
        marks: panels.marks.visible,
        repeat: panels.round.repeat,
    };
    let entries = pattern_tools(ctx, tool.0, pen.0, switches);
    let bar = tool_palette::show(ctx, canvas, true, &entries);
    match bar.pressed {
        Some(BarAction::Tool(action)) => {
            writer.write(UiActionMsg(action));
        }
        // Elegir pluma —por BOTÓN o por tecla M/V/X— significa querer DIBUJAR con ella, así que
        // además activa la herramienta Dibujar: con Seleccionar activa, cambiar solo la pluma no
        // hacía nada visible.
        Some(BarAction::Pen(which)) if session.allows_edits() => {
            pen.0 = which;
            if tool.0 == EditorTool::Curve && which != SegmentAssignment::Cut {
                mutated |= panels.curve.set_pen(&mut document.0, which);
            } else if tool.0 == EditorTool::Shape {
                if which != SegmentAssignment::Cut {
                    mutated |= panels.shape.set_pen(&mut document.0, which);
                }
            } else {
                writer.write(UiActionMsg(UiAction::ToolDraw));
            }
        }
        Some(BarAction::Pen(_)) | None => {}
        Some(BarAction::Menu(which)) => {
            menus.open = (menus.open != Some(which)).then_some(which);
        }
        // Sin vista, el siguiente fotograma vuelve a encuadrar la hoja.
        Some(BarAction::Fit) => panels.view.0 = None,
    }

    let open = menus.open.and_then(|m| Some((m, bar.place_of(&BarAction::Menu(m))?)));
    if let Some((which, beside)) = open {
        let (icon, title) = which.label();
        let stay = tool_palette::popover(ctx, canvas, beside, icon, title, |ui| {
            // En solo lectura se puede mirar: rejilla, marcas y vista no son del documento.
            let editable = session.allows_edits();
            match which {
                BarMenu::Folds => {
                    if !editable {
                        ui.disable();
                    }
                    let site = crate::mv_assign_ui::mv_assign_panel(
                        ui,
                        &mut panels.mv,
                        &document.0,
                        selection.0.selected(),
                    );
                    // Pulsar un sitio del informe lo enfoca y CENTRA el lienzo en él (spec).
                    if let Some(p) = site {
                        focus.0 = Some(p);
                        panels.view.0 = Some(crate::mv_assign_ui::center_view_on(
                            panels.view.0,
                            document.0.paper_extent(),
                            p,
                        ));
                    }
                }
                BarMenu::Paper => {
                    ui.add_enabled_ui(editable, |ui| mutated |= paper_panel(ui, &mut document.0));
                    view_controls(ui, &mut panels.view.0);
                }
                BarMenu::Grid => {
                    ui.add_enabled_ui(editable, |ui| mutated |= grid_panel(ui, &mut document.0));
                    ui.add_enabled(
                        document.0.grid_spec() != GridSpec::Off,
                        egui::Checkbox::new(&mut panels.grid_view.show, "Verla en el lienzo"),
                    );
                }
                BarMenu::Round => crate::round_ui::panel(ui, &mut panels.round),
                BarMenu::Marks => {
                    let marks = &mut *panels.marks;
                    ui.checkbox(&mut marks.visible, "Ver marcas en el lienzo").on_hover_text(
                        "Los cruces de pliegues que no se aplanan y los sitios de un aviso",
                    );
                    ui.add_enabled(
                        marks.visible,
                        egui::Checkbox::new(&mut marks.good, "Ver también los cruces correctos"),
                    )
                    .on_hover_text("Un punto verde en cada cruce que se aplana bien");
                    ui.add_space(4.0);
                    color_legend(ui);
                }
            }
        });
        if !stay {
            menus.open = None;
        }
    }

    // Menú contextual (herramienta Seleccionar, RMB).
    if let Some((x, y)) = context_menu.0 {
        let mut close = false;
        let response = egui::Area::new(egui::Id::new("editor_context_menu"))
            .fixed_pos(egui::pos2(x, y))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::menu(ui.style()).show(ui, |ui| {
                    ui.set_min_width(150.0);
                    let ids: Vec<ElementId> = selection.0.selected().to_vec();
                    let step = document.0.grid_step();
                    if ui.button("Copiar (Ctrl+C)").clicked() {
                        if !ids.is_empty() {
                            clipboard.0 = document.0.copy_elements(&ids);
                        }
                        close = true;
                    }
                    let paste = ui
                        .add_enabled(!clipboard.0.is_empty(), egui::Button::new("Pegar (Ctrl+V)"));
                    if paste.clicked() {
                        if let Ok(new_ids) = document.0.paste(&clipboard.0, (step, step)) {
                            if !new_ids.is_empty() {
                                selection.0.select_exact(&new_ids);
                                mutated = true;
                            }
                        }
                        close = true;
                    }
                    if ui.button("Duplicar (Ctrl+D)").clicked() {
                        if let Ok(new_ids) = document.0.duplicate_elements(&ids, (step, step)) {
                            if !new_ids.is_empty() {
                                selection.0.select_exact(&new_ids);
                                mutated = true;
                            }
                        }
                        close = true;
                    }
                    if ui.button("Borrar (Supr)").clicked() {
                        if document.0.delete_elements(&ids) > 0 {
                            mutated = true;
                        }
                        close = true;
                    }
                    ui.separator();
                    if ui.button("Agrupar").clicked() {
                        if document.0.group(&ids).is_some() {
                            mutated = true;
                        }
                        close = true;
                    }
                    if ui.button("Desagrupar").clicked() {
                        document.0.ungroup(&ids);
                        mutated = true;
                        close = true;
                    }
                });
            })
            .response;
        if close || response.clicked_elsewhere() {
            context_menu.0 = None;
        }
    }

    // Diálogo de violaciones del último "Simular en 3D".
    let mut open = rejection.0.is_some();
    if let Some(info) = &rejection.0 {
        // Un aviso (el plegado salió adelante) no «no valida»: título aparte.
        let title = if info.warning { "Detalle del aviso" } else { "El patrón no valida" };
        egui::Window::new(title).open(&mut open).default_width(380.0).show(ctx, |ui| {
            ui.label(&info.summary);
            ui.separator();
            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                for (text, position) in &info.items {
                    match position {
                        Some(p) => {
                            let link = ui
                                .link(format!("• {text}"))
                                .on_hover_text("click: localizar en el lienzo");
                            if link.clicked() {
                                focus.0 = Some(*p);
                            }
                        }
                        None => {
                            ui.label(format!("• {text}"));
                        }
                    }
                }
            });
        });
    }
    if !open {
        rejection.0 = None;
    }

    if mutated {
        selection.0.retain_existing(|id| document.0.element(id).is_some());
        if history.0.push_if_changed(document.0.clone()) {
            feedback.0 = BuildFeedback::Idle;
        }
    }
    Ok(())
}

/// Lo que hace cada botón de la barra flotante del patrón.
#[derive(Debug, Clone, Copy, PartialEq)]
enum BarAction {
    Tool(UiAction),
    Pen(SegmentAssignment),
    Menu(BarMenu),
    Fit,
}

/// Los botones de la barra que abren una ventanita de opciones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarMenu {
    Folds,
    Paper,
    Grid,
    Round,
    Marks,
}

impl BarMenu {
    fn label(self) -> (&'static str, &'static str) {
        match self {
            BarMenu::Folds => (icons::FOLDS, "Montes y valles"),
            BarMenu::Paper => (icons::SHEET, "Papel y vista"),
            BarMenu::Grid => (icons::GRID, "Rejilla"),
            BarMenu::Round => (icons::RADIAL, "Simetría radial"),
            BarMenu::Marks => (icons::MARKS, "Colores y marcas"),
        }
    }
}

/// Qué ventanita de la barra está abierta (una como mucho) y si se está preguntando antes de
/// empezar de cero.
#[derive(Resource, Debug, Default)]
pub struct EditorMenusRes {
    pub open: Option<BarMenu>,
    pub asking_clear: bool,
}

impl EditorMenusRes {
    /// Abre «Montes y valles» si el editor lo pidió, y da la petición por atendida.
    pub fn follow(&mut self, mv: &mut crate::mv_assign_ui::MvAssignRes) {
        if std::mem::take(&mut mv.show_panel) {
            self.open = Some(BarMenu::Folds);
        }
    }
}

/// Lo que se va a perder, contado.
fn clear_warning(document: &EditorDocument) -> String {
    let lines = match document.len() {
        0 => "No hay trazos, pero se quitan".to_string(),
        1 => "Se borra 1 trazo, junto con".to_string(),
        n => format!("Se borran {n} trazos, junto con"),
    };
    format!(
        "{lines} las guías, los recortes del papel y los ajustes de la rejilla. La hoja vuelve a \
         ser cuadrada. Ctrl+Z lo recupera."
    )
}

/// Los interruptores que la barra enseña encendidos.
#[derive(Debug, Clone, Copy, Default)]
struct Switches {
    grid: bool,
    marks: bool,
    repeat: bool,
}

/// La barra flotante del patrón: herramientas, plumas (con el color de su pliegue) y vista.
fn pattern_tools(
    ctx: &egui::Context,
    tool: EditorTool,
    pen: SegmentAssignment,
    switches: Switches,
) -> Vec<Entry<BarAction>> {
    let p = theme::of(ctx);
    let lent = (ctx.input(|i| i.key_down(egui::Key::Space)) && !ctx.wants_keyboard_input())
        .then_some(EditorTool::Hand);
    let tool_entry = |icon, name, key, hint, which: EditorTool, action| {
        entry(
            icon,
            name,
            key,
            hint,
            Look::of_tool(which, &tool, lent.as_ref()),
            BarAction::Tool(action),
        )
    };
    let options = |which: BarMenu, hint, look| {
        let (icon, name) = which.label();
        tool_palette::menu(icon, name, hint, look, BarAction::Menu(which))
    };
    let draws = matches!(tool, EditorTool::Draw | EditorTool::Curve | EditorTool::Shape);
    let pen_entry = |icon, name, key, which, tint| Entry::Button {
        icon,
        name,
        key,
        hint: "Pluma: elegirla activa Dibujar",
        // La pluma solo está en uso mientras se dibuja; con otra herramienta, espera.
        look: match (pen == which, draws && lent.is_none()) {
            (true, true) => Look::InUse,
            (true, false) => Look::Waiting,
            _ => Look::Idle,
        },
        tint: Some(tint),
        opens: false,
        does: BarAction::Pen(which),
    };
    vec![
        tool_entry(
            icons::SELECT,
            "Seleccionar",
            "S",
            "Elige y mueve trazos y extremos",
            EditorTool::Select,
            UiAction::ToolSelect,
        ),
        tool_entry(
            icons::DRAW,
            "Dibujar",
            "D",
            "Arrastra para trazar un pliegue con la pluma elegida",
            EditorTool::Draw,
            UiAction::ToolDraw,
        ),
        tool_entry(
            icons::AXIOM,
            "Axiomas",
            "A",
            "Construye pliegues a partir de puntos y rectas",
            EditorTool::Axiom,
            UiAction::ToolAxiom,
        ),
        tool_entry(
            icons::CURVE,
            "Curva",
            "O",
            "Pliegues curvos por puntos, y el borde curvo del papel. Se retocan cuando quieras",
            EditorTool::Curve,
            UiAction::ToolCurve,
        ),
        tool_entry(
            icons::SHAPES,
            "Formas",
            "U",
            "Cuadrado, círculo o polígono, arrastrando desde el centro. Se retocan cuando quieras",
            EditorTool::Shape,
            UiAction::ToolShape,
        ),
        tool_entry(
            icons::HAND,
            "Mano",
            "H",
            "Mueve el papel. También con Espacio o con el botón central",
            EditorTool::Hand,
            UiAction::ToolHand,
        ),
        Entry::Separator,
        pen_entry(icons::MOUNTAIN, "Montaña", "M", SegmentAssignment::Mountain, p.mountain),
        pen_entry(icons::VALLEY, "Valle", "V", SegmentAssignment::Valley, p.valley),
        pen_entry(icons::CUT, "Corte", "X", SegmentAssignment::Cut, p.cut),
        Entry::Separator,
        options(BarMenu::Folds, "Calcular, invertir y revisar la asignación", Look::Idle),
        options(BarMenu::Paper, "Cuadrado o redondo, tamaño, voltear y girar la vista", Look::Idle),
        options(
            BarMenu::Grid,
            "Divisiones, diagonales, radial y si se ve",
            Look::of_switch(switches.grid),
        ),
        options(
            BarMenu::Round,
            "Repite alrededor del centro lo que dibujas",
            Look::of_switch(switches.repeat),
        ),
        options(
            BarMenu::Marks,
            "Qué significa cada color y si se ven las marcas",
            Look::of_switch(switches.marks),
        ),
        Entry::Separator,
        entry(icons::FIT, "Encuadrar el papel", "F", "", Look::Idle, BarAction::Fit),
    ]
}

/// Panel de CAPAS: cuál recibe lo que se dibuja, cuáles se ven y cuáles están bloqueadas.
/// Devuelve si mutó el documento.
fn layers_panel(ui: &mut egui::Ui, document: &mut EditorDocument) -> bool {
    let mut ops: Vec<LayerOp> = Vec::new();
    let active = document.active_layer();
    let layer_count = document.layers().len();
    for layer in document.layers() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let (icon, label) = if layer.visible {
                (icons::VISIBLE, "Ocultar")
            } else {
                (icons::HIDDEN, "Mostrar")
            };
            if icons::button(ui, icon, label, false).clicked() {
                ops.push(LayerOp::SetVisible(layer.id, !layer.visible));
            }
            let (icon, label) = if layer.locked {
                (icons::LOCKED, "Desbloquear")
            } else {
                (icons::UNLOCKED, "Bloquear")
            };
            if icons::button(ui, icon, label, false).clicked() {
                ops.push(LayerOp::SetLocked(layer.id, !layer.locked));
            }
            if ui.selectable_label(layer.id == active, &layer.name).clicked() {
                ops.push(LayerOp::SetActive(layer.id));
            }
            // Con una sola capa no se ofrece: el documento siempre necesita dónde dibujar.
            if layer_count > 1
                && icons::button(ui, icons::DELETE, "Eliminar la capa y su contenido", false)
                    .clicked()
            {
                ops.push(LayerOp::Remove(layer.id));
            }
        });
    }
    if ui.button(icons::with_text(icons::ADD, "Nueva capa")).clicked() {
        ops.push(LayerOp::Add);
    }
    let mut mutated = false;
    for op in ops {
        mutated |= match op {
            LayerOp::SetActive(id) => document.set_active_layer(id).is_ok(),
            LayerOp::SetVisible(id, v) => document.set_layer_visible(id, v).is_ok(),
            LayerOp::SetLocked(id, l) => document.set_layer_locked(id, l).is_ok(),
            LayerOp::Remove(id) => document.remove_layer(id).is_ok(),
            LayerOp::Add => {
                let n = document.layers().len() + 1;
                document.add_layer(format!("Capa {n}"));
                true
            }
        };
    }
    mutated
}

/// Panel de la herramienta de AXIOMAS (6.6): selector O1–O7, prompt del
/// siguiente clic, deshacer/reiniciar y estado del último resultado. No muta
/// el documento (la inserción la hace `editor_axiom_input` al completar el
/// axioma); solo dirige el `AxiomTool` puro.
fn axiom_panel(ui: &mut egui::Ui, axiom: &mut EditorAxiomToolRes) {
    let current = axiom.tool.as_ref().map(|t| t.axiom());
    ui.horizontal_wrapped(|ui| {
        for a in Axiom::ALL {
            if ui
                .selectable_label(current == Some(a), a.label())
                .on_hover_text(a.description())
                .clicked()
                && current != Some(a)
            {
                axiom.tool = Some(AxiomTool::new(a));
                axiom.status.clear();
            }
        }
    });
    if let Some(a) = current {
        ui.weak(a.description());
    }
    // Modo de salida (7.4): referencia (construcción) o crease montaña/valle.
    ui.horizontal(|ui| {
        ui.label("Generar:");
        for (mode, label) in [
            (AxiomOutput::Reference, "Referencia"),
            (AxiomOutput::Mountain, "Montaña"),
            (AxiomOutput::Valley, "Valle"),
        ] {
            if ui.selectable_label(axiom.output == mode, label).clicked() {
                axiom.output = mode;
            }
        }
    });
    // Entrada por valor (7.4): longitud y ángulo del segmento.
    if current == Some(Axiom::ByValue) {
        if let Some(t) = axiom.tool.as_mut() {
            let (mut len, mut ang) = (t.value_length(), t.value_angle_deg());
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label("Long.");
                changed |=
                    ui.add(egui::DragValue::new(&mut len).speed(0.02).range(0.01..=64.0)).changed();
                ui.label("Áng.");
                changed |= ui.add(egui::DragValue::new(&mut ang).speed(1.0).suffix("°")).changed();
            });
            if changed {
                t.set_value(len, ang);
            }
        }
    }
    if let Some(t) = &axiom.tool {
        ui.add_space(4.0);
        ui.label(t.prompt());
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if ui.button("Deshacer clic (Esc)").clicked() {
            if let Some(t) = axiom.tool.as_mut() {
                t.undo();
            }
        }
        if ui.button("Reiniciar").clicked() {
            if let Some(t) = axiom.tool.as_mut() {
                t.reset();
            }
        }
    });
    if !axiom.status.is_empty() {
        ui.weak(&axiom.status);
    }
}

/// Panel de RESTRICCIONES paramétricas (6.7): lista con estado (satisfecha /
/// redundante / violada) y borrado, alta desde la selección (1 elemento →
/// longitud; 2 → paralela/perpendicular/ángulo/coincidencia/simetría) y botón
/// «Resolver». El solver es PURO (`editor_core::constraints`); al añadir,
/// borrar o resolver se re-resuelve globalmente y se refresca el estado.
/// Devuelve si mutó el documento (para el historial).
fn constraints_panel(
    ui: &mut egui::Ui,
    document: &mut EditorDocument,
    selection: &Selection2D,
    state: &mut EditorConstraintStateRes,
) -> bool {
    let mut mutated = false;
    let mut resolve = false;

    // Lista con estado y borrado.
    let mut remove_idx: Option<usize> = None;
    for i in 0..document.constraints().len() {
        let c = document.constraints()[i];
        ui.horizontal(|ui| {
            let (glyph, color) = status_badge(state.statuses.get(i).copied(), &theme::of(ui.ctx()));
            ui.colored_label(color, glyph);
            ui.label(c.label());
            if ui.small_button("×").on_hover_text("eliminar").clicked() {
                remove_idx = Some(i);
            }
        });
    }
    if let Some(i) = remove_idx {
        document.remove_constraint(i);
        mutated = true;
        resolve = true;
    }

    // Alta desde la selección.
    ui.add_space(2.0);
    let sel: Vec<ElementId> = selection.selected().to_vec();
    match sel.as_slice() {
        [id] => {
            if ui.button("Longitud fija").on_hover_text("fija la longitud actual").clicked() {
                let length = element_length(document, *id);
                document.add_constraint(Constraint::Length { element: *id, length });
                mutated = true;
                resolve = true;
            }
        }
        [a, b] => {
            let (a, b) = (*a, *b);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Paralela").clicked() {
                    document.add_constraint(Constraint::Parallel { a, b });
                    mutated = true;
                    resolve = true;
                }
                if ui.button("Perpendicular").clicked() {
                    document.add_constraint(Constraint::Perpendicular { a, b });
                    mutated = true;
                    resolve = true;
                }
                if ui
                    .button("Coincidencia")
                    .on_hover_text("une los extremos más cercanos")
                    .clicked()
                {
                    let (ea, eb) = nearest_endpoints(document, a, b);
                    document.add_constraint(Constraint::Coincident {
                        a: PointRef::new(a, ea),
                        b: PointRef::new(b, eb),
                    });
                    mutated = true;
                    resolve = true;
                }
            });
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut state.angle_input).range(0.0..=180.0).suffix("°"));
                if ui.button("Ángulo").clicked() {
                    document.add_constraint(Constraint::Angle { a, b, degrees: state.angle_input });
                    mutated = true;
                    resolve = true;
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Simetría |").on_hover_text("eje vertical").clicked() {
                    add_symmetry(document, a, b, GuideAxis::Vertical);
                    mutated = true;
                    resolve = true;
                }
                if ui.button("Simetría —").on_hover_text("eje horizontal").clicked() {
                    add_symmetry(document, a, b, GuideAxis::Horizontal);
                    mutated = true;
                    resolve = true;
                }
            });
        }
        _ => {
            ui.weak("Selecciona 1 o 2 elementos para añadir");
        }
    }

    if ui.button("Resolver").on_hover_text("ajusta la geometría a las restricciones").clicked() {
        resolve = true;
    }

    // Re-resolución global (sin extremos fijados): geometría → variedad.
    if resolve {
        if document.constraints().is_empty() {
            state.statuses.clear();
            state.residual = 0.0;
        } else {
            let cs = document.constraints().to_vec();
            let out = constraints::solve(document, &cs, &[], &SolverConfig::default());
            state.statuses = out.statuses;
            state.residual = out.residual_norm;
            mutated = true;
        }
    }
    if !state.statuses.is_empty() {
        ui.weak(format!("residuo {:.2e}", state.residual));
    }
    mutated
}

/// Glifo y color del estado de una restricción para la lista.
fn status_badge(
    status: Option<ConstraintStatus>,
    p: &theme::Palette,
) -> (&'static str, egui::Color32) {
    match status {
        None => ("○", p.text_weak),
        Some(ConstraintStatus::Satisfied) => (STATUS_DOT, p.ok),
        Some(ConstraintStatus::Redundant) => (STATUS_DOT, p.warning),
        Some(ConstraintStatus::Violated) => (STATUS_DOT, p.error),
    }
}

/// Longitud actual de un elemento (para «longitud fija»).
fn element_length(document: &EditorDocument, id: ElementId) -> f64 {
    match document.element(id) {
        Some(e) => {
            let (p1, p2) = e.kind.endpoints();
            ((p2.0 - p1.0).powi(2) + (p2.1 - p1.1).powi(2)).sqrt()
        }
        None => 0.0,
    }
}

/// Par de extremos MÁS CERCANOS entre dos elementos (para coincidencia/simetría
/// sin obligar al usuario a señalar extremos concretos).
fn nearest_endpoints(
    document: &EditorDocument,
    a: ElementId,
    b: ElementId,
) -> (EndpointRef, EndpointRef) {
    let (Some(ea), Some(eb)) = (document.element(a), document.element(b)) else {
        return (EndpointRef::P1, EndpointRef::P1);
    };
    let (a1, a2) = ea.kind.endpoints();
    let (b1, b2) = eb.kind.endpoints();
    let d = |p: (f64, f64), q: (f64, f64)| (p.0 - q.0).powi(2) + (p.1 - q.1).powi(2);
    let candidates = [
        (EndpointRef::P1, EndpointRef::P1, d(a1, b1)),
        (EndpointRef::P1, EndpointRef::P2, d(a1, b2)),
        (EndpointRef::P2, EndpointRef::P1, d(a2, b1)),
        (EndpointRef::P2, EndpointRef::P2, d(a2, b2)),
    ];
    let best = candidates
        .iter()
        .min_by(|x, y| x.2.partial_cmp(&y.2).unwrap_or(std::cmp::Ordering::Equal))
        .unwrap();
    (best.0, best.1)
}

/// Añade una simetría entre los extremos más cercanos de `a` y `b` respecto a
/// un eje cuya posición es el punto medio de esos extremos.
fn add_symmetry(document: &mut EditorDocument, a: ElementId, b: ElementId, axis: GuideAxis) {
    let (ea, eb) = nearest_endpoints(document, a, b);
    let point = |id: ElementId, end: EndpointRef| {
        document.element(id).map(|e| {
            let (p1, p2) = e.kind.endpoints();
            match end {
                EndpointRef::P1 => p1,
                EndpointRef::P2 => p2,
            }
        })
    };
    let (Some(pa), Some(pb)) = (point(a, ea), point(b, eb)) else {
        return;
    };
    let position = match axis {
        GuideAxis::Vertical => (pa.0 + pb.0) * 0.5,
        GuideAxis::Horizontal => (pa.1 + pb.1) * 0.5,
    };
    document.add_constraint(Constraint::Symmetric {
        a: PointRef::new(a, ea),
        b: PointRef::new(b, eb),
        axis,
        position,
    });
}

/// Leyenda de colores (7.2), convención de ORIPA, con los del tema.
fn color_legend(ui: &mut egui::Ui) {
    let item = |ui: &mut egui::Ui, color: egui::Color32, label: &str| {
        // Todo en un solo texto: al partirse la fila, el color no se queda sin su nombre.
        let mut job = egui::text::LayoutJob::default();
        let font = egui::TextStyle::Body.resolve(ui.style());
        let text = ui.visuals().text_color();
        for (piece, ink) in [("\u{25A0} ", color), (label, text)] {
            job.append(piece, 0.0, egui::TextFormat::simple(font.clone(), ink));
        }
        ui.add(egui::Label::new(job).extend());
    };
    let p = theme::of(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        item(ui, p.mountain, "Montaña");
        item(ui, p.valley, "Valle");
        item(ui, p.cut, "Corte");
        item(ui, p.reference, "Referencia");
        item(ui, p.selected, "Selección");
    });
    // Los MARCADORES de vértice, que hasta ahora no estaban en ninguna leyenda:
    // aparecían bolas de colores en el lienzo sin decir qué eran.
    //
    // Y dicen algo MUY distinto de lo que su color sugiere. Kawasaki y Maekawa
    // son las condiciones para APLANAR el papel del todo, no para doblarlo: un
    // vértice que las incumple se pliega en 3D perfectamente (comprobado contra
    // el solver rígido, que resuelve esos casos), solo que no se dejará aplastar
    // del todo. Por eso el texto habla de aplanar y no de errores: aquí no hay
    // nada roto que arreglar, hay una propiedad del dibujo que conviene conocer.
    ui.add_space(4.0);
    ui.label("Vértices");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        item(ui, egui::Color32::from_rgb(64, 184, 89), "Se aplana");
        item(ui, egui::Color32::from_rgb(255, 153, 26), "No del todo");
        item(ui, egui::Color32::from_rgb(242, 38, 26), "Ángulos desiguales");
    });
    ui.weak("Ninguno impide plegar en 3D: describen si el vértice puede APLANARSE.");
}

/// Lado admisible del papel en el panel: solo POSITIVO, sin tope.
///
/// Había un tope de 64 y dos fallos encadenados. Un patrón importado vive en la
/// escala de su fichero (484 px de lado el Bookman, 373 pt el dragón de Lang),
/// y en egui 0.33 un `DragValue` con rango RECORTA el valor al dibujarse
/// (`clamp_existing_to_range`, activo por defecto) y lo da por cambiado. Así que
/// solo con mostrar el panel el papel pasaba a 64 y `set_paper` recortaba la
/// geometría a esa esquina. De ahí también el `clamp_existing_to_range(false)`:
/// MOSTRAR el panel no puede editar el documento, pase lo que pase con el rango.
const PAPER_SIDE_RANGE: std::ops::RangeInclusive<f64> = 0.1..=f64::MAX;

/// Lo que «Empezar de cero» olvida además del documento: todo lo que SEÑALA el
/// dibujo anterior. Una sola función para las dos llamadas (fase Árbol y resto),
/// porque cuando eran dos copias del mismo bloque a las dos se les olvidó el
/// enfoque, y la cruz rosa quedaba sobre la hoja en blanco.
/// - el marcador del último rechazo y el aviso de construcción;
/// - la cruz del ENFOQUE, que pone pulsar un sitio del informe de montes y
///   valles o de la lista de fallos del 3D;
/// - la VISTA: vuelve al inicio, sin giro y encuadrando la hoja nueva (ver
///   `EditorView::reset`, que la reconstruye en el siguiente fotograma). Si no,
///   la hoja en blanco aparecía girada y con el zoom y el encuadre del patrón
///   anterior.
fn forget_the_old_drawing(
    rejection: &mut Option<crate::editor_ui::RejectionInfo>,
    feedback: &mut BuildFeedback,
    focus: &mut Option<(f64, f64)>,
    view: &mut Option<crate::editor_view::EditorView>,
) {
    *rejection = None;
    *feedback = BuildFeedback::Idle;
    *focus = None;
    *view = None;
}

/// Panel de PAPEL (7.0): forma (cuadrado, rectangular o redondo) y tamaño. Hacerlo redondo recorta lo dibujado
/// fuera; cambiar el lado de un cuadrado solo lo limita a la hoja. De un papel recortado a mano se
/// enseña cuántos lados tiene.
/// Devuelve si mutó el documento.
fn paper_panel(ui: &mut egui::Ui, document: &mut EditorDocument) -> bool {
    let mut mutated = false;
    let (w, h) = document.paper_extent();

    // Las demás formas, la ovalada incluida, salen de recortar con la pluma de corte (Fase 8).
    let round = document.round_paper();
    ui.horizontal(|ui| {
        ui.label("Forma");
        let square = matches!(document.paper(), Paper::Square { .. });
        if ui.selectable_label(square, "Cuadrado").clicked() && !square {
            mutated |= document.make_square().is_ok();
        }
        let rect = matches!(document.paper(), Paper::Rect { .. });
        let button = ui
            .selectable_label(rect, "Rectangular")
            .on_hover_text("El ancho y el alto se cambian por separado");
        if button.clicked() && !rect {
            mutated |= document.make_rect().is_ok();
        }
        ui.add_enabled_ui(document.can_be_round(), |ui| {
            let button = ui.selectable_label(round.is_some(), "Redondo").on_hover_text(
                "Recorta la hoja en el mayor círculo que cabe, con lo dibujado fuera (Ctrl+Z lo deshace)",
            );
            if button.clicked() && round.is_none() {
                mutated |= document.make_round().is_ok();
            }
        });
    });
    match document.paper() {
        Paper::Square { size } => {
            let mut s = *size;
            ui.horizontal(|ui| {
                ui.label("Lado");
                if ui
                    .add(
                        egui::DragValue::new(&mut s)
                            .speed(0.05)
                            .range(PAPER_SIDE_RANGE)
                            .clamp_existing_to_range(false),
                    )
                    .changed()
                    && document.set_paper(Paper::Square { size: s }).is_ok()
                {
                    mutated = true;
                }
            });
        }
        Paper::Rect { width, height } => {
            let (mut nw, mut nh) = (*width, *height);
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.label("Ancho");
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut nw)
                            .speed(0.05)
                            .range(PAPER_SIDE_RANGE)
                            .clamp_existing_to_range(false),
                    )
                    .changed();
                ui.label("Alto");
                changed |= ui
                    .add(
                        egui::DragValue::new(&mut nh)
                            .speed(0.05)
                            .range(PAPER_SIDE_RANGE)
                            .clamp_existing_to_range(false),
                    )
                    .changed();
            });
            if changed && document.set_paper(Paper::Rect { width: nw, height: nh }).is_ok() {
                mutated = true;
            }
        }
        Paper::Polygon { .. } if round.is_some() => {
            let mut diameter = round.map_or(0.0, |c| 2.0 * c.radius);
            ui.horizontal(|ui| {
                ui.label("Diámetro");
                let changed = ui
                    .add(
                        egui::DragValue::new(&mut diameter)
                            .speed(0.05)
                            .range(PAPER_SIDE_RANGE)
                            .clamp_existing_to_range(false),
                    )
                    .on_hover_text("El dibujo crece y encoge con el papel")
                    .changed();
                mutated |= changed && document.resize_round(diameter).is_ok();
            });
        }
        Paper::Polygon { outline } => {
            ui.weak(format!("Recortado: {} lados ({w:.2} x {h:.2})", outline.len()));
        }
    }
    // VOLTEAR: espejo del papel y de todo lo dibujado. No es lo mismo que girar
    // la vista, y por eso son dos controles distintos: girar mira el mismo dibujo
    // desde otro ángulo, voltear CAMBIA el dibujo — da el modelo ESPEJO, que es
    // una pieza del oficio (reutilizar un patrón reflejado) y también la salida
    // para un patrón que entra de un fichero ajeno en el sentido contrario.
    //
    // No cambia montaña por valle: eso sería dar la vuelta a la HOJA, otra
    // operación. El texto de ayuda lo dice, porque es la duda que salta.
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label("Voltear");
        if ui
            .button(icons::with_text(icons::SYMMETRY, "Lados"))
            .on_hover_text(
                "espejo izquierda-derecha del papel y del dibujo; no cambia montaña por valle (Ctrl+Z lo deshace)",
            )
            .clicked()
        {
            document.flip(FlipAxis::Horizontal);
            mutated = true;
        }
        if ui
            .button(icons::with_text(icons::FLIP_VERTICAL, "Arriba y abajo"))
            .on_hover_text(
                "espejo arriba-abajo del papel y del dibujo; no cambia montaña por valle (Ctrl+Z lo deshace)",
            )
            .clicked()
        {
            document.flip(FlipAxis::Vertical);
            mutated = true;
        }
    });

    mutated
}

/// GIRO DE LA VISTA, de 15 en 15 grados (ver `EditorView::rotated_by_steps`).
/// Sustituye al tirador de la esquina, que giraba a mano alzada: un ángulo
/// arbitrario no sirve para nada en un patrón. Gira la VISTA, no el dibujo,
/// como girar el papel real sobre la mesa.
fn view_controls(ui: &mut egui::Ui, view: &mut Option<crate::editor_view::EditorView>) {
    if let Some(v) = view.as_mut() {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.label("Vista");
            if ui
                .button(icons::with_text(icons::ROTATE_LEFT, "15°"))
                .on_hover_text("gira la vista 15° (Shift+R)")
                .clicked()
            {
                *v = v.rotated_by_steps(-1);
            }
            if ui
                .button(icons::with_text(icons::ROTATE_RIGHT, "15°"))
                .on_hover_text("gira la vista 15° (R)")
                .clicked()
            {
                *v = v.rotated_by_steps(1);
            }
            if ui.button("Enderezar").on_hover_text("vuelve a 0°").clicked() {
                *v = v.with_rotation(0.0);
            }
            ui.monospace(format!("{:>4}°", v.rotation_degrees()));
        });
    }
}

/// Panel de REJILLA (6.4 + 7.1): divisiones con x2/÷2 (como ORIPA), familias
/// (H/V, diagonales 45°) cuyos cruces son vértices virtuales snapeables, y
/// mostrar/ocultar (vista). Las divisiones y familias son estado del documento
/// (viajan con el proyecto); la visibilidad es de vista. Devuelve si mutó el
/// documento.
fn grid_panel(ui: &mut egui::Ui, document: &mut EditorDocument) -> bool {
    let mut mutated = false;
    // «Usar rejilla» (Fase 5, Front E, tarea 5.7): refleja `GridSpec::Off`
    // (Front B, Decisión 1) — un estado EXPLÍCITO del documento, no una
    // cuenta de familias a cero. Presets y control fino se apagan
    // visualmente mientras está activo: tocarlos la reactivaría de todos
    // modos (`set_grid_families` enciende, ver su doc-comment), así que
    // dejarlos habilitados invitaría a una acción que no hace lo que
    // parece.
    let mut on = document.grid_spec() != GridSpec::Off;
    if ui
        .checkbox(&mut on, "Usar rejilla")
        .on_hover_text("sin ella, los trazos tampoco se ajustan a sus cruces")
        .changed()
    {
        document.set_grid_spec(toggled_grid_spec(!on));
        mutated = true;
    }
    let off = !on;
    ui.add_enabled_ui(!off, |ui| {
        mutated |= polar_grid_controls(ui, document);
        // PRESETS: las mallas habituales del diseño de patrones. 8 y sus múltiplos
        // son las del box-pleating; tenerlas a un clic evita teclear lo de siempre.
        ui.horizontal(|ui| {
            for n in GRID_PRESETS {
                let g = document.grid_families();
                let active = g.vertical == n && g.horizontal == n;
                if ui.selectable_label(active, format!("{n}")).clicked() {
                    let diag = document.grid_families().diag45;
                    document.set_grid_families(GridFamilies {
                        vertical: n,
                        horizontal: n,
                        diag45: diag,
                    });
                    mutated = true;
                }
            }
        });
        // Y el control fino, familia a familia (0 = apagada).
        let mut fams = document.grid_families();
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label("Columnas");
            changed |= ui
                .add(egui::DragValue::new(&mut fams.vertical).range(0..=64))
                .on_hover_text("columnas (lineas verticales); 0 = apagada")
                .changed();
            ui.label("Filas");
            changed |= ui
                .add(egui::DragValue::new(&mut fams.horizontal).range(0..=64))
                .on_hover_text("filas (lineas horizontales); 0 = apagada")
                .changed();
            ui.label("45°");
            changed |= ui
                .add(egui::DragValue::new(&mut fams.diag45).range(0..=64))
                .on_hover_text("diagonales a 45 grados; 0 = apagada")
                .changed();
        });
        if changed {
            document.set_grid_families(fams);
            mutated = true;
        }
    });
    mutated
}

/// La rejilla radial: radios desde el centro y circunferencias. Convive con la cuadrada.
fn polar_grid_controls(ui: &mut egui::Ui, document: &mut EditorDocument) -> bool {
    let before = document.polar_grid();
    let mut on = before.is_some();
    let mut grid = before.unwrap_or_default();
    ui.horizontal(|ui| {
        ui.checkbox(&mut on, "Radial");
        ui.add_enabled_ui(on, |ui| {
            ui.label("Sectores");
            ui.add(egui::DragValue::new(&mut grid.sectors).range(0..=PolarGrid::MAX_SECTORS))
                .on_hover_text("radios desde el centro; 0 = ninguno");
            ui.label("Anillos");
            ui.add(egui::DragValue::new(&mut grid.rings).range(0..=PolarGrid::MAX_RINGS))
                .on_hover_text("circunferencias; 0 = ninguna");
        });
    });
    let after = on.then_some(grid);
    if after != before {
        document.set_polar_grid(after);
    }
    after != before
}

/// El `GridSpec` resultante de (des)marcar «Usar rejilla» (tarea 5.7): apagar
/// es SIEMPRE `Off`; volver a encenderla vuelve a HEREDAR (`Inherit`), no
/// restaura ninguna familia explícita anterior — `set_grid_spec(Off)` ya las
/// pone a cero por construcción (Front B), así que no hay nada que
/// restaurar.
fn toggled_grid_spec(off: bool) -> GridSpec {
    if off {
        GridSpec::Off
    } else {
        GridSpec::Inherit
    }
}

/// Inspector de UN elemento: edición numérica de extremos (LA edición
/// paramétrica básica), longitud/ángulo derivados y asignación. Devuelve si
/// mutó el documento.
fn inspector_single(ui: &mut egui::Ui, document: &mut EditorDocument, id: ElementId) -> bool {
    let Some(element) = document.element(id).copied() else {
        return false;
    };
    let (p1, p2) = element.kind.endpoints();
    let (mut x1, mut y1, mut x2, mut y2) = (p1.0, p1.1, p2.0, p2.1);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("P1");
        changed |= ui.add(egui::DragValue::new(&mut x1).speed(0.01)).changed();
        changed |= ui.add(egui::DragValue::new(&mut y1).speed(0.01)).changed();
    });
    ui.horizontal(|ui| {
        ui.label("P2");
        changed |= ui.add(egui::DragValue::new(&mut x2).speed(0.01)).changed();
        changed |= ui.add(egui::DragValue::new(&mut y2).speed(0.01)).changed();
    });
    let length = ((x2 - x1).powi(2) + (y2 - y1).powi(2)).sqrt();
    let angle = (y2 - y1).atan2(x2 - x1).to_degrees();
    ui.weak(format!("longitud {length:.4} · ángulo {angle:.2}°"));

    let mut mutated = false;
    if changed && document.set_element_endpoints(id, (x1, y1), (x2, y2)).is_ok() {
        mutated = true;
    }
    if let ElementKind::Crease { assignment, .. } = element.kind {
        let mut current = assignment;
        egui::ComboBox::from_label("asignación").selected_text(assignment_label(current)).show_ui(
            ui,
            |ui| {
                for option in
                    [SegmentAssignment::Mountain, SegmentAssignment::Valley, SegmentAssignment::Cut]
                {
                    ui.selectable_value(&mut current, option, assignment_label(option));
                }
            },
        );
        if current != assignment && document.set_assignment_bulk(&[id], current) > 0 {
            mutated = true;
        }
    }
    mutated
}

/// Acciones en masa del inspector multi-selección. Devuelve si mutó.
fn bulk_actions(
    ui: &mut egui::Ui,
    document: &mut EditorDocument,
    selection: &mut Selection2D,
    clipboard: &mut Clipboard,
    round: &RoundToolsRes,
    ids: Vec<ElementId>,
) -> bool {
    let mut mutated = false;
    let p = theme::of(ui.ctx());
    let side = ui.spacing().interact_size.y + 2.0;
    ui.horizontal(|ui| {
        ui.label("Cambiar a");
        for (icon, label, tint, a) in [
            (icons::MOUNTAIN, "Montaña", p.mountain, SegmentAssignment::Mountain),
            (icons::VALLEY, "Valle", p.valley, SegmentAssignment::Valley),
            (icons::CUT, "Corte", p.cut, SegmentAssignment::Cut),
        ] {
            mutated |= icons::sized_button(ui, icon, label, false, side, Some(tint)).clicked()
                && document.set_assignment_bulk(&ids, a) > 0;
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        // Transformaciones (6.3) alrededor del centro del bbox de la selección:
        // rotar 90° y los dos espejos (la simetría especular es EL gesto de
        // diseño del origami). Las operaciones puras viven en editor_core.
        if let Some(center) = selection_center(document, &ids) {
            mutated |= icons::button(ui, icons::ROTATE_LEFT, "Rotar 90°", false).clicked()
                && document.rotate_elements(&ids, center, std::f64::consts::FRAC_PI_2) > 0;
            mutated |= icons::button(ui, icons::SYMMETRY, "Espejo izquierda-derecha", false)
                .clicked()
                && document.mirror_elements(&ids, GuideAxis::Vertical, center.0) > 0;
            mutated |= icons::button(ui, icons::FLIP_VERTICAL, "Espejo arriba-abajo", false)
                .clicked()
                && document.mirror_elements(&ids, GuideAxis::Horizontal, center.1) > 0;
        }
        let repeat = format!("Repetir {} veces alrededor del centro del papel", round.copies);
        if icons::button(ui, icons::RADIAL, &repeat, false).clicked() {
            let radial = round.radial(document);
            mutated |= document.repeat_around(&ids, &radial).is_ok_and(|new| !new.is_empty());
        }
        mutated |= icons::button(ui, icons::GROUP, "Agrupar", false).clicked()
            && document.group(&ids).is_some();
        if icons::button(ui, icons::UNGROUP, "Desagrupar", false).clicked() {
            document.ungroup(&ids);
            mutated = true;
        }
        if icons::button(ui, icons::COPY, "Copiar (Ctrl+C)", false).clicked() {
            *clipboard = document.copy_elements(&ids);
        }
        if icons::button(ui, icons::DELETE, "Borrar (Supr)", false).clicked()
            && document.delete_elements(&ids) > 0
        {
            selection.retain_existing(|id| document.element(id).is_some());
            mutated = true;
        }
    });
    mutated
}

/// Centro del bounding box de los elementos de `ids` (None si ninguno existe).
fn selection_center(document: &EditorDocument, ids: &[ElementId]) -> Option<(f64, f64)> {
    let mut min = (f64::INFINITY, f64::INFINITY);
    let mut max = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut any = false;
    for &id in ids {
        if let Some(e) = document.element(id) {
            any = true;
            for p in [e.kind.endpoints().0, e.kind.endpoints().1] {
                min = (min.0.min(p.0), min.1.min(p.1));
                max = (max.0.max(p.0), max.1.max(p.1));
            }
        }
    }
    any.then_some(((min.0 + max.0) / 2.0, (min.1 + max.1) / 2.0))
}

fn assignment_label(a: SegmentAssignment) -> &'static str {
    match a {
        SegmentAssignment::Mountain => "Montaña",
        SegmentAssignment::Valley => "Valle",
        SegmentAssignment::Cut => "Corte",
        SegmentAssignment::Unfolded => "Sin plegar",
    }
}

#[cfg(test)]
mod tests {
    /// GARANTIZA: MOSTRAR el panel del papel no cambia el documento.
    ///
    /// El tamaño se editaba con un `DragValue` de rango 0,1..=64, y en egui 0.33
    /// `clamp_existing_to_range` viene a `true`: al DIBUJARSE recorta el valor al
    /// rango y lo da por cambiado. Medido: 484 → 64 con `changed() == true`. Un
    /// patrón importado vive en la escala de su fichero (484 px de lado el
    /// Bookman), así que abrirlo llamaba a `set_paper(64)`, que recorta la
    /// geometría a la caja nueva: solo quedaba la esquina de 64×64. El dragón se
    /// salvaba por tener papel POLIGONAL, que no muestra ese control.
    #[test]
    fn showing_the_paper_panel_never_shrinks_a_big_imported_paper() {
        use editor_core::document::{EditorDocument, ElementKind};
        use engine::planar::SegmentAssignment;
        for mut doc in [
            EditorDocument::new(484.0, 1).unwrap(),
            EditorDocument::with_rect_paper(484.0, 300.0, 1).unwrap(),
        ] {
            let extent = doc.paper_extent();
            doc.add_crease((0.0, 0.0), extent, SegmentAssignment::Mountain).unwrap();
            let ctx = egui::Context::default();
            let mut mutado = false;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    mutado = super::paper_panel(ui, &mut doc);
                });
            });
            assert!(!mutado, "mostrar el panel no es editar");
            assert_eq!(doc.paper_extent(), extent, "el papel conserva su tamaño");
            let llega = doc
                .elements()
                .iter()
                .any(|e| matches!(e.kind, ElementKind::Crease { p2, .. } if p2 == extent));
            assert!(llega, "el pliegue sigue llegando a la esquina opuesta: no se recortó");
        }
    }

    use super::*;

    /// GARANTIZA (tarea 5.7, Decisión 1 del diseño de importación de
    /// patrones): el control «Usar rejilla» del panel de rejilla apaga por
    /// `GridSpec::Off` — NUNCA por una cuenta de familias a cero — y
    /// encenderla de nuevo vuelve a HEREDAR (`Inherit`), no restaura
    /// ninguna familia explícita previa: `set_grid_spec(Off)` ya las pone a
    /// cero por construcción (ver su doc-comment en `document.rs`), así que
    /// no queda nada que restaurar.
    #[test]
    fn apagar_la_rejilla_es_off_encenderla_vuelve_a_heredar() {
        assert_eq!(toggled_grid_spec(true), GridSpec::Off);
        assert_eq!(toggled_grid_spec(false), GridSpec::Inherit);
    }

    /// GARANTIZA: «Empezar de cero» olvida TODO lo que señalaba el dibujo
    /// anterior, también la cruz rosa del ENFOQUE. Ese marcador lo pone pulsar
    /// un sitio del informe de montes y valles o de la lista de fallos del 3D;
    /// el botón limpiaba el rechazo, el aviso y la vista, pero no el enfoque, y
    /// la cruz quedaba sobre la hoja en blanco apuntando a un punto de un dibujo
    /// que ya no existe (visto en la prueba manual de escritorio de la v0.2.0).
    #[test]
    fn empezar_de_cero_olvida_el_enfoque_el_rechazo_el_aviso_y_la_vista() {
        let mut rejection = Some(crate::editor_ui::RejectionInfo {
            warning: false,
            summary: "rechazo del dibujo anterior".into(),
            items: vec![("vertice roto".into(), Some((0.25, 0.25)))],
        });
        let mut feedback = BuildFeedback::Rejected("dibujo anterior".into());
        let mut focus = Some((0.125, 0.125));
        let mut view = Some(crate::editor_view::EditorView::reset((2.0, 2.0)));

        forget_the_old_drawing(&mut rejection, &mut feedback, &mut focus, &mut view);

        assert!(rejection.is_none(), "el marcador del ultimo rechazo");
        assert!(matches!(feedback, BuildFeedback::Idle), "el aviso de construccion");
        assert_eq!(focus, None, "la cruz del enfoque");
        assert!(view.is_none(), "la vista se reconstruye encuadrando la hoja nueva");
    }
}

#[cfg(test)]
mod side_panel_tests {
    use super::*;

    fn frames(
        ctx: &egui::Context,
        n: usize,
        mut ui_fn: impl FnMut(&egui::Context) -> (egui::Rect, egui::Vec2),
    ) -> (egui::Rect, egui::Vec2) {
        let mut out = (egui::Rect::NOTHING, egui::Vec2::ZERO);
        for _ in 0..n {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1024.0, 640.0),
                )),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| out = ui_fn(ctx));
        }
        out
    }

    /// GARANTIZA (#7): un texto largo en una sola fila NO ensancha el panel
    /// del editor: egui guarda el ancho del fotograma anterior, asi que se
    /// mide tras varios fotogramas.
    #[test]
    fn panel_width_is_bounded_with_long_content() {
        let ctx = egui::Context::default();
        let long = "Calculando: ".to_string() + &"x".repeat(200);
        let (rect, _) = frames(&ctx, 6, |ctx| {
            let r = editor_side_panel(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(&long);
                });
            });
            (r.response.rect, r.inner.content_size)
        });
        assert!(
            rect.width() <= PANEL_MAX_WIDTH + 1.0,
            "ancho {} > {PANEL_MAX_WIDTH}",
            rect.width()
        );
        assert!(
            rect.width() >= PANEL_MIN_WIDTH - 1.0,
            "ancho {} < {PANEL_MIN_WIDTH}",
            rect.width()
        );
    }

    /// GARANTIZA (#8): el contenido mas alto que la ventana se desplaza dentro
    /// del panel (ScrollArea), en lugar de cortarse o empujar la pantalla.
    #[test]
    fn panel_scrolls_content_taller_than_the_window() {
        let ctx = egui::Context::default();
        let (rect, content) = frames(&ctx, 4, |ctx| {
            let r = editor_side_panel(ctx, |ui| {
                for i in 0..100 {
                    ui.label(format!("fila {i}"));
                }
            });
            (r.response.rect, r.inner.content_size)
        });
        assert!(rect.height() <= 640.0 + 1.0, "el panel cabe en la ventana: {}", rect.height());
        assert!(content.y > 640.0, "el contenido {} desborda y se desplaza", content.y);
    }
}

#[cfg(test)]
mod icon_tests {
    use super::*;

    /// GARANTIZA: cada icono de la interfaz tiene glifo en las fuentes que trae
    /// egui. Un carácter sin glifo no falla: se pinta como un cuadro vacío, y
    /// nadie lo nota hasta que lo ve en pantalla. Medido con egui 0.33.3: ⇄, ⇅,
    /// ●, ⋯ y ✕ no lo tienen; ↔, ↕, ⏺, ↺, ↻, … y 🗙 sí.
    #[test]
    fn every_ui_icon_has_a_glyph() {
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            for icono in [STATUS_DOT, MORE_ACTIONS_ICON, CLOSE_ICON] {
                for c in icono.chars() {
                    let tiene = ctx.fonts_mut(|f| f.has_glyph(&egui::FontId::default(), c));
                    assert!(tiene, "sin glifo en las fuentes de egui: {c} (U+{:04X})", c as u32);
                }
            }
        });
    }
}

#[cfg(test)]
mod pattern_tools_tests {
    use super::*;

    fn look(entries: &[Entry<BarAction>], wanted: BarAction) -> Look {
        entries
            .iter()
            .find_map(|e| match e {
                Entry::Button { does, look, .. } if *does == wanted => Some(*look),
                _ => None,
            })
            .expect("el botón existe")
    }

    /// GARANTIZA: el aviso dice cuánto se va a perder, y cómo recuperarlo.
    #[test]
    fn the_warning_counts_what_will_be_lost() {
        let mut doc = EditorDocument::default();
        assert!(doc.is_blank_sheet());
        doc.add_crease((0.0, 0.0), (1.0, 1.0), SegmentAssignment::Mountain).unwrap();
        assert!(clear_warning(&doc).starts_with("Se borra 1 trazo,"));
        doc.add_crease((0.0, 1.0), (1.0, 0.0), SegmentAssignment::Valley).unwrap();
        let text = clear_warning(&doc);
        assert!(text.starts_with(&format!("Se borran {} trazos,", doc.len())), "{text}");
        assert!(text.contains("Ctrl+Z"));
    }

    /// GARANTIZA (#20 y la barra flotante): las marcas y la rejilla se encienden aparte de la
    /// herramienta, y la pluma solo figura en uso mientras se dibuja.
    #[test]
    fn the_bar_tells_the_tool_the_pen_and_the_switches_apart() {
        let ctx = egui::Context::default();
        let mountain = SegmentAssignment::Mountain;
        let on = Switches { grid: true, ..Default::default() };
        let draw = pattern_tools(&ctx, EditorTool::Draw, mountain, on);
        assert_eq!(look(&draw, BarAction::Tool(UiAction::ToolDraw)), Look::InUse);
        assert_eq!(look(&draw, BarAction::Pen(mountain)), Look::InUse);
        assert_eq!(look(&draw, BarAction::Menu(BarMenu::Grid)), Look::On);
        assert_eq!(look(&draw, BarAction::Menu(BarMenu::Marks)), Look::Idle);
        let on = Switches { grid: true, marks: true, repeat: true };
        let select = pattern_tools(&ctx, EditorTool::Select, mountain, on);
        assert_eq!(look(&select, BarAction::Menu(BarMenu::Round)), Look::On);
        // La curva también dibuja con la pluma.
        let curve = pattern_tools(&ctx, EditorTool::Curve, mountain, on);
        assert_eq!(look(&curve, BarAction::Pen(mountain)), Look::InUse);
        assert_eq!(look(&select, BarAction::Pen(mountain)), Look::Waiting);
        assert_eq!(look(&select, BarAction::Menu(BarMenu::Marks)), Look::On);
    }
}
