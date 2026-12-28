//! El panel del chat.

use agent_chat::{Attachment, Command, Fix, KeyState, ModelRef, Problem, Providers, Route, Usage};
use bevy_egui::egui;

use super::commands::{self, Act, Parsed, Slash};
use super::gate::{self, Block};
use super::picker;
use super::view::{tool_label, ChatView, Entry, ToolState};
use crate::icons;
use crate::theme;

/// Lo que se ha pedido desde el panel.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    Do(Command),
    New,
    Pick(ModelRef),
    /// Elegir archivos.
    Attach,
    /// Adjuntar lo que haya en el portapapeles, si no es texto.
    Paste,
    Settings,
    /// Ir a la pestaña Árbol.
    Tree,
    /// Ir al patrón 2D.
    Pattern,
    /// El formulario de un proveedor.
    Edit(String),
    AddProvider,
    Close,
}

/// Donde se ve lo gastado del plan de ChatGPT y se ponen límites a cada aplicación.
pub(super) const USAGE_PAGE: &str = "https://chatgpt.com/settings/usage";
pub(super) const MANAGE_USAGE: &str = "Gestionar el uso";

const IDEAS: [&str; 3] = [
    "Diseña un zorro con la cola larga",
    "Dibuja un teselado Miura de 4 por 4",
    "Comprueba si este patrón se pliega y explícame qué falla",
];

pub fn show(
    ctx: &egui::Context,
    view: &mut ChatView,
    providers: &Providers,
    route: Option<&Route>,
) -> Vec<Ask> {
    let mut asks = Vec::new();
    let frame =
        egui::Frame::side_top_panel(&ctx.style()).inner_margin(egui::Margin::symmetric(12, 10));
    egui::SidePanel::right("chat_panel")
        .default_width(340.0)
        .width_range(280.0..=560.0)
        .frame(frame)
        .show(ctx, |ui| {
            header(ui, view, &mut asks);
            ui.separator();
            if let Some(why) = &view.broken {
                ui.colored_label(theme::of(ui.ctx()).warning, why);
            } else {
                composer(ui, view, providers, route, &mut asks);
                messages(ui, view, providers, route, &mut asks);
            }
        });
    asks
}

fn header(ui: &mut egui::Ui, view: &ChatView, asks: &mut Vec<Ask>) {
    ui.horizontal(|ui| {
        ui.strong(icons::with_text(icons::CHAT, "Chat"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::button(ui, icons::REMOVE, "Cerrar el chat", false).clicked() {
                asks.push(Ask::Close);
            }
            if icons::button(ui, icons::SETTINGS, "Proveedores y modelos", false).clicked() {
                asks.push(Ask::Settings);
            }
            ui.add_enabled_ui(!view.is_empty(), |ui| {
                if icons::button(ui, icons::NEW_CHAT, "Conversación nueva", false).clicked() {
                    asks.push(Ask::New);
                }
            });
        });
    });
}

pub(super) fn unsaved_text(why: &str) -> String {
    format!("Se olvidará al cerrar la aplicación: {why}.")
}

fn warning(ui: &egui::Ui, text: &str) -> egui::RichText {
    egui::RichText::new(text).color(theme::of(ui.ctx()).warning)
}

