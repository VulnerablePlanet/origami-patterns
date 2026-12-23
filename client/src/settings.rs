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
use crate::theme::{self, Palette, ThemeId, ThemeRes, UiSize};
use crate::ui::UiActionMsg;
use crate::ui_panel::{self, UiAction};

/// Lo que el usuario ha elegido.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preferences {
    pub theme: ThemeId,
    pub size: UiSize,
    /// Dibujar el árbol con longitudes enteras y ángulos de 15 grados.
    pub tree_snap: bool,
    pub tree_lengths: bool,
    /// Qué botones giran y desplazan la vista 3D.
    pub mouse: InputPreset,
}

impl Default for Preferences {
    fn default() -> Self {
        Preferences {
            theme: ThemeId::default(),
            size: UiSize::default(),
            tree_snap: true,
            tree_lengths: true,
            mouse: InputPreset::default(),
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
        Preferences {
            theme: v["theme"].as_str().and_then(ThemeId::from_key).unwrap_or(base.theme),
            size: v["size"].as_str().and_then(UiSize::from_key).unwrap_or(base.size),
            tree_snap: v["tree_snap"].as_bool().unwrap_or(base.tree_snap),
            tree_lengths: v["tree_lengths"].as_bool().unwrap_or(base.tree_lengths),
            mouse: v["mouse"]
                .as_str()
                .and_then(|k| PRESETS.iter().find(|p| p.1 == k))
                .map_or(base.mouse, |p| p.0),
        }
    }

    pub fn to_json(&self) -> String {
        let mouse = PRESETS.iter().find(|p| p.0 == self.mouse).map_or("blender", |p| p.1);
        serde_json::json!({
            "theme": self.theme.key(),
            "size": self.size.key(),
            "tree_snap": self.tree_snap,
            "tree_lengths": self.tree_lengths,
            "mouse": mouse,
        })
        .to_string()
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
        PreferencesRes { values, store, saved: values }
    }

    fn save_if_changed(&mut self) {
        if self.values == self.saved {
            return;
        }
        // Si no se puede escribir, se avisa una vez y el cambio vale para esta sesión.
        self.saved = self.values;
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
    Agents,
    Shortcuts,
    About,
}

impl Section {
    const ALL: [Section; 6] = [
        Section::Appearance,
        Section::Editor,
        Section::Projects,
        Section::Agents,
        Section::Shortcuts,
        Section::About,
    ];

    fn label(self) -> (&'static str, &'static str) {
        match self {
            Section::Appearance => (icons::THEME, "Apariencia"),
            Section::Editor => (icons::EDITOR, "Editor"),
            Section::Projects => (icons::PROJECTS, "Proyectos"),
            Section::Agents => (icons::AGENTS, "Agentes"),
            Section::Shortcuts => (icons::KEYBOARD, "Atajos de teclado"),
            Section::About => (icons::ABOUT, "Acerca de"),
        }
    }

    fn exists(self) -> bool {
        cfg!(not(target_arch = "wasm32")) || !matches!(self, Section::Projects | Section::Agents)
    }
}

/// La ventana de ajustes.
#[derive(Resource, Default)]
pub struct SettingsRes {
    open: bool,
    section: Section,
}

impl SettingsRes {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Abre la ventana en el último apartado visto.
    pub fn open(&mut self) {
        self.open = true;
    }

    pub fn open_at(&mut self, section: Section) {
        self.section = section;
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
    let (mut section, mut values) = (settings.section, prefs.values);
    let mut done = false;
    let keep = window(ctx, &mut section, &mut values, |ui, section| {
        done |= desktop_section(ui, section, &mut desktop);
    });
    if prefs.values != values {
        prefs.values = values;
    }
    if settings.section != section {
        settings.section = section;
    }
    if !keep || done {
        settings.open = false;
    }
    Ok(())
}

/// El contenido de «Proyectos» y «Agentes». `true` = hay que cerrar los ajustes.
#[cfg(not(target_arch = "wasm32"))]
fn desktop_section(ui: &mut egui::Ui, section: Section, desktop: &mut DesktopParams) -> bool {
    use crate::app_screen::AppScreen;
    match section {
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
fn desktop_section(_: &mut egui::Ui, _: Section, _: &mut DesktopParams) -> bool {
    false
}

/// Pinta la ventana modal; `false` = se pidió cerrarla. `extra` pinta los apartados que
/// dependen de la plataforma.
fn window(
    ctx: &egui::Context,
    section: &mut Section,
    values: &mut Preferences,
    mut extra: impl FnMut(&mut egui::Ui, Section),
) -> bool {
    let screen = ctx.content_rect().size();
    let size = egui::vec2((screen.x - 80.0).clamp(300.0, 780.0), (screen.y - 100.0).min(520.0));
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::new("ajustes"))
        .frame(egui::Frame::window(&ctx.style()))
        .show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_height(size.y);
            ui.horizontal(|ui| {
                ui.heading("Ajustes");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = icons::button(ui, egui_phosphor::regular::X, "Cerrar (Esc)", false)
                        .clicked();
                });
            });
            ui.separator();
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
                            Section::Appearance => appearance(ui, values),
                            Section::Editor => editor(ui, values),
                            Section::Shortcuts => {
                                let rows: Vec<_> =
                                    ui_panel::help_rows().into_iter().copied().collect();
                                ui_panel::help_grid(ui, &rows);
                            }
                            Section::About => about(ui),
                            other => extra(ui, other),
                        });
                },
            );
        });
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

