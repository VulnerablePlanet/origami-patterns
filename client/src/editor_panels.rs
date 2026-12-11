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

use crate::editor::BuildFeedback;
use crate::editor_ui::{
    AxiomOutput, EditorAxiomToolRes, EditorClipboardRes, EditorConstraintStateRes,
    EditorContextMenuRes, EditorDocumentRes, EditorFeedbackRes, EditorFocusRes, EditorGridViewRes,
    EditorHistoryRes, EditorModeRes, EditorPenRes, EditorRejectionRes, EditorSelectionRes,
    EditorStageRes, EditorTool, EditorToolPanels, EditorToolRes, EditorTreeRes,
};
use crate::ui::UiActionMsg;
use crate::ui_panel::UiAction;
use editor_core::axiom_tool::{Axiom, AxiomTool};
use editor_core::constraints::{self, Constraint, ConstraintStatus, PointRef, SolverConfig};
use editor_core::document::{
    Clipboard, EditorDocument, ElementId, ElementKind, EndpointRef, FlipAxis, GridFamilies,
    GridSpec, GuideAxis, Paper,
};
use editor_core::selection::Selection2D;
use editor_core::stage::DesignStage;
use editor_core::tree_sketch;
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
const FLIP_H_ICON: &str = "↔";
const FLIP_V_ICON: &str = "↕";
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

