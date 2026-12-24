//! Interfaz del plegado completo (cambio `estado-plano-con-capas`): el panel «Plegado» del 3D, los
//! avisos de por qué no hay pista y el resaltado del problema en el patrón 2D.
//!
//! * [`fold_panel`] (egui, solo en la vista 3D): «Calculando el plegado completo…» con su
//!   progreso, el aviso de traspaso en la zona marcada, el aviso de error del patrón o de plegado
//!   completo no disponible (con «Ver en el patrón») y «Aspecto del papel».
//! * [`draw_figure_failure_2d`] (gizmos, solo en el editor 2D): marca los sitios del patrón donde
//!   está el problema (rojo si es un error del dibujo, ámbar si es un límite del plegado).
//! * [`figure_focus_on_enter`]: «Ver en el patrón» lleva al 2D con ese sitio enfocado.
//!
//! Dos casos con textos distintos (ver `Notice`): «el patrón tiene un error aquí» (culpa del
//! dibujo) frente a «el plegado completo todavía no está disponible» (límite nuestro: no se culpa
//! a quien dibuja). No hay botón ni vista aparte de la figura final: es lo que se ve con la
//! barra al 100 %.

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use figure_protocol::{CulpritGeom, PhaseTag};

use crate::appearance::{
    is_translucent, LayerSupport, ModeKind, RenderAppearance, ViewMode, MIN_PAPER_OPACITY,
};
use crate::appearance_render::AppearanceStatus;
use crate::editor_ui::{EditorDocumentRes, EditorFocusRes, EditorModeRes, EditorViewRes};
use crate::final_figure::{notice, FailureItem, FigureFailure, FinalFigureRes, Notice};
use crate::layers_job::{press_calculate, LayerData, LayersJob};
use crate::mv_assign_ui::MvAssignRes;
use crate::track_stages::{penetration_note, penetration_summary};
use crate::track_systems::TrackCache;
use crate::ui::UiActionMsg;
use crate::ui_panel::UiAction;

/// Cuántos sitios se listan en el panel (el resto se resume: todos van marcados en el patrón).
const MAX_LISTED: usize = 6;

/// Nota bajo el color de «Densidad de capas»: qué es exacto y cuándo cambia el tono.
const DENSITY_NOTE: &str = "Exacto en cada estado plano: el papel sin plegar (1 capa), cada \
     pliegue completado y la figura final. Mientras se pliega, cada zona conserva el tono del \
     último pliegue completado y cambia al final de cada etapa.";

/// Nota bajo la leyenda de «Número de capas por color».
const LAYER_COLOR_NOTE: &str = "Color = número de capas de la zona en el último pliegue \
     completado, igual por el anverso y por el reverso: cambia al completarse cada pliegue. No \
     dice cuál capa está encima.";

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
        // Las del calculo de montes y valles guiado por roles (el lote 10 las muestra).
        PhaseTag::Tables => "estudiando cada vértice",
        PhaseTag::Encode => "planteando el problema",
        PhaseTag::Sat => "eligiendo qué se pliega",
        PhaseTag::Global => "comprobando el orden de las capas",
    }
}

/// Tono de un aviso (el color con que se pinta).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Error del dibujo.
    Error,
    /// Límite del plegado: no es culpa del dibujo.
    Warning,
    /// Calculando.
    Info,
}

/// Título y tono de un aviso.
pub fn notice_title(notice: &Notice) -> (String, Tone) {
    match notice {
        Notice::Computing { stage: Some((k, n)), .. } => {
            (format!("Calculando el plegado: etapa {k} de {n}"), Tone::Info)
        }
        Notice::Computing { .. } => ("Calculando el plegado completo…".to_string(), Tone::Info),
        Notice::PatternError(_) => ("El patrón tiene un error".to_string(), Tone::Error),
        Notice::Approximate { .. } => ("Plegado aproximado".to_string(), Tone::Warning),
        Notice::StageFailed { .. } => ("Plegado parcial".to_string(), Tone::Warning),
        Notice::ApproxStages { .. } => ("Etapas aproximadas".to_string(), Tone::Warning),
    }
}

/// Lo que hay que marcar en el patrón 2D: el tono y los sitios localizados del aviso del patrón
/// de ahora (`None` si no hay nada que marcar).
pub fn marks(figure: &FinalFigureRes) -> Option<(Tone, &[FailureItem])> {
    match notice(&figure.state, &figure.track, figure.current_hash)? {
        Notice::PatternError(failure) => Some((Tone::Error, &failure.items)),
        Notice::Approximate { items, .. }
        | Notice::StageFailed { items, .. }
        | Notice::ApproxStages { items, .. }
            if !items.is_empty() =>
        {
            Some((Tone::Warning, items))
        }
        _ => None,
    }
}

/// «Ver marcas»: si se pintan los marcadores de fallo del lienzo 2D. Es de VISTA (no viaja con
/// el proyecto) y nace VISIBLE; se reinicia con la sesión.
#[derive(Resource)]
pub struct MarksVisibleRes(pub bool);

impl Default for MarksVisibleRes {
    fn default() -> Self {
        MarksVisibleRes(true)
    }
}

/// Lo que hay que PINTAR del aviso de la figura: lo de [`marks`] salvo que «Ver marcas» esté
/// apagado.
pub fn visible_marks(figure: &FinalFigureRes, visible: bool) -> Option<(Tone, &[FailureItem])> {
    if !visible {
        return None;
    }
    marks(figure)
}

fn tone_color(tone: Tone, p: &crate::theme::Palette) -> egui::Color32 {
    match tone {
        Tone::Error => p.error,
        Tone::Warning => p.warning,
        Tone::Info => p.text,
    }
}

