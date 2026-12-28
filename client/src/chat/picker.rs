//! El selector de modelos: todos los de todos los proveedores, juntos.

use agent_chat::{ModelRef, Providers, Route};
use bevy_egui::egui;

use super::commands::{fuzzy, plain};
use super::panel::Ask;
use super::view::ChatView;
use crate::icons;
use crate::theme;

/// Con menos, buscar estorba.
const SEARCH_FROM: usize = 8;
const CHOOSE: &str = "Elige un modelo";

/// `place` distingue el del chat del de los ajustes.
pub fn show(
    ui: &mut egui::Ui,
    view: &mut ChatView,
    providers: &Providers,
    route: Option<&Route>,
    place: &str,
) -> Option<Ask> {
    let mut ask = None;
    // Con identificador propio: lo que cambie alrededor no debe cerrar el menú.
    let scope = egui::UiBuilder::new().id(egui::Id::new(("model_picker", place)));
    ui.scope_builder(scope, |ui| {
        let (name, hint) = match route {
            Some(Route { provider, model }) => {
                (short(model.label()), format!("Modelo: {} ({})", model.label(), provider.name))
            }
            None => (CHOOSE.to_string(), "El modelo que contesta en el chat".to_string()),
        };
        let button = ui.button(format!("{name} {}", icons::MORE)).on_hover_text(hint);
        let id = egui::Popup::default_response_id(&button);
        let mut opened = button.clicked() && !egui::Popup::is_id_open(ui.ctx(), id);
        if place == "chat" && std::mem::take(&mut view.open_picker) {
            egui::Popup::open_id(ui.ctx(), id);
            opened = true;
        }
        if opened {
            view.picker_filter.clear();
        }
        egui::Popup::menu(&button)
            .width(290.0)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ask = menu(ui, view, providers, route, opened);
                if ask.is_some() {
                    ui.close();
                }
            });
    });
    ask
}

fn short(name: &str) -> String {
    if name.chars().count() <= 26 {
        return name.to_string();
    }
    name.chars().take(25).chain(['…']).collect()
}

fn menu(
    ui: &mut egui::Ui,
    view: &mut ChatView,
    providers: &Providers,
    route: Option<&Route>,
    opened: bool,
) -> Option<Ask> {
    if providers.all().is_empty() {
        ui.weak("Todavía no hay ningún proveedor.");
        let add = ui.button(icons::with_text(icons::ADD, "Añadir proveedor"));
        return add.clicked().then_some(Ask::AddProvider);
    }
    let mut ask = None;
    let mut first = false;
    let total: usize = providers.all().iter().map(|p| p.models.len()).sum();
    if total >= SEARCH_FROM {
        let field = ui.add(
            egui::TextEdit::singleline(&mut view.picker_filter)
                .hint_text(icons::with_text(icons::SEARCH, "Buscar un modelo"))
                .desired_width(f32::INFINITY),
        );
        if opened {
            field.request_focus();
        }
        first = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(2.0);
    }
    let current = route.map(Route::reference);
    let mut any = false;
    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
        for provider in providers.all() {
            let models: Vec<_> = provider
                .models
                .iter()
                .filter(|m| matches(&view.picker_filter, m.label(), &provider.name))
                .collect();
            if models.is_empty() {
                continue;
            }
            any = true;
            let usable = view.usable(provider);
            ui.horizontal(|ui| {
                ui.weak(&provider.name);
                if !usable && view.key(provider).is_some() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let fix = if provider.signs_in() { "Entrar" } else { "Poner la clave" };
                        if ui.small_button(fix).clicked() {
                            ask = Some(Ask::Edit(provider.id.clone()));
                        }
                    });
                }
            });
            for model in models {
                let to = ModelRef { provider: provider.id.clone(), model: model.id.clone() };
                let mark = if model.images { icons::IMAGE } else { "" };
                let row = egui::Button::selectable(current.as_ref() == Some(&to), model.label())
                    .right_text(egui::RichText::new(mark).color(theme::of(ui.ctx()).text_weak))
                    .min_size(egui::vec2(ui.available_width(), 0.0))
                    .truncate();
                let sees = if model.images { "Entiende imágenes" } else { "Solo texto" };
                let row = ui.add_enabled(usable, row).on_hover_text(sees);
                if row.clicked() || (first && usable && ask.is_none()) {
                    ask = Some(Ask::Pick(to));
                }
            }
            ui.add_space(4.0);
        }
    });
    if !any {
        ui.weak("Ninguno se llama así.");
    }
    ui.separator();
    if ui.button(icons::with_text(icons::SETTINGS, "Proveedores y modelos…")).clicked() {
        ask = Some(Ask::Settings);
    }
    ask
}

fn matches(filter: &str, model: &str, provider: &str) -> bool {
    let name = plain(&format!("{provider} {model}"));
    plain(filter).split_whitespace().all(|word| name.contains(word))
}

/// El que mejor casa con un nombre escrito a medias, entre los que se pueden usar.
pub fn best(view: &ChatView, providers: &Providers, name: &str) -> Option<ModelRef> {
    let name = plain(name).replace(' ', "");
    let all = providers.all().iter().filter(|p| view.usable(p));
    all.flat_map(|p| p.models.iter().map(move |m| (p, m)))
        .filter_map(|(p, m)| {
            let labels = [&m.id, &m.name].map(|t| plain(t).replace(' ', ""));
            let score = |t: &String| match t.find(&name) {
                Some(0) if t.len() == name.len() => Some(0),
                Some(0) => Some(1),
                Some(_) => Some(2),
                None => fuzzy(&name, t).then_some(3),
            };
            let score = labels.iter().filter_map(score).min()?;
            Some((score, ModelRef { provider: p.id.clone(), model: m.id.clone() }))
        })
        .min_by_key(|(score, _)| *score)
        .map(|(_, to)| to)
}
