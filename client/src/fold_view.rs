//! La VISTA 3D: su barra flotante (girar, mano, reproducir…), las ventanitas de opciones y el
//! estado del plegado.
//!
//! El estado se cuenta en dos niveles: una PASTILLA sobre el lienzo con una frase (se puede
//! quitar) y, al pedirlo, la ventanita con el detalle. Un error del dibujo abre el detalle solo,
//! una vez por patrón; un límite del plegado nunca lo abre.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::appearance::{
    is_translucent, LayerSupport, RenderAppearance, ViewMode, MIN_PAPER_OPACITY,
};
use crate::appearance_render::AppearanceStatus;
use crate::editor_ui::{EditorDocumentRes, EditorFocusRes, EditorModeRes};
use crate::final_figure::{notice, FigureState, FinalFigureRes, Notice};
use crate::final_figure_ui::{
    foreign_note, go_assign, notice_title, notice_ui, pattern_error_ui, penetration_line,
    phase_label, refinement_cost_notice, tone_color, PanelAction, Tone, NEEDS_ASSIGNMENT_TITLE,
};
use crate::icons;
use crate::layers_job::{press_calculate, LayerData, LayersJob};
use crate::mv_assign_ui::MvAssignRes;
use crate::theme;
use crate::tool_palette::{self, entry, Entry, Look};
use crate::track_stages::{approx_spans, penetration_summary};
use crate::track_systems::TrackCache;
use crate::ui::UiActionMsg;
use crate::ui_panel::UiAction;

/// Los botones de la barra 3D que abren una ventanita.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldMenu {
    Status,
    Paper,
    Layers,
    /// La figura plegada por delante y por detrás ([`crate::two_sides`]).
    Sides,
}

impl FoldMenu {
    fn label(self) -> (&'static str, &'static str) {
        match self {
            FoldMenu::Status => (icons::STATUS, "Estado del plegado"),
            FoldMenu::Paper => (icons::PAPER_LOOK, "Aspecto del papel"),
            FoldMenu::Layers => (icons::LAYERS, "Capas del papel"),
            FoldMenu::Sides => (icons::BOTH_SIDES, "Las dos caras"),
        }
    }
}

/// La herramienta de la vista 3D y sus ventanitas.
#[derive(Resource, Debug, Default)]
pub struct FoldToolsRes {
    /// La mano: el botón izquierdo mueve el papel en vez de girarlo.
    pub hand: bool,
    pub open: Option<FoldMenu>,
    /// Se pidió encuadrar con el botón (lo consume la cámara, como la tecla F).
    pub fit: bool,
    /// El patrón cuya pastilla de aviso se quitó.
    hushed: Option<u64>,
    /// El patrón cuyo error ya abrió el detalle.
    announced: Option<u64>,
}

impl FoldToolsRes {
    /// Un error del dibujo abre el detalle la primera vez que se ve ese patrón.
    fn announce(&mut self, tone: Option<Tone>, hash: Option<u64>) {
        if tone == Some(Tone::Error) && hash.is_some() && self.announced != hash {
            self.announced = hash;
            self.open = Some(FoldMenu::Status);
        }
    }
}

