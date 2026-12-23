//! El PINTADO del panel «Carpeta de proyectos…» (T18.2): egui sobre
//! [`FolderSettingsRes`]. Solo pinta y devuelve lo pedido ([`FolderAction`]); quien
//! lo ejecuta es `FolderSettingsRes::apply`, sin egui por medio.

use bevy_egui::egui;
use project_store::relocate::{DeleteReport, RelocateReport};
use project_store::root::PathWarning;

use super::{DeleteStage, Done, FolderSettingsRes, FolderState, Work};

/// Lo que el usuario pidió en el panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderAction {
    Close,
    OpenExplorer,
    Change,
    UseRecommended,
    Move,
    Start,
    AskDelete,
    ConfirmDelete,
    CancelDelete,
    /// «Avisar de versiones nuevas» (el valor NUEVO que pide el usuario).
    SetCheckUpdates(bool),
}

impl FolderSettingsRes {
    /// Ejecuta lo que se pidió en el panel.
    pub fn apply(&mut self, action: FolderAction) {
        match action {
            FolderAction::Close => {
                self.close();
            }
            FolderAction::OpenExplorer => self.request_explorer(),
            FolderAction::Change => self.begin_choose(),
            FolderAction::UseRecommended => self.use_recommended(),
            FolderAction::Move => self.choose_move(),
            FolderAction::Start => self.choose_start(),
            FolderAction::AskDelete => self.ask_delete_old(),
            FolderAction::ConfirmDelete => self.confirm_delete_old(),
            FolderAction::CancelDelete => self.cancel_delete_old(),
            FolderAction::SetCheckUpdates(value) => self.set_check_updates(value),
        }
    }
}

/// Las líneas que cuentan lo que pasó con un movimiento: lo omitido, lo fusionado y lo
/// que falló. Vacío si todo se copió sin incidencias.
pub fn report_lines(report: &RelocateReport) -> Vec<String> {
    let mut lines = Vec::new();
    let plural =
        |n: usize, one: &str, many: &str| if n == 1 { one.to_string() } else { many.to_string() };
    let locked = report.skipped_locked.len();
    if locked == 1 {
        lines.push(
            "1 proyecto abierto en otra ventana no se movió. Ciérralo allí y vuelve a mover."
                .to_string(),
        );
    } else if locked > 1 {
        lines.push(format!(
            "{locked} proyectos abiertos en otra ventana no se movieron. Ciérralos allí y \
             vuelve a mover."
        ));
    }
    let kept = report.kept_destination.len();
    if kept > 0 {
        lines.push(format!(
            "{kept} {} ya {} en la carpeta nueva con una versión igual o más reciente: se \
             conservó esa.",
            plural(kept, "proyecto", "proyectos"),
            plural(kept, "estaba", "estaban"),
        ));
    }
    let replaced = report.replaced_destination.len();
    if replaced > 0 {
        lines.push(format!(
            "{replaced} {} de la carpeta nueva se {} por una versión más reciente.",
            plural(replaced, "proyecto", "proyectos"),
            plural(replaced, "sustituyó", "sustituyeron"),
        ));
    }
    for failure in &report.failed {
        lines.push(format!("No se pudo copiar «{}»: {}.", failure.what, failure.reason));
    }
    lines
}

/// Las líneas que cuentan lo que NO se borró de la copia antigua porque el original
/// cambió después de copiarlo (S2). Vacío si se borró todo lo que tocaba.
pub fn delete_lines(deleted: &DeleteReport) -> Vec<String> {
    match deleted.kept_changed.len() {
        0 => Vec::new(),
        1 => vec!["1 proyecto cambió en la carpeta antigua después de copiarlo: se conservó \
                   allí. Vuelve a mover tus proyectos para llevarte la versión nueva."
            .to_string()],
        n => vec![format!(
            "{n} proyectos cambiaron en la carpeta antigua después de copiarlos: se \
             conservaron allí. Vuelve a mover tus proyectos para llevarte las versiones nuevas."
        )],
    }
}

fn project_count(n: usize) -> String {
    if n == 1 {
        "1 proyecto".to_string()
    } else {
        format!("{n} proyectos")
    }
}

fn lines(ui: &mut egui::Ui, report: &RelocateReport) {
    for line in report_lines(report) {
        ui.colored_label(crate::theme::of(ui.ctx()).warning, line);
    }
}

