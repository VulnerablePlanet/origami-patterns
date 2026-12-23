//! AJUSTES de la aplicación: lo que se recuerda entre arranques y la ventana que lo cambia.
//!
//! Hay un solo sitio donde buscar un ajuste. La ventana se abre desde el editor y desde la
//! lista de proyectos (engranaje o `Ctrl+,`), y cada cambio se ve y se guarda al momento: no
//! hay «Aceptar». Lo que es de un proyecto (papel, rejilla) sigue en su panel.
//!
//! En escritorio se guarda en `preferences.json`, junto a `config.json`; en la web, en
//! `localStorage`. Un archivo ausente, roto o de otra versión da los valores por defecto.

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::app::PresetRes;
use crate::icons;
use crate::input_map::InputPreset;
use crate::theme::custom::{CustomTheme, ThemeChoice};
use crate::theme::{self, Palette, ThemeId, ThemeRes, UiSize};
use crate::ui::UiActionMsg;
use crate::ui_panel::{self, UiAction};

mod themes;

/// Lo que el usuario ha elegido.
#[derive(Debug, Clone, PartialEq)]
pub struct Preferences {
    pub theme: ThemeChoice,
    /// Los temas creados por el usuario, en el orden en que los creó.
    pub custom: Vec<CustomTheme>,
    pub size: UiSize,
    /// Dibujar el árbol con longitudes enteras y ángulos de 15 grados.
    pub tree_snap: bool,
    pub tree_lengths: bool,
    /// Qué botones giran y desplazan la vista 3D.
    pub mouse: InputPreset,
    /// El modelo del chat (solo escritorio); `None` = el de por defecto.
    pub chat_model: Option<String>,
    /// Los servicios de IA y sus modelos (solo escritorio). Los entiende `chat`; sin claves.
    pub chat_providers: serde_json::Value,
}

impl Default for Preferences {
    fn default() -> Self {
        Preferences {
            theme: ThemeChoice::default(),
            custom: Vec::new(),
            size: UiSize::default(),
            tree_snap: true,
            tree_lengths: true,
            mouse: InputPreset::default(),
            chat_model: None,
            chat_providers: serde_json::Value::Null,
        }
    }
}

const PRESETS: [(InputPreset, &str, &str); 3] = [
    (InputPreset::Blender, "blender", "Blender"),
    (InputPreset::Maya, "maya", "Maya"),
    (InputPreset::Cad, "cad", "CAD"),
];

impl Preferences {
    /// Cada valor que falte o no se entienda se queda en el de por defecto; el resto vale.
    pub fn from_json(text: &str) -> Preferences {
        let v: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
        let base = Preferences::default();
        let custom: Vec<CustomTheme> = v["themes"]
            .as_array()
            .map(|all| all.iter().filter_map(CustomTheme::from_json).collect())
            .unwrap_or_default();
        Preferences {
            // Un tema propio que ya no está deja el de por defecto.
            theme: v["theme"]
                .as_str()
                .and_then(ThemeChoice::from_key)
                .filter(|t| match t {
                    ThemeChoice::Custom(id) => custom.iter().any(|c| c.id == *id),
                    ThemeChoice::BuiltIn(_) => true,
                })
                .unwrap_or(base.theme),
            custom,
            size: v["size"].as_str().and_then(UiSize::from_key).unwrap_or(base.size),
            tree_snap: v["tree_snap"].as_bool().unwrap_or(base.tree_snap),
            tree_lengths: v["tree_lengths"].as_bool().unwrap_or(base.tree_lengths),
            mouse: v["mouse"]
                .as_str()
                .and_then(|k| PRESETS.iter().find(|p| p.1 == k))
                .map_or(base.mouse, |p| p.0),
            chat_model: v["chat_model"].as_str().map(str::to_string),
            chat_providers: v["chat_providers"].clone(),
        }
    }

