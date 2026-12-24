//! La ventana de «Reportar un problema» y la pregunta tras un cierre inesperado.

use bevy::prelude::*;
use bevy::render::renderer::RenderAdapterInfo;
use bevy_egui::{egui, EguiContexts};
use editor_core::stage::DesignStage;

use super::{Draft, Facts};
use crate::app_screen::{AppScreen, AppScreenRes};
use crate::editor::BuildFeedback;
use crate::editor_ui::{
    EditorDocumentRes, EditorFeedbackRes, EditorModeRes, EditorStageRes, EditorViewRes,
};
use crate::settings::SettingsRes;
use crate::ui::UiActionMsg;
use crate::ui_panel::UiAction;
use crate::{icons, theme};

const WIDTH: f32 = 520.0;
/// Más de esto no ayuda a entender un fallo.
const MAX_CHARS: usize = 3_000;

#[derive(Resource, Default)]
pub struct ReportRes {
    open: bool,
    draft: Draft,
    /// Lo que pasó al pulsar un botón: que GitHub ya está abierto, o dónde quedó la copia.
    message: Option<String>,
    sent: bool,
    crash: Option<String>,
    /// Falta preguntar por el fallo de la última vez.
    ask: bool,
}

impl ReportRes {
    /// Con el fallo que cerró la aplicación la última vez, si lo hubo.
    pub fn after(crash: Option<String>) -> Self {
        Self { ask: crash.is_some(), crash, ..default() }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Abre la ventana. Lo que se dejó a medio escribir sigue ahí; los datos se renuevan.
    fn open(&mut self, facts: Facts) {
        if std::mem::take(&mut self.sent) {
            self.draft = Draft::default();
        }
        self.draft.technical = facts.text();
        self.message = None;
        self.open = true;
        self.ask = false;
    }
}

/// Lo que pidió quien usa la ventana.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    Send,
    SavePattern,
    Close,
}

/// La pregunta tras un cierre inesperado: `true` = contarlo.
fn ask_about_crash(ctx: &egui::Context) -> Option<bool> {
    let modal = egui::Modal::new(egui::Id::new("fallo_anterior")).show(ctx, |ui| {
        ui.set_max_width(400.0);
        ui.heading("La última vez hubo un fallo");
        ui.add_space(6.0);
        ui.label(
            "Origami Patterns tuvo un error inesperado. Si nos lo cuentas, podremos arreglarlo. \
             Verás todo antes de enviarlo.",
        );
        ui.add_space(12.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let yes = ui.add(icons::primary(ui, icons::BUG, "Contarlo")).clicked();
            let no = ui.button("Ahora no").clicked();
            yes.then_some(true).or(no.then_some(false))
        })
        .inner
    });
    modal.inner.or(modal.should_close().then_some(false))
}

fn field(ui: &mut egui::Ui, label: &str, hint: &str, text: &mut String, rows: usize) {
    let name = ui.strong(label).id;
    egui::ScrollArea::vertical().id_salt(label).max_height(rows as f32 * 22.0).show(ui, |ui| {
        ui.add(
            egui::TextEdit::multiline(text)
                .hint_text(hint)
                .desired_rows(rows)
                .desired_width(f32::INFINITY)
                .char_limit(MAX_CHARS),
        )
        .labelled_by(name);
    });
    ui.add_space(8.0);
}