fn composer(
    ui: &mut egui::Ui,
    view: &mut ChatView,
    providers: &Providers,
    route: Option<&Route>,
    asks: &mut Vec<Ask>,
) {
    let frame = egui::Frame::new().inner_margin(egui::Margin { top: 8, ..Default::default() });
    egui::TopBottomPanel::bottom("chat_composer").frame(frame).show_inside(ui, |ui| {
        let menu = view.slash_menu();
        let chosen = slash_keys(ui, view, &menu).or(slash_rows(ui, view, &menu));
        attachments(ui, view, route);
        let gate = gate::check(view, providers, route);
        if let Err(block) = &gate {
            asks.extend(blocked(ui, view, block));
        }
        if let Some(hint) = &view.hint {
            ui.add(egui::Label::new(warning(ui, hint)).wrap());
        }
        let shift_enter = egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, egui::Key::Enter);
        // Con tope y su propia barra: un texto largo no se come la conversación.
        let field = egui::ScrollArea::vertical()
            .id_salt("chat_draft")
            .max_height(140.0)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut view.draft)
                        .id(egui::Id::new("chat_field"))
                        .hint_text("Pide un cambio o una figura. Con / salen los comandos")
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        // Con el menú abierto el tabulador completa; si no, pasa al siguiente.
                        .lock_focus(!menu.is_empty())
                        .return_key(shift_enter),
                )
            })
            .inner;
        if field.changed() {
            view.hint = None;
            view.slash_row = 0;
            view.slash_closed = false;
        }
        if let Some((slash, run)) = chosen {
            pick_slash(view, slash, run, providers, route, asks);
        }
        if std::mem::take(&mut view.focus) {
            field.request_focus();
            // Detrás de lo que se haya escrito solo.
            let end = egui::text::CCursor::new(view.draft.chars().count());
            let mut state = egui::TextEdit::load_state(ui.ctx(), field.id).unwrap_or_default();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            state.store(ui.ctx(), field.id);
        }
        view.focused = field.has_focus();
        // Los modificadores de la PULSACIÓN: enviar con Mayús e Intro costaría dinero.
        let plain_enter = |e: &egui::Event| {
            matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. }
                if modifiers.is_none())
        };
        let enter = view.focused && ui.input(|i| i.events.iter().any(plain_enter));
        // Si el portapapeles tuviera texto, vendría también como texto pegado.
        let paste = |i: &egui::InputState| {
            let key = i.events.iter().any(|e| {
                matches!(e, egui::Event::Key { key: egui::Key::V, pressed: true, modifiers, .. }
                    if modifiers.command)
            });
            key && !i.events.iter().any(|e| matches!(e, egui::Event::Paste(t) if !t.is_empty()))
        };
        if view.focused && ui.input(paste) {
            asks.push(Ask::Paste);
        }
        ui.horizontal(|ui| {
            if icons::button(ui, icons::ATTACH, "Adjuntar imágenes o patrones", false).clicked() {
                asks.push(Ask::Attach);
            }
            asks.extend(picker::show(ui, view, providers, route, "chat"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if view.busy() {
                    let stop = egui::Button::new(icons::with_text(icons::STOP, "Detener"));
                    if ui.add(stop).clicked() {
                        asks.push(Ask::Do(Command::Stop));
                    }
                    return;
                }
                let something = !view.draft.trim().is_empty() || !view.files.is_empty();
                let ready = something && !view.reading;
                let send = icons::primary(ui, icons::SEND, "Enviar");
                // Los comandos que no gastan funcionan siempre: `say` vuelve a comprobarlo.
                let open = gate.is_ok() || view.draft.trim_start().starts_with('/');
                let why = gate.as_ref().err().map_or("Escribe algo para enviarlo", Block::text);
                let clicked = ui
                    .add_enabled(ready && open, send)
                    .on_hover_text("Intro envía; Mayús e Intro, otra línea")
                    .on_disabled_hover_text(why)
                    .clicked();
                if (clicked || enter) && ready {
                    submit(view, providers, route, asks);
                }
            });
        });
        if route.is_some_and(|r| r.provider.signs_in()) {
            ui.horizontal_wrapped(|ui| {
                ui.weak("Usando tu plan de ChatGPT");
                ui.hyperlink_to(MANAGE_USAGE, USAGE_PAGE);
            });
        }
        let spent = view.spent();
        if spent.tokens > 0 {
            ui.weak(spent_text(spent)).on_hover_text(
                "Aproximado, de esta conversación. Lo que vale es la factura de cada proveedor.",
            );
        }
    });
}

