//! El fallo que para la aplicación en la WEB: allí no hay archivo de registro.
//!
//! El gancho de pánico guarda el mensaje en el almacenamiento del navegador y enseña el aviso de
//! `index.html` (la página se queda quieta y, sin él, nadie sabría por qué). Al volver a abrir,
//! [`take`] entrega el fallo a «Reportar un problema», una sola vez.

/// Un texto que cabe en un reporte.
#[cfg(any(test, target_arch = "wasm32"))]
const MAX_CHARS: usize = 600;

/// Lo que se guarda: con la misma forma que en el registro de escritorio, sin traza (la de wasm no
/// trae nombres).
#[cfg(any(test, target_arch = "wasm32"))]
fn text(payload: &str, location: Option<&str>) -> String {
    let place = location.unwrap_or("ubicación desconocida");
    let room = MAX_CHARS.saturating_sub(place.chars().count());
    let message: String = payload.chars().take(room).collect();
    format!("PÁNICO: {message}\nubicación: {place}")
}

#[cfg(target_arch = "wasm32")]
pub use web::{remember_crashes, take};

#[cfg(target_arch = "wasm32")]
mod web {
    const KEY: &str = "origami-patterns.fallo";

    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok().flatten()
    }

    /// Encadena el gancho previo (el de Bevy, que escribe en la consola).
    pub fn remember_crashes() {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            previous(info);
            let payload = info.payload();
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("(sin mensaje)");
            let place = info.location().map(|l| format!("{}:{}", l.file(), l.line()));
            if let Some(storage) = storage() {
                let _ = storage.set_item(KEY, &super::text(message, place.as_deref()));
            }
            let body = web_sys::window().and_then(|w| w.document()).and_then(|d| d.body());
            if let Some(body) = body {
                let _ = body.set_attribute("data-parada", "");
            }
        }));
    }

    /// El fallo de la última vez, que se olvida al leerlo.
    pub fn take() -> Option<String> {
        let storage = storage()?;
        let crash = storage.get_item(KEY).ok().flatten()?;
        let _ = storage.remove_item(KEY);
        Some(crash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA: el sitio del fallo se guarda siempre, por largo que sea el mensaje.
    #[test]
    fn el_sitio_del_fallo_cabe_aunque_el_mensaje_sea_enorme() {
        let kept = text(&"ñ".repeat(5_000), Some("engine/src/a.rs:3"));
        assert!(kept.ends_with("engine/src/a.rs:3"), "{kept}");
        assert!(kept.chars().count() < MAX_CHARS + 40);
        assert!(text("x", None).contains("ubicación desconocida"));
    }

    /// GARANTIZA: los nombres que la aplicación busca en la página existen en ella. Son dos
    /// archivos sin compilador que los una.
    #[test]
    fn la_pagina_tiene_lo_que_la_aplicacion_busca() {
        let dir = env!("CARGO_MANIFEST_DIR");
        let read = |p: &str| std::fs::read_to_string(format!("{dir}/{p}")).unwrap();
        let (page, script) = (read("index.html"), read("web/cargando.mjs"));
        for id in ["cargando", "cargando-texto", "cargando-barra", "parada"] {
            assert!(page.contains(&format!("id=\"{id}\"")), "falta #{id}");
        }
        assert!(page.contains("data-initializer=\"web/cargando.mjs\""));
        assert!(page.contains("body[data-parada] #parada"));
        assert!(script.contains("cargando-texto") && script.contains("cargando-barra"));
        assert!(read("src/web_startup.rs").contains("get_element_by_id(\"cargando\")"));
    }
}