fn form(ctx: &egui::Context, res: &mut ReportRes, has_pattern: bool) -> Option<Asked> {
    let modal = egui::Modal::new(egui::Id::new("reportar")).show(ctx, |ui| {
        ui.set_width(WIDTH.min(ui.ctx().content_rect().width() - 48.0));
        ui.heading("Reportar un problema");
        ui.add_space(8.0);
        let room = (ui.ctx().content_rect().height() - 190.0).max(120.0);
        egui::ScrollArea::vertical().id_salt("reporte").max_height(room).show(ui, |ui| {
            let draft = &mut res.draft;
            field(
                ui,
                "¿Qué ha pasado?",
                "Por ejemplo: la barra no pasa del 40 %",
                &mut draft.problem,
                3,
            );
            field(
                ui,
                "¿Cómo se repite? (opcional)",
                "Los pasos, uno por línea",
                &mut draft.steps,
                3,
            );
            field(ui, "Datos que se incluyen", "", &mut draft.technical, 5);
            ui.weak(
                "Puedes cambiar o borrar cualquier dato. El reporte será público, y GitHub te \
                 pedirá una cuenta para enviarlo.",
            );
            if has_pattern {
                ui.add_space(6.0);
                ui.weak(
                    "Tu patrón no se incluye. Si ayuda a entender el fallo, guarda una copia y \
                     arrástrala a la página de GitHub.",
                );
            }
        });
        if let Some(message) = &res.message {
            ui.add_space(6.0);
            ui.colored_label(theme::of(ui.ctx()).ok, message);
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let mut asked = None;
            if has_pattern && ui.button("Guardar copia del patrón").clicked() {
                asked = Some(Asked::SavePattern);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let send = icons::primary(ui, icons::BUG, "Continuar en GitHub");
                let send = ui.add_enabled(res.draft.is_ready(), send);
                if send.on_disabled_hover_text("Cuenta antes qué ha pasado").clicked() {
                    asked = Some(Asked::Send);
                }
                if ui.button("Cerrar").clicked() {
                    asked = Some(Asked::Close);
                }
            });
            asked
        })
        .inner
    });
    modal.inner.or(modal.should_close().then_some(Asked::Close))
}

fn send(ctx: &egui::Context, res: &mut ReportRes) {
    let out = res.draft.outgoing();
    ctx.open_url(egui::OpenUrl::new_tab(out.url));
    res.sent = true;
    res.message = Some(
        match out.copy {
            Some(whole) => {
                ctx.copy_text(whole);
                "El reporte es largo y está copiado: pégalo en la página de GitHub y envíalo allí."
            }
            None => "Se ha abierto GitHub en tu navegador. Revisa el texto y envíalo allí.",
        }
        .to_string(),
    );
}

fn system() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let agent = web_sys::window().and_then(|w| w.navigator().user_agent().ok());
        format!("web, {}", agent.unwrap_or_else(|| "navegador desconocido".into()))
    }
    #[cfg(not(target_arch = "wasm32"))]
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}

/// De dónde salen los datos del reporte.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Sources<'w> {
    gpu: Option<Res<'w, RenderAdapterInfo>>,
    screen: Option<Res<'w, AppScreenRes>>,
    mode: Res<'w, EditorModeRes>,
    stage: Res<'w, EditorStageRes>,
    document: Res<'w, EditorDocumentRes>,
    view: Res<'w, EditorViewRes>,
    feedback: Res<'w, EditorFeedbackRes>,
}

impl Sources<'_> {
    fn in_editor(&self) -> bool {
        !self.screen.as_ref().is_some_and(|s| s.screen() == AppScreen::Projects)
    }

    fn facts(&self, crash: Option<String>) -> Facts {
        let editor = self.in_editor();
        let screen = match (editor, self.mode.0, self.stage.0.current()) {
            (false, ..) => "Proyectos",
            (_, false, _) => "Vista 3D",
            (_, true, DesignStage::Tree) => "Árbol",
            (_, true, _) => "Patrón 2D",
        };
        let notice = match &self.feedback.0 {
            BuildFeedback::Rejected(text) | BuildFeedback::Warning(text) => Some(text.clone()),
            _ => None,
        };
        Facts {
            version: env!("CARGO_PKG_VERSION").into(),
            system: system(),
            gpu: self.gpu.as_ref().map(|g| {
                format!("{} ({:?}) {}", g.name, g.backend, g.driver_info).trim().to_string()
            }),
            screen: screen.into(),
            strokes: editor.then(|| self.document.0.elements().len()),
            notice: notice.filter(|_| editor),
            crash,
        }
    }
}