/// Qué pidió el usuario en el panel.
enum PanelAction {
    /// «Ver en el patrón», con el punto a enfocar si lo hay.
    ViewInPattern(Option<(f64, f64)>),
    /// «Cancelar» el cálculo en marcha.
    Cancel,
    /// «Calcular de nuevo» lo que se canceló.
    Restart,
    /// «Ir al editor» desde «Faltan los montes y valles»: llega a un editor limpio.
    GoAssign,
}

/// Lo que el panel dice cuando el 3D enseña un modelo que no es el patrón del editor.
fn foreign_note(kind: crate::build_task::ForeignModel) -> String {
    format!(
        "Estás viendo {}, no tu patrón. Para ver el tuyo, vuelve al editor y pulsa Simular en 3D.",
        kind.label()
    )
}

/// Prepara el editor para ASIGNAR: olvida el rechazo y el foco de un intento anterior (si no, el
/// «Detalle del aviso» y la cruz de otro dibujo se quedan colgados) y la nota vieja de la barra.
fn go_assign(
    figure: &mut FinalFigureRes,
    rejection: &mut crate::editor_ui::EditorRejectionRes,
    focus: &mut EditorFocusRes,
    feedback: &mut crate::editor_ui::EditorFeedbackRes,
) {
    figure.focus_on_enter = None;
    rejection.0 = None;
    focus.0 = None;
    feedback.0 = crate::editor::BuildFeedback::Idle;
}

/// El aviso de que el plegado se muestra sin afinar por ser demasiado caro de afinar.
pub const REFINEMENT_COST_NOTICE: &str =
    "Se muestra el plegado sin afinar: con este patrón, afinarlo tardaría demasiado.";

/// El aviso de coste del panel, si toca: se descartó el afinado por caro (`skipped_for_cost`) y
/// no manda la pista (`drives`). Con la pista al mando la barra recorre el plegado certificado y
/// no hay nada «sin afinar» que decir.
pub fn refinement_cost_notice(skipped_for_cost: bool, drives: bool) -> Option<&'static str> {
    (skipped_for_cost && !drives).then_some(REFINEMENT_COST_NOTICE)
}