    pub fn to_json(&self) -> String {
        let mouse = PRESETS.iter().find(|p| p.0 == self.mouse).map_or("blender", |p| p.1);
        serde_json::json!({
            "theme": self.theme.key(),
            "themes": self.custom.iter().map(CustomTheme::to_json).collect::<Vec<_>>(),
            "size": self.size.key(),
            "tree_snap": self.tree_snap,
            "tree_lengths": self.tree_lengths,
            "mouse": mouse,
            "chat_model": self.chat_model,
            "chat_providers": self.chat_providers,
        })
        .to_string()
    }

    /// Los colores en uso.
    pub fn palette(&self) -> Palette {
        self.palette_of(self.theme)
    }

    fn palette_of(&self, choice: ThemeChoice) -> Palette {
        match choice {
            ThemeChoice::BuiltIn(id) => *id.palette(),
            ThemeChoice::Custom(id) => self
                .custom
                .iter()
                .find(|c| c.id == id)
                .map_or(*ThemeId::default().palette(), |c| c.palette),
        }
    }
}

/// Las preferencias y dónde se guardan.
#[derive(Resource, Default)]
pub struct PreferencesRes {
    pub values: Preferences,
    store: Store,
    /// Lo último que se guardó, para no escribir dos veces lo mismo.
    saved: Preferences,
}

/// Dónde viven. `Nowhere`: funcionan, pero no se recuerdan (las pruebas).
#[derive(Default)]
enum Store {
    #[default]
    Nowhere,
    #[cfg(not(target_arch = "wasm32"))]
    File(std::path::PathBuf),
    #[cfg(target_arch = "wasm32")]
    Browser,
}

#[cfg(target_arch = "wasm32")]
const BROWSER_KEY: &str = "origami-preferences";

#[cfg(target_arch = "wasm32")]
fn browser_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

impl Store {
    fn read(&self) -> Option<String> {
        match self {
            Store::Nowhere => None,
            #[cfg(not(target_arch = "wasm32"))]
            Store::File(path) => std::fs::read_to_string(path).ok(),
            #[cfg(target_arch = "wasm32")]
            Store::Browser => browser_storage()?.get_item(BROWSER_KEY).ok().flatten(),
        }
    }

    fn write(&self, text: &str) -> Result<(), String> {
        match self {
            Store::Nowhere => {
                let _ = text;
                Ok(())
            }
            #[cfg(not(target_arch = "wasm32"))]
            Store::File(path) => write_file(path, text).map_err(|e| e.to_string()),
            #[cfg(target_arch = "wasm32")]
            Store::Browser => browser_storage()
                .ok_or("el navegador no deja guardar")?
                .set_item(BROWSER_KEY, text)
                .map_err(|_| "el navegador no deja guardar".to_string()),
        }
    }
}

/// Escribe aparte y renombra: un corte a medias no deja un archivo roto.
#[cfg(not(target_arch = "wasm32"))]
fn write_file(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

impl PreferencesRes {
    /// Las del usuario de este equipo (o de este navegador).
    pub fn from_system() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let store = {
            let dirs = crate::project_store::startup::platform_dirs();
            project_store::root::config_dir_for_settings(&dirs)
                .map_or(Store::Nowhere, |d| Store::File(d.join("preferences.json")))
        };
        #[cfg(target_arch = "wasm32")]
        let store = Store::Browser;
        PreferencesRes::load(store)
    }

    fn load(store: Store) -> Self {
        let values = store.read().map(|t| Preferences::from_json(&t)).unwrap_or_default();
        PreferencesRes { saved: values.clone(), values, store }
    }

    fn save_if_changed(&mut self) {
        if self.values == self.saved {
            return;
        }
        // Si no se puede escribir, se avisa una vez y el cambio vale para esta sesión.
        self.saved = self.values.clone();
        if let Err(why) = self.store.write(&self.values.to_json()) {
            warn!("no se pudieron guardar las preferencias: {why}");
        }
    }
}