/// `H` en la vista 3D alterna entre girar y la mano; el comando «Mano» la elige.
pub fn fold_tools_input(
    mode: Res<EditorModeRes>,
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: MessageReader<UiActionMsg>,
    mut tools: ResMut<FoldToolsRes>,
) {
    let asked = actions.read().any(|m| m.0 == UiAction::ToolHand);
    if mode.0 {
        return;
    }
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    if asked {
        tools.hand = true;
    } else if keys.just_pressed(KeyCode::KeyH) && !ctrl {
        tools.hand = !tools.hand;
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum BarAction {
    Turn,
    Hand,
    Do(UiAction),
    Menu(FoldMenu),
    Fit,
}

fn fold_tools(
    p: &theme::Palette,
    hand: bool,
    playing: bool,
    tone: Option<Tone>,
) -> Vec<Entry<BarAction>> {
    let tool = |which: bool| Look::of_tool(which, &hand, None);
    let menu = |which: FoldMenu, hint| {
        let (icon, name) = which.label();
        tool_palette::menu(icon, name, hint, Look::Idle, BarAction::Menu(which))
    };
    // El botón del estado lleva el color de lo que hay que contar.
    let mut status = menu(FoldMenu::Status, "Avisos, etapas aproximadas y cruces del papel");
    if let Entry::Button { icon, tint, .. } = &mut status {
        *tint = tone.filter(|t| *t != Tone::Info).map(|t| tone_color(t, p));
        if tint.is_some() {
            *icon = icons::WARNING;
        }
    }
    vec![
        entry(
            icons::TURN,
            "Girar",
            "H",
            "Arrastra para girar el papel. H cambia entre girar y la mano",
            tool(false),
            BarAction::Turn,
        ),
        entry(
            icons::HAND,
            "Mano",
            "H",
            "Arrastra para mover el papel. Con cualquier herramienta, también con el botón derecho",
            tool(true),
            BarAction::Hand,
        ),
        Entry::Separator,
        entry(
            icons::PLAY,
            "Plegar o pausar",
            "Espacio",
            "Reproduce el plegado. La rueda pliega a mano",
            Look::of_switch(playing),
            BarAction::Do(UiAction::ToggleFoldPlayback),
        ),
        entry(
            icons::RESTART,
            "Reiniciar la física",
            "F5",
            "Vuelve a empezar con el papel plano",
            Look::Idle,
            BarAction::Do(UiAction::SimulatePhysics),
        ),
        Entry::Separator,
        menu(FoldMenu::Sides, "La figura plegada por delante y por detrás, a dos colores"),
        menu(FoldMenu::Paper, "Colores, opacidad y textura"),
        menu(FoldMenu::Layers, "Dónde se acumula el papel"),
        status,
        Entry::Separator,
        entry(
            icons::PATTERN,
            "Editar este patrón",
            "Ctrl+E",
            "Lleva al editor 2D el patrón que se ve",
            Look::Idle,
            BarAction::Do(UiAction::EditCurrentPattern),
        ),
        entry(
            icons::FIT,
            "Encuadrar el papel",
            "F",
            "Lo centra y endereza la vista",
            Look::Idle,
            BarAction::Fit,
        ),
    ]
}

/// Lo que la vista necesita del plegado y del editor.
#[derive(SystemParam)]
pub struct FoldViewParams<'w> {
    figure: ResMut<'w, FinalFigureRes>,
    anim: ResMut<'w, crate::app::FoldAnimationRes>,
    physics: Res<'w, crate::app::PhysicsSessionRes>,
    status: Res<'w, AppearanceStatus>,
    layers_job: ResMut<'w, LayersJob>,
    cache: Res<'w, TrackCache>,
    built: Res<'w, crate::build_task::Built3dRes>,
    document: Res<'w, EditorDocumentRes>,
    mv: ResMut<'w, MvAssignRes>,
    rejection: ResMut<'w, crate::editor_ui::EditorRejectionRes>,
    focus: ResMut<'w, EditorFocusRes>,
    feedback: ResMut<'w, crate::editor_ui::EditorFeedbackRes>,
}

/// La barra, la pastilla de estado y las ventanitas de la vista 3D.
pub fn fold_view_ui(
    mut contexts: EguiContexts,
    mode: Res<EditorModeRes>,
    mut tools: ResMut<FoldToolsRes>,
    mut appearance: ResMut<RenderAppearance>,
    mut view: FoldViewParams,
    mut sides: ResMut<crate::two_sides::TwoSidesRes>,
    mut writer: MessageWriter<UiActionMsg>,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    if mode.0 {
        return Ok(()); // en el editor 2D no hay plegado que enseñar
    }
    let canvas = ctx.available_rect();
    let figure = &*view.figure;
    let hash = figure.current_hash;
    let foreign = view.built.foreign();
    // Con una forma ajena a la vista no se habla de «tu» patrón.
    let current = if foreign.is_some() { None } else { notice(&figure.state, &figure.track, hash) };
    // La misma detección que el panel 2D, sin marcar el recurso cada fotograma.
    let unassigned = matches!(current, Some(Notice::PatternError(_)))
        && view.mv.bypass_change_detection().doc_looks_unassigned(&view.document.0);
    let tone = current.as_ref().map(|n| if unassigned { Tone::Warning } else { notice_title(n).1 });
    if tone == Some(Tone::Error) {
        tools.announce(tone, hash);
    }

    let p = theme::of(ctx);
    let entries = fold_tools(&p, tools.hand, view.anim.0.is_playing(), tone);
    let bar = tool_palette::show(ctx, canvas, true, &entries);
    match bar.pressed {
        Some(BarAction::Turn) => tools.hand = false,
        Some(BarAction::Hand) => tools.hand = true,
        Some(BarAction::Do(action)) => {
            writer.write(UiActionMsg(action));
        }
        Some(BarAction::Menu(which)) => tools.open = (tools.open != Some(which)).then_some(which),
        Some(BarAction::Fit) => tools.fit = true,
        None => {}
    }

    let mut action = None;
    if tools.open != Some(FoldMenu::Status) {
        let text = match (&current, foreign) {
            (_, Some(kind)) => Some((format!("Estás viendo {}", kind.label()), Tone::Info)),
            (Some(n), _) => Some(headline(n, unassigned, figure)),
            _ => None,
        };
        let progress = match current {
            Some(Notice::Computing { progress, .. } | Notice::Refining { progress, .. }) => {
                Some(progress)
            }
            _ => None,
        };
        // Un cálculo en marcha se ve siempre; lo demás se puede quitar.
        let hushed = progress.is_none() && hash.is_some() && tools.hushed == hash;
        if let Some((text, tone)) = text.filter(|_| !hushed) {
            match pill(ctx, canvas, &text, tone, progress) {
                Some(Pill::Details) => tools.open = Some(FoldMenu::Status),
                Some(Pill::Hush) => tools.hushed = hash,
                Some(Pill::Cancel) => action = Some(PanelAction::Cancel),
                None => {}
            }
        }
    }

    // Sin papel y sin nada en marcha, el lienzo vacío parecería un fallo: se dice cómo llenarlo.
    let computing = matches!(current, Some(Notice::Computing { .. }));
    if !computing && !view.built.has_paper() && figure.playable_track().is_none() {
        egui::Area::new(egui::Id::new("sin papel"))
            .order(egui::Order::Background)
            .pivot(egui::Align2::CENTER_CENTER)
            .fixed_pos(canvas.center())
            .show(ctx, |ui| {
                ui.set_max_width(320.0);
                ui.vertical_centered(|ui| ui.weak(NO_PAPER));
            });
    }

    // Lo que se cambia va en COPIAS y se escribe al final, solo si cambió: así los recursos no se
    // marcan como modificados cada fotograma.
    let mut mark = figure.mark_penetration;
    let mut look = appearance.clone();
    let mut calculate = false;
    let mut go_to = None;
    let open = tools.open.and_then(|m| Some((m, bar.place_of(&BarAction::Menu(m))?)));
    if let Some((FoldMenu::Sides, beside)) = open {
        // La figura es del patrón del editor: con una forma ajena a la vista no se enseña.
        let mesh = match &figure.state {
            FigureState::Ready { hash: of, mesh } if foreign.is_none() && Some(*of) == hash => {
                Some(mesh)
            }
            _ => None,
        };
        let sides = sides.bypass_change_detection();
        if !crate::two_sides::show(ctx, canvas, beside, sides, &mut look, mesh) {
            tools.open = None;
        }
    } else if let Some((which, beside)) = open {
        let (icon, title) = which.label();
        let stay = tool_palette::popover(ctx, canvas, beside, icon, title, |ui| match which {
            FoldMenu::Sides => {} // tiene su propia ventanita, más grande
            FoldMenu::Status => {
                if let Some(kind) = foreign {
                    ui.label(foreign_note(kind));
                    return;
                }
                let cost = refinement_cost_notice(
                    view.physics.0.as_ref().is_some_and(|v| v.refinement_skipped_for_cost()),
                    figure.drives,
                );
                action = status_section(ui, current, unassigned, figure, &mut go_to);
                if let Some(text) = cost {
                    ui.separator();
                    ui.weak(text);
                }
                crossings_section(ui, figure, &mut mark);
            }
            FoldMenu::Paper => paper_section(ui, &mut look, figure.layers),
            FoldMenu::Layers => {
                let max = match look.mode {
                    ViewMode::LayerColor => view.status.layer_color_max,
                    ViewMode::LayerDensity => {
                        view.status.layer_color_max.or(view.status.max_layers)
                    }
                    _ => view.status.max_layers,
                };
                let data = view.layers_job.status(&view.cache, hash);
                calculate = layers_section(ui, &mut look, figure.layers, max, data);
            }
        });
        if !stay {
            tools.open = None;
        }
    }

    if let (true, Some(hash)) = (calculate, hash) {
        press_calculate(&mut look, &mut view.layers_job, hash);
    }
    if look != *appearance {
        *appearance = look;
    }
    if mark != view.figure.mark_penetration {
        view.figure.mark_penetration = mark;
    }
    if let Some(at) = go_to {
        view.anim.0.pause();
        view.anim.0.seek(at);
        view.figure.bar = at;
    }
    match action {
        Some(PanelAction::ViewInPattern(point)) => {
            view.figure.focus_on_enter = point;
            writer.write(UiActionMsg(UiAction::ToggleEditor));
        }
        Some(PanelAction::GoAssign) => {
            go_assign(&mut view.figure, &mut view.rejection, &mut view.focus, &mut view.feedback);
            writer.write(UiActionMsg(UiAction::ToggleEditor));
        }
        Some(PanelAction::Cancel) => view.figure.cancel_by_user(),
        Some(PanelAction::Restart) => view.figure.restart(),
        None => {}
    }
    Ok(())
}

/// Las etapas aproximadas de la pista, cada una con dónde empieza en la barra.
fn approx_stages(figure: &FinalFigureRes) -> Vec<(u32, f64)> {
    let mut out: Vec<(u32, f64)> = figure
        .playable_track()
        .map(|(t, _)| approx_spans(t).into_iter().map(|s| (s.stage, s.from)).collect())
        .unwrap_or_default();
    out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    out.dedup_by_key(|s| s.0);
    out
}

/// Lo que se lee en el lienzo cuando no hay papel que enseñar.
const NO_PAPER: &str =
    "Aquí se verá tu patrón plegado. Ábrelo en «Patrón 2D» y pulsa «Simular en 3D».";

fn approx_headline(stages: usize) -> String {
    match stages {
        0 => "Hay etapas con movimiento aproximado".to_string(),
        1 => "1 etapa con movimiento aproximado".to_string(),
        n => format!("{n} etapas con movimiento aproximado"),
    }
}

/// La frase de la pastilla.
fn headline(n: &Notice, unassigned: bool, figure: &FinalFigureRes) -> (String, Tone) {
    match n {
        _ if unassigned => (NEEDS_ASSIGNMENT_TITLE.to_string(), Tone::Warning),
        Notice::ApproxStages { .. } => {
            (approx_headline(approx_stages(figure).len()), Tone::Warning)
        }
        other => notice_title(other),
    }
}

enum Pill {
    Details,
    Hush,
    Cancel,
}

/// La pastilla: una frase arriba del lienzo y qué hacer con ella.
fn pill(
    ctx: &egui::Context,
    canvas: egui::Rect,
    text: &str,
    tone: Tone,
    progress: Option<f32>,
) -> Option<Pill> {
    let mut pressed = None;
    egui::Area::new(egui::Id::new("estado del plegado"))
        .order(egui::Order::Middle)
        .pivot(egui::Align2::CENTER_TOP)
        .fixed_pos(canvas.center_top() + egui::vec2(0.0, 12.0))
        .constrain_to(canvas.shrink(12.0))
        .show(ctx, |ui| {
            tool_palette::floating_frame(ctx).inner_margin(egui::Margin::symmetric(12, 6)).show(
                ui,
                |ui| {
                    ui.horizontal(|ui| {
                        if let Some(progress) = progress {
                            ui.spinner();
                            ui.label(text);
                            ui.weak(format!("{:.0} %", progress * 100.0));
                        } else {
                            let icon =
                                if tone == Tone::Info { icons::ABOUT } else { icons::WARNING };
                            ui.colored_label(tone_color(tone, &theme::of(ctx)), icon);
                            ui.label(text);
                        }
                        if ui.button("Detalles").clicked() {
                            pressed = Some(Pill::Details);
                        }
                        if progress.is_some() {
                            if ui
                                .button("Cancelar")
                                .on_hover_text("La barra sigue con la vista previa")
                                .clicked()
                            {
                                pressed = Some(Pill::Cancel);
                            }
                            // Sin entrada del usuario egui no repintaría.
                            ctx.request_repaint_after(std::time::Duration::from_millis(200));
                        } else if icons::button(ui, icons::REMOVE, "Quitar el aviso", false)
                            .clicked()
                        {
                            pressed = Some(Pill::Hush);
                        }
                    });
                },
            );
        });
    pressed
}

/// El detalle del estado: qué pasa, qué significa y qué se puede hacer.
fn status_section(
    ui: &mut egui::Ui,
    current: Option<Notice>,
    unassigned: bool,
    figure: &FinalFigureRes,
    go_to: &mut Option<f64>,
) -> Option<PanelAction> {
    let p = theme::of(ui.ctx());
    let Some(n) = current else {
        ui.colored_label(p.ok, icons::with_text(icons::CHECK, "Plegado completo"));
        ui.label("La barra recorre el movimiento calculado, del papel plano a la figura final.");
        return None;
    };
    let (title, tone) = notice_title(&n);
    match n {
        Notice::Computing { progress, phase, stage } => {
            ui.strong(title);
            ui.add(egui::ProgressBar::new(progress).show_percentage());
            if let Some(phase) = phase {
                ui.weak(phase_label(phase));
            }
            ui.label("Mientras tanto la barra muestra una vista previa aproximada.");
            if stage.is_some() {
                ui.weak("Puede tardar unos minutos. Se guarda mientras el patrón no cambie.");
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
            ui.button("Cancelar")
                .on_hover_text("Detiene el cálculo; la barra sigue con la vista previa")
                .clicked()
                .then_some(PanelAction::Cancel)
        }
        Notice::Refining { progress, .. } => {
            ui.strong(title);
            ui.add(egui::ProgressBar::new(progress).show_percentage());
            ui.label(
                "La barra ya va del papel a la figura. Este patrón obliga al papel a flexionar, y \
                 la física calcula ahora un movimiento que lo estire menos.",
            );
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
            ui.button("Cancelar")
                .on_hover_text("Deja el movimiento que ya se ve")
                .clicked()
                .then_some(PanelAction::Cancel)
        }
        Notice::Curved { summary } => {
            ui.strong(title);
            ui.label(summary);
            None
        }
        Notice::ApproxMotion { summary, unrefined } => {
            ui.colored_label(p.warning, egui::RichText::new(title).strong());
            ui.label(summary);
            (unrefined && ui.button("Afinar el movimiento").clicked())
                .then_some(PanelAction::Restart)
        }
        Notice::PatternError(failure) => pattern_error_ui(ui, &title, tone, failure, unassigned),
        Notice::Approximate { summary, items } => {
            let action = notice_ui(ui, &title, tone, summary, items, false);
            let cancelled =
                figure.cancelled_hash.is_some() && figure.cancelled_hash == figure.current_hash;
            if cancelled && ui.button("Calcular de nuevo").clicked() {
                return Some(PanelAction::Restart);
            }
            action
        }
        Notice::StageFailed { summary, items } => {
            notice_ui(ui, &title, tone, summary, items, !items.is_empty())
        }
        Notice::ApproxStages { summary, items } => {
            let stages = approx_stages(figure);
            ui.colored_label(
                p.warning,
                egui::RichText::new(approx_headline(stages.len())).strong(),
            );
            ui.label(
                "La figura final es exacta. Solo el movimiento de estas etapas es aproximado: ahí \
                 el papel puede atravesarse.",
            )
            .on_hover_text(summary);
            if !stages.is_empty() {
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.weak("Ir a la etapa");
                    for (stage, from) in stages {
                        let button = ui.small_button(stage.to_string());
                        if button.on_hover_text("Lleva la barra a su comienzo").clicked() {
                            *go_to = Some(from);
                        }
                    }
                });
            }
            let first = items.iter().find_map(|i| i.focus_point());
            let folds = match items.len() {
                0 => return None,
                1 => "Ver el pliegue en el patrón".to_string(),
                n => format!("Ver los {n} pliegues en el patrón"),
            };
            ui.button(folds)
                .on_hover_text("Abre el editor 2D con esos pliegues marcados")
                .clicked()
                .then_some(PanelAction::ViewInPattern(first))
        }
    }
}

