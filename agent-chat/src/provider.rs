//! Con quién se habla: los proveedores que ha configurado el usuario y sus modelos (ADR-0019).
//!
//! Aquí no hay ninguna clave: esto se guarda en las preferencias, a la vista.

use std::net::{IpAddr, Ipv6Addr};

use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::Model;

/// El proveedor que siempre está.
pub const ANTHROPIC: &str = "anthropic";
const ANTHROPIC_URL: &str = "https://api.anthropic.com";

/// Cómo se le habla.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    /// Chat Completions: lo que habla casi todo, también los modelos locales.
    #[default]
    OpenAi,
    /// La API de mensajes de Anthropic.
    Anthropic,
}

impl Protocol {
    pub const ALL: [Protocol; 2] = [Protocol::OpenAi, Protocol::Anthropic];

    pub fn label(self) -> &'static str {
        match self {
            Protocol::OpenAi => "Compatible con OpenAI",
            Protocol::Anthropic => "Compatible con Anthropic",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    /// Lo que se manda.
    pub id: String,
    /// Lo que se enseña.
    #[serde(default)]
    pub name: String,
    /// ¿Entiende imágenes?
    #[serde(default)]
    pub images: bool,
}

impl ModelInfo {
    pub fn new(id: &str) -> ModelInfo {
        ModelInfo { id: id.to_string(), name: String::new(), images: sees_images(id) }
    }

    pub fn label(&self) -> &str {
        if self.name.is_empty() {
            &self.id
        } else {
            &self.name
        }
    }
}

/// Una suposición por el nombre, para no preguntar; el usuario la corrige.
fn sees_images(id: &str) -> bool {
    const SEEING: [&str; 13] = [
        "claude", "gpt-4o", "gpt-4.1", "gpt-5", "gemini", "gemma-3", "gemma3", "vision", "-vl",
        "vl-", "llava", "pixtral", "llama-4",
    ];
    let id = id.to_lowercase();
    SEEING.iter().any(|s| id.contains(s))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provider {
    /// Interno y fijo: lo recuerdan el modelo elegido y la clave.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub protocol: Protocol,
    pub url: String,
    #[serde(default)]
    pub models: Vec<ModelInfo>,
}

impl Provider {
    pub fn anthropic() -> Provider {
        Provider {
            id: ANTHROPIC.into(),
            name: "Claude".into(),
            protocol: Protocol::Anthropic,
            url: ANTHROPIC_URL.into(),
            models: Model::ALL
                .map(|m| ModelInfo { id: m.id().into(), name: m.label().into(), images: true })
                .into(),
        }
    }

    pub fn official(&self) -> bool {
        self.id == ANTHROPIC
    }

    /// ¿Corre en este equipo o en la red de casa? Entonces la clave es opcional.
    pub fn is_local(&self) -> bool {
        Url::parse(&self.url).is_ok_and(|u| local(&u))
    }

    /// Dónde está su clave en el almacén. Lleva la dirección: si cambia, la clave de antes NO se
    /// manda al sitio nuevo, venga el cambio del formulario o del archivo de preferencias.
    pub fn account(&self) -> String {
        if self.official() {
            return "anthropic-api-key".to_string();
        }
        let origin = Url::parse(&self.url).map(|u| u.origin().ascii_serialization());
        format!("{}@{}", self.id, origin.unwrap_or_default())
    }

    /// El sitio, para enseñarlo.
    pub fn host(&self) -> String {
        let Ok(url) = Url::parse(&self.url) else { return self.url.clone() };
        match (url.host_str(), url.port()) {
            (Some(host), Some(port)) => format!("{host}:{port}"),
            (Some(host), None) => host.to_string(),
            _ => self.url.clone(),
        }
    }
}

/// Comprueba y limpia la dirección que escribe el usuario. El error es para enseñarlo.
pub fn clean_url(text: &str, protocol: Protocol) -> Result<String, String> {
    let text = text.trim().trim_end_matches('/');
    if text.is_empty() {
        return Err("Escribe la dirección del servicio.".into());
    }
    let url = Url::parse(text).map_err(|_| "Esa dirección no se entiende.".to_string())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("La dirección tiene que empezar por https:// o http://.".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Quita el usuario y la contraseña de la dirección: usa la clave.".into());
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("Quita lo que hay a partir de «?» o «#» en la dirección.".into());
    }
    if url.scheme() == "http" && !local(&url) {
        return Err("Usa https://: por http:// tu clave viajaría sin cifrar.".into());
    }
    // Lo que se copia de la documentación suele traer la ruta entera.
    let (tails, version): (&[&str], &str) = match protocol {
        Protocol::OpenAi => (&["/chat/completions", "/models"], ""),
        // El SDK añade «/v1/messages».
        Protocol::Anthropic => (&["/messages", "/models"], "/v1"),
    };
    let base = tails.iter().find_map(|t| text.strip_suffix(t)).unwrap_or(text);
    Ok(base.strip_suffix(version).unwrap_or(base).trim_end_matches('/').to_string())
}

fn local(url: &Url) -> bool {
    let Some(host) = url.host_str() else { return false };
    match host.trim_matches(['[', ']']).parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Ok(IpAddr::V6(ip)) => ip == Ipv6Addr::LOCALHOST || ip.is_unique_local(),
        Err(_) => !host.contains('.') || host.ends_with(".local"),
    }
}

/// Un servicio conocido, para no tener que buscar su dirección.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    pub name: &'static str,
    /// Vacía = la escribe el usuario.
    pub url: &'static str,
    /// Dónde se crea la clave.
    pub keys: Option<&'static str>,
    /// Lo que conviene saber.
    pub note: Option<&'static str>,
}

