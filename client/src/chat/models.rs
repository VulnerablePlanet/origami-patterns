//! El apartado «Modelos» de los ajustes: los servicios, sus claves y sus modelos.

use agent_chat::provider::{clean_url, Preset, PRESETS};
use agent_chat::{
    ApiKey, Command, KeyState, ModelInfo, ModelRef, Problem, Protocol, Provider, Providers,
};
use bevy_egui::egui;

use super::commands::plain;
use super::panel::{privacy_text, unsaved_text, Ask};
use super::{picker, ChatRes};
use crate::icons;
use crate::settings::Preferences;
use crate::theme;

const ADD: &str = "Añadir un servicio";
const EDIT: &str = "Editar el servicio";
/// Lo que lleva uno nuevo hasta que se guarda.
const UNSAVED_ID: &str = "nuevo";

/// Un servicio que se está añadiendo o cambiando.
pub struct Form {
    /// Como está guardado. `None` = es nuevo.
    old: Option<Provider>,
    preset: Option<&'static Preset>,
    name: String,
    protocol: Protocol,
    url: String,
    key: String,
    /// Todos los que se conocen, y si se van a usar.
    models: Vec<(ModelInfo, bool)>,
    filter: String,
    manual: String,
    /// La cuenta por la que se ha preguntado, mientras no conteste.
    asking: Option<String>,
    result: Option<Result<usize, Problem>>,
    /// Se pidió eliminarlo y falta confirmarlo.
    deleting: bool,
}

enum FormAsk {
    Do(Box<Command>),
    Save,
    Delete,
}

impl Form {
    fn new() -> Form {
        let mut form = Form::edit(&Provider {
            id: UNSAVED_ID.into(),
            name: String::new(),
            protocol: Protocol::OpenAi,
            url: String::new(),
            models: Vec::new(),
        });
        form.old = None;
        form
    }

    fn edit(provider: &Provider) -> Form {
        Form {
            old: Some(provider.clone()),
            preset: PRESETS.iter().find(|p| !p.url.is_empty() && p.url == provider.url),
            name: provider.name.clone(),
            protocol: provider.protocol,
            url: provider.url.clone(),
            key: String::new(),
            models: provider.models.iter().map(|m| (m.clone(), true)).collect(),
            filter: String::new(),
            manual: String::new(),
            asking: None,
            result: None,
            deleting: false,
        }
    }

    fn official(&self) -> bool {
        self.old.as_ref().is_some_and(Provider::official)
    }

    fn use_preset(&mut self, preset: &'static Preset) {
        let custom = preset.url.is_empty();
        *self = Form {
            preset: Some(preset),
            name: if custom { String::new() } else { preset.name.into() },
            url: preset.url.into(),
            key: std::mem::take(&mut self.key),
            ..Form::new()
        };
    }

    /// Lo escrito, si se entiende.
    fn provider(&self) -> Result<Provider, String> {
        Ok(Provider {
            id: self.old.as_ref().map_or(UNSAVED_ID, |p| &p.id).to_string(),
            name: self.name.trim().to_string(),
            protocol: self.protocol,
            url: clean_url(&self.url, self.protocol)?,
            models: self.models.iter().filter(|(_, on)| *on).map(|(m, _)| m.clone()).collect(),
        })
    }

    /// Lo que ha contestado el servicio. Lo que ya estaba elegido se queda como está.
    pub(super) fn found(&mut self, account: &str, found: &Result<Vec<ModelInfo>, Problem>) {
        if self.asking.as_deref() != Some(account) {
            return;
        }
        self.asking = None;
        self.result = Some(found.as_ref().map(Vec::len).map_err(Clone::clone));
        let Ok(found) = found else { return };
        // Con uno o dos no hay nada que elegir: es lo normal en un equipo propio.
        let all = self.models.is_empty() && found.len() <= 2;
        self.models.retain(|(_, on)| *on);
        for model in found {
            if self.models.iter().all(|(m, _)| m.id != model.id) {
                self.models.push((model.clone(), all));
            }
        }
    }