/// Los apartados de la ventana.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Appearance,
    Editor,
    /// Solo escritorio: el navegador no tiene carpeta que elegir ni puede abrir un puerto.
    Projects,
    Models,
    Agents,
    Shortcuts,
    About,
}

impl Section {
    const ALL: [Section; 7] = [
        Section::Appearance,
        Section::Editor,
        Section::Projects,
        Section::Models,
        Section::Agents,
        Section::Shortcuts,
        Section::About,
    ];

    fn label(self) -> (&'static str, &'static str) {
        match self {
            Section::Appearance => (icons::THEME, "Apariencia"),
            Section::Editor => (icons::EDITOR, "Editor"),
            Section::Projects => (icons::PROJECTS, "Proyectos"),
            Section::Models => (icons::MODELS, "Modelos"),
            Section::Agents => (icons::AGENTS, "Agentes"),
            Section::Shortcuts => (icons::KEYBOARD, "Atajos de teclado"),
            Section::About => (icons::ABOUT, "Acerca de"),
        }
    }

    fn exists(self) -> bool {
        cfg!(not(target_arch = "wasm32"))
            || !matches!(self, Section::Projects | Section::Models | Section::Agents)
    }
}

/// La ventana de ajustes.
#[derive(Resource, Default)]
pub struct SettingsRes {
    open: bool,
    view: View,
}

/// Qué enseña la ventana.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct View {
    section: Section,
    /// Se está editando el tema propio elegido.
    editing: bool,
    /// Se pidió borrar ese tema y falta confirmarlo.
    deleting: bool,
    /// El título de la página que ha abierto un apartado de los de [`desktop_section`].
    page: Option<&'static str>,
}

impl SettingsRes {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Abre la ventana en el último apartado visto.
    pub fn open(&mut self) {
        self.open = true;
    }

    /// Abre el editor del tema propio en uso.
    pub fn edit_theme(&mut self) {
        self.view = View { editing: true, ..View::default() };
        self.open = true;
    }

    /// Abre una página de un apartado.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_page(&mut self, section: Section, page: &'static str) {
        self.view = View { section, page: Some(page), ..View::default() };
        self.open = true;
    }

    pub fn open_at(&mut self, section: Section) {
        self.view = View { section, ..View::default() };
        self.open = true;
    }
}

/// Lo que solo existe en escritorio.
#[derive(bevy::ecs::system::SystemParam)]
pub struct DesktopParams<'w, 's> {
    #[cfg(not(target_arch = "wasm32"))]
    folder: Option<ResMut<'w, crate::folder_settings::FolderSettingsRes>>,
    #[cfg(not(target_arch = "wasm32"))]
    agents: Option<ResMut<'w, crate::agents::AgentsRes>>,
    #[cfg(not(target_arch = "wasm32"))]
    chat: Option<ResMut<'w, crate::chat::ChatRes>>,
    #[cfg(not(target_arch = "wasm32"))]
    proxy: Option<Res<'w, bevy::winit::EventLoopProxyWrapper>>,
    #[cfg(not(target_arch = "wasm32"))]
    port: Local<'s, Option<u16>>,
    #[cfg(not(target_arch = "wasm32"))]
    screen: Option<Res<'w, crate::app_screen::AppScreenRes>>,
    // Un SystemParam necesita usar sus dos vidas también en la web.
    #[cfg(target_arch = "wasm32")]
    _unused: (Local<'s, ()>, Option<Res<'w, Time>>),
}

/// La ventana. Corre en las dos pantallas.
pub fn settings_ui(
    mut contexts: EguiContexts,
    mut settings: ResMut<SettingsRes>,
    mut prefs: ResMut<PreferencesRes>,
    mut desktop: DesktopParams,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let shortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Comma);
    if ctx.input_mut(|i| i.consume_shortcut(&shortcut)) && !settings.open {
        settings.open();
    }
    if !settings.open {
        #[cfg(not(target_arch = "wasm32"))]
        if desktop.port.is_some() {
            *desktop.port = None;
        }
        return Ok(());
    }
    let (mut view, mut values) = (settings.view, prefs.values.clone());
    let mut done = false;
    let keep = theme::readable(ctx, values.size, || {
        window(ctx, &mut view, &mut values, |ui, section, values, page| {
            done |= desktop_section(ui, section, values, page, &mut desktop);
        })
    });
    if prefs.values != values {
        prefs.values = values;
    }
    if settings.view != view {
        settings.view = view;
    }
    if !keep || done {
        settings.open = false;
        settings.view = View { section: view.section, ..View::default() };
    }
    Ok(())
}