/// Por qué no se puede enviar todavía, con lo que lo arregla al lado. Lo escrito se conserva.
fn blocked(ui: &mut egui::Ui, view: &mut ChatView, block: &Block) -> Option<Ask> {
    let p = theme::of(ui.ctx());
    let mut ask = None;
    egui::Frame::new().fill(p.control).corner_radius(6).inner_margin(8).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if let Block::Wait(text) = block {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0));
                ui.add(egui::Label::new(egui::RichText::new(text).weak()).truncate());
            });
            return;
        }
        ui.add(egui::Label::new(block.text()).wrap());
        let (icon, text) = match block {
            Block::NoProvider => (icons::ADD, "Añadir proveedor"),
            Block::NoModel => (icons::MODELS, "Elegir modelo"),
            Block::SignIn { .. } => (icons::KEY, "Entrar"),
            _ => (icons::KEY, "Revisar la clave"),
        };
        if ui.add(icons::primary(ui, icon, text)).clicked() {
            match block {
                Block::NoProvider => ask = Some(Ask::AddProvider),
                Block::Key { provider, .. } | Block::SignIn { provider, .. } => {
                    ask = Some(Ask::Edit(provider.clone()))
                }
                _ => view.open_picker = true,
            }
        }
    });
    ui.add_space(4.0);
    ask
}

/// El menú de «/» con el teclado. Va ANTES del campo de texto, que si no se queda las teclas.
/// `true` = ejecutarlo; `false` = solo escribirlo.
fn slash_keys(
    ui: &egui::Ui,
    view: &mut ChatView,
    menu: &[&'static Slash],
) -> Option<(&'static Slash, bool)> {
    if menu.is_empty() || !view.focused {
        return None;
    }
    let press = |key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
    if press(egui::Key::Escape) {
        view.slash_closed = true;
        view.focus = true;
        return None;
    }
    let last = menu.len() - 1;
    let mut row = view.slash_row.min(last);
    if press(egui::Key::ArrowDown) {
        row = if row == last { 0 } else { row + 1 };
    }
    if press(egui::Key::ArrowUp) {
        row = if row == 0 { last } else { row - 1 };
    }
    view.slash_row = row;
    if press(egui::Key::Tab) {
        return Some((menu[row], false));
    }
    press(egui::Key::Enter).then(|| (menu[row], true))
}

fn slash_rows(
    ui: &mut egui::Ui,
    view: &ChatView,
    menu: &[&'static Slash],
) -> Option<(&'static Slash, bool)> {
    let mut chosen = None;
    if menu.is_empty() {
        return None;
    }
    let p = theme::of(ui.ctx());
    egui::Frame::new()
        .fill(p.raised)
        .stroke(egui::Stroke::new(1.0_f32, p.line))
        .corner_radius(6)
        .inner_margin(4)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            egui::ScrollArea::vertical().id_salt("slash").max_height(230.0).show(ui, |ui| {
                for (i, slash) in menu.iter().enumerate() {
                    let on = i == view.slash_row.min(menu.len() - 1);
                    let help = egui::RichText::new(slash.help).color(if on {
                        ui.visuals().selection.stroke.color
                    } else {
                        p.text_weak
                    });
                    let row = egui::Button::selectable(on, format!("/{}", slash.name))
                        .right_text(help)
                        .min_size(egui::vec2(ui.available_width(), 0.0));
                    let row = ui.add(row);
                    if row.clicked() {
                        chosen = Some((*slash, true));
                    }
                    if on && view.focused {
                        row.scroll_to_me(None);
                    }
                }
            });
        });
    chosen
}

/// Elegir uno del menú: se ejecuta, o se escribe si le falta algo detrás.
fn pick_slash(
    view: &mut ChatView,
    slash: &'static Slash,
    run: bool,
    providers: &Providers,
    route: Option<&Route>,
    asks: &mut Vec<Ask>,
) {
    let needs = matches!(slash.act, Act::Say(_)) && !slash.arg.is_empty() && view.files.is_empty();
    if run && !needs && !(view.busy() && matches!(slash.act, Act::Say(_) | Act::Retry)) {
        run_slash(view, slash, "", providers, route, asks);
    } else {
        view.draft = format!("/{} ", slash.name);
    }
    view.focus = true;
}

