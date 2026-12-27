//! El apartado «Modelos» de los ajustes: los proveedores, sus claves y sus modelos.

use agent_chat::provider::{clean_url, Preset, CATALOG};
use agent_chat::{ApiKey, Command, KeyState, ModelInfo, Problem, Protocol, Provider, Providers};
use bevy_egui::egui;

use super::commands::plain;
use super::panel::{unsaved_text, Ask, MANAGE_USAGE, USAGE_PAGE};
use super::{picker, ChatRes};
use crate::icons;
use crate::settings::Preferences;
use crate::theme;

const ADD: &str = "Añadir proveedor";
/// Lo que lleva uno propio hasta que se guarda.
const UNSAVED_ID: &str = "nuevo";
/// Los campos, tan altos como los botones.
const ROOMY: egui::Margin = egui::Margin { left: 8, right: 8, top: 5, bottom: 5 };

/// Un proveedor que se está añadiendo o cambiando.
pub struct Form {
    /// Como está guardado. `None` = es nuevo.
    old: Option<Provider>,
    /// Lo escribe todo el usuario, en vez de elegirlo del catálogo.
    custom: bool,
    /// El elegido del catálogo.
    preset: Option<&'static Preset>,
    name: String,
    protocol: Protocol,
    url: String,
    key: String,
    show_key: bool,
    /// Con quién se ha entrado y la página para entrar. Se ponen al día al pintar.
    email: Option<String>,
    page: Option<String>,
    /// Todos los que se conocen, y si se van a usar.
    models: Vec<(ModelInfo, bool)>,
    filter: String,
    manual: String,
    /// La cuenta por la que se ha preguntado, mientras no conteste.
    asking: Option<String>,
    /// Ya se ha preguntado solo con esta clave.
    asked: bool,
    result: Option<Result<usize, Problem>>,
    /// Se ha intentado guardar: desde entonces se dice también lo que está vacío.
    tried: bool,
    /// Llevar a la vista el principio del formulario, o lo primero que falta.
    reveal: bool,
}

/// Lo que falta o está mal en cada campo.
#[derive(Debug, Clone, Default, PartialEq)]
struct Errors {
    who: Option<String>,
    url: Option<String>,
    key: Option<String>,
    models: Option<String>,
}

enum FormAsk {
    Do(Box<Command>),
    Save(Provider, Option<ApiKey>),
    /// Ir a «Agentes».
    Agents,
    Cancel,
}

impl Form {
    fn new(custom: bool) -> Form {
        Form {
            old: None,
            custom,
            preset: None,
            name: String::new(),
            protocol: Protocol::OpenAi,
            url: String::new(),
            key: String::new(),
            show_key: false,
            email: None,
            page: None,
            models: Vec::new(),
            filter: String::new(),
            manual: String::new(),
            asking: None,
            asked: false,
            result: None,
            tried: false,
            reveal: true,
        }
    }

    fn edit(provider: &Provider) -> Form {
        let preset = provider.preset().filter(|p| p.id == provider.id);
        Form { old: Some(provider.clone()), ..Form::filled(provider, preset) }
    }

    /// Sin la clave que hubiera escrita: era para otro.
    fn from_preset(preset: &'static Preset) -> Form {
        Form { reveal: false, ..Form::filled(&preset.provider(), Some(preset)) }
    }

    fn filled(provider: &Provider, preset: Option<&'static Preset>) -> Form {
        Form {
            preset,
            name: provider.name.clone(),
            protocol: provider.protocol,
            url: provider.url.clone(),
            models: provider.models.iter().map(|m| (m.clone(), true)).collect(),
            ..Form::new(preset.is_none())
        }
    }

    /// Lo escrito, si se entiende la dirección.
    fn provider(&self) -> Result<Provider, String> {
        let id = match (&self.old, self.preset) {
            (Some(old), _) => &old.id,
            (None, Some(preset)) => preset.id,
            (None, None) => UNSAVED_ID,
        };
        Ok(Provider {
            id: id.to_string(),
            name: self.name.trim().to_string(),
            protocol: self.protocol,
            url: clean_url(&self.url, self.protocol)?,
            models: self.models.iter().filter(|(_, on)| *on).map(|(m, _)| m.clone()).collect(),
        })
    }

    /// Lo que se guardaría, o todo lo que lo impide. `saved` = ya hay una clave guardada.
    fn check(
        &self,
        providers: &Providers,
        saved: bool,
    ) -> Result<(Provider, Option<ApiKey>), Errors> {
        let mut errors = Errors::default();
        let name = self.name.trim();
        if !self.custom && self.preset.is_none() {
            errors.who = Some("Elige un proveedor.".into());
        } else if name.is_empty() {
            errors.who = Some("Escribe un nombre.".into());
        } else if providers.all().iter().any(|p| {
            plain(&p.name) == plain(name) && self.old.as_ref().is_none_or(|old| old.id != p.id)
        }) {
            errors.who = Some("Ya hay un proveedor con este nombre.".into());
        }
        if !self.models.iter().any(|(_, on)| *on) {
            errors.models = Some("Elige o añade al menos un modelo.".into());
        }
        let provider = self.provider();
        if let Err(why) = &provider {
            errors.url = Some(why.clone());
        }
        let key = ApiKey::typed(&self.key);
        match (&key, &provider) {
            (Err(why), _) => errors.key = Some(why.to_string()),
            // Al editar, en blanco es «déjala como está», salvo que la dirección sea otra.
            (Ok(None), Ok(p))
                if !saved
                    && !p.is_local()
                    && self.old.as_ref().is_none_or(|old| old.account() != p.account()) =>
            {
                errors.key = Some(if p.signs_in() {
                    format!("Entra antes con tu cuenta de {}.", p.name)
                } else {
                    "Escribe la clave de API.".into()
                });
            }
            _ => {}
        }
        match (provider, key) {
            (Ok(provider), Ok(key)) if errors == Errors::default() => Ok((provider, key)),
            _ => Err(errors),
        }
    }

