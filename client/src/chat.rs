//! CHAT integrado (ADR-0018 y 0019): el modelo que elija el usuario, con su clave, maneja el
//! proyecto abierto.
//!
//! Solo escritorio, como los agentes externos. No se enciende hasta que se abre el panel o su
//! apartado de los ajustes: hasta entonces no hay hilo ni se toca el almacén de credenciales.
//!
//! - [`view`]: lo que se ve de la conversación (sin egui ni red).
//! - [`panel`]: cómo se pinta. [`picker`], el selector de modelos; [`commands`], los de «/».
//! - [`models`]: el apartado «Modelos» de los ajustes.
//! - [`files`]: lo que se adjunta.
//!
//! Lo que piden sus herramientas lo atiende `agents::bridge`, con las reglas de cualquier agente.

pub mod commands;
pub mod files;
mod gate;
pub mod models;
pub mod panel;
pub mod picker;
pub mod view;

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;

use agent_chat::{Attachment, Chat, Command, Event, ModelRef, Parts, Providers, Route};
use bevy::prelude::*;
use bevy::winit::EventLoopProxyWrapper;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass};
use mcp_server::{Job, Jobs, LocalTools};
use project_store::ProjectId;

use crate::agents::waker;
use crate::app_screen::ScreenSet;
use crate::settings::{Preferences, PreferencesRes, Section, SettingsRes};
use crate::ui::{ChatStatusRes, UiActionMsg};
use crate::ui_panel::UiAction;
use view::ChatView;

/// Cuánto se espera a la ventana: más que con un agente externo, porque aquí un gesto a medias es
/// del mismo usuario que está pidiendo.
const APP_TIMEOUT: Duration = Duration::from_secs(20);
const COMPUTE_TIMEOUT: Duration = Duration::from_secs(120);

struct Running {
    chat: Chat,
    /// `Receiver` no es `Sync` y un recurso de Bevy debe serlo.
    jobs: Mutex<Jobs>,
}

/// Con qué nombre va la imagen de la pestaña Árbol.
const FIGURE: &str = "Figura.png";

#[derive(Resource, Default)]
pub struct ChatRes {
    pub view: ChatView,
    running: Option<Running>,
    /// `None` = no hay de dónde arrancar (las pruebas).
    parts: Option<fn(LocalTools) -> Parts>,
    /// De qué proyecto es la conversación.
    project: Option<Option<ProjectId>>,
    providers: Providers,
    /// Lo que había en las preferencias al leerlos.
    source: serde_json::Value,
    /// Las cuentas cuya clave ya se ha mandado buscar.
    watched: HashSet<String>,
    /// El proveedor que se está añadiendo o cambiando en los ajustes.
    form: Option<models::Form>,
    /// Se ha pedido ir al apartado «Agentes».
    to_agents: bool,
    /// El que se ha pedido eliminar y falta confirmarlo.
    deleting: Option<String>,
    /// El panel se veía en el fotograma anterior.
    shown: bool,
    files: files::Files,
}

impl ChatRes {
    /// Arranca si no lo estaba.
    pub fn ensure_started(&mut self, proxy: Option<&EventLoopProxyWrapper>) {
        let Some(parts) = self.parts.filter(|_| self.running.is_none()) else { return };
        let (tools, jobs) = LocalTools::new(waker(proxy), APP_TIMEOUT, COMPUTE_TIMEOUT);
        match Chat::start(parts(tools), waker(proxy)) {
            Ok(chat) => self.running = Some(Running { chat, jobs: Mutex::new(jobs) }),
            Err(why) => {
                warn!("no se pudo arrancar el chat: {why}");
                self.parts = None;
                self.view.broken = Some(format!("El chat no ha podido arrancar: {why}"));
            }
        }
    }

