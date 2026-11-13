//! Interfaz de la figura final (cambio `estado-plano-con-capas`, F3-C2): el panel del 3D, el
//! aviso de por qué no hay figura y el resaltado del error en el patrón 2D.
//!
//! * [`final_figure_panel`] (egui, solo en la vista 3D): el conmutador «Ver la figura final», el
//!   modo de capas («Grosor real» / «Capas separadas (×20)»), «Calculando la figura…» mientras el
//!   motor trabaja y, si no hay figura, el aviso con los sitios culpables y «Ver en el patrón».
//! * [`draw_figure_failure_2d`] (gizmos, solo en el editor 2D): marca en rojo los sitios del
//!   patrón donde el motor localizó el error, mientras el patrón siga siendo el que falló.
//! * [`figure_focus_on_enter`]: «Ver en el patrón» lleva al 2D con ese sitio enfocado.
//!
//! Dos casos con textos distintos (ver `Blame`): «el patrón tiene un error aquí» (culpa del
//! dibujo) frente a «no hemos podido calcularlo» (límite del motor: no se culpa a quien dibuja).

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use figure_protocol::{CulpritGeom, PhaseTag};

use crate::appearance::{ModeKind, RenderAppearance, ViewMode};
use crate::appearance_render::AppearanceStatus;
use crate::editor_ui::{EditorDocumentRes, EditorFocusRes, EditorModeRes, EditorViewRes};
use crate::final_figure::{Blame, FigureFailure, FigureState, FinalFigureRes};
use crate::final_figure_mesh::LayerMode;
use crate::ui::UiActionMsg;
use crate::ui_panel::UiAction;

/// Cuántos sitios se listan en el panel (el resto se resume: todos van marcados en el patrón).
const MAX_LISTED: usize = 6;

/// Nombre llano de cada fase del cálculo.
pub fn phase_label(phase: PhaseTag) -> &'static str {
    match phase {
        PhaseTag::Overlay => "dibujando el mapa de capas",
        PhaseTag::Problem => "planteando las restricciones",
        PhaseTag::Seed => "sembrando la solución",
        PhaseTag::InitialAssignment => "asignando capas",
        PhaseTag::Components => "separando zonas",
        PhaseTag::Search => "buscando el orden de las capas",
        PhaseTag::Figure => "construyendo la figura",
        PhaseTag::Verify => "comprobando que no se atraviesa",
    }
}

/// Qué pidió el usuario en el panel.
enum PanelAction {
    /// «Ver en el patrón», con el punto a enfocar si lo hay.
    ViewInPattern(Option<(f64, f64)>),
}