    fn add_manual(&mut self) {
        let id = self.manual.trim();
        if id.is_empty() {
            return;
        }
        match self.models.iter_mut().find(|(m, _)| m.id == id) {
            Some((_, on)) => *on = true,
            None => self.models.insert(0, (ModelInfo::new(id), true)),
        }
        self.manual.clear();
        self.filter.clear();
    }

    /// Lo que falta para poder guardarlo.
    fn missing(&self, provider: &Result<Provider, String>) -> Option<&'static str> {
        match provider {
            Err(_) => Some("Falta la dirección."),
            Ok(p) if p.name.is_empty() => Some("Falta el nombre."),
            Ok(p) if p.models.is_empty() => Some("Elige al menos un modelo."),
            Ok(_) => None,
        }
    }
}

impl ChatRes {
    /// Abre el formulario de un servicio. Devuelve el título de su página.
    pub fn edit(&mut self, id: &str) -> &'static str {
        match self.providers.all().iter().find(|p| p.id == id) {
            Some(provider) => {
                self.form = Some(Form::edit(provider));
                EDIT
            }
            None => self.add_service(),
        }
    }

    pub fn add_service(&mut self) -> &'static str {
        self.form = Some(Form::new());
        ADD
    }

    /// `page` es el título de la página abierta dentro del apartado.
    pub fn models_section(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        page: &mut Option<&'static str>,
    ) {
        self.sync(prefs);
        if let Some(why) = &self.view.broken {
            ui.colored_label(theme::of(ui.ctx()).warning, why);
            return;
        }
        if page.is_none() {
            self.form = None;
            *page = self.list(ui, prefs);
            return;
        }
        let Some(mut form) = self.form.take() else {
            *page = None;
            return;
        };
        let state = form.provider().ok().and_then(|p| self.view.key(&p).cloned());
        match form_page(ui, &mut form, state.as_ref()) {
            None => {}
            Some(FormAsk::Do(command)) => self.send(*command),
            Some(FormAsk::Save) => {
                self.save(form, prefs);
                *page = None;
                return;
            }
            Some(FormAsk::Delete) => {
                if let Some(old) = &form.old {
                    self.store(prefs, |all| all.remove(&old.id));
                    self.forget(old);
                }
                *page = None;
                return;
            }
        }
        self.form = Some(form);
    }

    /// La lista. Devuelve la página que se haya pedido abrir.
    fn list(&mut self, ui: &mut egui::Ui, prefs: &mut Preferences) -> Option<&'static str> {
        let mut page = None;
        let route = self.route(prefs);
        ui.strong("Modelo del chat");
        ui.add_space(2.0);
        let providers = self.providers.clone();
        match picker::show(ui, &mut self.view, &providers, &route, "settings") {
            Some(Ask::Pick(to)) => prefs.chat_model = Some(to.to_string()),
            Some(Ask::Edit(id)) => page = Some(self.edit(&id)),
            _ => {}
        }
        ui.weak("También se cambia desde el propio chat, en cualquier momento.");
        ui.add_space(12.0);
        ui.strong("Servicios");
        ui.add_space(2.0);
        for provider in providers.all() {
            if card(ui, provider, self.view.key(provider)) {
                page = Some(self.edit(&provider.id));
            }
            ui.add_space(4.0);
        }
        if ui.button(icons::with_text(icons::ADD, ADD)).clicked() {
            page = Some(self.add_service());
        }
        ui.add_space(8.0);
        ui.weak(
            "Las claves se guardan en el almacén de credenciales de tu sistema, no en tus \
             proyectos. Lo que hables con un modelo se envía solo a su servicio.",
        );
        page
    }

    fn store(&mut self, prefs: &mut Preferences, change: impl FnOnce(&mut Providers)) {
        let mut all = self.providers.clone();
        change(&mut all);
        prefs.chat_providers = all.to_json();
        self.sync(prefs);
        // Si ya no está el que se usaba, el primero de la lista.
        let chosen = prefs.chat_model.as_deref().map(ModelRef::parse);
        if chosen.is_some_and(|m| self.providers.route(&m).is_none()) {
            prefs.chat_model = None;
        }
    }

    fn forget(&mut self, provider: &Provider) {
        self.watched.remove(&provider.account());
        self.send(Command::ForgetKey(provider.clone()));
    }

    fn save(&mut self, form: Form, prefs: &mut Preferences) {
        let Ok(mut provider) = form.provider() else { return };
        if form.old.is_none() {
            provider.id = self.providers.free_id(&provider.name);
        }
        let before = self.route(prefs).provider;
        self.store(prefs, |all| all.put(provider.clone()));
        // En otra dirección, la clave de antes ya no sirve para nada.
        if let Some(old) = form.old.filter(|old| old.account() != provider.account()) {
            self.forget(&old);
        }
        let key = ApiKey::new(&form.key);
        // Quien añade su primer servicio quiere usarlo.
        if (key.is_some() || provider.is_local()) && !self.view.usable(&before) {
            if let Some(model) = provider.models.first() {
                let to = ModelRef { provider: provider.id.clone(), model: model.id.clone() };
                prefs.chat_model = Some(to.to_string());
            }
        }
        if let Some(key) = key {
            self.send(Command::SaveKey { provider, key });
        }
    }
}

