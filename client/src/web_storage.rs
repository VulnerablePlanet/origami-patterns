//! El estado del almacenamiento del navegador y su aviso permanente.
//!
//! En el navegador el almacén puede ser OPFS (lo normal) o, si el navegador no
//! deja, la MEMORIA: el gestor funciona igual pero lo que se haga se pierde al
//! cerrar la pestaña. En ese caso hay que decirlo SIEMPRE y sin posibilidad de
//! descartarlo: quien trabaja creyendo que se guarda y pierde un día de trabajo no
//! perdona. Este módulo copia el estado del backend a un recurso de Bevy y pinta el
//! aviso. La decisión de qué decir vive en `project_store::web_logic::banner_for`
//! (probada en nativo); aquí solo se pinta.
//!
//! Compila en todas las plataformas (en escritorio no se añade el plugin y el
//! recurso no se usa), para que lo cubran los mismos linters y pruebas.

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};

use crate::project_store::web_logic::{banner_for, BannerLevel, StorageMode, WebStorageStatus};
use crate::project_store::StoreClientRes;
use crate::projects_ui::ProjectsScreenRes;
use crate::web_durability::{durability_view, NOTICE_TEXT};

/// Lo último que dijo el backend del navegador sobre su almacenamiento.
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub struct WebStorageRes(pub WebStorageStatus);

/// ¿Está la web trabajando SOLO en memoria (sin OPFS)? Condición de ejecución de lo
/// que debe seguir protegiendo el trabajo con el autoguardado antiguo de
/// `localStorage`.
pub fn memory_mode(status: Option<Res<WebStorageRes>>) -> bool {
    status.is_some_and(|s| matches!(s.0.mode, StorageMode::Memory { .. }))
}

/// Copia el estado del backend al recurso (solo si cambió).
pub fn sync_web_storage(
    client: Option<NonSend<StoreClientRes>>,
    mut status: ResMut<WebStorageRes>,
) {
    let Some(current) = client.and_then(|c| c.web_status()) else { return };
    if status.0 != current {
        status.0 = current;
    }
}

const ERROR_FILL: egui::Color32 = egui::Color32::from_rgb(168, 38, 32);
const WARNING_FILL: egui::Color32 = egui::Color32::from_rgb(120, 86, 12);

/// El aviso, en una franja al pie de la ventana. Corre en las dos pantallas y ANTES
/// de sus paneles centrales (egui reparte el espacio en el orden en que se declaran).
pub fn storage_banner(mut contexts: EguiContexts, status: Res<WebStorageRes>) -> Result {
    let Some(banner) = banner_for(&status.0) else { return Ok(()) };
    let ctx = contexts.ctx_mut()?;
    let fill = match banner.level {
        BannerLevel::Error => ERROR_FILL,
        BannerLevel::Warning => WARNING_FILL,
    };
    egui::TopBottomPanel::bottom("storage_banner")
        .frame(egui::Frame::new().fill(fill).inner_margin(egui::Margin::symmetric(12, 8)))
        .show(ctx, |ui| {
            ui.colored_label(egui::Color32::WHITE, banner.text);
            if let Some(detail) = &banner.detail {
                egui::CollapsingHeader::new(
                    egui::RichText::new("Detalles").color(egui::Color32::WHITE),
                )
                .show(ui, |ui| {
                    ui.colored_label(egui::Color32::WHITE, detail);
                });
            }
        });
    Ok(())
}