/// El panel «Plegado», arriba a la derecha de la vista 3D: donde el resto de pestañas tienen
/// sus propiedades.
#[allow(clippy::too_many_arguments)]
pub fn fold_panel(
    mut contexts: EguiContexts,
    mode: Res<EditorModeRes>,
    mut figure: ResMut<FinalFigureRes>,
    mut appearance: ResMut<RenderAppearance>,
    status: Res<AppearanceStatus>,
    mut layers_job: ResMut<LayersJob>,
    cache: Res<TrackCache>,
    document: Res<EditorDocumentRes>,
    mut mv: ResMut<MvAssignRes>,
    built: Res<crate::build_task::Built3dRes>,
    mut rejection: ResMut<crate::editor_ui::EditorRejectionRes>,
    mut focus: ResMut<EditorFocusRes>,
    mut feedback: ResMut<crate::editor_ui::EditorFeedbackRes>,
    mut writer: MessageWriter<UiActionMsg>,
    physics: Res<crate::app::PhysicsSessionRes>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    if mode.0 {
        return Ok(()); // en el editor 2D no hay plegado que enseñar
    }
    let cost_notice = refinement_cost_notice(
        physics.0.as_ref().is_some_and(|v| v.refinement_skipped_for_cost()),
        figure.drives,
    );
    let mut action = None;
    // Lo que el panel cambia en el recurso se decide con COPIAS y se escribe al final, solo si
    // cambió: así el recurso no se marca como modificado cada fotograma.
    let cancelled = figure.cancelled_hash.is_some() && figure.cancelled_hash == figure.current_hash;
    let mut mark_penetration = figure.mark_penetration;
    egui::Window::new(egui::RichText::new("Plegado").text_style(egui::TextStyle::Body).strong())
        .anchor(egui::Align2::RIGHT_TOP, [-12.0, 52.0])
        .resizable(false)
        .default_width(280.0)
        .show(ctx, |ui| {
            ui.set_max_width(300.0);
            // Lo que se ve NO es el patrón del editor: el panel lo dice y no habla de él.
            let foreign = built.foreign();
            if let Some(kind) = foreign {
                ui.label(foreign_note(kind));
                ui.separator();
            }
            let current_notice = if foreign.is_some() {
                None
            } else {
                notice(&figure.state, &figure.track, figure.current_hash)
            };
            if let Some(n) = current_notice {
                let (title, tone) = notice_title(&n);
                match n {
                    Notice::Computing { progress, phase, stage } => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(&title);
                        });
                        ui.add(egui::ProgressBar::new(progress).desired_width(220.0));
                        if let Some(phase) = phase {
                            ui.weak(phase_label(phase));
                        }
                        if stage.is_some() {
                            ui.weak(
                                "Es un cálculo único (puede tardar unos minutos): se guarda \
                                 mientras el patrón no cambie.",
                            );
                        }
                        ui.weak(
                            "Mientras se calcula, la barra muestra una vista previa APROXIMADA \
                             (puede plegar unos lados más que otros). Al terminar, recorre el \
                             plegado exacto.",
                        );
                        if ui
                            .small_button("Cancelar")
                            .on_hover_text(
                                "detiene el cálculo; la barra sigue con el plegado de siempre",
                            )
                            .clicked()
                        {
                            action = Some(PanelAction::Cancel);
                        }
                        // Sin entrada del usuario egui no repintaría y el aviso se quedaría quieto.
                        ctx.request_repaint_after(std::time::Duration::from_millis(200));
                    }
                    Notice::PatternError(failure) => {
                        // La misma deteccion que el panel 2D, sin marcar el recurso cada frame.
                        let unassigned =
                            mv.bypass_change_detection().doc_looks_unassigned(&document.0);
                        action = pattern_error_ui(ui, &title, tone, failure, unassigned);
                    }
                    Notice::Approximate { summary, items } => {
                        action = notice_ui(ui, &title, tone, summary, items, false);
                        if cancelled && ui.small_button("Calcular de nuevo").clicked() {
                            action = Some(PanelAction::Restart);
                        }
                    }
                    Notice::StageFailed { summary, items }
                    | Notice::ApproxStages { summary, items } => {
                        action = notice_ui(ui, &title, tone, summary, items, !items.is_empty());
                    }
                }
                ui.separator();
            }
            if let Some(text) = cost_notice {
                ui.weak(text);
                ui.separator();
            }
            // El traspaso: una línea discreta (no un aviso fijo, ni color) con las etapas en las
            // que el papel se cruza; el rojo sobre el papel es solo la casilla de diagnóstico,
            // apagada por defecto. Las etapas aproximadas ya llevan su aviso y no se cuentan.
            let track = figure.drives.then(|| figure.playable_track()).flatten().map(|(t, _)| &**t);
            let measured = track.is_some_and(|t| penetration_summary(&t.metrics).is_some());
            if measured {
                if let Some(text) = track.and_then(penetration_line) {
                    ui.small(text);
                }
                ui.checkbox(&mut mark_penetration, "Marcar traspaso").on_hover_text(
                    "diagnóstico: pinta en rojo, sobre el papel, lo que se atraviesa en el \
                     fotograma que se ve. En la figura final no ocurre.",
                );
                ui.separator();
            }
            // Se edita una COPIA y solo se escribe si algo cambió: así el recurso no se marca
            // como modificado cada fotograma.
            let mut edited = appearance.clone();
            // Los modos que pintan el papel de la pista publican su máximo aparte; con la figura
            // final a la vista (la densidad al 100 %) vale el de la figura.
            let max_layers = match edited.mode {
                ViewMode::LayerColor => status.layer_color_max,
                ViewMode::LayerDensity => status.layer_color_max.or(status.max_layers),
                _ => status.max_layers,
            };
            let layer_data = layers_job.status(&cache, figure.current_hash);
            let mut calculate = false;
            appearance_section(
                ui,
                &mut edited,
                figure.layers,
                max_layers,
                layer_data,
                &mut calculate,
            );
            if let (true, Some(hash)) = (calculate, figure.current_hash) {
                // El único sitio donde el panel escribe la tarea: al pulsar, no cada fotograma.
                press_calculate(&mut edited, &mut layers_job, hash);
            }
            if edited != *appearance {
                *appearance = edited;
            }
        });
    if mark_penetration != figure.mark_penetration {
        figure.mark_penetration = mark_penetration;
    }
    match action {
        Some(PanelAction::ViewInPattern(point)) => {
            figure.focus_on_enter = point;
            writer.write(UiActionMsg(UiAction::ToggleEditor));
        }
        Some(PanelAction::GoAssign) => {
            go_assign(&mut figure, &mut rejection, &mut focus, &mut feedback);
            writer.write(UiActionMsg(UiAction::ToggleEditor));
        }
        Some(PanelAction::Cancel) => figure.cancel_by_user(),
        Some(PanelAction::Restart) => figure.restart(),
        None => {}
    }
    Ok(())
}

/// La línea del panel sobre el traspaso: por etapas si la pista las tiene; con una sola etapa, el
/// porcentaje de fotogramas. `None` si no hay nada que decir (o solo hay traspaso en etapas
/// aproximadas, que ya llevan su aviso).
fn penetration_line(track: &engine::fold_track::FoldTrack) -> Option<String> {
    if track.metrics.stages < 2 {
        penetration_summary(&track.metrics)
    } else {
        penetration_note(track)
    }
}

/// Un cuadrito de color de la leyenda.
fn swatch(ui: &mut egui::Ui, [r, g, b]: [u8; 3]) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 2.0, egui::Color32::from_rgb(r, g, b));
    ui.painter().rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0_f32, crate::theme::of(ui.ctx()).line),
        egui::StrokeKind::Inside,
    );
}

/// ¿Es un modo que cuenta capas (el grupo «Capas» del panel)?
fn is_layer_mode(mode: ViewMode) -> bool {
    mode.needs_track_layers() || mode.needs_figure()
}