/// `true` = se quiere editar.
fn card(ui: &mut egui::Ui, provider: &Provider, key: Option<&KeyState>) -> bool {
    let p = theme::of(ui.ctx());
    let mut edit = false;
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0_f32, p.line))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong(&provider.name);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let name = format!("Editar {}", provider.name);
                    edit = icons::button(ui, icons::DRAW, &name, false).clicked();
                    let models = match provider.models.len() {
                        1 => "1 modelo".to_string(),
                        n => format!("{n} modelos"),
                    };
                    ui.weak(models);
                });
            });
            ui.horizontal_wrapped(|ui| {
                let (color, text) = match key {
                    None => (p.text_weak, "Buscando la clave…".to_string()),
                    Some(KeyState::Checking) => (p.text_weak, "Comprobando la clave…".into()),
                    Some(KeyState::Rejected(why)) => {
                        (p.warning, icons::with_text(icons::WARNING, why))
                    }
                    Some(KeyState::Ready { unsaved: Some(why) }) => {
                        (p.warning, icons::with_text(icons::WARNING, &unsaved_text(why)))
                    }
                    Some(KeyState::Ready { .. }) => {
                        (p.ok, icons::with_text(icons::CHECK, "Clave guardada"))
                    }
                    Some(KeyState::Missing) if provider.is_local() => {
                        (p.ok, icons::with_text(icons::CHECK, "Sin clave: está en tu red"))
                    }
                    Some(KeyState::Missing) => {
                        (p.warning, icons::with_text(icons::KEY, "Falta la clave"))
                    }
                };
                ui.colored_label(color, text);
                if !provider.official() {
                    ui.weak(provider.host());
                }
            });
        });
    edit
}