/// Dónde se cruza el papel al moverse. Las etapas aproximadas ya llevan su aviso.
fn crossings_section(ui: &mut egui::Ui, figure: &FinalFigureRes, mark: &mut bool) {
    let track = figure.drives.then(|| figure.playable_track()).flatten().map(|(t, _)| &**t);
    let Some(track) = track.filter(|t| penetration_summary(&t.metrics).is_some()) else {
        return;
    };
    ui.separator();
    if let Some(text) = penetration_line(track) {
        ui.label(text);
    }
    ui.checkbox(mark, "Resaltar los cruces en el papel")
        .on_hover_text("Pinta en rojo lo que se atraviesa en el fotograma que se ve");
}

/// Un modo del selector, deshabilitado con su motivo si no está disponible.
fn mode_radio(
    ui: &mut egui::Ui,
    look: &mut RenderAppearance,
    mode: ViewMode,
    layers: LayerSupport,
) {
    let reason = RenderAppearance::unavailable_reason(mode, layers);
    let on = look.mode == mode;
    let response = ui.add_enabled(reason.is_none() || on, egui::RadioButton::new(on, mode.label()));
    if response.clicked() {
        look.mode = mode;
    }
    match reason {
        Some(reason) => response.on_disabled_hover_text(reason),
        None => response.on_hover_text(mode.explanation()),
    };
}