/// Un botón de opción del selector de modo, deshabilitado con su motivo si no está disponible.
fn mode_radio(
    ui: &mut egui::Ui,
    appearance: &mut RenderAppearance,
    mode: ViewMode,
    support: LayerSupport,
) {
    let reason = RenderAppearance::unavailable_reason(mode, support);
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

/// «Aspecto del papel»: selector de modo, ajustes del modo y leyenda. Solo toca la apariencia
/// (recurso de la app): nada de esto modifica el documento ni se guarda en el `.origami`.
fn appearance_section(
    ui: &mut egui::Ui,
    appearance: &mut RenderAppearance,
    support: LayerSupport,
    max_layers: Option<u32>,
    layer_data: LayerData,
    calculate: &mut bool,
) {
    egui::CollapsingHeader::new("Aspecto del papel").default_open(false).show(ui, |ui| {
        ui.weak("Solo cambia cómo se ve; no modifica el patrón ni se guarda en el archivo.");
        // Los modos que no son de capas, siempre a mano: la barra y el papel no esperan a nada.
        for mode in ViewMode::ALL.into_iter().filter(|m| !is_layer_mode(*m)) {
            mode_radio(ui, appearance, mode, support);
        }
        ui.separator();
        // Todo lo que cuenta capas va junto, bajo la acción bajo demanda: calcular las capas es
        // trabajo opcional que se hace en segundo plano (`layers_job`).
        ui.label(egui::RichText::new("Capas").strong());
        let calculating =
            layer_data == LayerData::Calculating || support == LayerSupport::Calculating;
        if calculating {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak("Calculando capas…");
            });
            // Sin entrada del usuario egui no repintaría y el aviso se quedaría quieto.
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        } else if layer_data == LayerData::Ready {
            ui.weak("Capas calculadas.");
        } else {
            let can = support != LayerSupport::NeedsCompleteFold;
            let button = ui.add_enabled(can, egui::Button::new("Calcular capas"));
            if button.clicked() {
                *calculate = true;
            }
            if can {
                button.on_hover_text(
                    "calcula cuántas capas hay en cada zona del plegado, en segundo plano: el \
                     plegado y la barra no esperan. Se calcula una sola vez por patrón.",
                );
            } else {
                button.on_disabled_hover_text(
                    "Necesita el plegado completo del patrón, que ahora no está disponible.",
                );
            }
        }
        // El interruptor del sombreado por capas (es el modo «Densidad de capas»): apagado
        // devuelve el modo de antes. Encendido siempre se puede apagar, aunque ahora no se vea.
        let shading_reason = RenderAppearance::unavailable_reason(ViewMode::LayerDensity, support);
        let mut shading = appearance.layer_shading();
        let switch = ui.add_enabled(
            shading_reason.is_none() || shading,
            egui::Checkbox::new(&mut shading, "Sombrear por capas"),
        );
        if switch.changed() {
            appearance.set_layer_shading(shading);
        }
        match shading_reason {
            Some(reason) => {
                switch.on_disabled_hover_text(reason);
            }
            None => {
                switch.on_hover_text(
                    "Tono por número de capas de papel: más capas, más oscuro, con el color que \
                     elijas. Se ve también mientras mueves la barra.",
                );
            }
        }
        for mode in ViewMode::ALL.into_iter().filter(|m| is_layer_mode(*m)) {
            mode_radio(ui, appearance, mode, support);
        }
        ui.separator();
        let mode = appearance.mode;
        ui.label(mode.explanation());
        if let Some(reason) = RenderAppearance::unavailable_reason(mode, support) {
            ui.colored_label(crate::theme::of(ui.ctx()).warning, reason);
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
            ViewMode::LayerDensity => {
                ui.horizontal(|ui| {
                    ui.label("Color del papel");
                    ui.color_edit_button_srgb(&mut appearance.layer_base);
                });
                // La paleta que sale de ese color, con el número de capas de cada nivel.
                ui.horizontal(|ui| {
                    let last = crate::layer_shading::LEVELS;
                    let palette = crate::layer_shading::layer_palette(appearance.layer_base);
                    for (i, color) in palette.into_iter().enumerate() {
                        swatch(ui, color);
                        let n = i + 1;
                        let label = if n == last { format!("{n}+") } else { n.to_string() };
                        ui.small(label).on_hover_text(if n == last {
                            format!("{n} o más capas")
                        } else if n == 1 {
                            "1 capa".to_owned()
                        } else {
                            format!("{n} capas")
                        });
                    }
                });
                ui.weak(DENSITY_NOTE);
            }
            ViewMode::LayerColor | ViewMode::Natural => {}
        }
        if mode != ViewMode::Natural && ui.small_button("Valores iniciales").clicked() {
            // La opacidad es de toda la vista, no del modo: se conserva.
            *appearance = RenderAppearance {
                mode,
                paper_opacity: appearance.paper_opacity,
                ..RenderAppearance::default()
            };
        }
        ui.separator();
        ui.add(
            egui::Slider::new(&mut appearance.paper_opacity, MIN_PAPER_OPACITY..=1.0)
                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0))
                .text("Opacidad del papel"),
        );
        ui.checkbox(&mut appearance.paper_texture, "Textura de papel").on_hover_text(
            "Grano y fibra sutiles sobre el papel natural (ilustrativo). Los modos de colores no \
             la llevan para no alterar los colores de la leyenda. Se ve en el papel de la pista.",
        );
        if is_translucent(appearance.paper_opacity) {
            ui.weak(
                "Ilustrativo: deja ver los pliegues y las capas que quedan dentro. Con varias \
                 capas el color mezclado no dice cuál está delante (lee las capas al 100 %).",
            );
        }
        // Leyenda: solo de lo que de verdad se está pintando.
        if appearance.effective_mode(support) == mode && mode != ViewMode::Natural {
            ui.separator();
            let counts_layers = mode.needs_figure() || mode == ViewMode::LayerColor;
            if counts_layers {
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
            if mode == ViewMode::LayerColor {
                ui.weak(LAYER_COLOR_NOTE);
            } else if mode.needs_figure() {
                ui.weak("El color indica cuántas capas hay, no cuál está encima.");
            }
        }
    });
}

/// El título del aviso cuando al patrón le faltan los montes y valles.
pub const NEEDS_ASSIGNMENT_TITLE: &str = "Faltan los montes y valles";

/// Lo que el panel dice cuando el patrón no trae montes y valles: antes de nada hay que
/// calcularlos (los errores de monte/valle serian ruido: aun no hay asignacion).
pub const NEEDS_ASSIGNMENT: &str = concat!(
    "Este patrón no trae montes y valles (sus colores no lo son). ",
    "Ve al editor y calcúlalos en «Montes y valles», en la barra de herramientas, para que pliegue."
);