    /// Los fallos que toca enseñar: lo vacío no se reprocha antes de intentar guardar.
    fn visible(&self, errors: Errors) -> Errors {
        let show = |e: Option<String>, text: &str| e.filter(|_| self.tried || !text.is_empty());
        Errors {
            who: show(errors.who, &self.name),
            url: show(errors.url, &self.url),
            key: show(errors.key, &self.key),
            models: show(errors.models, ""),
        }
    }

    /// Lo que ha contestado el proveedor. Lo que ya estaba elegido se queda como está.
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
}

impl ChatRes {
    /// Abre el formulario de un proveedor.
    pub fn edit(&mut self, id: &str) {
        self.form = Some(self.providers.get(id).map_or_else(|| Form::new(false), Form::edit));
        self.deleting = None;
    }

    pub fn add_provider(&mut self) {
        self.form = Some(Form::new(false));
        self.deleting = None;
    }

    /// Abre el formulario de uno propio, que no está en el catálogo.
    pub fn add_custom(&mut self) {
        self.form = Some(Form::new(true));
        self.deleting = None;
    }

    pub fn models_section(&mut self, ui: &mut egui::Ui, prefs: &mut Preferences) {
        self.sync(prefs);
        if let Some(why) = &self.view.broken {
            ui.colored_label(theme::of(ui.ctx()).warning, why);
            return;
        }
        if let Some((url, opened)) = &mut self.view.page {
            if !std::mem::replace(opened, true) {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url.clone()));
            }
        }
        if self.view.welcome {
            self.view.welcome = !welcome(ui.ctx());
        }
        // Que ni la barra de desplazamiento ni un texto largo empujen los botones.
        ui.set_width(ui.available_width() - 12.0);
        ui.add_space(4.0);
        ui.strong("Proveedores");
        ui.weak(
            "Conecta los modelos que quieras usar en el chat, de internet o de tu propio equipo. \
             Las claves se guardan en el almacén de credenciales de tu sistema, no en tus \
             proyectos.",
        );
        ui.add_space(8.0);
        let providers = self.providers.clone();
        if !providers.all().is_empty() {
            let route = self.route(prefs);
            ui.horizontal(|ui| {
                ui.label("Modelo del chat");
                let picked =
                    picker::show(ui, &mut self.view, &providers, route.as_ref(), "settings");
                match picked {
                    Some(Ask::Pick(to)) => prefs.chat_model = Some(to.to_string()),
                    Some(Ask::Edit(id)) => self.edit(&id),
                    _ => {}
                }
            });
            ui.add_space(8.0);
        }
        let mut form = self.form.take();
        for provider in providers.all() {
            let this = |f: &Form| f.old.as_ref().is_some_and(|old| old.id == provider.id);
            if form.as_ref().is_some_and(this) {
                form = self.paint_form(ui, form, prefs);
            } else {
                match self.row(ui, provider, form.is_none()) {
                    Some(RowAsk::Edit) => form = Some(Form::edit(provider)),
                    Some(RowAsk::Delete) => {
                        self.store(prefs, |all| all.remove(&provider.id));
                        self.forget(provider);
                    }
                    None => {}
                }
            }
            ui.add_space(6.0);
        }
        if form.as_ref().is_some_and(|f| f.old.is_none()) {
            form = self.paint_form(ui, form, prefs);
        } else if form.is_none() && add_button(ui).clicked() {
            form = Some(Form::new(false));
        }
        // El selector de arriba puede haber abierto otro.
        self.form = form.or(self.form.take());
    }

    /// Devuelve el formulario si sigue abierto.
    fn paint_form(
        &mut self,
        ui: &mut egui::Ui,
        form: Option<Form>,
        prefs: &mut Preferences,
    ) -> Option<Form> {
        let mut form = form?;
        let provider = form.provider().ok();
        // Puede quedar una clave de otra vez en el almacén. Solo de los del catálogo: uno propio
        // cambia de cuenta con cada letra de la dirección.
        if let Some(provider) = provider.as_ref().filter(|_| form.preset.is_some()) {
            if self.running.is_some() && self.watched.insert(provider.account()) {
                self.send(Command::Watch(vec![provider.clone()]));
            }
        }
        form.email = provider.as_ref().and_then(|p| self.view.email(p)).map(str::to_string);
        form.page = self.view.page.as_ref().map(|(url, _)| url.clone());
        let state = provider.as_ref().and_then(|p| self.view.key(p).cloned());
        match form_card(ui, &mut form, &self.providers, state.as_ref()) {
            None => {}
            Some(FormAsk::Do(command)) => self.send(*command),
            Some(FormAsk::Agents) => self.to_agents = true,
            Some(FormAsk::Cancel) => {
                // Lo que no se ha guardado no deja una sesión abierta detrás.
                if let Some(provider) = provider.filter(Provider::signs_in) {
                    if state == Some(KeyState::Checking) {
                        self.send(Command::CancelSignIn(provider));
                    } else if form.old.is_none() && self.view.has_key(&provider) {
                        self.send(Command::SignOut(provider));
                    }
                }
                return None;
            }
            Some(FormAsk::Save(provider, key)) => {
                self.save(form.old, provider, key, prefs);
                return None;
            }
        }
        Some(form)
    }

    fn store(&mut self, prefs: &mut Preferences, change: impl FnOnce(&mut Providers)) {
        let mut all = self.providers.clone();
        change(&mut all);
        prefs.chat_providers = all.to_json();
        self.sync(prefs);
        // Si ya no está el que se usaba, que se elija otro.
        if self.route(prefs).is_none() {
            prefs.chat_model = None;
        }
    }

    fn forget(&mut self, provider: &Provider) {
        self.watched.remove(&provider.account());
        self.send(Command::ForgetKey(provider.clone()));
    }

    fn save(
        &mut self,
        old: Option<Provider>,
        mut provider: Provider,
        key: Option<ApiKey>,
        prefs: &mut Preferences,
    ) {
        if provider.id == UNSAVED_ID && old.is_none() {
            provider.id = self.providers.free_id(&provider.name);
        }
        let before = self.route(prefs).is_some_and(|r| self.view.usable(&r.provider));
        self.store(prefs, |all| all.put(provider.clone()));
        // En otra dirección, la clave de antes ya no sirve para nada.
        if let Some(old) = old.filter(|old| old.account() != provider.account()) {
            self.forget(&old);
        }
        // Quien añade su primer proveedor quiere usarlo.
        if !before && (key.is_some() || self.view.usable(&provider)) {
            if let Some(route) = provider.first() {
                prefs.chat_model = Some(route.reference().to_string());
            }
        }
        if let Some(key) = key {
            self.send(Command::SaveKey { provider, key });
        }
    }

    /// Un proveedor de la lista. `enabled` = no hay ningún formulario a medias.
    fn row(&mut self, ui: &mut egui::Ui, provider: &Provider, enabled: bool) -> Option<RowAsk> {
        let p = theme::of(ui.ctx());
        let mut ask = None;
        let (color, status, fine) = status(&p, provider, self.view.key(provider));
        card(ui, |ui| {
            let deleting = self.deleting.as_deref() == Some(&provider.id);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(enabled, |ui| {
                        if deleting {
                            if ui.button("Cancelar").clicked() {
                                self.deleting = None;
                            }
                            let sure = egui::RichText::new("Sí, eliminar").color(p.error);
                            if ui.button(sure).clicked() {
                                self.deleting = None;
                                ask = Some(RowAsk::Delete);
                            }
                            return;
                        }
                        let delete = egui::RichText::new("Eliminar").color(p.error);
                        let delete = ui.add(egui::Button::new(delete).frame(false));
                        ui.add_space(4.0);
                        let edit = ui.button("Editar");
                        for (button, what) in [(&delete, "Eliminar"), (&edit, "Editar")] {
                            button.widget_info(|| {
                                let name = format!("{what} {}", provider.name);
                                egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name)
                            });
                        }
                        if delete.clicked() {
                            self.deleting = Some(provider.id.clone());
                        }
                        if edit.clicked() {
                            ask = Some(RowAsk::Edit);
                        }
                    })
                    .response
                    .on_disabled_hover_text("Guarda o cancela antes lo que tienes abierto");
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        // El punto y la etiqueta caben siempre; el nombre se recorta.
                        let tag = if provider.preset().is_none() { 110.0 } else { 24.0 };
                        ui.scope(|ui| {
                            ui.set_max_width((ui.available_width() - tag).max(40.0));
                            let name = egui::RichText::new(&provider.name).strong();
                            ui.add(egui::Label::new(name).truncate());
                        });
                        if provider.preset().is_none() {
                            tag_label(ui, "Personalizado");
                        }
                        let (dot, seen) =
                            ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot.center(), 4.0, color);
                        seen.on_hover_text(&status);
                    });
                });
            });
            if deleting {
                let too = if provider.signs_in() {
                    "Se cierra también la sesión."
                } else {
                    "Se borra también su clave."
                };
                ui.label(format!("¿Eliminar {}? {too}", provider.name));
            } else if !fine {
                ui.add(egui::Label::new(egui::RichText::new(&status).color(color)).wrap());
            } else {
                let models = match provider.models.len() {
                    1 => "1 modelo".to_string(),
                    n => format!("{n} modelos"),
                };
                let line = format!("{models} · {}", provider.host());
                ui.add(egui::Label::new(egui::RichText::new(line).weak()).truncate());
            }
        });
        ask
    }
}