fn is_layer_mode(mode: ViewMode) -> bool {
    mode.needs_track_layers() || mode.needs_figure()
}

fn paper_section(ui: &mut egui::Ui, look: &mut RenderAppearance, layers: LayerSupport) {
    for mode in [ViewMode::Natural, ViewMode::FrontBack, ViewMode::FaceOrientation] {
        mode_radio(ui, look, mode, layers);
    }
    if is_layer_mode(look.mode) {
        ui.weak("Ahora el color lo ponen las capas. Elige uno de estos para quitarlo.");
    }
    match look.mode {
        ViewMode::FrontBack => {
            ui.horizontal(|ui| {
                ui.label("Anverso");
                ui.color_edit_button_srgb(&mut look.front_color);
                ui.label("Reverso");
                ui.color_edit_button_srgb(&mut look.back_color);
            });
            ui.checkbox(&mut look.shade_front_back, "Con luz difusa")
                .on_hover_text("Deja leer el relieve");
        }
        ViewMode::FaceOrientation => {
            ui.add(egui::Slider::new(&mut look.ambient, 0.0..=1.0).text("Ambiente"));
            ui.add(egui::Slider::new(&mut look.diffuse, 0.0..=1.0).text("Difusa"));
        }
        _ => {}
    }
    ui.separator();
    ui.add(
        egui::Slider::new(&mut look.paper_opacity, MIN_PAPER_OPACITY..=1.0)
            .custom_formatter(|v, _| format!("{:.0} %", v * 100.0))
            .text("Opacidad"),
    );
    if is_translucent(look.paper_opacity) {
        ui.weak("Deja ver lo que queda dentro; no dice qué capa está delante.");
    }
    ui.checkbox(&mut look.paper_texture, "Textura de papel")
        .on_hover_text("Grano y fibra sutiles. Solo con el papel natural");
    ui.separator();
    if ui.button("Valores iniciales").clicked() {
        // Los colores y la luz; qué modo se ve no cambia.
        *look = RenderAppearance { mode: look.mode, ..RenderAppearance::default() };
    }
}

