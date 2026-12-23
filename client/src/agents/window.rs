//! La ventana «Agentes»: encender el servidor y copiar la conexión de cada herramienta.

use bevy::prelude::*;
use bevy::winit::EventLoopProxyWrapper;
use bevy_egui::{egui, EguiContexts};

use super::{new_token, waker, AgentSettings, AgentsRes};
use crate::ui::AgentsWindowRes;

/// Cómo se conecta una herramienta: nombre, dónde va el texto y el texto.
pub struct Recipe {
    pub tool: &'static str,
    pub how: &'static str,
    pub text: String,
}

/// Las tres documentan HTTP con cabecera fija. Cualquier otro cliente MCP sirve con la dirección
/// y la cabecera.
pub fn recipes(url: &str, token: &str) -> [Recipe; 4] {
    let header = format!("Authorization: Bearer {token}");
    [
        Recipe {
            tool: "Claude Code",
            how: "En una terminal:",
            text: format!(
                "claude mcp add --transport http --scope user origami-patterns {url} --header \
                 \"{header}\""
            ),
        },
        Recipe {
            tool: "Codex",
            how: "Al final de ~/.codex/config.toml:",
            text: format!(
                "[mcp_servers.origami-patterns]\nurl = \"{url}\"\nhttp_headers = {{ Authorization = \
                 \"Bearer {token}\" }}\n"
            ),
        },
        Recipe {
            tool: "Antigravity",
            how: "En una terminal:",
            text: format!("agy mcp add --type http --header \"{header}\" origami-patterns {url}"),
        },
        Recipe {
            tool: "Otra",
            how: "Servidor MCP «Streamable HTTP», con esta dirección y esta cabecera:",
            text: format!("{url}\n{header}"),
        },
    ]
}

pub fn agents_window(
    mut contexts: EguiContexts,
    mut window: ResMut<AgentsWindowRes>,
    mut agents: ResMut<AgentsRes>,
    proxy: Option<Res<EventLoopProxyWrapper>>,
    mut port: Local<Option<u16>>,
) -> Result {
    // Lo que el menú necesita saber para mostrar que está encendido.
    if window.running != agents.is_running() {
        window.running = agents.is_running();
    }
    if !window.open {
        *port = None;
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let mut open = true;
    let mut wanted: Option<AgentSettings> = None;
    egui::Window::new("Agentes").open(&mut open).resizable(false).default_width(460.0).show(
        ctx,
        |ui| {
            ui.set_max_width(460.0);
            ui.label(
                "Deja que Claude Code, Codex, Antigravity u otra herramienta MCP lea y edite el \
                 proyecto abierto. Verás cada cambio al momento y Ctrl+Z lo deshace.",
            );
            let settings = agents.settings().clone();
            let mut enabled = settings.enabled;
            if ui.checkbox(&mut enabled, "Permitir agentes en este equipo").changed() {
                wanted = Some(AgentSettings { enabled, ..settings.clone() });
            }
            if let Some(why) = agents.problem() {
                ui.colored_label(egui::Color32::from_rgb(230, 120, 60), why);
            }
            ui.horizontal(|ui| {
                let value = port.get_or_insert(settings.port);
                ui.label("Puerto");
                ui.add(egui::DragValue::new(value).range(1024..=u16::MAX));
                if *value != settings.port && ui.button("Usar este puerto").clicked() {
                    wanted = Some(AgentSettings { port: *value, ..settings.clone() });
                }
            });
            let Some(url) = agents.url() else { return };
            ui.separator();
            for recipe in recipes(&url, &settings.token) {
                ui.horizontal(|ui| {
                    ui.strong(recipe.tool);
                    if ui.button("Copiar").clicked() {
                        ui.ctx().copy_text(recipe.text.clone());
                    }
                });
                ui.weak(recipe.how);
                // A la vista sin el token: esta ventana sale en capturas y pantallas compartidas.
                ui.monospace(recipe.text.trim().replace(&settings.token, "••••"));
            }
            ui.separator();
            ui.weak(
                "El texto copiado lleva una clave secreta: quien la tenga en este equipo puede \
                 editar tu proyecto. No la compartas ni la subas a un repositorio.",
            );
            if ui
                .button("Cambiar la clave")
                .on_hover_text(
                    "Desconecta a todas las herramientas: habrá que configurarlas otra vez",
                )
                .clicked()
            {
                wanted = Some(AgentSettings { token: new_token(), ..settings.clone() });
            }
        },
    );
    if let Some(settings) = wanted {
        agents.apply(settings, waker(proxy.as_deref()));
        *port = None;
    }
    window.open = open;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA que cada receta lleva la dirección y el token.
    #[test]
    fn las_recetas_llevan_direccion_y_token() {
        for r in recipes("http://127.0.0.1:47821/mcp", "abc123") {
            assert!(r.text.contains("http://127.0.0.1:47821/mcp"), "{}", r.tool);
            assert!(r.text.contains("Bearer abc123"), "{}", r.tool);
        }
    }
}