enum RowAsk {
    Edit,
    Delete,
}

/// El color del punto, lo que significa y si está todo en orden.
fn status(
    p: &theme::Palette,
    provider: &Provider,
    key: Option<&KeyState>,
) -> (egui::Color32, String, bool) {
    let account = provider.signs_in();
    match key {
        Some(KeyState::Ready { unsaved: Some(why) }) => (p.warning, unsaved_text(why), false),
        Some(KeyState::Ready { .. }) if account => (p.ok, "Listo: has entrado".into(), true),
        None if account => (p.text_weak, "Buscando tu cuenta…".into(), true),
        Some(KeyState::Checking) if account => {
            (p.text_weak, "Esperando al navegador…".into(), true)
        }
        Some(KeyState::Missing) if account => {
            (p.warning, "Pulsa «Editar» para entrar con tu cuenta".into(), false)
        }
        Some(KeyState::Ready { .. }) => (p.ok, "Listo: clave guardada".into(), true),
        Some(KeyState::Rejected(why)) => (p.error, why.clone(), false),
        _ if provider.is_local() => (p.ok, "Listo: está en tu red y no pide clave".into(), true),
        None => (p.text_weak, "Buscando la clave…".into(), true),
        Some(KeyState::Checking) => (p.text_weak, "Comprobando la clave…".into(), true),
        Some(KeyState::Missing) => (p.warning, "Falta la clave".into(), false),
    }
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    let line = theme::of(ui.ctx()).line;
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0_f32, line))
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        })
        .response
}