fn run_slash(
    view: &mut ChatView,
    slash: &'static Slash,
    arg: &str,
    providers: &Providers,
    route: Option<&Route>,
    asks: &mut Vec<Ask>,
) {
    let mut keep = false;
    match slash.act {
        Act::New => asks.push(Ask::New),
        Act::Attach => asks.push(Ask::Attach),
        Act::Settings => asks.push(Ask::Settings),
        Act::Model if arg.is_empty() => view.open_picker = true,
        Act::Model => match picker::best(view, providers, arg) {
            Some(to) => asks.push(Ask::Pick(to)),
            None => {
                view.hint = Some(format!("Ningún modelo disponible se llama «{arg}»."));
                keep = true;
            }
        },
        Act::Retry if view.can_retry() => retry(view, providers, route, asks),
        Act::Retry => view.hint = Some("No hay nada que reintentar.".into()),
        Act::Say(text) => {
            let arg = match arg {
                "" if slash.arg.is_empty() => "",
                "" if !view.files.is_empty() => "la de lo que adjunto",
                "" => {
                    view.hint =
                        Some(format!("Escribe detrás de /{} la {}.", slash.name, slash.arg));
                    return;
                }
                arg => arg,
            };
            return say(view, text.replace("{}", arg), providers, route, asks);
        }
    }
    if !keep {
        view.draft.clear();
    }
}

/// Lo escrito: un comando o un mensaje.
fn submit(view: &mut ChatView, providers: &Providers, route: Option<&Route>, asks: &mut Vec<Ask>) {
    let draft = view.draft.trim().to_string();
    match commands::parse(&draft) {
        Parsed::Text => say(view, draft, providers, route, asks),
        Parsed::Run(slash, arg) => run_slash(view, slash, arg, providers, route, asks),
        Parsed::Unknown(name) => {
            view.hint = Some(format!("No hay ningún comando «/{name}»."));
        }
    }
    view.focus = true;
}

fn retry(view: &ChatView, providers: &Providers, route: Option<&Route>, asks: &mut Vec<Ask>) {
    if let Ok(route) = gate::check(view, providers, route) {
        asks.push(Ask::Do(Command::Retry { route: route.clone() }));
    }
}

/// Lo que esperaba el visto bueno vale. Lo que se estuviera escribiendo se queda.
fn go_on(
    view: &mut ChatView,
    text: &str,
    providers: &Providers,
    route: Option<&Route>,
    asks: &mut Vec<Ask>,
) {
    if let Ok(route) = gate::check(view, providers, route) {
        let text = text.to_string();
        asks.push(Ask::Do(Command::Send { text, files: Vec::new(), route: route.clone() }));
    }
}

fn say(
    view: &mut ChatView,
    text: String,
    providers: &Providers,
    route: Option<&Route>,
    asks: &mut Vec<Ask>,
) {
    // El motivo ya está a la vista, encima de lo escrito.
    let Ok(route) = gate::check(view, providers, route) else { return };
    if !route.model.images && view.files.iter().any(Attachment::is_image) {
        view.hint = Some(blind_text(route));
        return;
    }
    let files = std::mem::take(&mut view.files);
    view.draft.clear();
    asks.push(Ask::Do(Command::Send { text, files, route: route.clone() }));
}

fn blind_text(route: &Route) -> String {
    format!("{} no entiende imágenes. Elige otro modelo o quita la imagen.", route.model.label())
}