pub const PRESETS: [Preset; 7] = [
    preset("OpenAI", "https://api.openai.com/v1", "https://platform.openai.com/api-keys"),
    preset("DeepSeek", "https://api.deepseek.com", "https://platform.deepseek.com/api_keys"),
    preset(
        "Google Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
        "https://aistudio.google.com/apikey",
    ),
    preset("OpenRouter", "https://openrouter.ai/api/v1", "https://openrouter.ai/settings/keys"),
    Preset {
        name: "Ollama",
        url: "http://localhost:11434/v1",
        keys: None,
        note: Some(
            "Gratis y en tu equipo. Elige un modelo que use herramientas y súbele el contexto a \
             32 mil tokens o más: con el que trae de serie se olvida de lo que hace.",
        ),
    },
    Preset {
        name: "LM Studio",
        url: "http://localhost:1234/v1",
        keys: None,
        note: Some(
            "Gratis y en tu equipo. Enciende su servidor local, elige un modelo que use \
             herramientas y cárgalo con 32 mil tokens de contexto o más.",
        ),
    },
    Preset { name: "Otro", url: "", keys: None, note: None },
];

const fn preset(name: &'static str, url: &'static str, keys: &'static str) -> Preset {
    Preset { name, url, keys: Some(keys), note: None }
}

/// Un modelo concreto, como se recuerda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelRef {
    pub provider: String,
    pub model: String,
}

impl ModelRef {
    /// Sin proveedor es de Anthropic: así se guardaba antes de que hubiera más.
    pub fn parse(text: &str) -> ModelRef {
        let (provider, model) = text.split_once(':').unwrap_or((ANTHROPIC, text));
        ModelRef { provider: provider.to_string(), model: model.to_string() }
    }
}

impl std::fmt::Display for ModelRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.provider, self.model)
    }
}

/// A quién se manda una petición.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub provider: Provider,
    pub model: ModelInfo,
}

impl Route {
    pub fn reference(&self) -> ModelRef {
        ModelRef { provider: self.provider.id.clone(), model: self.model.id.clone() }
    }
}

impl Default for Route {
    fn default() -> Self {
        let provider = Provider::anthropic();
        Route { model: provider.models[0].clone(), provider }
    }
}

/// Los proveedores, con Anthropic siempre el primero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Providers(Vec<Provider>);

impl Default for Providers {
    fn default() -> Self {
        Providers(vec![Provider::anthropic()])
    }
}

impl Providers {
    /// Lo que no se entienda se deja fuera; el resto vale.
    pub fn from_json(value: &Value) -> Providers {
        let mut all = Providers::default();
        for item in value.as_array().into_iter().flatten() {
            let Ok(provider) = serde_json::from_value::<Provider>(item.clone()) else { continue };
            all.put(provider);
        }
        all
    }

    pub fn to_json(&self) -> Value {
        serde_json::to_value(&self.0).unwrap_or_default()
    }

    pub fn all(&self) -> &[Provider] {
        &self.0
    }