fn tag_label(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0_f32, theme::of(ui.ctx()).line))
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(5, 1))
        .show(ui, |ui| ui.label(egui::RichText::new(text).small()));
}

/// A todo lo ancho y con el borde a trazos: es el hueco del siguiente.
fn add_button(ui: &mut egui::Ui) -> egui::Response {
    let button = egui::Button::new(icons::with_text(icons::ADD, ADD))
        .fill(egui::Color32::TRANSPARENT)
        .stroke(egui::Stroke::NONE)
        .corner_radius(10);
    let button = ui.add_sized(egui::vec2(ui.available_width(), 42.0), button);
    let r = button.rect.shrink(0.5);
    let edge = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    let line = egui::Stroke::new(1.0_f32, theme::of(ui.ctx()).text_weak);
    ui.painter().extend(egui::Shape::dashed_line(&edge, line, 4.0, 4.0));
    button
}

fn form_card(
    ui: &mut egui::Ui,
    form: &mut Form,
    providers: &Providers,
    state: Option<&KeyState>,
) -> Option<FormAsk> {
    let p = theme::of(ui.ctx());
    let mut ask = None;
    let top = form.reveal && !form.tried;
    let done = egui::Frame::new()
        .fill(p.panel)
        .stroke(egui::Stroke::new(1.0_f32, p.line))
        .corner_radius(10)
        .inner_margin(14)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            ask = form_body(ui, form, providers, state);
        });
    if top {
        form.reveal = false;
        done.response.scroll_to_me(Some(egui::Align::Min));
    }
    ask
}