/// El contenido de «Proyectos», «Modelos» y «Agentes». `true` = hay que cerrar los ajustes.
#[cfg(not(target_arch = "wasm32"))]
fn desktop_section(
    ui: &mut egui::Ui,
    section: Section,
    values: &mut Preferences,
    page: &mut Option<&'static str>,
    desktop: &mut DesktopParams,
) -> bool {
    use crate::app_screen::AppScreen;
    match section {
        Section::Models => {
            if let Some(chat) = desktop.chat.as_deref_mut() {
                chat.ensure_started(desktop.proxy.as_deref());
                chat.models_section(ui, values, page);
            }
            false
        }
        Section::Agents => {
            if let Some(agents) = desktop.agents.as_deref_mut() {
                let proxy = desktop.proxy.as_deref();
                crate::agents::window::agents_section(ui, agents, proxy, &mut desktop.port);
            }
            false
        }
        Section::Projects => {
            let Some(folder) = desktop.folder.as_deref_mut() else { return false };
            title(ui, "Carpeta de proyectos");
            ui.monospace(folder.env().current_root.display().to_string());
            let listing =
                desktop.screen.as_ref().is_some_and(|s| s.screen() == AppScreen::Projects);
            let change = ui
                .add_enabled(listing, egui::Button::new("Cambiar o mover la carpeta…"))
                .on_disabled_hover_text("Vuelve antes a la lista de proyectos");
            if !listing {
                ui.weak("Para cambiarla, vuelve a la lista de proyectos.");
            }
            let go = change.clicked();
            if go {
                folder.open();
            }
            title(ui, "Versiones nuevas");
            let mut check = folder.check_updates();
            if ui.checkbox(&mut check, "Avisar de versiones nuevas").changed() {
                folder.set_check_updates(check);
            }
            ui.weak("Una consulta al arrancar a la página de versiones. Nunca descarga nada.");
            go
        }
        _ => false,
    }
}

#[cfg(target_arch = "wasm32")]
fn desktop_section(
    _: &mut egui::Ui,
    _: Section,
    _: &mut Preferences,
    _: &mut Option<&'static str>,
    _: &mut DesktopParams,
) -> bool {
    false
}