/// Lo que se va a mandar con el mensaje.
fn attachments(ui: &mut egui::Ui, view: &mut ChatView, route: Option<&Route>) {
    if view.files.is_empty() && !view.reading {
        return;
    }
    let p = theme::of(ui.ctx());
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        for (i, file) in view.files.iter().enumerate() {
            let blind = route.filter(|r| file.is_image() && !r.model.images);
            let chip = chip_text(file.is_image(), &file.name);
            let text = egui::RichText::new(icons::with_text(&chip, icons::REMOVE));
            let text = if blind.is_some() { text.color(p.warning) } else { text };
            let button = ui.add(egui::Button::new(text).small());
            let button = button.on_hover_ui(|ui| {
                ui.label(format!("Quitar {}", file.name));
                if let Some(route) = blind {
                    ui.label(blind_text(route));
                }
            });
            if button.clicked() {
                remove = Some(i);
            }
        }
        if view.reading {
            ui.add(egui::Spinner::new().size(14.0));
        }
    });
    if let Some(i) = remove {
        view.files.remove(i);
        view.hint = None;
        view.focus = true;
    }
}

fn chip_text(image: bool, name: &str) -> String {
    let short = if name.chars().count() > 22 {
        name.chars().take(21).chain(['…']).collect()
    } else {
        name.to_string()
    };
    icons::with_text(if image { icons::IMAGE } else { icons::FILE }, &short)
}

fn spent_text(spent: Usage) -> String {
    let count = |n: u64| {
        if n < 1000 {
            "menos de mil tokens".to_string()
        } else {
            format!("{} mil tokens", n / 1000)
        }
    };
    let priced = spent.tokens - spent.unpriced;
    if priced == 0 {
        return format!("Usados: {}", count(spent.tokens));
    }
    let cost = if spent.dollars < 0.01 {
        "menos de 0,01 $".to_string()
    } else {
        format!("unos {:.2} $", spent.dollars).replace('.', ",")
    };
    let rest = if spent.unpriced > 0 {
        format!(", más {} de precio desconocido", count(spent.unpriced))
    } else {
        String::new()
    };
    format!("Gastado: {cost} ({}){rest}", count(priced))
}

fn messages(
    ui: &mut egui::Ui,
    view: &mut ChatView,
    providers: &Providers,
    route: Option<&Route>,
    asks: &mut Vec<Ask>,
) {
    if view.is_empty() {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.label("Dile qué quieres plegar. El modelo ve el patrón abierto y lo cambia por ti.");
            ui.add_space(8.0);
            for idea in IDEAS {
                // Se escribe y no se envía: enviar cuesta dinero.
                if ui.add(egui::Button::new(idea).wrap()).clicked() {
                    view.draft = idea.to_string();
                    view.focus = true;
                }
            }
            let key = route.and_then(|r| view.key(&r.provider));
            if let Some(KeyState::Ready { unsaved: Some(why) }) = key {
                ui.add_space(8.0);
                ui.colored_label(theme::of(ui.ctx()).warning, unsaved_text(why));
            }
        });
        return;
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        let mut act = None;
        for (i, entry) in view.entries().iter().enumerate() {
            ui.push_id(i, |ui| act = act.or(paint_entry(ui, entry)));
        }
        match act {
            Some(ProblemAct::Retry) => retry(view, providers, route, asks),
            Some(ProblemAct::Fix(Fix::Settings)) => {
                asks.push(route.map_or(Ask::Settings, |r| Ask::Edit(r.provider.id.clone())));
            }
            Some(ProblemAct::Fix(Fix::OtherModel)) => view.open_picker = true,
            Some(ProblemAct::Fix(Fix::NewChat)) => asks.push(Ask::New),
            Some(ProblemAct::Fix(Fix::Usage)) => {
                ui.ctx().open_url(egui::OpenUrl::new_tab(USAGE_PAGE));
            }
            Some(ProblemAct::Fix(Fix::Retry)) | None => {}
        }
        if view.tree_waits() {
            ui.horizontal_wrapped(|ui| {
                if ui.add(icons::primary(ui, icons::PATTERN, "Crear el patrón")).clicked() {
                    go_on(view, commands::GO_ON, providers, route, asks);
                }
                if ui.button(icons::with_text(icons::TREE, "Ver el árbol")).clicked() {
                    asks.push(Ask::Tree);
                }
            });
            ui.weak("Corrígelo en la pestaña Árbol o pide aquí los cambios.");
        }
        if view.pattern_waits() {
            ui.horizontal_wrapped(|ui| {
                if ui.add(icons::primary(ui, icons::VIEW_3D, "Plegar en 3D")).clicked() {
                    go_on(view, commands::FOLD_IT, providers, route, asks);
                }
                if ui.button(icons::with_text(icons::PATTERN, "Ver el patrón")).clicked() {
                    asks.push(Ask::Pattern);
                }
            });
            ui.weak(
                "Antes puedes retocar el patrón 2D o pedir aquí escamas, texturas u otros cambios.",
            );
        }
        let quiet =
            !matches!(view.entries().last(), Some(Entry::Tool { state: ToolState::Running, .. }));
        if view.busy() && quiet {
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Spinner::new().size(14.0));
                ui.weak(view.retrying.as_deref().unwrap_or("Pensando"));
            });
        }
    });
}

