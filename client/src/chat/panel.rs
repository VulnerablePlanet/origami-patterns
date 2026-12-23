//! El panel del chat y el formulario de la clave, que también sale en los ajustes.

use agent_chat::{ApiKey, Command, KeyState, Model};
use bevy_egui::egui;

use super::view::{tool_label, ChatView, Entry, ToolState};
use crate::icons;
use crate::theme;

/// Lo que se ha pedido desde el panel.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    Do(Command),
    New,
    Settings,
    Close,
}

const KEYS_URL: &str = "https://platform.claude.com/settings/keys";

const IDEAS: [&str; 3] = [
    "Diseña un zorro con la cola larga",
    "Dibuja un teselado Miura de 4 por 4",
    "Comprueba si este patrón se pliega y explícame qué falla",
];

pub fn show(ctx: &egui::Context, view: &mut ChatView, model: &mut Model) -> Vec<Ask> {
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
            if view.has_key() {
                composer(ui, view, model, &mut asks);
                messages(ui, view, *model, &mut asks);
            } else {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    ui.label(
                        "Pide un cambio o una figura con tus palabras y Claude lo dibuja en el \
                         patrón abierto. Cada cambio se deshace con Ctrl+Z.",
                    );
                    ui.add_space(8.0);
                    asks.extend(key_form(ui, view).map(Ask::Do));
                });
            }
        });
    asks
}

fn header(ui: &mut egui::Ui, view: &ChatView, asks: &mut Vec<Ask>) {
    ui.horizontal(|ui| {
        ui.strong(icons::with_text(icons::CHAT, "Chat"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::button(ui, egui_phosphor::regular::X, "Cerrar el chat", false).clicked() {
                asks.push(Ask::Close);
            }
            if icons::button(ui, icons::SETTINGS, "Clave y modelo", false).clicked() {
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

fn composer(ui: &mut egui::Ui, view: &mut ChatView, model: &mut Model, asks: &mut Vec<Ask>) {
    let frame = egui::Frame::new().inner_margin(egui::Margin { top: 8, ..Default::default() });
    egui::TopBottomPanel::bottom("chat_composer").frame(frame).show_inside(ui, |ui| {
        let shift_enter = egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, egui::Key::Enter);
        // Con tope y su propia barra: un texto largo no se come la conversación.
        let field = egui::ScrollArea::vertical()
            .id_salt("chat_draft")
            .max_height(140.0)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut view.draft)
                        .id_salt("chat_field")
                        .hint_text("Pide un cambio o una figura")
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .return_key(shift_enter),
                )
            })
            .inner;
        if std::mem::take(&mut view.focus) {
            field.request_focus();
        }
        // Los modificadores de la PULSACIÓN: enviar con Mayús e Intro costaría dinero.
        let plain_enter = |e: &egui::Event| {
            matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. }
                if modifiers.is_none())
        };
        let enter = field.has_focus() && ui.input(|i| i.events.iter().any(plain_enter));
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("chat_model").selected_text(model.label()).show_ui(
                ui,
                |ui| {
                    for m in Model::ALL {
                        ui.selectable_value(model, m, m.label()).on_hover_text(m.hint());
                    }
                },
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if view.busy() {
                    let stop = egui::Button::new(icons::with_text(icons::STOP, "Detener"));
                    if ui.add(stop).clicked() {
                        asks.push(Ask::Do(Command::Stop));
                    }
                    return;
                }
                let text = view.draft.trim().to_string();
                let send = icons::primary(ui, icons::SEND, "Enviar");
                let clicked = ui
                    .add_enabled(!text.is_empty(), send)
                    .on_hover_text("Intro envía; Mayús e Intro, otra línea")
                    .clicked();
                if (clicked || enter) && !text.is_empty() {
                    view.draft.clear();
                    view.focus = true;
                    asks.push(Ask::Do(Command::Send { text, model: *model }));
                }
            });
        });
        let spent = view.spent();
        if spent.tokens > 0 {
            ui.weak(spent_text(spent.dollars, spent.tokens)).on_hover_text(
                "Aproximado, de esta conversación. Lo que vale es la factura de Anthropic.",
            );
        }
    });
}

fn spent_text(dollars: f64, tokens: u64) -> String {
    let cost = if dollars < 0.01 {
        "menos de 0,01 $".to_string()
    } else {
        format!("unos {dollars:.2} $").replace('.', ",")
    };
    let tokens =
        if tokens < 1000 { "menos de mil".into() } else { format!("{} mil", tokens / 1000) };
    format!("Gastado: {cost} ({tokens} tokens)")
}