/// El panel de la figura final, anclado arriba a la izquierda de la vista 3D.
pub fn final_figure_panel(
    mut contexts: EguiContexts,
    mode: Res<EditorModeRes>,
    mut figure: ResMut<FinalFigureRes>,
    mut appearance: ResMut<RenderAppearance>,
    status: Res<AppearanceStatus>,
    mut writer: MessageWriter<UiActionMsg>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    if mode.0 {
        return Ok(()); // en el editor 2D la figura no se enseña
    }
    let mut action = None;
    egui::Window::new("Figura final")
        .anchor(egui::Align2::LEFT_TOP, [8.0, 44.0])
        .resizable(false)
        .default_width(280.0)
        .show(ctx, |ui| {
            ui.set_max_width(300.0);
            ui.checkbox(&mut figure.show, "Ver la figura final").on_hover_text(
                "el papel plegado plano, calculado con sus capas, en lugar del plegado animado",
            );
            if figure.show {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut figure.layer_mode, LayerMode::RealThickness, "Grosor real");
                    ui.radio_value(
                        &mut figure.layer_mode,
                        LayerMode::Separated,
                        "Capas separadas (×20)",
                    );
                });
            }
            ui.separator();
            let current = figure.current_hash;
            match &figure.state {
                FigureState::Computing { phase, .. } => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Calculando la figura…");
                    });
                    if let Some(phase) = phase {
                        ui.weak(phase_label(*phase));
                    }
                    // Sin entrada del usuario egui no repintaría y el aviso se quedaría quieto.
                    ctx.request_repaint_after(std::time::Duration::from_millis(200));
                }
                FigureState::Ready { hash, mesh } if Some(*hash) == current => {
                    ui.label(format!(
                        "Figura lista: {} capas, {} triángulos.",
                        mesh.stats.max_k + 1,
                        mesh.triangles.len()
                    ));
                    if let Some(strain) =
                        mesh.bar_strain.filter(|s| *s > engine::physics::DISTORTION_WARNING)
                    {
                        ui.colored_label(
                            egui::Color32::from_rgb(255, 166, 26),
                            format!("La figura estira el papel un {:.1} %.", strain * 100.0),
                        );
                    }
                }
                FigureState::Failed { hash, failure } if Some(*hash) == current => {
                    action = failure_ui(ui, failure);
                }
                // Reposo o figura de un patrón anterior: en cuanto el sistema lo vea, calcula.
                _ => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Calculando la figura…");
                    });
                    ctx.request_repaint_after(std::time::Duration::from_millis(200));
                }
            }
            ui.separator();
            // Se edita una COPIA y solo se escribe si algo cambió: así el recurso no se marca
            // como modificado cada fotograma.
            let mut edited = appearance.clone();
            appearance_section(ui, &mut edited, figure.displayed, status.max_layers);
            if edited != *appearance {
                *appearance = edited;
            }
        });
    if let Some(PanelAction::ViewInPattern(point)) = action {
        figure.focus_on_enter = point;
        writer.write(UiActionMsg(UiAction::ToggleEditor));
    }
    Ok(())
}

/// Un cuadrito de color de la leyenda.
fn swatch(ui: &mut egui::Ui, [r, g, b]: [u8; 3]) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 2.0, egui::Color32::from_rgb(r, g, b));
    ui.painter().rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0_f32, egui::Color32::from_gray(90)),
        egui::StrokeKind::Inside,
    );
}

/// «Aspecto del papel»: selector de modo, ajustes del modo y leyenda. Solo toca la apariencia
/// (recurso de la app): nada de esto modifica el documento ni se guarda en el `.origami`.
fn appearance_section(
    ui: &mut egui::Ui,
    appearance: &mut RenderAppearance,
    figure_displayed: bool,
    max_layers: Option<u32>,
) {
    egui::CollapsingHeader::new("Aspecto del papel").default_open(false).show(ui, |ui| {
        ui.weak("Solo cambia cómo se ve; no modifica el patrón ni se guarda en el archivo.");
        for mode in ViewMode::ALL {
            let reason = RenderAppearance::unavailable_reason(mode, figure_displayed);
            let response = ui.add_enabled(
                reason.is_none(),
                egui::RadioButton::new(appearance.mode == mode, mode.label()),
            );
            if response.clicked() {
                appearance.mode = mode;
            }
            if let Some(reason) = reason {
                response.on_disabled_hover_text(reason);
            }
        }
        let mode = appearance.mode;
        ui.label(mode.explanation());
        if let Some(reason) = RenderAppearance::unavailable_reason(mode, figure_displayed) {
            ui.colored_label(egui::Color32::from_rgb(255, 166, 26), reason);
        }
        let kind = match mode.kind() {
            ModeKind::Physical => "Refleja la geometría del papel.",
            ModeKind::Illustrative => "Ilustrativo: ayuda a leer, no mide.",
        };
        if mode != ViewMode::Natural {
            ui.weak(kind);
        }
        match mode {
            ViewMode::FrontBack => {
                ui.horizontal(|ui| {
                    ui.label("Anverso");
                    ui.color_edit_button_srgb(&mut appearance.front_color);
                    ui.label("Reverso");
                    ui.color_edit_button_srgb(&mut appearance.back_color);
                });
                ui.checkbox(&mut appearance.shade_front_back, "Con luz difusa (se lee el relieve)");
            }
            ViewMode::FaceOrientation => {
                ui.add(egui::Slider::new(&mut appearance.ambient, 0.0..=1.0).text("Ambiente"));
                ui.add(egui::Slider::new(&mut appearance.diffuse, 0.0..=1.0).text("Difusa"));
            }
            ViewMode::LayerAlpha => {
                ui.add(
                    egui::Slider::new(&mut appearance.alpha_per_layer, 0.02..=0.9)
                        .text("Opacidad por capa"),
                );
            }
            ViewMode::LayerDensity | ViewMode::Natural => {}
        }
        if mode != ViewMode::Natural && ui.small_button("Valores iniciales").clicked() {
            *appearance = RenderAppearance { mode, ..RenderAppearance::default() };
        }
        // Leyenda: solo de lo que de verdad se está pintando.
        if appearance.effective_mode(figure_displayed) == mode && mode != ViewMode::Natural {
            ui.separator();
            if mode.needs_figure() {
                match max_layers {
                    Some(max) => ui.label(format!("Máximo en esta figura: {max} capas.")),
                    None => ui.label("Calculando las capas…"),
                };
            }
            for entry in crate::appearance::legend(appearance, mode, max_layers) {
                ui.horizontal(|ui| {
                    swatch(ui, entry.color);
                    ui.label(entry.label);
                });
            }
            if mode.needs_figure() {
                ui.weak("El color indica cuántas capas hay, no cuál está encima.");
            }
        }
    });
}