/// Lo que se pulsa en un fallo.
#[derive(Clone, Copy)]
enum ProblemAct {
    Retry,
    Fix(Fix),
}

fn paint_entry(ui: &mut egui::Ui, entry: &Entry) -> Option<ProblemAct> {
    let p = theme::of(ui.ctx());
    match entry {
        Entry::User { text, files } => {
            egui::Frame::new().fill(p.control).corner_radius(6).inner_margin(8).show(ui, |ui| {
                ui.set_width(ui.available_width());
                for name in files {
                    ui.add(egui::Label::new(icons::with_text(icons::ATTACH, name)).truncate());
                }
                if !text.is_empty() {
                    ui.add(egui::Label::new(text).wrap().selectable(true));
                }
            });
        }
        Entry::Assistant(text) => {
            let text = text.trim();
            if !text.is_empty() {
                ui.add(egui::Label::new(text).wrap().selectable(true));
            }
        }
        Entry::Tool { name, state } => {
            ui.horizontal(|ui| {
                match state {
                    ToolState::Running => {
                        ui.add(egui::Spinner::new().size(14.0));
                    }
                    ToolState::Done => {
                        ui.colored_label(p.ok, icons::CHECK);
                    }
                    ToolState::Failed => {
                        ui.colored_label(p.warning, icons::WARNING).on_hover_text(
                            "No salió. El modelo recibe el motivo y puede corregirlo.",
                        );
                    }
                    ToolState::Stopped => {
                        ui.weak(icons::CANCEL);
                    }
                }
                ui.weak(tool_label(name));
            });
        }
        Entry::Notice(text) => {
            ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap());
        }
        Entry::Problem { problem, retry } => return paint_problem(ui, problem, *retry),
    }
    None
}

fn paint_problem(ui: &mut egui::Ui, problem: &Problem, retry: bool) -> Option<ProblemAct> {
    let mut act = None;
    ui.add(egui::Label::new(warning(ui, &problem.text)).wrap().selectable(true));
    if let Some(detail) = &problem.detail {
        ui.collapsing("Detalles", |ui| {
            let text = egui::RichText::new(detail).monospace().small();
            ui.add(egui::Label::new(text).wrap().selectable(true));
        });
    }
    ui.horizontal_wrapped(|ui| {
        let fix = match problem.fix {
            Fix::Retry => None,
            Fix::Settings => Some((icons::KEY, "Revisar el proveedor")),
            Fix::OtherModel => Some((icons::MODELS, "Elegir otro modelo")),
            Fix::NewChat => Some((icons::NEW_CHAT, "Conversación nueva")),
            Fix::Usage => Some((icons::STATUS, MANAGE_USAGE)),
        };
        if let Some((icon, text)) = fix {
            if ui.button(icons::with_text(icon, text)).clicked() {
                act = Some(ProblemAct::Fix(problem.fix));
            }
        }
        if retry && ui.button(icons::with_text(icons::RESTART, "Reintentar")).clicked() {
            act = Some(ProblemAct::Retry);
        }
    });
    act
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