/// Las capas: qué se marca y su leyenda. Devuelve si se pidió calcularlas.
fn layers_section(
    ui: &mut egui::Ui,
    look: &mut RenderAppearance,
    layers: LayerSupport,
    max: Option<u32>,
    data: LayerData,
) -> bool {
    if ui.radio(!is_layer_mode(look.mode), "Sin marcar").clicked() {
        look.set_layer_shading(false);
        if is_layer_mode(look.mode) {
            look.mode = ViewMode::Natural;
        }
    }
    for mode in ViewMode::LAYERS_OFFERED {
        mode_radio(ui, look, mode, layers);
    }
    let shown = look.effective_mode(layers) == look.mode;
    match look.mode {
        ViewMode::LayerDensity => {
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Color");
                ui.color_edit_button_srgb(&mut look.layer_base);
            });
            // La paleta que sale de ese color, con el número de capas de cada nivel.
            ui.horizontal(|ui| {
                let last = crate::layer_shading::LEVELS;
                let palette = crate::layer_shading::layer_palette(look.layer_base);
                for (i, color) in palette.into_iter().enumerate() {
                    swatch(ui, color);
                    let n = i + 1;
                    ui.small(if n == last { format!("{n}+") } else { n.to_string() });
                }
                ui.weak("capas");
            });
            ui.weak(DENSITY_NOTE);
        }
        ViewMode::LayerAlpha => {
            ui.separator();
            ui.add(
                egui::Slider::new(&mut look.alpha_per_layer, 0.02..=0.9).text("Opacidad por capa"),
            );
            for entry in
                crate::appearance::legend(look, look.mode, max).into_iter().filter(|_| shown)
            {
                ui.horizontal(|ui| {
                    swatch(ui, entry.color);
                    ui.label(entry.label);
                });
            }
        }
        _ => {}
    }
    if let Some(max) = max.filter(|_| shown && is_layer_mode(look.mode)) {
        ui.label(format!("Máximo en esta figura: {max} capas."));
    }
    // Calcular las capas es trabajo opcional, en segundo plano (`layers_job`).
    if data == LayerData::Calculating || layers == LayerSupport::Calculating {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.weak("Calculando capas…");
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        return false;
    }
    if data == LayerData::Ready {
        return false;
    }
    ui.separator();
    ui.add_enabled(layers != LayerSupport::NeedsCompleteFold, egui::Button::new("Calcular capas"))
        .on_hover_text("En segundo plano y una sola vez por patrón")
        .on_disabled_hover_text(
            "Necesita el plegado completo del patrón, que ahora no está disponible.",
        )
        .clicked()
}