/// El aviso de por qué no hay figura. Devuelve lo que pidió el usuario.
fn failure_ui(ui: &mut egui::Ui, failure: &FigureFailure) -> Option<PanelAction> {
    let (color, head) = match failure.blame {
        Blame::Pattern => (egui::Color32::from_rgb(235, 90, 80), "El patrón tiene un error"),
        Blame::Engine => (egui::Color32::from_rgb(255, 166, 26), "No hemos podido calcularlo"),
    };
    ui.colored_label(color, egui::RichText::new(head).strong());
    ui.label(&failure.summary);
    let mut action = None;
    for item in failure.items.iter().take(MAX_LISTED) {
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("• {}", item.text)).on_hover_text(&item.detail);
            if let Some(p) = item.focus_point() {
                if ui.small_button("Ver").on_hover_text("lleva al patrón, a este sitio").clicked()
                {
                    action = Some(PanelAction::ViewInPattern(Some(p)));
                }
            } else {
                ui.weak("(sin ubicación)");
            }
        });
    }
    if failure.items.len() > MAX_LISTED {
        ui.weak(format!(
            "… y {} más (todos están marcados en el patrón)",
            failure.items.len() - MAX_LISTED
        ));
    }
    if failure.blame == Blame::Pattern
        && ui
            .button("Ver en el patrón")
            .on_hover_text("abre el editor con el error marcado")
            .clicked()
    {
        let first = failure.items.iter().find_map(|i| i.focus_point());
        action = Some(PanelAction::ViewInPattern(first));
    }
    action
}