    /// Pone al día los proveedores con las preferencias y busca las claves que falten.
    pub fn sync(&mut self, prefs: &Preferences) {
        if self.source != prefs.chat_providers {
            self.source = prefs.chat_providers.clone();
            self.providers = Providers::from_json(&self.source);
        }
        if self.running.is_none() {
            return;
        }
        let new: Vec<_> = self
            .providers
            .all()
            .iter()
            .filter(|p| self.watched.insert(p.account()))
            .cloned()
            .collect();
        if !new.is_empty() {
            self.send(Command::Watch(new));
        }
    }

    /// `true` una vez tras pedir ir a «Agentes».
    pub fn take_agents_request(&mut self) -> bool {
        std::mem::take(&mut self.to_agents)
    }

    pub fn providers(&self) -> &Providers {
        &self.providers
    }

    /// El modelo elegido. Si ya no está NO se pone otro: mandaría la conversación, y el gasto, a
    /// quien el usuario no ha elegido.
    pub fn route(&self, prefs: &Preferences) -> Option<Route> {
        self.providers.route(&ModelRef::parse(prefs.chat_model.as_deref()?))
    }

    pub fn send(&mut self, command: Command) {
        self.view.sent(&command);
        if let Some(running) = &self.running {
            running.chat.send(command);
        }
    }

    /// Pone este texto en el campo.
    pub fn write(&mut self, draft: &str) {
        self.view.draft = draft.to_string();
        self.view.focus = true;
    }

    /// Abre el selector de modelos.
    pub fn show_models(&mut self) {
        self.view.open_picker = true;
    }

    /// Lo que se ha soltado sobre la ventana con el chat abierto.
    pub fn attach_dropped(&mut self, files: Vec<(String, Result<Vec<u8>, String>)>) {
        self.files.dropped(files);
    }

    /// Deja listo el encargo de sacar el esqueleto de esta imagen. Lo envía el usuario: gasta su
    /// dinero y la imagen sale de su equipo.
    pub fn ask_with_picture(&mut self, png: &[u8]) {
        // Lo que el usuario tuviera a medio escribir se conserva; pulsar dos veces no lo duplica.
        if !self.view.draft.contains(commands::SKELETON) {
            let draft = format!("{}\n\n{}", commands::SKELETON, self.view.draft);
            self.write(draft.trim_end());
        }
        self.view.files.retain(|f| f.name != FIGURE);
        self.view.attached(Attachment::read(FIGURE, png));
    }

    pub fn reset(&mut self) {
        self.view.reset();
        if let Some(running) = &mut self.running {
            running.chat.reset();
        }
    }

    /// Otro proyecto, otra conversación: si siguiera la anterior, editaría el que no es.
    pub fn follow(&mut self, project: Option<ProjectId>) {
        if self.project != Some(project) {
            self.project = Some(project);
            if !self.view.is_empty() {
                self.reset();
            }
        }
    }

    /// La siguiente petición de una herramienta. Las de una conversación ya olvidada se tiran.
    pub(crate) fn next_job(&self) -> Option<Job> {
        let running = self.running.as_ref()?;
        let jobs = running.jobs.lock().ok()?;
        while let Some(job) = jobs.next() {
            if running.chat.settled() {
                return Some(job);
            }
        }
        None
    }

    fn poll(&mut self) -> bool {
        // Antes de recoger: si ya no queda nada en marcha, lo último ya está en el canal.
        let reading = self.files.busy();
        let mut any = std::mem::replace(&mut self.view.reading, reading) != reading;
        for file in self.files.ready() {
            self.view.attached(file);
            any = true;
        }
        let Some(running) = &mut self.running else { return any };
        while let Some(event) = running.chat.next_event() {
            if let (Event::Models { account, found }, Some(form)) = (&event, &mut self.form) {
                form.found(account, found);
            }
            self.view.apply(event);
            any = true;
        }
        any
    }
}

/// Recoge lo que haya dicho el hilo del chat.
fn poll_chat(mut chat: ResMut<ChatRes>, mut status: ResMut<ChatStatusRes>) {
    if chat.bypass_change_detection().poll() {
        chat.set_changed();
    }
    if status.busy != chat.view.busy() {
        status.busy = chat.view.busy();
    }
}