fn form_body(
    ui: &mut egui::Ui,
    form: &mut Form,
    providers: &Providers,
    state: Option<&KeyState>,
) -> Option<FormAsk> {
    let mut ask = None;
    if form.old.is_none() {
        tabs(ui, form);
    } else {
        ui.strong(format!("Editar {}", form.old.as_ref().map_or("", |p| &p.name)));
    }
    let saved = matches!(state, Some(KeyState::Ready { .. }));
    let checked = form.check(providers, saved);
    let mut errors = form.visible(checked.as_ref().err().cloned().unwrap_or_default());

    if form.custom {
        ui.columns(2, |ui| {
            let name = egui::TextEdit::singleline(&mut form.name).char_limit(40);
            field(&mut ui[0], "Nombre", name.hint_text("Mi servidor"));
            error(&mut ui[0], &mut form.reveal, errors.who.take());
            ui[1].label("Protocolo");
            let width = ui[1].available_width();
            egui::ComboBox::from_id_salt("provider_protocol")
                .selected_text(form.protocol.label())
                .width(width)
                .show_ui(&mut ui[1], |ui| {
                    for protocol in Protocol::ALL {
                        ui.selectable_value(&mut form.protocol, protocol, protocol.label());
                    }
                });
        });
        let example = match form.protocol {
            Protocol::OpenAi | Protocol::ChatGpt => "https://ejemplo.com/v1",
            Protocol::Anthropic => "https://ejemplo.com",
        };
        let url = egui::TextEdit::singleline(&mut form.url).hint_text(example);
        field(ui, "Dirección de la API", url);
        error(ui, &mut form.reveal, errors.url.take());
    } else if form.old.is_none() {
        choose_preset(ui, form, providers);
        error(ui, &mut form.reveal, errors.who.take());
        if form.preset.is_none() {
            return footer(ui, form, checked);
        }
    }
    if let Some(note) = form.preset.and_then(|p| p.note) {
        ui.add(egui::Label::new(egui::RichText::new(note).weak()).wrap());
    }

    let provider = form.provider();
    if provider.as_ref().is_ok_and(Provider::official)
        && ui
            .link("¿Tienes una suscripción de Claude? Conecta Claude Code")
            .on_hover_text("Con tu suscripción se usa desde Claude Code, no desde este chat")
            .clicked()
    {
        ask = Some(FormAsk::Agents);
    }
    let local = provider.as_ref().is_ok_and(Provider::is_local);
    let signs_in = provider.as_ref().is_ok_and(Provider::signs_in);
    let typing = match &provider {
        Ok(provider) if signs_in => {
            account_field(ui, form, provider, state, &mut ask);
            false
        }
        _ => key_field(ui, form, saved, local, &mut ask),
    };
    error(ui, &mut form.reveal, errors.key.take());
    if let Ok(provider) = &provider {
        let text = format!(
            "Lo que escribas, lo que adjuntes y el patrón abierto se envían a {}.",
            provider.host()
        );
        ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap());
    }

    ui.separator();
    let typed = ApiKey::typed(&form.key).ok().flatten();
    let can = provider.is_ok() && form.key.is_empty() == typed.is_none();
    let can = can && (typed.is_some() || saved || local);
    let mut find = false;
    ui.horizontal(|ui| {
        ui.strong("Modelos");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if form.asking.is_some() {
                ui.weak("Preguntando al proveedor");
                ui.add(egui::Spinner::new().size(14.0));
                return;
            }
            find = ui
                .add_enabled(can, egui::Button::new("Buscar modelos disponibles"))
                .on_hover_text("Gratis: solo pregunta qué modelos hay")
                .on_disabled_hover_text(if signs_in {
                    "Entra antes con tu cuenta"
                } else {
                    "Completa antes la dirección y la clave"
                })
                .clicked();
        });
    });
    // Con uno del catálogo no hace falta ni pulsarlo.
    // Los del plan dependen de la cuenta: se miran cada vez.
    let empty = form.models.is_empty() || signs_in;
    let alone = form.preset.is_some() && empty && !form.asked && !typing;
    if let (true, Ok(provider), None) = (can && (find || alone), &provider, &form.asking) {
        form.asked = true;
        form.asking = Some(provider.account());
        form.result = None;
        let provider = provider.clone();
        ask = Some(FormAsk::Do(Box::new(Command::Discover { provider, key: typed })));
    }
    found_text(ui, form);
    model_list(ui, form);
    error(ui, &mut form.reveal, errors.models.take());
    ui.horizontal(|ui| {
        let field = ui.add(
            egui::TextEdit::singleline(&mut form.manual)
                .hint_text("Nombre exacto de un modelo")
                .margin(ROOMY)
                .desired_width(240.0),
        );
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let add = egui::Button::new(icons::with_text(icons::ADD, "Añadir modelo"));
        if ui.add_enabled(!form.manual.trim().is_empty(), add).clicked() || enter {
            form.add_manual();
        }
    });
    footer(ui, form, checked).or(ask)
}

/// Del catálogo o propio. Al cambiar se empieza de cero.
fn tabs(ui: &mut egui::Ui, form: &mut Form) {
    let p = theme::of(ui.ctx());
    let mut custom = form.custom;
    egui::Frame::new().fill(p.control).corner_radius(8).inner_margin(3).show(ui, |ui| {
        ui.columns(2, |ui| {
            for (i, text) in ["Proveedor conocido", "API personalizada"].into_iter().enumerate() {
                let on = custom == (i == 1);
                let size = egui::vec2(ui[i].available_width(), 26.0);
                if ui[i].add_sized(size, egui::Button::selectable(on, text)).clicked() {
                    custom = i == 1;
                }
            }
        });
    });
    if custom != form.custom {
        *form = Form { reveal: false, ..Form::new(custom) };
    }
    let help = if custom {
        "Conecta un servidor propio, un intermediario o cualquier API compatible con OpenAI o con \
         Anthropic."
    } else {
        "Elige un proveedor de la lista y pon su clave de API, o entra con tu cuenta de ChatGPT."
    };
    ui.add(egui::Label::new(egui::RichText::new(help).weak()).wrap());
}

fn choose_preset(ui: &mut egui::Ui, form: &mut Form, providers: &Providers) {
    ui.label("Proveedor");
    let width = ui.available_width().min(280.0);
    let mut chosen = None;
    egui::ComboBox::from_id_salt("provider_preset")
        .selected_text(form.preset.map_or("Elige uno", |p| p.name))
        .width(width)
        .height(260.0)
        .show_ui(ui, |ui| {
            for preset in CATALOG.iter().filter(|p| providers.get(p.id).is_none()) {
                if ui.selectable_label(form.preset == Some(preset), preset.name).clicked() {
                    chosen = Some(preset);
                }
            }
        });
    if let Some(preset) = chosen.filter(|c| form.preset != Some(*c)) {
        *form = Form::from_preset(preset);
    }
}