/// Pinta la ventana modal; `false` = se pidió cerrarla. `extra` pinta los apartados que
/// dependen de la plataforma.
fn window(
    ctx: &egui::Context,
    view: &mut View,
    values: &mut Preferences,
    mut extra: impl FnMut(&mut egui::Ui, Section, &mut Preferences, &mut Option<&'static str>),
) -> bool {
    let screen = ctx.content_rect().size();
    let size = egui::vec2((screen.x - 80.0).clamp(300.0, 780.0), (screen.y - 100.0).min(560.0));
    let (mut close, mut back) = (false, false);
    let (was_editing, was_page) = (view.editing, view.page.is_some());
    let modal = egui::Modal::new(egui::Id::new("ajustes"))
        .frame(egui::Frame::window(&ctx.style()))
        .show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_height(size.y);
            ui.horizontal(|ui| {
                if view.editing {
                    back =
                        icons::button(ui, icons::BACK, "Volver a los temas (Esc)", false).clicked();
                    ui.heading("Editar tema");
                } else if let Some(page) = view.page {
                    back = icons::button(ui, icons::BACK, "Volver (Esc)", false).clicked();
                    ui.heading(page);
                } else {
                    ui.heading("Ajustes");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = icons::button(ui, egui_phosphor::regular::X, "Cerrar (Esc)", false)
                        .clicked();
                });
            });
            ui.separator();
            // Otra página de la MISMA ventana, no una ventana encima de otra.
            if view.editing {
                themes::editor_page(ui, view, values);
                return;
            }
            if view.page.is_some() {
                egui::ScrollArea::vertical()
                    .id_salt("página")
                    .auto_shrink([false, false])
                    .show(ui, |ui| extra(ui, view.section, values, &mut view.page));
                return;
            }
            let section = &mut view.section;
            let page = &mut view.page;
            let (editing, deleting) = (&mut view.editing, &mut view.deleting);
            let area = ui.available_rect_before_wrap();
            let nav = 170.0_f32.min(area.width() * 0.36);
            let (left, right) = area.split_left_right_at_x(area.left() + nav);
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(left.with_max_x(left.right() - 10.0)),
                |ui| {
                    for s in Section::ALL.into_iter().filter(|s| s.exists()) {
                        nav_item(ui, s, section);
                    }
                },
            );
            ui.painter().vline(left.right(), area.y_range(), ui.visuals().window_stroke);
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(right.with_min_x(right.left() + 16.0)),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(section.label().1)
                        .auto_shrink([false, false])
                        .show(ui, |ui| match *section {
                            Section::Appearance => appearance(ui, values, editing, deleting),
                            Section::Editor => editor(ui, values),
                            Section::Shortcuts => {
                                let rows: Vec<_> =
                                    ui_panel::help_rows().into_iter().copied().collect();
                                ui_panel::help_grid(ui, &rows);
                            }
                            Section::About => about(ui),
                            other => extra(ui, other, values, page),
                        });
                },
            );
        });
    if was_editing && !close {
        // Escape o un clic fuera deshacen UN paso: del tema a la galería, no a la aplicación.
        if back || modal.should_close() {
            themes::leave_editor(view, values);
        }
        return true;
    }
    if was_page && !close {
        // Un clic fuera no: perdería lo que se está escribiendo.
        if back || (modal.should_close() && ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
            view.page = None;
        }
        return true;
    }
    if close {
        themes::leave_editor(view, values);
    }
    !(close || modal.should_close())
}

fn nav_item(ui: &mut egui::Ui, item: Section, current: &mut Section) {
    let (icon, label) = item.label();
    let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y + 6.0);
    let text = icons::with_text(icon, label);
    let button = egui::Button::selectable(*current == item, text)
        .min_size(size)
        .right_text(egui::RichText::new(""));
    if ui.add(button).clicked() {
        *current = item;
    }
}

/// El título de un grupo de ajustes.
fn title(ui: &mut egui::Ui, text: &str) {
    if ui.min_rect().height() > 1.0 {
        ui.add_space(12.0);
    }
    ui.strong(text);
    ui.add_space(2.0);
}

fn appearance(
    ui: &mut egui::Ui,
    values: &mut Preferences,
    editing: &mut bool,
    deleting: &mut bool,
) {
    themes::gallery(ui, values, editing, deleting);
    title(ui, "Tamaño de los textos y botones");
    choices(ui, &UiSize::ALL.map(|s| (s, s.label())), &mut values.size);
}

/// Un grupo de opciones excluyentes en una fila.
fn choices<T: Copy + PartialEq>(ui: &mut egui::Ui, options: &[(T, &str)], value: &mut T) {
    ui.horizontal(|ui| {
        for (option, label) in options {
            ui.selectable_value(value, *option, *label);
        }
    });
}