fn paint_done(ui: &mut egui::Ui, done: &Done, out: &mut Vec<FolderAction>) {
    match done {
        Done::Started { to } => {
            ui.label(format!("Listo. Ahora tus proyectos se guardan en «{}».", to.display()));
            ui.weak("Los que tenías antes siguen en la carpeta anterior; no se ha movido ni borrado nada.");
        }
        Done::Moved { from, to, report, delete } => {
            ui.label(format!(
                "Se movieron {} a «{}».",
                project_count(report.copied.len()),
                to.display()
            ));
            lines(ui, report);
            match delete {
                DeleteStage::Offered => {
                    ui.weak(format!("Los originales siguen en «{}».", from.display()));
                    if ui.button("Borrar la copia antigua").clicked() {
                        out.push(FolderAction::AskDelete);
                    }
                }
                DeleteStage::Confirming => {
                    ui.colored_label(
                        crate::theme::of(ui.ctx()).warning,
                        format!(
                            "Se borrarán {} de «{}». Esto no se puede deshacer.",
                            project_count(report.copied.len()),
                            from.display()
                        ),
                    );
                    ui.horizontal(|ui| {
                        // El foco empieza en la salida SEGURA.
                        let keep = ui.button("Conservarla");
                        keep.request_focus();
                        if keep.clicked() {
                            out.push(FolderAction::CancelDelete);
                        }
                        if ui.button("Sí, borrar la copia antigua").clicked() {
                            out.push(FolderAction::ConfirmDelete);
                        }
                    });
                }
                DeleteStage::Deleted(deleted) => {
                    ui.label(format!(
                        "Se borró la copia antigua ({}).",
                        project_count(deleted.removed_projects.len())
                    ));
                    for line in delete_lines(deleted) {
                        ui.colored_label(crate::theme::of(ui.ctx()).warning, line);
                    }
                    for failure in &deleted.failed {
                        ui.colored_label(
                            crate::theme::of(ui.ctx()).error,
                            format!("No se pudo borrar «{}»: {}.", failure.what, failure.reason),
                        );
                    }
                }
                DeleteStage::Failed(why) => {
                    ui.colored_label(
                        crate::theme::of(ui.ctx()).error,
                        format!("No se pudo borrar la copia antigua: {why}."),
                    );
                }
            }
        }
    }
}

fn paint_state(ui: &mut egui::Ui, panel: &FolderSettingsRes, out: &mut Vec<FolderAction>) {
    match panel.state() {
        FolderState::Idle => {}
        FolderState::Choosing => {
            ui.label("Elige la carpeta en la ventana del sistema…");
        }
        FolderState::Working(work) => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(match work {
                    Work::Validating(p) => format!("Comprobando «{}»…", p.display()),
                    Work::Moving(p) => format!(
                        "Moviendo tus proyectos a «{}»… No cierres la aplicación.",
                        p.display()
                    ),
                    Work::Starting(p) => format!("Preparando «{}»…", p.display()),
                    Work::DeletingOld => "Borrando la copia antigua…".to_string(),
                });
            });
        }
        FolderState::Picked { path, verdict: Err(why) } => {
            ui.label(format!("Carpeta elegida: «{}».", path.display()));
            ui.colored_label(crate::theme::of(ui.ctx()).error, why.to_string());
        }
        FolderState::Picked { path, verdict: Ok(verdict) } => {
            ui.label(format!("Carpeta elegida: «{}».", path.display()));
            for warning in &verdict.warnings {
                match warning {
                    PathWarning::NetworkDrive => {
                        ui.colored_label(
                            crate::theme::of(ui.ctx()).warning,
                            "Es una unidad de red: el aviso de «abierto en otra ventana» puede \
                             no ser fiable ahí.",
                        );
                    }
                }
            }
            ui.add_space(4.0);
            if ui.button("Mover mis proyectos").clicked() {
                out.push(FolderAction::Move);
            }
            ui.weak(
                "Copia todos tus proyectos (también los de la papelera) a la carpeta nueva y \
                 comprueba cada copia. Los originales no se tocan.",
            );
            if ui.button("Empezar en la carpeta nueva").clicked() {
                out.push(FolderAction::Start);
            }
            ui.weak("Usa la carpeta nueva tal cual; tus proyectos actuales se quedan donde están.");
        }
        FolderState::Done(done) => paint_done(ui, done, out),
        FolderState::Failed { message, report } => {
            ui.colored_label(crate::theme::of(ui.ctx()).error, message);
            ui.label("Tu carpeta de proyectos no ha cambiado.");
            if let Some(report) = report {
                lines(ui, report);
            }
        }
    }
}

/// Pinta el panel (si está abierto) y devuelve lo pedido.
pub fn paint_folder_panel(ctx: &egui::Context, panel: &FolderSettingsRes) -> Vec<FolderAction> {
    let mut out = Vec::new();
    if !panel.is_open() {
        return out;
    }
    let busy = panel.is_busy();
    egui::Window::new("Carpeta de proyectos")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.label("Tus proyectos se guardan en:");
            ui.monospace(panel.env().current_root.display().to_string());
            ui.horizontal(|ui| {
                if ui.button("Abrir en el explorador").clicked() {
                    out.push(FolderAction::OpenExplorer);
                }
                if ui.add_enabled(!busy, egui::Button::new("Cambiar carpeta…")).clicked() {
                    out.push(FolderAction::Change);
                }
            });
            if let Some(recommended) = panel.recommended() {
                ui.add_space(6.0);
                ui.label(format!(
                    "Te recomendamos «{}»: suele entrar en la copia de seguridad de tus \
                     documentos.",
                    recommended.display()
                ));
                if ui.add_enabled(!busy, egui::Button::new("Usar esta carpeta")).clicked() {
                    out.push(FolderAction::UseRecommended);
                }
            }
            ui.separator();
            paint_state(ui, panel, &mut out);
            ui.separator();
            let mut check = panel.check_updates();
            if ui.checkbox(&mut check, "Avisar de versiones nuevas").changed() {
                out.push(FolderAction::SetCheckUpdates(check));
            }
            ui.weak("Una consulta al arrancar a la página de versiones. Nunca descarga nada.");
            ui.separator();
            if ui.add_enabled(!busy, egui::Button::new("Cerrar")).clicked() {
                out.push(FolderAction::Close);
            }
        });
    if !busy && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        out.push(FolderAction::Close);
    }
    out
}