/// Pie permanente de la lista de proyectos (T21.4): el estado de la durabilidad, el
/// aviso único con «Entendido» y «Exportar todo». La decisión de qué enseñar es de
/// `web_durability::durability_view` (probada en nativo); aquí solo se pinta.
pub fn durability_footer(
    mut contexts: EguiContexts,
    status: Res<WebStorageRes>,
    projects: Option<ResMut<ProjectsScreenRes>>,
    client: Option<NonSendMut<StoreClientRes>>,
) -> Result {
    let (Some(mut projects), Some(mut client)) = (projects, client) else { return Ok(()) };
    let view =
        durability_view(&status.0, projects.durability_ack(), projects.active_project_count());
    let Some(footer) = view.footer else { return Ok(()) };
    let ctx = contexts.ctx_mut()?;
    egui::TopBottomPanel::bottom("durability_footer")
        .frame(
            egui::Frame::new()
                .fill(ctx.style().visuals.faint_bg_color)
                .inner_margin(egui::Margin::symmetric(12, 6)),
        )
        .show(ctx, |ui| {
            if view.notice {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(WARNING_FILL, NOTICE_TEXT);
                    if ui.button("Entendido").clicked() {
                        projects.ack_durability(&mut client);
                    }
                });
                ui.separator();
            }
            ui.horizontal_wrapped(|ui| {
                if let Some(text) = footer.text {
                    let text = egui::RichText::new(text).small();
                    ui.label(if footer.warning { text.color(WARNING_FILL) } else { text.weak() });
                }
                let running = projects.export_all_running();
                let button = egui::Button::new("Exportar todo");
                if ui.add_enabled(footer.can_export_all && !running, button).clicked() {
                    projects.begin_export_all();
                }
                if running {
                    ui.weak(format!("Exportando… faltan {}", projects.export_all_pending()));
                }
            });
        });
    Ok(())
}

/// Avanza «Exportar todo»: una descarga cada pocos cientos de milisegundos para que
/// el navegador no las bloquee como ráfaga. La descarga en sí la hace
/// `file_io::projects_export_dialog`, que recoge cada `.origami` según llega.
pub fn export_all_driver(
    time: Res<Time>,
    projects: Option<ResMut<ProjectsScreenRes>>,
    client: Option<NonSendMut<StoreClientRes>>,
) {
    let (Some(mut projects), Some(mut client)) = (projects, client) else { return };
    if projects.export_all_running() {
        projects.tick_export_all(time.elapsed().as_millis() as i64, &mut client);
    }
}

/// Cablea el estado y el aviso del almacenamiento del navegador.
pub struct WebStoragePlugin;

impl Plugin for WebStoragePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WebStorageRes>()
            .add_systems(Update, (sync_web_storage, export_all_driver))
            .add_systems(
                bevy_egui::EguiPrimaryContextPass,
                (
                    storage_banner.before(crate::ui::workspace_ui),
                    durability_footer.run_if(crate::app_screen::in_projects),
                )
                    .before(crate::projects_ui::projects_ui),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<WebStorageRes>().add_systems(Update, sync_web_storage);
        app
    }

    #[test]
    fn por_defecto_no_es_modo_memoria() {
        let mut app = app();
        let on = app.world_mut().run_system_once(memory_mode).unwrap();
        assert!(!on);
    }

    #[test]
    fn solo_el_modo_memoria_activa_la_condicion() {
        let mut app = app();
        for (mode, esperado) in [
            (StorageMode::Probing, false),
            (StorageMode::Opfs, false),
            (StorageMode::Memory { reason: "x".into() }, true),
        ] {
            app.world_mut().resource_mut::<WebStorageRes>().0.mode = mode;
            assert_eq!(app.world_mut().run_system_once(memory_mode).unwrap(), esperado);
        }
    }

    #[test]
    fn sin_recurso_la_condicion_es_falsa() {
        let mut world = World::new();
        assert!(!world.run_system_once(memory_mode).unwrap());
    }

    /// En nativo no hay backend web: sincronizar no toca nada.
    #[test]
    fn sincronizar_con_un_almacen_que_no_es_web_no_cambia_el_estado() {
        let mut app = app();
        app.insert_non_send_resource(StoreClientRes::inline());
        app.update();
        assert_eq!(app.world().resource::<WebStorageRes>().0, WebStorageStatus::default());
    }
}