fn editor(ui: &mut egui::Ui, values: &mut Preferences) {
    title(ui, "Árbol");
    ui.checkbox(&mut values.tree_snap, "Ajustar a medidas exactas");
    ui.weak("Longitudes enteras y ángulos de 15 grados. Alt lo desactiva un momento.");
    ui.checkbox(&mut values.tree_lengths, "Mostrar longitudes");
    title(ui, "Ratón en la vista 3D");
    choices(ui, &PRESETS.map(|(p, _, label)| (p, label)), &mut values.mouse);
    ui.weak(match values.mouse {
        InputPreset::Blender => "Girar: botón central. Desplazar: Shift y botón central.",
        InputPreset::Maya => {
            "Girar: Alt y botón izquierdo. Desplazar: Alt y botón central. Zoom: Alt y botón derecho."
        }
        InputPreset::Cad => "Girar: Shift y botón central. Desplazar: botón central.",
    });
    ui.weak("El arrastre con el botón izquierdo gira el modelo en los tres.");
}

fn about(ui: &mut egui::Ui) {
    title(ui, "Origami Patterns");
    ui.label(format!("Versión {}", env!("CARGO_PKG_VERSION")));
    ui.label("Diseño de patrones de origami: del árbol al papel plegado.");
    title(ui, "Con la ayuda de");
    ui.label("Bevy, egui y los iconos de Phosphor (licencia MIT).");
}

/// El tema de la aplicación es el de las preferencias.
fn sync_theme(prefs: Res<PreferencesRes>, mut theme: ResMut<ThemeRes>) {
    let wanted = ThemeRes { palette: prefs.values.palette(), size: prefs.values.size };
    if *theme != wanted {
        *theme = wanted;
    }
}

/// El ratón del 3D se cambia aquí y con F1, F2 y F3: gana lo último que se tocó, y al arrancar
/// lo guardado.
fn sync_mouse(
    mut prefs: ResMut<PreferencesRes>,
    preset: Option<ResMut<PresetRes>>,
    mut started: Local<bool>,
) {
    let Some(mut preset) = preset else { return };
    if preset.0 == prefs.values.mouse {
        *started = true;
    } else if *started && preset.is_changed() {
        prefs.values.mouse = preset.0;
    } else {
        preset.0 = prefs.values.mouse;
        *started = true;
    }
}

/// Guarda al soltar el ratón: arrastrar por un selector de color no debe escribir en el disco
/// en cada fotograma.
fn save_preferences(
    mut prefs: ResMut<PreferencesRes>,
    mouse: Option<Res<ButtonInput<MouseButton>>>,
) {
    if mouse.is_some_and(|m| m.pressed(MouseButton::Left)) || prefs.values == prefs.saved {
        return;
    }
    prefs.bypass_change_detection().save_if_changed();
}

/// La acción «Ajustes» del catálogo (paleta de comandos) y el engranaje de la lista.
fn open_settings(
    mut actions: MessageReader<UiActionMsg>,
    projects: Option<ResMut<crate::projects_ui::ProjectsScreenRes>>,
    mut settings: ResMut<SettingsRes>,
) {
    let listed = projects.is_some_and(|mut p| p.bypass_change_detection().take_settings_request());
    if actions.read().any(|m| m.0 == UiAction::OpenSettings) || listed {
        settings.open();
    }
}

/// Ajustes y tema: los recursos y lo que los mantiene al día.
pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PreferencesRes>()
            .init_resource::<SettingsRes>()
            .init_resource::<ThemeRes>()
            .init_resource::<ClearColor>()
            .add_systems(
                Update,
                (open_settings, sync_mouse, sync_theme, save_preferences, theme::apply_to_scene)
                    .chain(),
            )
            .add_systems(
                bevy_egui::EguiPrimaryContextPass,
                (
                    theme::apply_to_ui
                        .before(crate::ui::workspace_ui)
                        .before(crate::projects_ui::projects_ui),
                    // Después de las dos pantallas y antes de publicar el puntero: mientras está
                    // abierta, el lienzo no debe recibir clics.
                    settings_ui
                        .after(crate::ui::workspace_ui)
                        .after(crate::projects_ui::projects_ui)
                        .before(crate::ui::publish_hover),
                ),
            );
    }
}

#[cfg(test)]
#[path = "settings/tests.rs"]
mod tests;