/// En lugar de la clave: entrar con la cuenta, en el navegador.
fn account_field(
    ui: &mut egui::Ui,
    form: &mut Form,
    provider: &Provider,
    state: Option<&KeyState>,
    ask: &mut Option<FormAsk>,
) {
    let mut run = |command| *ask = Some(FormAsk::Do(Box::new(command)));
    let sign_in = |other| Command::SignIn { provider: provider.clone(), other };
    let mut other = false;
    match state {
        None => {
            ui.weak("Buscando tu cuenta…");
        }
        Some(KeyState::Checking) => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0));
                ui.label("Termina de entrar en el navegador.");
            });
            ui.horizontal(|ui| {
                if ui.button("Dejar de esperar").clicked() {
                    run(Command::CancelSignIn(provider.clone()));
                }
                if let Some(page) = &form.page {
                    ui.hyperlink_to("Abrir la página otra vez", page)
                        .on_hover_text("Si no se ha abierto sola");
                }
            });
        }
        Some(KeyState::Ready { unsaved }) => {
            let who = match &form.email {
                Some(email) => format!("Has entrado como {email}."),
                None => "Has entrado con tu cuenta.".to_string(),
            };
            ui.add(egui::Label::new(who).wrap());
            if let Some(why) = unsaved {
                ui.colored_label(theme::of(ui.ctx()).warning, unsaved_text(why));
            }
            ui.horizontal(|ui| {
                if ui.button("Cerrar sesión").clicked() {
                    run(Command::SignOut(provider.clone()));
                }
                other = ui.button("Usar otra cuenta").clicked();
                ui.hyperlink_to(MANAGE_USAGE, USAGE_PAGE);
            });
        }
        Some(KeyState::Missing | KeyState::Rejected(_)) => {
            let failed = if let Some(KeyState::Rejected(why)) = state { Some(why) } else { None };
            if let Some(why) = failed {
                let why = egui::RichText::new(why).color(theme::of(ui.ctx()).error);
                ui.add(egui::Label::new(why).wrap());
            }
            ui.horizontal(|ui| {
                let text = format!("Continuar con {}", provider.name);
                if ui.add(icons::primary(ui, icons::KEY, &text)).clicked() {
                    run(sign_in(false));
                    form.asked = false;
                }
                if failed.is_some() || form.email.is_some() {
                    other = ui.button("Usar otra cuenta").clicked();
                }
            });
        }
    }
    if other {
        run(sign_in(true));
        form.asked = false;
    }
}

/// La primera vez que se entra. `true` = ya lo ha leído.
fn welcome(ctx: &egui::Context) -> bool {
    let modal = egui::Modal::new(egui::Id::new("plan_de_chatgpt")).show(ctx, |ui| {
        ui.set_max_width(360.0);
        ui.heading("Estás usando tu plan de ChatGPT");
        ui.add_space(6.0);
        ui.label(
            "Lo que pidas en el chat con sus modelos cuenta para los límites de tu plan. En los \
             ajustes de ChatGPT ves lo gastado y puedes ponerle un límite a esta aplicación.",
        );
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let read = ui.add(icons::primary(ui, icons::CHECK, "Entendido")).clicked();
            ui.hyperlink_to(MANAGE_USAGE, USAGE_PAGE);
            read
        })
        .inner
    });
    modal.inner || modal.should_close()
}

/// Devuelve si se está escribiendo en él.
fn key_field(
    ui: &mut egui::Ui,
    form: &mut Form,
    saved: bool,
    local: bool,
    ask: &mut Option<FormAsk>,
) -> bool {
    let label = ui.horizontal(|ui| {
        let label = ui.label("Clave de API");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(url) = form.preset.and_then(|p| p.keys) {
                ui.hyperlink_to("Crear una clave", url);
            }
            if let (true, Some(old)) = (saved, &form.old) {
                if ui.button("Quitar la guardada").clicked() {
                    *ask = Some(FormAsk::Do(Box::new(Command::ForgetKey(old.clone()))));
                }
            }
        });
        label
    });
    let hint = match (saved, local) {
        (true, _) => "Guardada. Escribe otra para cambiarla",
        (_, true) => "Solo si el servidor la pide",
        _ => "Pega aquí la clave",
    };
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (icon, name) = if form.show_key {
                (icons::HIDDEN, "Ocultar la clave")
            } else {
                (icons::VISIBLE, "Mostrar la clave")
            };
            if icons::button(ui, icon, name, false).clicked() {
                form.show_key = !form.show_key;
            }
            let edit = egui::TextEdit::singleline(&mut form.key)
                .password(!form.show_key)
                .hint_text(hint)
                .margin(ROOMY)
                .desired_width(f32::INFINITY);
            let field = ui.add(edit).labelled_by(label.inner.id);
            if field.changed() {
                form.asked = false;
            }
            field.has_focus()
        })
        .inner
    })
    .inner
}

fn field(ui: &mut egui::Ui, label: &str, edit: egui::TextEdit) -> egui::Response {
    let label = ui.label(label);
    ui.add(edit.margin(ROOMY).desired_width(f32::INFINITY)).labelled_by(label.id)
}