fn messages(ui: &mut egui::Ui, view: &mut ChatView, model: Model, asks: &mut Vec<Ask>) {
    if view.is_empty() {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.label("Dile qué quieres plegar. Claude ve el patrón abierto y lo cambia por ti.");
            ui.add_space(8.0);
            for idea in IDEAS {
                // Se escribe y no se envía: enviar cuesta dinero.
                if ui.add(egui::Button::new(idea).wrap()).clicked() {
                    view.draft = idea.to_string();
                    view.focus = true;
                }
            }
            if let Some(KeyState::Ready { unsaved: Some(why) }) = view.key() {
                ui.add_space(8.0);
                ui.colored_label(theme::of(ui.ctx()).warning, unsaved_text(why));
            }
        });
        return;
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 8.0;
        for entry in view.entries() {
            if paint_entry(ui, entry) {
                asks.push(Ask::Do(Command::Retry { model }));
            }
        }
        let quiet =
            !matches!(view.entries().last(), Some(Entry::Tool { state: ToolState::Running, .. }));
        if view.busy() && quiet {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0));
                ui.weak("Pensando");
            });
        }
    });
}

/// `true` = se pidió reintentar.
fn paint_entry(ui: &mut egui::Ui, entry: &Entry) -> bool {
    let p = theme::of(ui.ctx());
    match entry {
        Entry::User(text) => {
            egui::Frame::new().fill(p.control).corner_radius(6).inner_margin(8).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(text).wrap().selectable(true));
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
                        ui.colored_label(p.warning, icons::WARNING)
                            .on_hover_text("No salió. Claude recibe el motivo y puede corregirlo.");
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
        Entry::Problem { text, retry } => {
            ui.add(egui::Label::new(egui::RichText::new(text).color(p.warning)).wrap());
            return *retry && ui.button(icons::with_text(icons::RESTART, "Reintentar")).clicked();
        }
    }
    false
}

fn unsaved_text(why: &str) -> String {
    format!("La clave vale hasta que cierres la aplicación: {why}.")
}

/// Poner, cambiar o quitar la clave.
pub fn key_form(ui: &mut egui::Ui, view: &mut ChatView) -> Option<Command> {
    let p = theme::of(ui.ctx());
    let mut command = None;
    if view.has_key() && !view.changing_key {
        ui.horizontal(|ui| {
            ui.colored_label(p.ok, icons::CHECK);
            ui.label("Clave puesta");
        });
        if let Some(KeyState::Ready { unsaved: Some(why) }) = view.key() {
            ui.colored_label(p.warning, unsaved_text(why));
        }
        ui.horizontal(|ui| {
            view.changing_key = ui.button("Cambiar la clave").clicked();
            if ui.button("Quitar la clave").clicked() {
                command = Some(Command::ForgetKey);
            }
        });
        return command;
    }
    match view.key() {
        None => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0));
                ui.weak("Buscando la clave guardada");
            });
            return None;
        }
        Some(KeyState::Checking) => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0));
                ui.weak("Comprobando la clave con Anthropic");
            });
            return None;
        }
        _ => {}
    }
    ui.label(
        "Hace falta una clave de API de Anthropic. Se paga aparte según el uso: no es la \
         suscripción de claude.ai.",
    );
    ui.hyperlink_to("Crear una clave", KEYS_URL);
    ui.add_space(4.0);
    let field = ui.add(
        egui::TextEdit::singleline(&mut view.key_draft)
            .password(true)
            .hint_text("Pega aquí la clave")
            .desired_width(f32::INFINITY),
    );
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if let Some(KeyState::Rejected(why)) = view.key() {
        ui.add(egui::Label::new(egui::RichText::new(why).color(p.warning)).wrap());
    }
    ui.horizontal(|ui| {
        let key = ApiKey::new(&view.key_draft);
        let save = icons::primary(ui, icons::KEY, "Guardar la clave");
        let clicked = ui.add_enabled(key.is_some(), save).clicked();
        if let Some(key) = key.filter(|_| clicked || enter) {
            command = Some(Command::SaveKey(key));
        }
        if view.changing_key && ui.button("Cancelar").clicked() {
            view.changing_key = false;
            view.key_draft.clear();
        }
    });
    ui.add_space(4.0);
    ui.weak(
        "Se guarda en el almacén de credenciales de tu sistema, no en tus proyectos. Lo que \
         escribas y el patrón abierto se envían a Anthropic; con Claude Opus 5.6 los conserva 30 \
         días.",
    );
    command
}

/// El apartado «Chat» de los ajustes.
pub fn chat_section(ui: &mut egui::Ui, view: &mut ChatView, model: &mut Model) -> Option<Command> {
    ui.strong("Clave de API");
    ui.add_space(2.0);
    let command = key_form(ui, view);
    ui.add_space(12.0);
    ui.strong("Modelo");
    ui.add_space(2.0);
    for m in Model::ALL {
        ui.radio_value(model, m, m.label());
        ui.weak(m.hint());
    }
    command
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