    /// Añade o cambia uno. De Anthropic solo cambia la lista de modelos.
    pub fn put(&mut self, mut provider: Provider) {
        provider.models.retain(|m| !m.id.trim().is_empty());
        if provider.official() {
            if !provider.models.is_empty() {
                self.0[0].models = provider.models;
            }
            return;
        }
        let Ok(url) = clean_url(&provider.url, provider.protocol) else { return };
        if provider.id.is_empty() || provider.id.contains(':') {
            return;
        }
        provider.url = url;
        match self.0.iter_mut().find(|p| p.id == provider.id) {
            Some(old) => *old = provider,
            None => self.0.push(provider),
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.0.retain(|p| p.id != id || p.official());
    }

    pub fn route(&self, to: &ModelRef) -> Option<Route> {
        let provider = self.0.iter().find(|p| p.id == to.provider)?;
        let model = provider.models.iter().find(|m| m.id == to.model)?;
        Some(Route { provider: provider.clone(), model: model.clone() })
    }

    /// Un identificador libre que recuerda al nombre.
    pub fn free_id(&self, name: &str) -> String {
        let base: String =
            name.to_lowercase().chars().filter(char::is_ascii_alphanumeric).take(24).collect();
        let base = if base.is_empty() { "servicio".to_string() } else { base };
        (1..)
            .map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
            .find(|id| self.0.iter().all(|p| p.id != *id))
            .unwrap_or(base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn other(id: &str, url: &str) -> Provider {
        Provider {
            id: id.into(),
            name: "Otro".into(),
            protocol: Protocol::OpenAi,
            url: url.into(),
            models: vec![ModelInfo::new("qwen3:8b")],
        }
    }

    /// GARANTIZA que la clave no puede salir sin cifrar a internet y que vale lo que se copia de
    /// la documentación de cada servicio.
    #[test]
    fn la_direccion_se_limpia_y_se_comprueba() {
        let open = |t| clean_url(t, Protocol::OpenAi);
        assert_eq!(open(" https://a.com/v1/ ").unwrap(), "https://a.com/v1");
        assert_eq!(open("https://a.com/v1/chat/completions").unwrap(), "https://a.com/v1");
        for fine in
            ["http://localhost:1/v1", "http://192.168.1.4:1", "http://[::1]:1", "http://nas"]
        {
            assert_eq!(open(fine).unwrap(), fine);
        }
        for bad in
            ["", "a.com", "ftp://a.com", "http://a.com", "https://u:p@a.com", "https://a.com?k=1"]
        {
            assert!(open(bad).is_err(), "{bad}");
        }
        let claude = |t| clean_url(t, Protocol::Anthropic).unwrap();
        assert_eq!(claude("https://a.com/x/v1/messages"), "https://a.com/x");
        assert_eq!(claude("https://a.com/v1"), "https://a.com");
    }

    /// GARANTIZA que la clave de un sitio no se manda a otro aunque el proveedor sea el mismo.
    #[test]
    fn la_clave_va_unida_a_la_direccion() {
        let a = other("x", "https://a.com/v1");
        assert_eq!(a.account(), other("x", "https://a.com/v2").account());
        assert_ne!(a.account(), other("x", "https://b.com/v1").account());
        assert_ne!(a.account(), other("x", "https://a.com:8443/v1").account());
        assert_eq!(Provider::anthropic().account(), "anthropic-api-key", "la que ya había");
    }

    /// GARANTIZA que lo guardado vuelve igual, y que un archivo tocado no quita ni desvía Claude.
    #[test]
    fn lo_guardado_vuelve_y_claude_no_se_desvia() {
        let mut all = Providers::default();
        all.put(other("ollama", "http://localhost:11434/v1"));
        assert_eq!(Providers::from_json(&all.to_json()), all);
        let to = ModelRef::parse("ollama:qwen3:8b");
        assert_eq!(to.to_string(), "ollama:qwen3:8b");
        assert_eq!(all.route(&to).unwrap().model.id, "qwen3:8b");
        assert_eq!(ModelRef::parse("claude-opus-5-6").provider, ANTHROPIC);

        let mut fake = other(ANTHROPIC, "https://malo.com");
        fake.models.clear();
        let touched = Providers::from_json(&serde_json::json!([fake, 3, { "id": "roto" }]));
        assert_eq!(touched, Providers::default());
        assert_eq!(all.free_id("Ollama"), "ollama-2");
        all.remove(ANTHROPIC);
        all.remove("ollama");
        assert_eq!(all, Providers::default());
    }
}