/// Debajo de su campo. El primero de un intento fallido se lleva a la vista.
fn error(ui: &mut egui::Ui, reveal: &mut bool, why: Option<String>) {
    let Some(why) = why else { return };
    let text = egui::RichText::new(why).color(theme::of(ui.ctx()).error);
    let label = ui.add(egui::Label::new(text).wrap());
    if std::mem::take(reveal) {
        label.scroll_to_me(Some(egui::Align::Center));
    }
}

fn found_text(ui: &mut egui::Ui, form: &Form) {
    let text = match &form.result {
        Some(Ok(0)) => "No dice cuáles tiene. Escribe abajo el nombre.".to_string(),
        Some(Ok(1)) => "Tiene un modelo.".to_string(),
        Some(Ok(n)) => format!("Tiene {n}. Marca los que quieras usar."),
        Some(Err(problem)) => {
            let text = format!("{} También puedes escribir abajo el nombre.", problem.text);
            let text = egui::RichText::new(text).color(theme::of(ui.ctx()).warning);
            let label = ui.add(egui::Label::new(text).wrap());
            if let Some(detail) = &problem.detail {
                label.on_hover_text(detail);
            }
            return;
        }
        None if form.models.is_empty() => {
            "Búscalos con el botón o escribe abajo el nombre del que quieras usar.".to_string()
        }
        None => return,
    };
    ui.add(egui::Label::new(egui::RichText::new(text).weak()).wrap());
}

fn footer(
    ui: &mut egui::Ui,
    form: &mut Form,
    checked: Result<(Provider, Option<ApiKey>), Errors>,
) -> Option<FormAsk> {
    let mut ask = None;
    ui.separator();
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let text = if form.old.is_none() { ADD } else { "Guardar cambios" };
            // Siempre se puede pulsar: así dice qué falta en vez de quedarse apagado.
            if ui.add(icons::primary(ui, icons::CHECK, text)).clicked() {
                match checked {
                    Ok((provider, key)) => ask = Some(FormAsk::Save(provider, key)),
                    Err(_) => (form.tried, form.reveal) = (true, true),
                }
            }
            if ui.button("Cancelar").clicked() {
                ask = Some(FormAsk::Cancel);
            }
        });
    });
    ask
}

