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

/// Cablea el estado y el aviso del almacenamiento del navegador.
pub struct WebStoragePlugin;

impl Plugin for WebStoragePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WebStorageRes>().add_systems(Update, sync_web_storage).add_systems(
            bevy_egui::EguiPrimaryContextPass,
            storage_banner.before(crate::projects_ui::projects_ui).before(crate::ui::workspace_ui),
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