/// El aviso de un error del patrón. Si el patron no trae montes y valles, ABRE con esa causa y no
/// lista los errores de asignacion (son ruido: no hay asignacion que juzgar); ya no se listan
/// ni los demas, porque con otra asignacion pueden cambiar. Devuelve lo que pidió el usuario.
fn pattern_error_ui(
    ui: &mut egui::Ui,
    title: &str,
    tone: Tone,
    failure: &FigureFailure,
    unassigned: bool,
) -> Option<PanelAction> {
    if !unassigned {
        return notice_ui(ui, title, tone, &failure.summary, &failure.items, true);
    }
    ui.colored_label(
        tone_color(Tone::Warning, &crate::theme::of(ui.ctx())),
        egui::RichText::new(NEEDS_ASSIGNMENT_TITLE).strong(),
    );
    ui.label(NEEDS_ASSIGNMENT);
    ui.button("Ir al editor")
        .on_hover_text("abre el editor: allí está «Calcular montes y valles»")
        .clicked()
        .then_some(PanelAction::GoAssign)
}

/// Los fallos con el MISMO texto, juntos: una entrada con su recuento en vez de la misma frase
/// repetida (con 529 vértices, seis líneas idénticas no dicen nada).
pub struct ItemGroup<'a> {
    first: &'a FailureItem,
    /// Cuántos fallos comparten el texto.
    pub count: usize,
}

impl<'a> ItemGroup<'a> {
    /// El primero del grupo: a él lleva «Ver» y de él sale el tooltip.
    pub fn first(&self) -> &'a FailureItem {
        self.first
    }

    /// «529 × texto», o el texto solo si es único.
    pub fn label(&self) -> String {
        if self.count > 1 {
            format!("{} × {}", self.count, self.first.text)
        } else {
            self.first.text.clone()
        }
    }
}

/// Agrupa por texto, en el orden de la primera aparición.
pub fn group_items(items: &[FailureItem]) -> Vec<ItemGroup<'_>> {
    let mut groups: Vec<ItemGroup<'_>> = Vec::new();
    for item in items {
        match groups.iter_mut().find(|g| g.first.text == item.text) {
            Some(group) => group.count += 1,
            None => groups.push(ItemGroup { first: item, count: 1 }),
        }
    }
    groups
}

/// Cuánto se atenúa una marca que NO es la enfocada (1.0 = plena).
const UNFOCUSED_EMPHASIS: f32 = 0.3;

/// La intensidad de una marca: con un foco, solo la enfocada va a plena; las demás se atenúan
/// (siguen a la vista, pero ya no compiten con la que se está mirando).
pub fn mark_emphasis(item: &FailureItem, focus: Option<(f64, f64)>) -> f32 {
    let Some((fx, fy)) = focus else {
        return 1.0;
    };
    match item.focus_point() {
        Some((x, y)) if (x - fx).abs() < 1e-9 && (y - fy).abs() < 1e-9 => 1.0,
        _ => UNFOCUSED_EMPHASIS,
    }
}

/// Un aviso con título, resumen y los sitios del patrón. Devuelve lo que pidió el usuario.
fn notice_ui(
    ui: &mut egui::Ui,
    title: &str,
    tone: Tone,
    summary: &str,
    items: &[FailureItem],
    view_button: bool,
) -> Option<PanelAction> {
    ui.colored_label(
        tone_color(tone, &crate::theme::of(ui.ctx())),
        egui::RichText::new(title).strong(),
    );
    // La frase llana se ve; el detalle técnico (si lo hay) solo al pasar el ratón.
    let (plain, detail) = crate::final_figure::split_detail(summary);
    let label = ui.label(plain);
    if let Some(detail) = detail {
        label.on_hover_text(detail);
    }
    let mut action = None;
    let groups = group_items(items);
    for group in groups.iter().take(MAX_LISTED) {
        let item = group.first();
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("• {}", group.label())).on_hover_text(&item.detail);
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
    if groups.len() > MAX_LISTED {
        let rest: usize = groups[MAX_LISTED..].iter().map(|g| g.count).sum();
        ui.weak(format!("… y {rest} más (todos están marcados en el patrón)"));
    }
    if view_button
        && ui
            .button("Ver en el patrón")
            .on_hover_text("abre el editor con el error marcado")
            .clicked()
    {
        let first = items.iter().find_map(|i| i.focus_point());
        action = Some(PanelAction::ViewInPattern(first));
    }
    action
}

/// En el editor 2D: marca los sitios del problema mientras el patrón siga siendo el del aviso.
pub fn draw_figure_failure_2d(
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    figure: Res<FinalFigureRes>,
    focus: Res<EditorFocusRes>,
    visible: Res<MarksVisibleRes>,
    time: Res<Time>,
    mut gizmos: Gizmos,
) {
    if !mode.0 {
        return;
    }
    let Some((tone, items)) = visible_marks(&figure, visible.0) else {
        return;
    };
    paint_marks(
        &mut gizmos,
        document.0.paper_size() as f32,
        time.elapsed_secs(),
        tone,
        items,
        focus.0,
    );
}