fn form_page(ui: &mut egui::Ui, form: &mut Form, state: Option<&KeyState>) -> Option<FormAsk> {
    let p = theme::of(ui.ctx());
    let mut ask = None;
    if form.old.is_none() {
        ui.horizontal_wrapped(|ui| {
            for preset in &PRESETS {
                if ui.selectable_label(form.preset == Some(preset), preset.name).clicked() {
                    form.use_preset(preset);
                }
            }
        });
        if form.preset.is_none() {
            ui.add_space(4.0);
            ui.weak(
                "Elige un servicio. Con «Otro» vale cualquiera compatible con OpenAI o Anthropic.",
            );
            return None;
        }
        ui.add_space(8.0);
    }
    if let Some(note) = form.preset.and_then(|p| p.note) {
        ui.add(egui::Label::new(note).wrap());
        ui.add_space(8.0);
    }
    let provider = form.provider();
    let saved = matches!(state, Some(KeyState::Ready { .. }));
    let local = provider.as_ref().is_ok_and(Provider::is_local);
    let known = form.preset.is_some_and(|p| !p.url.is_empty());
    let wide = (ui.available_width() - 100.0).clamp(160.0, 460.0);
    egui::Grid::new("service_form").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
        let line = |ui: &mut egui::Ui, label: &str, field: egui::TextEdit| {
            let label = ui.label(label);
            ui.add(field.desired_width(wide)).labelled_by(label.id);
            ui.end_row();
        };
        if !form.official() {
            let name = egui::TextEdit::singleline(&mut form.name).char_limit(40);
            line(ui, "Nombre", name.hint_text("Como quieras llamarlo"));
            let url = egui::TextEdit::singleline(&mut form.url);
            line(ui, "Dirección", url.hint_text("https://…/v1"));
        }
        let key = egui::TextEdit::singleline(&mut form.key).password(true);
        let hint = match (saved, local) {
            (true, _) => "Guardada. Escribe otra para cambiarla",
            (_, true) => "Solo si el servicio la pide",
            _ => "Pega aquí la clave",
        };
        line(ui, "Clave", key.hint_text(hint));
        if !form.official() && !known {
            ui.label("Tipo");
            ui.horizontal(|ui| {
                for protocol in Protocol::ALL {
                    ui.selectable_value(&mut form.protocol, protocol, protocol.label());
                }
            });
            ui.end_row();
        }
    });
    if let (Err(why), false) = (&provider, form.url.is_empty()) {
        ui.colored_label(p.warning, why);
    }
    ui.horizontal(|ui| {
        if form.official() {
            ui.hyperlink_to("Crear una clave", "https://platform.claude.com/settings/keys");
        } else if let Some(url) = form.preset.and_then(|p| p.keys) {
            ui.hyperlink_to("Crear una clave", url);
        }
        if let (true, Ok(provider)) = (saved, &provider) {
            if ui.button("Quitar la clave").clicked() {
                ask = Some(FormAsk::Do(Box::new(Command::ForgetKey(provider.clone()))));
            }
        }
    });
    if let Ok(provider) = &provider {
        ui.weak(privacy_text(provider));
    }

    ui.add_space(10.0);
    ui.strong("Modelos");
    ui.add_space(2.0);
    let typed = ApiKey::new(&form.key);
    ui.horizontal(|ui| {
        if form.asking.is_some() {
            ui.add(egui::Spinner::new().size(14.0));
            ui.weak("Preguntando al servicio");
            return;
        }
        let can = provider.is_ok() && (typed.is_some() || saved || local);
        let find = egui::Button::new(icons::with_text(icons::SEARCH, "Buscar los que tiene"));
        let find = ui
            .add_enabled(can, find)
            .on_disabled_hover_text("Escribe antes la dirección y la clave");
        if let (true, Ok(provider)) = (find.clicked(), &provider) {
            form.asking = Some(provider.account());
            form.result = None;
            ask = Some(FormAsk::Do(Box::new(Command::Discover {
                provider: provider.clone(),
                key: typed.clone(),
            })));
        }
        match &form.result {
            Some(Ok(0)) => {
                ui.weak("No dice cuáles tiene. Escribe su nombre abajo.");
            }
            Some(Ok(n)) => {
                ui.weak(format!("Tiene {n}. Marca los que quieras usar."));
            }
            _ => {}
        }
    });
    if let Some(Err(problem)) = &form.result {
        let text = format!("{} También puedes escribir su nombre abajo.", problem.text);
        let label = ui.add(egui::Label::new(egui::RichText::new(text).color(p.warning)).wrap());
        if let Some(detail) = &problem.detail {
            label.on_hover_text(detail);
        }
    }
    model_list(ui, form);
    ui.horizontal(|ui| {
        let field = ui.add(
            egui::TextEdit::singleline(&mut form.manual)
                .hint_text("Nombre exacto de otro modelo")
                .desired_width(260.0),
        );
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let add = egui::Button::new(icons::with_text(icons::ADD, "Añadir"));
        if ui.add_enabled(!form.manual.trim().is_empty(), add).clicked() || enter {
            form.add_manual();
        }
    });

    ui.add_space(12.0);
    let missing = form.missing(&form.provider());
    ui.horizontal(|ui| {
        let save = icons::primary(ui, icons::CHECK, "Guardar");
        if ui.add_enabled(missing.is_none(), save).clicked() {
            ask = Some(FormAsk::Save);
        }
        if let Some(missing) = missing {
            ui.weak(missing);
        }
        if form.old.is_none() || form.official() {
            return;
        }
        if !form.deleting {
            form.deleting =
                ui.button(icons::with_text(icons::DELETE, "Eliminar el servicio")).clicked();
            return;
        }
        ui.label("Se borra también su clave.");
        if ui.button("Eliminar").clicked() {
            ask = Some(FormAsk::Delete);
        }
        if ui.button("Cancelar").clicked() {
            form.deleting = false;
        }
    });
    ask
}