/// La acción del menú, el botón de «Acerca de» y las dos ventanas. Corre en las dos pantallas.
pub fn report_ui(
    mut contexts: EguiContexts,
    mut actions: MessageReader<UiActionMsg>,
    mut settings: ResMut<SettingsRes>,
    mut res: ResMut<ReportRes>,
    sources: Sources,
) -> Result {
    let ctx = contexts.ctx_mut()?;
    let asked = actions.read().any(|m| m.0 == UiAction::ReportProblem);
    let mut open = asked | settings.bypass_change_detection().take_report_request();
    if res.ask && !open {
        match ask_about_crash(ctx) {
            Some(true) => open = true,
            Some(false) => (res.ask, res.crash) = (false, None),
            None => {}
        }
    }
    if open {
        let facts = sources.facts(res.crash.clone());
        res.open(facts);
    }
    if !res.open {
        return Ok(());
    }
    match form(ctx, &mut res, sources.in_editor()) {
        Some(Asked::Send) => send(ctx, &mut res),
        Some(Asked::Close) => res.open = false,
        Some(Asked::SavePattern) => {
            match crate::file_io::save_report_copy(&sources.document, &sources.view) {
                Ok(true) => res.message = Some("Copia guardada: arrástrala a GitHub.".into()),
                Ok(false) => {}
                Err(why) => res.message = Some(format!("No se pudo guardar la copia: {why}")),
            }
        }
        None => {}
    }
    Ok(())
}

pub struct ReportPlugin;

impl Plugin for ReportPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ReportRes>().add_systems(
            bevy_egui::EguiPrimaryContextPass,
            // Tras los ajustes, que la abren, y antes de publicar el puntero: mientras está
            // abierta, el lienzo no debe recibir clics.
            report_ui.after(crate::settings::settings_ui).before(crate::ui::publish_hover),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::confirm::testing::{frame, key};

    fn facts() -> Facts {
        Facts { version: "9.9".into(), ..default() }
    }

    /// GARANTIZA: cerrar por descuido no pierde lo escrito; tras enviarlo se empieza de cero.
    #[test]
    fn lo_escrito_sobrevive_a_cerrar_y_no_a_enviar() {
        let ctx = egui::Context::default();
        let mut res = ReportRes::default();
        res.open(facts());
        res.draft.problem = "se cuelga".into();
        let mut asked = None;
        for events in [vec![], vec![], key(egui::Key::Escape), vec![]] {
            frame(&ctx, events, |ctx| asked = asked.or(form(ctx, &mut res, true)));
        }
        assert_eq!(asked, Some(Asked::Close));
        res.open = false;
        res.open(facts());
        assert_eq!(res.draft.problem, "se cuelga");
        frame(&ctx, vec![], |ctx| send(ctx, &mut res));
        assert!(res.open && res.message.is_some(), "avisa de que falta enviarlo en GitHub");
        res.open(facts());
        assert_eq!(res.draft.problem, "");
        assert!(res.draft.technical.contains("9.9"));
    }

    /// GARANTIZA: tras un fallo se pregunta UNA vez, y Escape es «Ahora no».
    #[test]
    fn el_fallo_anterior_se_pregunta_una_vez() {
        assert!(!ReportRes::after(None).ask);
        let mut res = ReportRes::after(Some("PÁNICO: x".into()));
        assert!(res.ask && !res.open);
        let ctx = egui::Context::default();
        let mut answer = None;
        for events in [vec![], vec![], key(egui::Key::Escape), vec![]] {
            frame(&ctx, events, |ctx| answer = answer.or(ask_about_crash(ctx)));
        }
        assert_eq!(answer, Some(false));
        res.open(facts());
        assert!(!res.ask);
    }
}