/// Qué es exacto en el sombreado por capas y cuándo cambia el tono.
const DENSITY_NOTE: &str =
    "Más capas, más oscuro. Cada zona cambia de tono con cada pliegue completado.";

/// Un cuadrito de color de la leyenda.
fn swatch(ui: &mut egui::Ui, [r, g, b]: [u8; 3]) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 2.0, egui::Color32::from_rgb(r, g, b));
    ui.painter().rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0_f32, theme::of(ui.ctx()).line),
        egui::StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// GARANTIZA: un error del dibujo abre el detalle UNA vez por patrón; un límite del plegado
    /// no lo abre nunca.
    #[test]
    fn only_a_pattern_error_opens_the_details_and_only_once() {
        let mut tools = FoldToolsRes::default();
        tools.announce(Some(Tone::Warning), Some(1));
        assert_eq!(tools.open, None);
        tools.announce(Some(Tone::Error), Some(1));
        assert_eq!(tools.open, Some(FoldMenu::Status));
        tools.open = None;
        tools.announce(Some(Tone::Error), Some(1));
        assert_eq!(tools.open, None, "cerrado por el usuario: no insiste");
        tools.announce(Some(Tone::Error), Some(2));
        assert_eq!(tools.open, Some(FoldMenu::Status), "otro patrón, otro aviso");
    }

    /// GARANTIZA: H alterna la mano en la vista 3D, y en el editor 2D no la toca.
    #[test]
    fn the_h_key_toggles_the_hand_only_in_the_3d_view() {
        let mut w = World::new();
        w.init_resource::<FoldToolsRes>();
        w.init_resource::<Messages<UiActionMsg>>();
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::KeyH);
        w.insert_resource(keys);
        for (editing, hand) in [(true, false), (false, true), (false, false)] {
            w.insert_resource(EditorModeRes(editing));
            w.run_system_once(fold_tools_input).unwrap();
            assert_eq!(w.resource::<FoldToolsRes>().hand, hand);
        }
    }

    /// GARANTIZA: «Número de capas por color» no se ofrece; el sombreado y la transparencia, sí.
    #[test]
    fn layer_colors_are_not_offered() {
        assert_eq!(ViewMode::LAYERS_OFFERED, [ViewMode::LayerDensity, ViewMode::LayerAlpha]);
    }

    /// GARANTIZA: los textos hablan de lo que pasa, en singular y en plural, sin decir «error».
    #[test]
    fn approximate_stages_are_told_plainly() {
        assert_eq!(approx_headline(1), "1 etapa con movimiento aproximado");
        assert_eq!(approx_headline(6), "6 etapas con movimiento aproximado");
        assert!(DENSITY_NOTE.contains("pliegue completado"));
    }
}