/// Pinta en el lienzo 2D los sitios de un aviso (puntos, segmentos, polígonos) con el pulso del
/// tono. Lo comparten el aviso de la figura y el del cálculo de montes y valles. Con `focus`
/// (el sitio que se está mirando) solo ese va a plena intensidad: el resto se atenúa.
pub fn paint_marks(
    gizmos: &mut Gizmos,
    size: f32,
    elapsed: f32,
    tone: Tone,
    items: &[FailureItem],
    focus: Option<(f64, f64)>,
) {
    let lift = Vec3::Y * (size * 0.003);
    let radius = size * 0.012;
    let pulse = 0.65 + 0.35 * (elapsed * 4.0).sin().abs();
    let fade = 0.5 * (1.0 - pulse);
    let pulsing = match tone {
        Tone::Warning => Color::srgb(1.0, 0.65 + fade * 0.3, 0.1 + fade),
        _ => Color::srgb(1.0, 0.2 + fade, 0.2 + fade),
    };
    let at = |p: &[f64; 2]| crate::editor::paper_point_to_render((p[0], p[1])) + lift;
    for item in items {
        // Los gizmos no mezclan alfa de forma fiable: se atenúa hacia el papel.
        let color = crate::editor_ui::dim_toward_paper(pulsing, mark_emphasis(item, focus));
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
    view.0 = Some(crate::mv_assign_ui::center_view_on(view.0, document.0.paper_extent(), point));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Las notas de los modos de capas describen lo que se ve: los colores entran pliegue a
    /// pliegue (cambio `capas-por-pliegue`), no hacia la cuenta final ni desde el principio.
    #[test]
    fn las_notas_de_capas_dicen_que_el_color_entra_pliegue_a_pliegue() {
        for note in [DENSITY_NOTE, LAYER_COLOR_NOTE] {
            assert!(!note.to_lowercase().contains("aproximaci"), "{note}");
            assert!(!note.contains("que tendrá al final"), "{note}");
            assert!(note.contains("pliegue completado"), "{note}");
        }
    }

    /// GARANTIZA el aviso de coste: solo cuando se descartó el afinado por caro Y no
    /// gobierna la pista (con la pista al mando no hay plegado sin afinar que
    /// avisar), y en español llano, sin jerga del motor.
    #[test]
    fn el_aviso_de_coste_solo_sale_si_se_descarto_por_caro_y_no_manda_la_pista() {
        assert_eq!(refinement_cost_notice(true, false), Some(REFINEMENT_COST_NOTICE));
        assert_eq!(refinement_cost_notice(true, true), None, "gobierna la pista");
        assert_eq!(refinement_cost_notice(false, false), None, "no se descartó por coste");
        assert_eq!(refinement_cost_notice(false, true), None);
        assert_eq!(
            REFINEMENT_COST_NOTICE,
            "Se muestra el plegado sin afinar: con este patrón, afinarlo tardaría demasiado."
        );
        for jerga in ["NEB", "XPBD", "BVH", "CCD"] {
            assert!(!REFINEMENT_COST_NOTICE.contains(jerga), "jerga: {jerga}");
        }
    }
    use bevy::ecs::system::RunSystemOnce;
    use editor_core::document::EditorDocument;

    /// 10.8b — GARANTIZA (prueba manual web): con un patron SIN montes y valles el panel
    /// «Plegado» abre con el mensaje de calcularlos en el editor y NO lista los errores de
    /// asignacion (ruido: no hay asignacion); con montes y valles lista lo de siempre.
    #[test]
    fn sin_montes_y_valles_el_panel_lo_dice_y_no_lista_errores_de_asignacion() {
        use crate::final_figure::{Blame, FigureFailure};
        let failure = FigureFailure {
            blame: Blame::Pattern,
            summary: "El patrón tiene un error: 217 vértices tienen mal la asignación monte/valle."
                .to_string(),
            items: vec![FailureItem {
                text: "En este vértice las montañas y los valles no cuadran".into(),
                detail: String::new(),
                geom: CulpritGeom::Point([1.0, 1.0]),
            }],
        };
        let pintado = |unassigned: bool| -> Vec<String> {
            let ctx = egui::Context::default();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 600.0));
            let run = || {
                ctx.run(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        pattern_error_ui(
                            ui,
                            "El patrón tiene un error",
                            Tone::Error,
                            &failure,
                            unassigned,
                        );
                    });
                })
            };
            run();
            let mut out = Vec::new();
            fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
                match shape {
                    egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                    _ => {}
                }
            }
            run().shapes.iter().for_each(|s| walk(&s.shape, &mut out));
            out
        };
        let sin = pintado(true);
        assert!(sin.iter().any(|x| x == NEEDS_ASSIGNMENT_TITLE), "{sin:?}");
        assert!(sin.iter().any(|x| x.contains("«Montes y valles», en la barra")), "{sin:?}");
        assert!(
            !sin.iter().any(|x| x.contains("mal la asignación") || x.contains("no cuadran")),
            "ningun error de asignacion: {sin:?}"
        );
        let con = pintado(false);
        assert!(con.iter().any(|x| x.contains("217 vértices tienen mal la asignación")), "{con:?}");
        assert!(con.iter().any(|x| x.contains("no cuadran")), "{con:?}");
        assert!(!con.iter().any(|x| x == NEEDS_ASSIGNMENT_TITLE), "{con:?}");
    }

    /// GARANTIZA (decisión 1): «Ir al editor» desde el 3D sin asignar llega a un editor LIMPIO:
    /// sin el «Detalle del aviso» de un intento anterior, sin foco, sin sitio pendiente y sin el
    /// rechazo viejo en la barra.
    #[test]
    fn go_assign_clears_rejection_and_focus() {
        use crate::editor::BuildFeedback;
        use crate::editor_ui::{EditorFeedbackRes, EditorRejectionRes, RejectionInfo};
        let mut figure = FinalFigureRes::default();
        figure.focus_on_enter = Some((1.0, 2.0));
        let mut rejection = EditorRejectionRes(Some(RejectionInfo {
            warning: false,
            summary: "viejo".into(),
            items: vec![("x".into(), Some((1.0, 1.0)))],
        }));
        let mut focus = EditorFocusRes(Some((3.0, 3.0)));
        let mut feedback = EditorFeedbackRes(BuildFeedback::Rejected("viejo".into()));
        go_assign(&mut figure, &mut rejection, &mut focus, &mut feedback);
        assert!(rejection.0.is_none());
        assert!(focus.0.is_none());
        assert!(figure.focus_on_enter.is_none());
        assert_eq!(feedback.0, BuildFeedback::Idle);
    }

    /// GARANTIZA (#6): con una forma ajena a la vista el panel dice QUÉ se ve y cómo llegar a
    /// «tu patrón», sin jerga.
    #[test]
    fn the_panel_names_the_foreign_model_and_the_way_to_your_pattern() {
        use crate::build_task::ForeignModel;
        for kind in [ForeignModel::Preset, ForeignModel::Candidate, ForeignModel::Generated] {
            let text = foreign_note(kind);
            assert!(text.starts_with("Estás viendo "), "{text}");
            assert!(text.contains(kind.label()), "{text}");
            assert!(text.contains("Simular en 3D"), "{text}");
        }
    }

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
            PhaseTag::Tables,
            PhaseTag::Encode,
            PhaseTag::Sat,
            PhaseTag::Global,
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

    /// GARANTIZA: cada aviso tiene su título y su tono: el error del dibujo no se confunde con el
    /// plegado aproximado ni con el cálculo en marcha.
    #[test]
    fn each_notice_has_its_own_title_and_tone() {
        let failure =
            crate::final_figure::failure_of_planar(&engine::planar::PlanarError::Disconnected);
        let computing = Notice::Computing { progress: 0.1, phase: None, stage: None };
        let approx = Notice::Approximate { summary: "s", items: &[] };
        assert_eq!(
            notice_title(&computing),
            ("Calculando el plegado completo…".to_string(), Tone::Info)
        );
        assert_eq!(notice_title(&Notice::PatternError(&failure)).1, Tone::Error);
        assert_eq!(notice_title(&approx), ("Plegado aproximado".to_string(), Tone::Warning));
    }

    /// GARANTIZA: con una pista por etapas el título dice en qué etapa va («etapa k de N»), y la
    /// etapa que no salió tiene su propio aviso ámbar.
    #[test]
    fn the_staged_computation_says_which_stage_it_is_on() {
        let staged = Notice::Computing { progress: 0.4, phase: None, stage: Some((3, 9)) };
        assert_eq!(
            notice_title(&staged),
            ("Calculando el plegado: etapa 3 de 9".to_string(), Tone::Info)
        );
        let failed = Notice::StageFailed { summary: "s", items: &[] };
        assert_eq!(notice_title(&failed), ("Plegado parcial".to_string(), Tone::Warning));
    }

    /// GARANTIZA: la línea del traspaso aparece solo si hay etapas con traspaso (o, con una sola
    /// etapa, fotogramas con traspaso) y nunca nombra el color rojo.
    #[test]
    fn the_penetration_line_appears_only_with_penetrating_stages_and_is_not_red() {
        let base = |stages: u32, pen_frames: u32| engine::fold_track::FoldTrack {
            status: engine::fold_track::TrackStatus::Complete,
            metrics: engine::fold_track::TrackMetrics {
                stages,
                frames: 10,
                pen_frames,
                pen_measured: true,
                ..Default::default()
            },
            diagonal: 1.0,
            paper: vec![],
            triangles: vec![],
            tri_face: vec![],
            frames: vec![],
            fold_t: vec![],
            arc: vec![],
            pen_offsets: vec![],
            pen_tris: vec![],
        };
        let single = penetration_line(&base(1, 2)).expect("una etapa con traspaso");
        assert!(
            single.contains("atraviesa") && !single.to_lowercase().contains("rojo"),
            "{single}"
        );
        assert_eq!(penetration_line(&base(1, 0)), None, "sin traspaso no hay línea");
        // varias etapas pero sin ninguna etapa física con traspaso (p. ej. solo aproximadas)
        assert_eq!(penetration_line(&base(3, 2)), None);
    }

    /// GARANTIZA: los pliegues de la etapa que no salió se marcan en el patrón en ÁMBAR.
    #[test]
    fn the_failed_stage_creases_are_marked_in_amber() {
        use crate::final_figure::{Approximation, FigureState, TrackState};
        use crate::track_view::TrackPose;
        let item = FailureItem {
            text: "t".into(),
            detail: String::new(),
            geom: CulpritGeom::Segment([[0.0, 0.0], [1.0, 1.0]]),
        };
        let track = engine::fold_track::FoldTrack {
            status: engine::fold_track::TrackStatus::Complete,
            metrics: Default::default(),
            diagonal: 1.0,
            paper: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            triangles: vec![[0, 1, 2]],
            tri_face: vec![0],
            frames: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            fold_t: vec![1.0],
            arc: vec![1.0],
            pen_offsets: vec![],
            pen_tris: vec![],
        };
        let pose = TrackPose::of(&track).unwrap();
        let mesh = std::sync::Arc::new(figure_protocol::FigureMesh {
            thickness: 0.01,
            points: vec![],
            nodes: vec![],
            triangles: vec![],
            face_flipped: vec![],
            notes: vec![],
            stats: Default::default(),
            bar_strain: None,
        });
        let mut figure = FinalFigureRes::default();
        figure.state = FigureState::Ready { hash: 7, mesh };
        figure.current_hash = Some(7);
        figure.track = TrackState::Partial {
            hash: 7,
            track: std::sync::Arc::new(track),
            pose,
            why: Approximation { summary: "s".into(), items: vec![item] },
        };
        let (tone, items) = marks(&figure).expect("la etapa que no salio se marca");
        assert_eq!((tone, items.len()), (Tone::Warning, 1));
    }

    /// GARANTIZA: en el patrón 2D solo se marca un problema LOCALIZADO del patrón de ahora: rojo
    /// si es un error del dibujo, ámbar si es un límite del plegado; nada si no hay sitios, si es
    /// de otro patrón o si ya hay pista completa.
    #[test]
    fn only_current_located_problems_are_marked_in_the_pattern() {
        use crate::final_figure::{failure_of_planar, Approximation, FigureState, TrackState};
        use engine::planar::PlanarError;
        let located = failure_of_planar(&PlanarError::DanglingCrease { x: 0.25, y: 0.5 });
        let mut figure = FinalFigureRes::default();
        figure.state = FigureState::Failed { hash: 7, failure: located };
        figure.current_hash = Some(7);
        let (tone, items) = marks(&figure).expect("error localizado");
        assert_eq!((tone, items.len()), (Tone::Error, 1));
        figure.current_hash = Some(8);
        assert!(marks(&figure).is_none(), "patron cambiado");
        figure.current_hash = Some(7);
        figure.state =
            FigureState::Failed { hash: 7, failure: failure_of_planar(&PlanarError::Disconnected) };
        let (_, items) = marks(&figure).expect("hay aviso del patron");
        assert!(items.iter().all(|i| i.focus_point().is_none()), "sin ubicacion: nada que pintar");
        let item = FailureItem {
            text: "t".into(),
            detail: String::new(),
            geom: CulpritGeom::Segment([[0.0, 0.0], [1.0, 1.0]]),
        };
        let mesh = std::sync::Arc::new(figure_protocol::FigureMesh {
            thickness: 0.01,
            points: vec![],
            nodes: vec![],
            triangles: vec![],
            face_flipped: vec![],
            notes: vec![],
            stats: Default::default(),
            bar_strain: None,
        });
        figure.state = FigureState::Ready { hash: 7, mesh };
        figure.track = TrackState::Approximate {
            hash: 7,
            why: Approximation { summary: "s".into(), items: vec![item] },
        };
        let (tone, items) = marks(&figure).expect("pliegues que no abren");
        assert_eq!((tone, items.len()), (Tone::Warning, 1));
        figure.track = TrackState::Approximate {
            hash: 7,
            why: Approximation { summary: "s".into(), items: vec![] },
        };
        assert!(marks(&figure).is_none(), "sin sitios no hay marca");
    }

    fn punto(text: &str, x: f64, y: f64) -> FailureItem {
        FailureItem {
            text: text.into(),
            detail: format!("detalle {x}"),
            geom: CulpritGeom::Point([x, y]),
        }
    }

    /// GARANTIZA (#11): los fallos con el mismo texto son UNA entrada con su recuento, en el
    /// orden de la primera aparición, y su «Ver» lleva al primero.
    #[test]
    fn group_items_counts_repeats_in_first_seen_order() {
        let mut items: Vec<FailureItem> =
            (0..529).map(|i| punto("vértice sin giro", i as f64, 0.5)).collect();
        items.insert(3, punto("otro fallo", 9.0, 9.0));
        let groups = group_items(&items);
        assert_eq!(groups.len(), 2, "dos textos distintos, dos entradas");
        assert_eq!(groups[0].count, 529);
        assert_eq!(groups[0].label(), "529 × vértice sin giro");
        assert_eq!(groups[0].first().focus_point(), Some((0.0, 0.5)), "el primero de su texto");
        assert_eq!((groups[1].count, groups[1].label()), (1, "otro fallo".to_string()));
        assert!(group_items(&[]).is_empty());
    }

    /// GARANTIZA (#11): con un foco, solo el enfocado va a plena opacidad; sin foco, todos.
    #[test]
    fn mark_emphasis_keeps_only_the_focused_one_at_full_strength() {
        let a = punto("t", 0.25, 0.25);
        let b = punto("t", 0.75, 0.25);
        assert_eq!(mark_emphasis(&a, None), 1.0);
        assert_eq!(mark_emphasis(&b, None), 1.0);
        assert_eq!(mark_emphasis(&a, Some((0.25, 0.25))), 1.0);
        let dim = mark_emphasis(&b, Some((0.25, 0.25)));
        assert!(dim < 1.0 && dim > 0.0, "los demás se atenúan, no desaparecen: {dim}");
    }

    /// GARANTIZA (#20): con «Ver marcas» apagado no se pinta NINGUNA marca de fallo, y el estado
    /// de arranque es VISIBLE.
    #[test]
    fn marks_hidden_paints_nothing() {
        use crate::final_figure::{failure_of_planar, FigureState};
        use engine::planar::PlanarError;
        assert!(MarksVisibleRes::default().0, "nace visible");
        let mut figure = FinalFigureRes::default();
        figure.state = FigureState::Failed {
            hash: 7,
            failure: failure_of_planar(&PlanarError::DanglingCrease { x: 0.25, y: 0.5 }),
        };
        figure.current_hash = Some(7);
        assert_eq!(visible_marks(&figure, true).map(|(_, items)| items.len()), Some(1));
        assert!(visible_marks(&figure, false).is_none(), "apagadas: nada que pintar");
    }
}