fn chat_ui(
    mut contexts: EguiContexts,
    mut chat: ResMut<ChatRes>,
    mut status: ResMut<ChatStatusRes>,
    mut prefs: ResMut<PreferencesRes>,
    mut settings: ResMut<SettingsRes>,
    mut actions: MessageWriter<UiActionMsg>,
    proxy: Option<Res<EventLoopProxyWrapper>>,
) -> Result {
    if !status.open {
        if chat.shown {
            chat.shown = false;
        }
        return Ok(());
    }
    if !chat.shown {
        // Se abre listo para escribir.
        chat.shown = true;
        chat.view.focus = true;
    }
    let ctx = contexts.ctx_mut()?;
    let proxy = proxy.as_deref();
    chat.ensure_started(proxy);
    let route = {
        let chat = chat.bypass_change_detection();
        chat.sync(&prefs.values);
        chat.route(&prefs.values)
    };
    let chat = &mut *chat;
    for ask in panel::show(ctx, &mut chat.view, &chat.providers, route.as_ref()) {
        match ask {
            panel::Ask::Do(command) => chat.send(command),
            panel::Ask::New => chat.reset(),
            panel::Ask::Pick(model) => prefs.values.chat_model = Some(model.to_string()),
            panel::Ask::Attach => {
                chat.files.read(files::pick(), waker(proxy));
            }
            panel::Ask::Paste => chat.files.paste(waker(proxy)),
            panel::Ask::Settings => settings.open_at(Section::Models),
            // Lo mismo que pulsar la pestaña.
            panel::Ask::Tree => {
                actions.write(UiActionMsg(UiAction::StageTree));
            }
            panel::Ask::Pattern => {
                actions.write(UiActionMsg(UiAction::StagePattern));
            }
            panel::Ask::Edit(id) => {
                chat.edit(&id);
                settings.open_at(Section::Models);
            }
            panel::Ask::AddProvider => {
                chat.add_provider();
                settings.open_at(Section::Models);
            }
            panel::Ask::Close => status.open = false,
        }
    }
    Ok(())
}

pub struct ChatPlugin {
    parts: Option<fn(LocalTools) -> Parts>,
}

impl ChatPlugin {
    pub fn real() -> Self {
        ChatPlugin { parts: Some(Parts::real) }
    }

    /// Sin red ni almacén de credenciales: solo el panel.
    pub fn offline() -> Self {
        ChatPlugin { parts: None }
    }
}

impl Plugin for ChatPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ChatRes { parts: self.parts, ..default() })
            .init_resource::<ChatStatusRes>()
            .add_systems(Update, poll_chat)
            .add_systems(
                EguiPrimaryContextPass,
                // Entre las barras y los paneles del editor: ocupa el borde derecho entero y el
                // lienzo se queda con lo que sobra, en las tres pestañas.
                chat_ui
                    .after(crate::ui::workspace_ui)
                    .before(crate::editor_panels::editor_panels)
                    .in_set(ScreenSet::Editor),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA que «Proponer el esqueleto» deja la imagen y el encargo sin enviar nada, que no
    /// pisa lo que el usuario estaba escribiendo y que repetirlo no los duplica.
    #[test]
    fn asking_for_the_skeleton_only_prepares_the_message() {
        let mut chat = ChatRes::default();
        chat.write("con las alas abiertas");
        let png = files::png(2, 2, &[90; 16]).unwrap();
        for _ in 0..2 {
            chat.ask_with_picture(&png);
        }
        let view = &chat.view;
        assert_eq!(view.draft, format!("{}\n\ncon las alas abiertas", commands::SKELETON));
        assert_eq!(view.files.len(), 1, "{:?}", view.hint);
        assert!(view.files[0].is_image() && view.is_empty() && !view.busy());
    }
}