/// En el editor 2D: marca los sitios culpables mientras el patrón siga siendo el que falló.
pub fn draw_figure_failure_2d(
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    figure: Res<FinalFigureRes>,
    time: Res<Time>,
    mut gizmos: Gizmos,
) {
    if !mode.0 {
        return;
    }
    let FigureState::Failed { hash, failure } = &figure.state else {
        return;
    };
    if failure.blame != Blame::Pattern || Some(*hash) != figure.current_hash {
        return;
    }
    let size = document.0.paper_size() as f32;
    let lift = Vec3::Y * (size * 0.003);
    let radius = size * 0.012;
    let pulse = 0.65 + 0.35 * (time.elapsed_secs() * 4.0).sin().abs();
    let fade = 0.5 * (1.0 - pulse);
    let color = Color::srgb(1.0, 0.2 + fade, 0.2 + fade);
    let at = |p: &[f64; 2]| crate::editor::paper_point_to_render((p[0], p[1])) + lift;
    for item in &failure.items {
        match &item.geom {
            CulpritGeom::Point(p) => {
                let c = at(p);
                gizmos.sphere(c, radius, color);
                gizmos.line(c - Vec3::X * radius * 1.8, c + Vec3::X * radius * 1.8, color);
                gizmos.line(c - Vec3::Z * radius * 1.8, c + Vec3::Z * radius * 1.8, color);
            }
            CulpritGeom::Segment([a, b]) => {
                gizmos.line(at(a), at(b), color);
                gizmos.sphere(at(a), radius * 0.6, color);
                gizmos.sphere(at(b), radius * 0.6, color);
            }
            CulpritGeom::Polygon(points) => {
                for (i, p) in points.iter().enumerate() {
                    gizmos.line(at(p), at(&points[(i + 1) % points.len()]), color);
                }
            }
            CulpritGeom::None => {}
        }
    }
}

/// Al llegar al editor desde «Ver en el patrón»: enfoca el sitio (cruz del foco) y centra la
/// vista en él, conservando el zoom y el giro. Se consume una vez.
pub fn figure_focus_on_enter(
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    mut figure: ResMut<FinalFigureRes>,
    mut focus: ResMut<EditorFocusRes>,
    mut view: ResMut<EditorViewRes>,
) {
    if !mode.0 || figure.focus_on_enter.is_none() {
        return;
    }
    let Some(point) = figure.focus_on_enter.take() else {
        return;
    };
    focus.0 = Some(point);
    let v =
        view.0.unwrap_or_else(|| crate::editor_view::EditorView::reset(document.0.paper_extent()));
    let delta = (point.0 - v.center.0, point.1 - v.center.1);
    view.0 = Some(v.pan(delta, document.0.paper_extent()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use editor_core::document::EditorDocument;

    /// GARANTIZA: cada fase del cálculo tiene un nombre llano distinto y no vacío.
    #[test]
    fn every_phase_has_its_own_plain_label() {
        let all = [
            PhaseTag::Overlay,
            PhaseTag::Problem,
            PhaseTag::Seed,
            PhaseTag::InitialAssignment,
            PhaseTag::Components,
            PhaseTag::Search,
            PhaseTag::Figure,
            PhaseTag::Verify,
        ];
        let labels: std::collections::HashSet<_> = all.iter().map(|p| phase_label(*p)).collect();
        assert_eq!(labels.len(), all.len());
    }

    /// GARANTIZA: «Ver en el patrón» enfoca el sitio y lo consume UNA vez; en la vista 3D no
    /// hace nada (el foco espera a llegar al editor).
    #[test]
    fn focus_on_enter_applies_once_and_only_in_the_editor() {
        let mut world = World::new();
        world.insert_resource(EditorModeRes(false));
        world.insert_resource(EditorDocumentRes(EditorDocument::default()));
        let mut figure = FinalFigureRes::default();
        figure.focus_on_enter = Some((0.25, 0.75));
        world.insert_resource(figure);
        world.init_resource::<EditorFocusRes>();
        world.init_resource::<EditorViewRes>();
        world.run_system_once(figure_focus_on_enter).unwrap();
        assert!(world.resource::<EditorFocusRes>().0.is_none(), "en 3D espera");
        assert!(world.resource::<FinalFigureRes>().focus_on_enter.is_some());
        world.resource_mut::<EditorModeRes>().0 = true;
        world.run_system_once(figure_focus_on_enter).unwrap();
        assert_eq!(world.resource::<EditorFocusRes>().0, Some((0.25, 0.75)));
        assert!(world.resource::<EditorViewRes>().0.is_some(), "la vista se centra");
        assert!(world.resource::<FinalFigureRes>().focus_on_enter.is_none(), "consumido");
    }
}