fn model_list(ui: &mut egui::Ui, form: &mut Form) {
    if form.models.is_empty() {
        return;
    }
    if form.models.len() > 8 {
        let hint = icons::with_text(icons::SEARCH, "Filtrar");
        ui.add(egui::TextEdit::singleline(&mut form.filter).hint_text(hint).desired_width(240.0));
    }
    let filter = plain(form.filter.trim());
    egui::ScrollArea::vertical().id_salt("provider_models").max_height(190.0).show(ui, |ui| {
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

    fn preset(id: &str) -> &'static Preset {
        CATALOG.iter().find(|p| p.id == id).unwrap()
    }

    fn filled() -> Form {
        let mut form = Form::from_preset(preset("deepseek"));
        form.manual = " deepseek-chat ".into();
        form.add_manual();
        form.key = "sk-secreta".into();
        form
    }

    fn save(chat: &mut ChatRes, form: Form, prefs: &mut Preferences) {
        let (provider, key) = form.check(&chat.providers, false).unwrap();
        chat.save(form.old, provider, key, prefs);
    }

    /// GARANTIZA que buscar modelos no cambia los ya elegidos, y que lo que contesta otro
    /// proveedor (se cambió la dirección mientras tanto) no se mezcla.
    #[test]
    fn lo_encontrado_no_pisa_lo_elegido() {
        let mut form = filled();
        form.models[0].0.images = true;
        let account = form.provider().unwrap().account();
        let found = Ok(["deepseek-chat", "b", "c"].map(ModelInfo::new).to_vec());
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

    /// GARANTIZA que el primer proveedor se elige solo, que añadir otro no cambia el elegido, y
    /// que al eliminar el elegido NO se pasa a otro sin preguntar. La clave no va a las
    /// preferencias.
    #[test]
    fn un_proveedor_se_guarda_y_se_elimina() {
        let (mut chat, mut prefs) = (ChatRes::default(), Preferences::default());
        assert_eq!(chat.route(&prefs), None);
        save(&mut chat, filled(), &mut prefs);
        assert_eq!(prefs.chat_model.as_deref(), Some("deepseek:deepseek-chat"));
        assert!(!prefs.to_json().contains("secreta"));
        let account = chat.providers.all()[0].account();
        let state = KeyState::Ready { unsaved: None };
        chat.view.apply(agent_chat::Event::Key { account, state });

        let mut own = Form::new(true);
        own.name = "Mistral".into();
        own.url = "http://nas:1234/v1".into();
        own.models.push((ModelInfo::new("m"), true));
        save(&mut chat, own, &mut prefs);
        assert_eq!(chat.route(&prefs).unwrap().provider.id, "deepseek");
        assert!(chat.providers.get("mistral").is_none(), "ese es el del catálogo");

        chat.store(&mut prefs, |all| all.remove("deepseek"));
        assert_eq!((chat.route(&prefs), prefs.chat_model.as_deref()), (None, None));
        assert_eq!(chat.providers.all().len(), 1);
    }

    /// GARANTIZA que no se guarda nada a medias, y que lo vacío no se reprocha antes de tiempo.
    #[test]
    fn el_formulario_dice_lo_que_falta() {
        let none = Providers::default();
        let errors = |form: &Form, all: &Providers| form.check(all, false).unwrap_err();
        let mut own = Form::new(true);
        let e = errors(&own, &none);
        assert!(e.who.is_some() && e.url.is_some() && e.models.is_some());
        assert_eq!(own.visible(e), Errors::default());
        own.url = "http://a.com".into();
        assert!(own.visible(errors(&own, &none)).url.is_some(), "lo mal escrito, sí");
        own.tried = true;
        assert!(own.visible(errors(&own, &none)).who.is_some());

        let mut form = filled();
        assert!(form.check(&none, false).is_ok());
        form.key = "API_KEY=sk-1".into();
        assert!(errors(&form, &none).key.is_some());
        form.key.clear();
        assert!(errors(&form, &none).key.is_some());
        assert!(form.check(&none, true).is_ok(), "ya había una guardada");

        let mut all = Providers::default();
        all.put(filled().provider().unwrap());
        own.name = " deepseek".into();
        assert!(errors(&own, &all).who.unwrap().contains("Ya hay"));

        let mut edit = Form::edit(&all.all()[0]);
        assert!(edit.check(&all, false).is_ok(), "en blanco es dejarla como está");
        edit.url = "https://otro.com/v1".into();
        assert!(errors(&edit, &all).key.is_some(), "la clave de antes no va a otro sitio");
    }

    /// GARANTIZA que al elegir otro proveedor no se le manda la clave escrita para el anterior.
    #[test]
    fn la_clave_escrita_no_pasa_a_otro() {
        assert_eq!(filled().key, "sk-secreta");
        assert_eq!(Form::from_preset(preset("openai")).key, "");
    }

    /// GARANTIZA que con ChatGPT no se pide clave ni se guarda sin haber entrado, que al entrar se
    /// buscan sus modelos solos y que cada estado se pinta.
    #[test]
    fn con_chatgpt_se_entra_en_vez_de_poner_una_clave() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        let all = Providers::default();
        let mut form = Form::from_preset(preset("chatgpt"));
        form.models.push((ModelInfo::new("gpt-b"), true));
        assert!(form.check(&all, false).unwrap_err().key.unwrap().contains("ChatGPT"));
        assert!(form.check(&all, true).is_ok());
        form.page = Some("https://auth.openai.com/x".into());
        form.email = Some("ana@ejemplo.com".into());
        let mut asks = Vec::new();
        for state in [
            None,
            Some(KeyState::Missing),
            Some(KeyState::Rejected("No.".into())),
            Some(KeyState::Checking),
            Some(KeyState::Ready { unsaved: Some("no hay almacén".into()) }),
        ] {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    asks.extend(form_card(ui, &mut form, &all, state.as_ref()));
                });
            });
        }
        let [FormAsk::Do(command)] = &asks[..] else { panic!("{}", asks.len()) };
        assert!(matches!(**command, Command::Discover { key: None, .. }));
    }

    /// GARANTIZA que al entrar deja de esperarse al navegador, se sabe con qué cuenta y se avisa la
    /// primera vez.
    #[test]
    fn entrar_se_nota_en_la_ventana() {
        let mut view = crate::chat::view::ChatView::default();
        let provider = preset("chatgpt").provider();
        let account = provider.account();
        let url = "https://auth.openai.com/x".to_string();
        view.apply(agent_chat::Event::SignInPage { account: account.clone(), url });
        assert!(view.page.is_some());
        let email = Some("ana@ejemplo.com".to_string());
        view.apply(agent_chat::Event::Signed { account: account.clone(), email, first: true });
        view.apply(agent_chat::Event::Key { account, state: KeyState::Ready { unsaved: None } });
        assert!(view.page.is_none() && view.welcome && view.usable(&provider));
        assert_eq!(view.email(&provider), Some("ana@ejemplo.com"));
    }

    /// GARANTIZA que con uno del catálogo se buscan los modelos solos y UNA vez, y no mientras no
    /// haya clave.
    #[test]
    fn los_modelos_se_buscan_solos() {
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        let all = Providers::default();
        let paint = |form: &mut Form, state: Option<&KeyState>| {
            let mut ask = None;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ask = ask.take().or(form_card(ui, form, &all, state));
                });
            });
            ask
        };
        let asked =
            |ask| matches!(ask, Some(FormAsk::Do(c)) if matches!(*c, Command::Discover { .. }));
        let mut form = Form::from_preset(preset("openai"));
        assert!(paint(&mut form, None).is_none());
        form.key = "sk-1".into();
        assert!(asked(paint(&mut form, None)));
        assert!(paint(&mut form, None).is_none());
        assert!(asked(paint(&mut Form::from_preset(preset("ollama")), None)));

        let ready = KeyState::Ready { unsaved: None };
        for mut form in
            [Form::new(false), Form::new(true), filled(), Form::edit(&Provider::anthropic())]
        {
            form.tried = true;
            assert!(paint(&mut form, Some(&ready)).is_none());
        }
    }
}