/// El panel izquierdo del editor: ancho acotado y contenido desplazable. El
/// limite se sostiene aunque aparezca otro widget que no se parta.
pub(crate) fn editor_side_panel<R>(
    ctx: &egui::Context,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<egui::containers::scroll_area::ScrollAreaOutput<R>> {
    egui::SidePanel::left("editor_panel")
        .default_width(230.0)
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
    if !mode.0 {
        context_menu.0 = None;
        return Ok(());
    }
    let mut mutated = false;

    editor_side_panel(ctx, |ui| {
        ui.add_space(4.0);
        let current = stage.0.current();
        // UNA fila para todo: las tres herramientas de pliegue y el ARBOL.
        // Hubo una barra de fases aparte y se retiró: el modelo por fases es
        // correcto y se queda por dentro (es lo que atenúa y lo que decide qué
        // panel se ve), pero gastaba una franja de pantalla para enseñar una
        // secuencia que el usuario ya tiene clara. Modelo por dentro, un solo
        // editor por fuera.
        ui.horizontal_wrapped(|ui| {
            let mut tool_button =
                |ui: &mut egui::Ui, which: EditorTool, label: &str, act: UiAction| {
                    let active = current == DesignStage::Pattern && tool.0 == which;
                    if ui.selectable_label(active, label).clicked() {
                        // Elegir una herramienta de pliegue SIGNIFICA querer ajustar
                        // el patrón, así que también sale de la fase árbol. Sin esto
                        // el click no hacía nada visible y parecía roto.
                        writer.write(UiActionMsg(UiAction::StagePattern));
                        writer.write(UiActionMsg(act));
                    }
                };
            tool_button(ui, EditorTool::Select, "Sel (S)", UiAction::ToolSelect);
            tool_button(ui, EditorTool::Draw, "Dibujar (D)", UiAction::ToolDraw);
            tool_button(ui, EditorTool::Axiom, "Axiomas (A)", UiAction::ToolAxiom);
            tool_button(ui, EditorTool::Hand, "Mano (H)", UiAction::ToolHand);
            ui.separator();
            if ui
                .selectable_label(current == DesignStage::Tree, "Arbol (T)")
                .on_hover_text(current_hint(DesignStage::Tree))
                .clicked()
            {
                writer.write(UiActionMsg(UiAction::StageTree));
            }
        });
        ui.separator();

        // Solo lectura (T17.1): el resto del panel se ve pero no se puede tocar. La
        // herramienta y la fase de arriba siguen vivas (mirar no cambia el documento).
        if !session.allows_edits() {
            ui.disable();
        }
        // FASE ÁRBOL (8.10): el panel es SUYO entero. Lo que se quería arreglar
        // es exactamente esto — el árbol vivía apretado entre la pluma y las
        // capas, que no pintan nada mientras describes la forma del modelo.
        if current == DesignStage::Tree {
            if tree_panel(ui, &mut panels.tree, document.0.paper_size()) {
                writer.write(UiActionMsg(UiAction::DesignFromTree));
            }
            ui.add_space(6.0);
            ui.separator();
            let (paper_mutated, paper_reset) = paper_panel(ui, &mut document.0, &mut panels.view.0);
            mutated |= paper_mutated;
            if paper_reset {
                forget_the_old_drawing(
                    &mut rejection.0,
                    &mut feedback.0,
                    &mut focus.0,
                    &mut panels.view.0,
                );
            }
            return;
        }

        // Pluma. Elegir pluma —por BOTÓN o por tecla M/V/X— significa querer
        // DIBUJAR con ella, así que además activa la herramienta Dibujar. Sin
        // esto, cambiar de pluma con la herramienta Seleccionar activa no hacía
        // nada visible: el arrastre seguía siendo rubber-band y parecía que la
        // pluma se hubiera «quedado pegada» en la anterior.
        ui.add_space(6.0);
        ui.label("Pluma");
        ui.horizontal(|ui| {
            let mut choose = |ui: &mut egui::Ui, which: SegmentAssignment, label: &str| {
                if ui.selectable_label(pen.0 == which, label).clicked() {
                    pen.0 = which;
                    writer.write(UiActionMsg(UiAction::ToolDraw));
                }
            };
            choose(ui, SegmentAssignment::Mountain, "Montaña (M)");
            choose(ui, SegmentAssignment::Valley, "Valle (V)");
            choose(ui, SegmentAssignment::Cut, "Corte (X)");
        });
        color_legend(ui);

        // Montes y valles: calcular la asignación (para los patrones que solo traen la
        // estructura, como los PDF de Lang). El cálculo corre en `drive_mv_assign`.
        ui.add_space(6.0);
        ui.separator();
        // Pulsar un sitio del informe lo enfoca y CENTRA el lienzo en él (spec).
        if let Some(p) = crate::mv_assign_ui::mv_assign_panel(
            ui,
            &mut panels.mv,
            &document.0,
            selection.0.selected(),
        ) {
            focus.0 = Some(p);
            panels.view.0 = Some(crate::mv_assign_ui::center_view_on(
                panels.view.0,
                document.0.paper_extent(),
                p,
            ));
        }

        // Axiomas de Huzita-Justin (6.6): visible solo con la herramienta
        // activa. Cambiar de axioma reinicia los picks; el estado y la
        // geometría son PUROS (editor_core::axiom_tool).
        if tool.0 == EditorTool::Axiom {
            ui.add_space(6.0);
            ui.separator();
            axiom_panel(ui, &mut panels.axiom);
        }

        // Papel (7.0): forma y tamaño. Cambiarlo recorta la geometría al nuevo
        // bbox (nunca la borra). Es estado del documento (viaja con el proyecto).
        ui.add_space(6.0);
        ui.separator();
        let (paper_mutated, paper_reset) = paper_panel(ui, &mut document.0, &mut panels.view.0);
        mutated |= paper_mutated;
        if paper_reset {
            forget_the_old_drawing(
                &mut rejection.0,
                &mut feedback.0,
                &mut focus.0,
                &mut panels.view.0,
            );
        }

        // Rejilla configurable (6.4 + 7.1): divisiones, familias y visibilidad.
        ui.add_space(6.0);
        ui.separator();
        mutated |= grid_panel(ui, &mut document.0, &mut panels.grid_view);
        marks_toggle(ui, &mut panels.marks);

        // Capas.
        ui.add_space(6.0);
        ui.separator();
        ui.label("Capas");
        let mut ops: Vec<LayerOp> = Vec::new();
        let active = document.0.active_layer();
        let layer_count = document.0.layers().len();
        for layer in document.0.layers() {
            ui.horizontal(|ui| {
                let mut visible = layer.visible;
                if ui.checkbox(&mut visible, "").on_hover_text("visible").changed() {
                    ops.push(LayerOp::SetVisible(layer.id, visible));
                }
                let mut locked = layer.locked;
                if ui.toggle_value(&mut locked, "B").on_hover_text("bloqueada").changed() {
                    ops.push(LayerOp::SetLocked(layer.id, locked));
                }
                if ui.selectable_label(layer.id == active, &layer.name).clicked() {
                    ops.push(LayerOp::SetActive(layer.id));
                }
                // Eliminar: deshabilitado con una sola capa (el documento
                // siempre necesita una donde dibujar).
                let can_remove = layer_count > 1;
                if ui
                    .add_enabled(can_remove, egui::Button::new("x").small())
                    .on_hover_text("eliminar la capa y su contenido")
                    .on_disabled_hover_text("no se puede eliminar la ultima capa")
                    .clicked()
                {
                    ops.push(LayerOp::Remove(layer.id));
                }
            });
        }
        if ui.button("+ Nueva capa").clicked() {
            ops.push(LayerOp::Add);
        }
        for op in ops {
            let ok = match op {
                LayerOp::SetActive(id) => document.0.set_active_layer(id).is_ok(),
                LayerOp::SetVisible(id, v) => document.0.set_layer_visible(id, v).is_ok(),
                LayerOp::SetLocked(id, l) => document.0.set_layer_locked(id, l).is_ok(),
                LayerOp::Remove(id) => document.0.remove_layer(id).is_ok(),
                LayerOp::Add => {
                    let n = document.0.layers().len() + 1;
                    document.0.add_layer(format!("Capa {n}"));
                    true
                }
            };
            mutated |= ok;
        }

        // Inspector.
        ui.add_space(6.0);
        ui.separator();
        ui.label("Inspector");
        let selected: Vec<ElementId> = selection.0.selected().to_vec();
        match selected.as_slice() {
            [] => {
                ui.weak("Sin selección");
            }
            [id] => {
                mutated |= inspector_single(ui, &mut document.0, *id);
                mutated |= bulk_actions(
                    ui,
                    &mut document.0,
                    &mut selection.0,
                    &mut clipboard.0,
                    vec![*id],
                );
            }
            many => {
                ui.label(format!("{} elementos", many.len()));
                mutated |= bulk_actions(
                    ui,
                    &mut document.0,
                    &mut selection.0,
                    &mut clipboard.0,
                    many.to_vec(),
                );
            }
        }

        // Restricciones paramétricas (6.7): en la herramienta Seleccionar,
        // se construyen desde la selección y se resuelven aquí mismo.
        if tool.0 == EditorTool::Select {
            ui.add_space(6.0);
            ui.separator();
            mutated |=
                constraints_panel(ui, &mut document.0, &selection.0, &mut panels.constraints);
        }
    });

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

/// Panel de la herramienta de AXIOMAS (6.6): selector O1–O7, prompt del
/// siguiente clic, deshacer/reiniciar y estado del último resultado. No muta
/// el documento (la inserción la hace `editor_axiom_input` al completar el
/// axioma); solo dirige el `AxiomTool` puro.
fn axiom_panel(ui: &mut egui::Ui, axiom: &mut EditorAxiomToolRes) {
    ui.label("Axioma");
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
    ui.label("Restricciones");
    let mut mutated = false;
    let mut resolve = false;

    // Lista con estado y borrado.
    let mut remove_idx: Option<usize> = None;
    for i in 0..document.constraints().len() {
        let c = document.constraints()[i];
        ui.horizontal(|ui| {
            let (glyph, color) = status_badge(state.statuses.get(i).copied());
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
fn status_badge(status: Option<ConstraintStatus>) -> (&'static str, egui::Color32) {
    match status {
        None => ("○", egui::Color32::GRAY),
        Some(ConstraintStatus::Satisfied) => (STATUS_DOT, egui::Color32::from_rgb(80, 200, 100)),
        Some(ConstraintStatus::Redundant) => (STATUS_DOT, egui::Color32::from_rgb(230, 200, 60)),
        Some(ConstraintStatus::Violated) => (STATUS_DOT, egui::Color32::from_rgb(230, 80, 60)),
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

/// Leyenda de colores (7.2), convención de ORIPA. Los valores replican las
/// constantes de `editor_ui` (montaña roja, valle azul, corte púrpura,
/// referencia gris, selección verde) — mantener en sincronía si cambian.
fn color_legend(ui: &mut egui::Ui) {
    let item = |ui: &mut egui::Ui, rgb: (u8, u8, u8), label: &str| {
        ui.colored_label(egui::Color32::from_rgb(rgb.0, rgb.1, rgb.2), "\u{25A0}");
        ui.label(label);
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        item(ui, (217, 64, 51), "Montaña");
        item(ui, (51, 115, 229), "Valle");
        item(ui, (158, 89, 217), "Corte");
        item(ui, (140, 140, 148), "Ref.");
        item(ui, (64, 217, 102), "Selección");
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
        ui.spacing_mut().item_spacing.x = 4.0;
        item(ui, (64, 184, 89), "Se aplana");
        item(ui, (255, 153, 26), "No del todo");
        item(ui, (242, 38, 26), "Ángulos desiguales");
    });
    ui.weak("Ninguno impide plegar en 3D: describen si el vértice puede APLANARSE.");
}

/// Iconos de los botones de giro. Con nombre para que un test compruebe que las
/// fuentes de egui TIENEN glifo para ellos: uno sin glifo no da error, se pinta
/// como un cuadro vacío (medido con egui 0.33.3: ↺ y ↻ sí lo tienen).
const ROTATE_CCW_ICON: &str = "↺ 15°";
const ROTATE_CW_ICON: &str = "↻ 15°";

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

/// Panel de PAPEL (7.0): forma (cuadrado/rectángulo) y tamaño. Aplicar recorta
/// la geometría al nuevo bbox (nunca la borra). Un papel poligonal importado se
/// muestra de solo lectura, con la opción de reemplazarlo por cuadrado/rect.
/// Devuelve si mutó el documento.
fn paper_panel(
    ui: &mut egui::Ui,
    document: &mut EditorDocument,
    view: &mut Option<crate::editor_view::EditorView>,
) -> (bool, bool) {
    let mut mutated = false;
    // Empezar de cero limpia TAMBIÉN el diagnóstico del último rechazo: su
    // marcador rosa señala un punto de un dibujo que ya no existe, y dejarlo
    // apuntando al vacío es peor que no señalar nada.
    let mut reset = false;
    ui.label("Papel");
    let (w, h) = document.paper_extent();

    // SIN selector cuadrado/rectángulo (Fase 8): la FORMA del papel no es un
    // ajuste, es el resultado de lo que el usuario recorte con la pluma de corte
    // — un rombo, un octógono o lo que quiera. Aquí solo se fija el TAMAÑO de
    // partida, que es cuadrado porque es lo que se usa en el 99 % del origami.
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
            .button(FLIP_H_ICON)
            .on_hover_text(
                "espejo izquierda-derecha del papel y del dibujo; no cambia montaña por valle (Ctrl+Z lo deshace)",
            )
            .clicked()
        {
            document.flip(FlipAxis::Horizontal);
            mutated = true;
        }
        if ui
            .button(FLIP_V_ICON)
            .on_hover_text(
                "espejo arriba-abajo del papel y del dibujo; no cambia montaña por valle (Ctrl+Z lo deshace)",
            )
            .clicked()
        {
            document.flip(FlipAxis::Vertical);
            mutated = true;
        }
    });

    // GIRO DE LA VISTA, de 15 en 15 grados (ver `EditorView::rotated_by_steps`).
    // Sustituye al tirador de la esquina, que giraba a mano alzada: un ángulo
    // arbitrario no sirve para nada en un patrón. Gira la VISTA, no el dibujo,
    // como girar el papel real sobre la mesa.
    if let Some(v) = view.as_mut() {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.label("Vista");
            if ui.button(ROTATE_CCW_ICON).on_hover_text("gira la vista 15° (Shift+R)").clicked() {
                *v = v.rotated_by_steps(-1);
            }
            if ui.button(ROTATE_CW_ICON).on_hover_text("gira la vista 15° (R)").clicked() {
                *v = v.rotated_by_steps(1);
            }
            if ui.button("0°").on_hover_text("endereza la vista").clicked() {
                *v = v.with_rotation(0.0);
            }
            ui.monospace(format!("{:>4}°", v.rotation_degrees()));
        });
    }

    // EMPEZAR DE CERO: siempre visible — es la red de seguridad de una
    // herramienta destructiva. Deja la hoja en blanco (cuadrada, sin trazos ni
    // guías); la lógica vive en `EditorDocument::reset_to_blank_sheet`, aquí solo
    // se pulsa. La etiqueta dice lo que HACE: borra el dibujo, no solo el papel.
    // Entra en el historial, así que `Ctrl+Z` lo revierte.
    ui.add_space(2.0);
    if ui
        .button("Empezar de cero")
        .on_hover_text(
            "hoja cuadrada en blanco: borra recortes, trazos y guias (Ctrl+Z lo deshace)",
        )
        .clicked()
        && document.reset_to_blank_sheet().is_ok()
    {
        mutated = true;
        reset = true;
    }
    (mutated, reset)
}

/// La casilla «Ver marcas»: oculta los marcadores de fallo del lienzo (vértices que no cumplen
/// y sitios de un aviso) sin tocar el aviso ni el documento. Es de vista.
fn marks_toggle(ui: &mut egui::Ui, marks: &mut crate::final_figure_ui::MarksVisibleRes) {
    ui.checkbox(&mut marks.0, "Ver marcas").on_hover_text(
        "muestra u oculta en el lienzo los marcadores de fallo (vértices que no cumplen y los \
         sitios de un aviso)",
    );
}

/// Panel de REJILLA (6.4 + 7.1): divisiones con x2/÷2 (como ORIPA), familias
/// (H/V, diagonales 45°) cuyos cruces son vértices virtuales snapeables, y
/// mostrar/ocultar (vista). Las divisiones y familias son estado del documento
/// (viajan con el proyecto); la visibilidad es de vista. Devuelve si mutó el
/// documento.
fn grid_panel(
    ui: &mut egui::Ui,
    document: &mut EditorDocument,
    grid_view: &mut EditorGridViewRes,
) -> bool {
    let mut mutated = false;
    ui.horizontal(|ui| {
        ui.label("Rejilla");
        ui.checkbox(&mut grid_view.show, "Ver");
    });
    // «Sin rejilla» (Fase 5, Front E, tarea 5.7): refleja `GridSpec::Off`
    // (Front B, Decisión 1) — un estado EXPLÍCITO del documento, no una
    // cuenta de familias a cero. Presets y control fino se apagan
    // visualmente mientras está activo: tocarlos la reactivaría de todos
    // modos (`set_grid_families` enciende, ver su doc-comment), así que
    // dejarlos habilitados invitaría a una acción que no hace lo que
    // parece.
    let mut off = document.grid_spec() == GridSpec::Off;
    if ui.checkbox(&mut off, "Sin rejilla").changed() {
        document.set_grid_spec(toggled_grid_spec(off));
        mutated = true;
    }
    ui.add_enabled_ui(!off, |ui| {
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
            ui.label("V");
            changed |= ui
                .add(egui::DragValue::new(&mut fams.vertical).range(0..=64))
                .on_hover_text("columnas (lineas verticales); 0 = apagada")
                .changed();
            ui.label("H");
            changed |= ui
                .add(egui::DragValue::new(&mut fams.horizontal).range(0..=64))
                .on_hover_text("filas (lineas horizontales); 0 = apagada")
                .changed();
            ui.label("45");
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

/// El `GridSpec` resultante de (des)marcar «Sin rejilla» (tarea 5.7): apagar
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
    ids: Vec<ElementId>,
) -> bool {
    let mut mutated = false;
    ui.horizontal(|ui| {
        if ui.button("Agrupar").clicked() && document.group(&ids).is_some() {
            mutated = true;
        }
        if ui.button("Desagrupar").clicked() {
            document.ungroup(&ids);
            mutated = true;
        }
    });
    ui.horizontal(|ui| {
        ui.label("Asignar:");
        for (label, a) in [
            ("M", SegmentAssignment::Mountain),
            ("V", SegmentAssignment::Valley),
            ("Corte", SegmentAssignment::Cut),
        ] {
            if ui.button(label).clicked() && document.set_assignment_bulk(&ids, a) > 0 {
                mutated = true;
            }
        }
    });
    // Transformaciones (6.3) alrededor del centro del bbox de la selección:
    // rotar 90° y los dos espejos (la simetría especular es EL gesto de
    // diseño del origami). Las operaciones puras viven en editor_core.
    if let Some(center) = selection_center(document, &ids) {
        ui.horizontal(|ui| {
            ui.label("Transformar:");
            if ui.button("Rotar 90°").clicked()
                && document.rotate_elements(&ids, center, std::f64::consts::FRAC_PI_2) > 0
            {
                mutated = true;
            }
            if ui.button("Espejo |").on_hover_text("reflejar respecto al eje vertical").clicked()
                && document.mirror_elements(
                    &ids,
                    editor_core::document::GuideAxis::Vertical,
                    center.0,
                ) > 0
            {
                mutated = true;
            }
            if ui.button("Espejo —").on_hover_text("reflejar respecto al eje horizontal").clicked()
                && document.mirror_elements(
                    &ids,
                    editor_core::document::GuideAxis::Horizontal,
                    center.1,
                ) > 0
            {
                mutated = true;
            }
        });
    }
    ui.horizontal(|ui| {
        if ui.button("Copiar").clicked() {
            *clipboard = document.copy_elements(&ids);
        }
        if ui.button("Borrar").clicked() && document.delete_elements(&ids) > 0 {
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

/// Panel de la herramienta de ÁRBOL. Devuelve `true` si se pide DISEÑAR.
///
/// El semáforo no lo decide este panel: lo decide `TreeSketch::status`, que es
/// puro y está testeado contra el motor. Aquí solo se pinta. Duplicar la regla
/// «cuándo se puede generar» en la UI es exactamente cómo se acaba con un botón
/// habilitado que revienta al pulsarlo.
fn tree_panel(ui: &mut egui::Ui, tree: &mut EditorTreeRes, paper: f64) -> bool {
    ui.label("Arbol (muñeco de palos)");
    ui.weak(
        "Click en vacio: nueva punta desde el nodo blanco. Click en un nodo: seleccionarlo. Arrastrar: moverlo. Supr: borrarlo.",
    );
    ui.add_space(4.0);

    let status = tree.sketch.status();
    let (color, text) = match &status {
        tree_sketch::SketchStatus::Empty => (
            egui::Color32::GRAY,
            "Dibuja al menos dos nodos: uno por cada punta del modelo.".to_string(),
        ),
        tree_sketch::SketchStatus::Incomplete { unconnected } => (
            egui::Color32::from_rgb(230, 170, 60),
            format!("{unconnected} nodo(s) sueltos: unelos al resto del muñeco."),
        ),
        tree_sketch::SketchStatus::Ready { leaves } => (
            egui::Color32::from_rgb(90, 200, 110),
            format!("Listo: {leaves} puntas. Cada punta sera una solapa del modelo."),
        ),
        tree_sketch::SketchStatus::Invalid { reason } => {
            (egui::Color32::from_rgb(230, 90, 80), reason.clone())
        }
    };
    ui.colored_label(color, text);

    if let Some(err) = &tree.last_error {
        ui.colored_label(egui::Color32::from_rgb(230, 90, 80), err);
    }

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(format!("Nodos: {}", tree.sketch.nodes().len()));
        ui.label(format!("Huesos: {}", tree.sketch.edges().len()));
    });
    ui.weak(format!("Papel actual: {paper:.2} (se usa tal cual para el empaquetado)"));

    ui.add_space(6.0);
    // La frontera REAL, medida y fijada en tests. El semaforo de arriba dice si
    // el ARBOL es valido; esto dice si el motor sabra convertirlo, que es otra
    // pregunta y hoy la respuesta es «casi nunca». Callarlo seria vender humo.
    ui.colored_label(
        egui::Color32::from_rgb(230, 170, 60),
        "El diseño automatico esta INCOMPLETO: hoy solo convierte la estrella de 4 puntas. Los demas arboles fallan con motivo.",
    );
    ui.add_space(4.0);
    let generate = ui
        .add_enabled(status.is_ready(), egui::Button::new("Generar patron"))
        .on_hover_text(
            "Empaqueta las puntas en el papel y rellena con la molecula universal. La escala que encuentra es una COTA INFERIOR del optimo: el empaquetado optimo es NP-duro.",
        )
        .clicked();

    if ui.button("Borrar arbol").clicked() {
        tree.sketch = tree_sketch::TreeSketch::new();
        tree.selected = None;
        tree.last_error = None;
    }
    generate
}

/// Pista de una fase, para el tooltip del botón. La fase sigue existiendo en el
/// modelo aunque ya no tenga barra propia.
fn current_hint(s: DesignStage) -> &'static str {
    s.hint()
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
                    mutado = super::paper_panel(ui, &mut doc, &mut None).0;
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
    /// patrones): el control «Sin rejilla» del panel de rejilla apaga por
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
            for icono in [
                FLIP_H_ICON,
                FLIP_V_ICON,
                STATUS_DOT,
                ROTATE_CCW_ICON,
                ROTATE_CW_ICON,
                MORE_ACTIONS_ICON,
                CLOSE_ICON,
            ] {
                for c in icono.chars() {
                    let tiene = ctx.fonts_mut(|f| f.has_glyph(&egui::FontId::default(), c));
                    assert!(tiene, "sin glifo en las fuentes de egui: {c} (U+{:04X})", c as u32);
                }
            }
        });
    }
}

#[cfg(test)]
mod marks_toggle_tests {
    use super::*;
    use crate::final_figure_ui::MarksVisibleRes;

    fn frame(
        ctx: &egui::Context,
        input: egui::RawInput,
        marks: &mut MarksVisibleRes,
    ) -> egui::Rect {
        let mut rect = egui::Rect::NOTHING;
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.horizontal(|ui| {
                    marks_toggle(ui, marks);
                    rect = ui.min_rect();
                });
            });
        });
        rect
    }

    /// GARANTIZA (#20): un clic en «Ver marcas» las apaga y otro las vuelve a encender.
    #[test]
    fn clicking_the_checkbox_flips_the_marks() {
        let ctx = egui::Context::default();
        let mut marks = MarksVisibleRes::default();
        assert!(marks.0, "visibles por defecto");
        let rect = frame(&ctx, egui::RawInput::default(), &mut marks);
        let at = rect.left_center() + egui::vec2(6.0, 0.0);
        for round in 0..2 {
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            // Un fotograma por evento: egui decide el clic con el estado del anterior.
            for event in [egui::Event::PointerMoved(at), button(true), button(false)] {
                frame(
                    &ctx,
                    egui::RawInput { events: vec![event], ..Default::default() },
                    &mut marks,
                );
            }
            assert_eq!(marks.0, round == 1, "tras el clic {}", round + 1);
        }
    }
}