fn appearance(ui: &mut egui::Ui, values: &mut Preferences) {
    title(ui, "Tema");
    ui.horizontal_wrapped(|ui| {
        for id in ThemeId::ALL {
            if theme_card(ui, id, values.theme == id).clicked() {
                values.theme = id;
            }
        }
    });
    ui.weak("Cambia toda la aplicación, también el lienzo. No cambia tus proyectos.");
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

/// Un tema en miniatura: su lienzo, su panel y dos pliegues, con sus colores de verdad.
fn theme_card(ui: &mut egui::Ui, id: ThemeId, chosen: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(150.0, 112.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, chosen, id.label())
    });
    let now = theme::of(ui.ctx());
    let painter = ui.painter_at(rect);
    let picture = rect.with_max_y(rect.max.y - 26.0).shrink(3.0);
    paint_miniature(&painter, picture, id.palette());
    let (width, color) = if chosen {
        (2.5_f32, now.accent)
    } else if response.hovered() || response.has_focus() {
        (1.5, now.text)
    } else {
        (1.0, now.line)
    };
    let stroke = egui::Stroke::new(width, color);
    painter.rect_stroke(picture, 7.0, stroke, egui::StrokeKind::Outside);
    let label = if chosen { icons::with_text(icons::CHECK, id.label()) } else { id.label().into() };
    painter.text(
        egui::pos2(rect.center().x, rect.max.y - 12.0),
        egui::Align2::CENTER_CENTER,
        label,
        egui::TextStyle::Body.resolve(ui.style()),
        now.text,
    );
    response
}

fn paint_miniature(painter: &egui::Painter, area: egui::Rect, p: &Palette) {
    let corner = egui::CornerRadius::same(7);
    painter.rect_filled(area, corner, p.canvas);
    let bar = area.with_max_y(area.top() + 13.0);
    painter.rect_filled(bar, egui::CornerRadius { sw: 0, se: 0, ..corner }, p.panel);
    painter.rect_filled(
        egui::Rect::from_center_size(bar.center(), egui::vec2(30.0, 6.0)),
        3.0,
        p.accent,
    );
    let side = egui::Rect::from_min_max(egui::pos2(area.right() - 38.0, bar.bottom()), area.max);
    painter.rect_filled(side, egui::CornerRadius { nw: 0, sw: 0, ne: 0, ..corner }, p.panel);
    for (k, color) in [p.text, p.text_weak, p.text_weak].into_iter().enumerate() {
        let y = side.top() + 10.0 + 9.0 * k as f32;
        let line = [egui::pos2(side.left() + 7.0, y), egui::pos2(side.right() - 7.0, y)];
        painter.line_segment(line, egui::Stroke::new(2.0_f32, color));
    }
    let middle =
        egui::pos2((area.left() + side.left()) / 2.0, (bar.bottom() + area.bottom()) / 2.0);
    let sheet = egui::Rect::from_center_size(middle, egui::Vec2::splat(52.0));
    let edge = egui::Stroke::new(1.0_f32, p.sheet_edge);
    painter.rect(sheet, 0.0, p.sheet, edge, egui::StrokeKind::Inside);
    let mountain = egui::Stroke::new(1.5_f32, p.mountain);
    let valley = egui::Stroke::new(1.5_f32, p.valley);
    painter.line_segment([sheet.left_top(), sheet.right_bottom()], mountain);
    painter.line_segment([sheet.right_top(), sheet.left_bottom()], mountain);
    painter.line_segment([sheet.left_center(), sheet.right_center()], valley);
}

/// El tema de la aplicación es el de las preferencias.
fn sync_theme(prefs: Res<PreferencesRes>, mut theme: ResMut<ThemeRes>) {
    let wanted = ThemeRes { id: prefs.values.theme, size: prefs.values.size };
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

fn save_preferences(mut prefs: ResMut<PreferencesRes>) {
    if prefs.is_changed() {
        prefs.save_if_changed();
    }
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