fn model_list(ui: &mut egui::Ui, form: &mut Form) {
    if form.models.is_empty() {
        return;
    }
    if form.models.len() > 8 {
        let hint = icons::with_text(icons::SEARCH, "Filtrar");
        ui.add(egui::TextEdit::singleline(&mut form.filter).hint_text(hint).desired_width(260.0));
    }
    let filter = plain(form.filter.trim());
    egui::ScrollArea::vertical().id_salt("service_models").max_height(190.0).show(ui, |ui| {
        for (model, on) in &mut form.models {
            if !plain(&format!("{} {}", model.name, model.id)).contains(&filter) {
                continue;
            }
            ui.horizontal(|ui| {
                ui.set_width(ui.available_width());
                ui.checkbox(on, model.label()).on_hover_text(&model.id);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(12.0);
                    ui.add_enabled_ui(*on, |ui| {
                        ui.toggle_value(
                            &mut model.images,
                            icons::with_text(icons::IMAGE, "Imágenes"),
                        )
                        .on_hover_text("Enciéndelo si este modelo entiende imágenes");
                    });
                });
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str) -> ModelInfo {
        ModelInfo::new(id)
    }

    fn filled() -> Form {
        let mut form = Form::new();
        form.use_preset(&PRESETS[1]);
        form.manual = " deepseek-chat ".into();
        form.add_manual();
        form
    }

    /// GARANTIZA que buscar modelos no cambia los ya elegidos, y que lo que contesta otro
    /// servicio (se cambió la dirección mientras tanto) no se mezcla.
    #[test]
    fn lo_encontrado_no_pisa_lo_elegido() {
        let mut form = filled();
        form.models[0].0.images = true;
        let account = form.provider().unwrap().account();
        let found = Ok(vec![model("deepseek-chat"), model("b"), model("c")]);
        form.found(&account, &found);
        assert_eq!(form.models.len(), 1, "no se había preguntado");
        form.asking = Some(account.clone());
        form.found("otra", &found);
        assert_eq!(form.models.len(), 1);
        form.found(&account, &found);
        let on: Vec<_> = form.models.iter().map(|(m, on)| (m.id.as_str(), *on)).collect();
        assert_eq!(on, [("deepseek-chat", true), ("b", false), ("c", false)]);
        assert!(form.models[0].0.images);
    }

    /// GARANTIZA que un servicio nuevo se guarda, se elige si no había con qué hablar, y que al
    /// eliminarlo se vuelve a Claude. La clave no pasa por las preferencias.
    #[test]
    fn un_servicio_se_guarda_y_se_elimina() {
        let (mut chat, mut prefs) = (ChatRes::default(), Preferences::default());
        let mut form = filled();
        form.key = "sk-secreta".into();
        chat.save(form, &mut prefs);
        assert_eq!(prefs.chat_model.as_deref(), Some("deepseek:deepseek-chat"));
        assert_eq!(chat.route(&prefs).provider.name, "DeepSeek");
        assert!(!prefs.to_json().contains("secreta"));
        assert_eq!(chat.edit("deepseek"), EDIT);
        chat.store(&mut prefs, |all| all.remove("deepseek"));
        assert!(chat.route(&prefs).provider.official());
        assert_eq!(prefs.chat_model, None);
    }

    /// GARANTIZA que el formulario se pinta en todos sus estados y no deja guardar a medias.
    #[test]
    fn el_formulario_dice_lo_que_falta() {
        let form = Form::new();
        assert_eq!(form.missing(&form.provider()), Some("Falta la dirección."));
        let mut form = filled();
        assert_eq!(form.missing(&form.provider()), None);
        form.models[0].1 = false;
        assert_eq!(form.missing(&form.provider()), Some("Elige al menos un modelo."));
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        for mut form in [Form::new(), filled(), Form::edit(&Provider::anthropic())] {
            for state in [None, Some(KeyState::Ready { unsaved: None })] {
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        assert!(form_page(ui, &mut form, state.as_ref()).is_none());
                    });
                });
            }
        }
    }
}
