//! Con quién se habla: los proveedores que ha configurado el usuario y sus modelos (ADR-0019).
//!
//! Aquí no hay ninguna clave: esto se guarda en las preferencias, a la vista.

use std::net::{IpAddr, Ipv6Addr};

use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::Model;

const ANTHROPIC: &str = "anthropic";
pub(crate) const CHATGPT: &str = "chatgpt";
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
    /// El plan de ChatGPT del usuario, sin clave: se entra con el navegador.
    ChatGpt,
}

impl Protocol {
    /// Los que se pueden elegir para un servicio propio.
    pub const ALL: [Protocol; 2] = [Protocol::OpenAi, Protocol::Anthropic];

    pub fn label(self) -> &'static str {
        match self {
            Protocol::OpenAi => "OpenAI Chat Completions",
            Protocol::Anthropic => "Anthropic Messages",
            Protocol::ChatGpt => "ChatGPT",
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
        CATALOG[0].provider()
    }

    /// ¿Es la API de Anthropic, y no otra que habla su protocolo?
    pub fn official(&self) -> bool {
        self.protocol == Protocol::Anthropic && self.url == ANTHROPIC_URL
    }

    /// ¿Se entra con una cuenta, en vez de poner una clave?
    pub fn signs_in(&self) -> bool {
        self.protocol == Protocol::ChatGpt
    }

    /// Lo que se sabe de él; `None` = es uno propio del usuario.
    pub fn preset(&self) -> Option<&'static Preset> {
        CATALOG.iter().find(|p| p.url == self.url && p.protocol == self.protocol)
    }

    /// Su primer modelo.
    pub fn first(&self) -> Option<Route> {
        let model = self.models.first()?.clone();
        Some(Route { provider: self.clone(), model })
    }

    /// ¿Corre en este equipo o en la red de casa? Entonces la clave es opcional.
    pub fn is_local(&self) -> bool {
        Url::parse(&self.url).is_ok_and(|u| local(&u))
    }

    /// Dónde está su clave en el almacén. Lleva la dirección: si cambia, la clave de antes NO se
    /// manda al sitio nuevo, venga el cambio del formulario o del archivo de preferencias.
    pub fn account(&self) -> String {
        if self.id == ANTHROPIC && self.official() {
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
        return Err("Escribe la dirección de la API.".into());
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
        Protocol::OpenAi | Protocol::ChatGpt => (&["/chat/completions", "/models"], ""),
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

/// Un proveedor conocido: basta con poner la clave.
#[derive(Debug, PartialEq, Eq)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub protocol: Protocol,
    pub url: &'static str,
    /// Dónde se crea la clave. `None` = no hace falta, o se entra con una cuenta.
    pub keys: Option<&'static str>,
    /// Lo que conviene saber.
    pub note: Option<&'static str>,
}

impl Preset {
    pub fn provider(&self) -> Provider {
        let known = if self.id == ANTHROPIC { &Model::ALL[..] } else { &[] };
        let info =
            |m: &Model| ModelInfo { id: m.id().into(), name: m.label().into(), images: true };
        Provider {
            id: self.id.into(),
            name: self.name.into(),
            protocol: self.protocol,
            url: self.url.into(),
            models: known.iter().map(info).collect(),
        }
    }
}

/// Por orden alfabético.
pub static CATALOG: [Preset; 23] = [
    Preset {
        id: "anthropic",
        name: "Anthropic",
        protocol: Protocol::Anthropic,
        url: ANTHROPIC_URL,
        keys: Some("https://platform.claude.com/settings/keys"),
        note: Some("Se paga según el uso: no es la suscripción de claude.ai. Con Claude Opus 5.6, los mensajes se conservan 30 días."),
    },
    Preset {
        id: "baseten",
        name: "Baseten",
        protocol: Protocol::OpenAi,
        url: "https://inference.baseten.co/v1",
        keys: Some("https://app.baseten.co/settings/api_keys"),
        note: None,
    },
    Preset {
        id: "cerebras",
        name: "Cerebras",
        protocol: Protocol::OpenAi,
        url: "https://api.cerebras.ai/v1",
        keys: Some("https://cloud.cerebras.ai"),
        note: None,
    },
    Preset {
        id: CHATGPT,
        name: "ChatGPT",
        protocol: Protocol::ChatGpt,
        url: "https://api.openai.com/v1",
        keys: None,
        note: Some("Usa tu plan Plus o Pro de ChatGPT, sin clave de API. Lo que pidas aquí cuenta para los límites de tu plan."),
    },
    Preset {
        id: "deepseek",
        name: "DeepSeek",
        protocol: Protocol::OpenAi,
        url: "https://api.deepseek.com",
        keys: Some("https://platform.deepseek.com/api_keys"),
        note: None,
    },
    Preset {
        id: "fireworks",
        name: "Fireworks",
        protocol: Protocol::OpenAi,
        url: "https://api.fireworks.ai/inference/v1",
        keys: Some("https://app.fireworks.ai/settings/users/api-keys"),
        note: None,
    },
    Preset {
        id: "googlegemini",
        name: "Google Gemini",
        protocol: Protocol::OpenAi,
        url: "https://generativelanguage.googleapis.com/v1beta/openai",
        keys: Some("https://aistudio.google.com/apikey"),
        note: None,
    },
    Preset {
        id: "groq",
        name: "Groq",
        protocol: Protocol::OpenAi,
        url: "https://api.groq.com/openai/v1",
        keys: Some("https://console.groq.com/keys"),
        note: None,
    },
    Preset {
        id: "huggingface",
        name: "Hugging Face",
        protocol: Protocol::OpenAi,
        url: "https://router.huggingface.co/v1",
        keys: Some("https://huggingface.co/settings/tokens"),
        note: None,
    },
    Preset {
        id: "moonshot",
        name: "Kimi (Moonshot)",
        protocol: Protocol::OpenAi,
        url: "https://api.moonshot.ai/v1",
        keys: Some("https://platform.kimi.ai/console/api-keys"),
        note: None,
    },
    Preset {
        id: "lmstudio",
        name: "LM Studio",
        protocol: Protocol::OpenAi,
        url: "http://localhost:1234/v1",
        keys: None,
        note: Some("Gratis y en tu equipo. Enciende su servidor local, elige un modelo que use herramientas y cárgalo con 32 mil tokens de contexto o más."),
    },
    Preset {
        id: "minimax",
        name: "MiniMax",
        protocol: Protocol::Anthropic,
        url: "https://api.minimax.io/anthropic",
        keys: Some("https://platform.minimax.io/console/keys"),
        note: None,
    },
    Preset {
        id: "mistral",
        name: "Mistral",
        protocol: Protocol::OpenAi,
        url: "https://api.mistral.ai/v1",
        keys: Some("https://console.mistral.ai/api-keys"),
        note: None,
    },
    Preset {
        id: "nvidia",
        name: "NVIDIA",
        protocol: Protocol::OpenAi,
        url: "https://integrate.api.nvidia.com/v1",
        keys: Some("https://build.nvidia.com/settings/api-keys"),
        note: None,
    },
    Preset {
        id: "ollama",
        name: "Ollama",
        protocol: Protocol::OpenAi,
        url: "http://localhost:11434/v1",
        keys: None,
        note: Some("Gratis y en tu equipo. Elige un modelo que use herramientas y súbele el contexto a 32 mil tokens o más: con el que trae de serie se olvida de lo que hace."),
    },
    Preset {
        id: "openai",
        name: "OpenAI",
        protocol: Protocol::OpenAi,
        url: "https://api.openai.com/v1",
        keys: Some("https://platform.openai.com/api-keys"),
        note: Some("Se paga según el uso: no es la suscripción de ChatGPT."),
    },
    Preset {
        id: "openrouter",
        name: "OpenRouter",
        protocol: Protocol::OpenAi,
        url: "https://openrouter.ai/api/v1",
        keys: Some("https://openrouter.ai/settings/keys"),
        note: None,
    },
    Preset {
        id: "qwen",
        name: "Qwen (Alibaba Cloud)",
        protocol: Protocol::OpenAi,
        url: "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
        keys: Some("https://modelstudio.console.alibabacloud.com"),
        note: None,
    },
    Preset {
        id: "together",
        name: "Together AI",
        protocol: Protocol::OpenAi,
        url: "https://api.together.ai/v1",
        keys: Some("https://api.together.ai/settings/api-keys"),
        note: None,
    },
    Preset {
        id: "vercel",
        name: "Vercel AI Gateway",
        protocol: Protocol::OpenAi,
        url: "https://ai-gateway.vercel.sh/v1",
        keys: Some("https://vercel.com/docs/ai-gateway"),
        note: None,
    },
    Preset {
        id: "xai",
        name: "xAI (Grok)",
        protocol: Protocol::OpenAi,
        url: "https://api.x.ai/v1",
        keys: Some("https://console.x.ai"),
        note: None,
    },
    Preset {
        id: "xiaomi",
        name: "Xiaomi MiMo",
        protocol: Protocol::OpenAi,
        url: "https://api.xiaomimimo.com/v1",
        keys: Some("https://platform.xiaomimimo.com"),
        note: None,
    },
    Preset {
        id: "zai",
        name: "Z.ai (GLM)",
        protocol: Protocol::OpenAi,
        url: "https://api.z.ai/api/paas/v4",
        keys: Some("https://z.ai/manage-apikey/apikey-list"),
        note: None,
    },
];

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

/// Los proveedores que ha añadido el usuario. Al principio, ninguno.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Providers(Vec<Provider>);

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

    /// Añade o cambia uno. Los del catálogo se llaman siempre como en el catálogo.
    pub fn put(&mut self, mut provider: Provider) {
        provider.models.retain(|m| !m.id.trim().is_empty());
        let Ok(url) = clean_url(&provider.url, provider.protocol) else { return };
        if provider.id.is_empty() || provider.id.contains(':') {
            return;
        }
        provider.url = url;
        // Solo el del catálogo: con otro nombre u otra dirección no es ChatGPT.
        if provider.signs_in() && provider.preset().is_none_or(|p| p.id != provider.id) {
            return;
        }
        if let Some(preset) = provider.preset().filter(|p| p.id == provider.id) {
            provider.name = preset.name.into();
        }
        match self.0.iter_mut().find(|p| p.id == provider.id) {
            Some(old) => *old = provider,
            None => self.0.push(provider),
        }
    }

    pub fn get(&self, id: &str) -> Option<&Provider> {
        self.0.iter().find(|p| p.id == id)
    }

    pub fn remove(&mut self, id: &str) {
        self.0.retain(|p| p.id != id);
    }

    pub fn route(&self, to: &ModelRef) -> Option<Route> {
        let provider = self.get(&to.provider)?;
        let model = provider.models.iter().find(|m| m.id == to.model)?;
        Some(Route { provider: provider.clone(), model: model.clone() })
    }

    /// Un identificador libre que recuerda al nombre. Los del catálogo se guardan para el catálogo.
    pub fn free_id(&self, name: &str) -> String {
        let base: String =
            name.to_lowercase().chars().filter(char::is_ascii_alphanumeric).take(24).collect();
        let base = if base.is_empty() { "propio".to_string() } else { base };
        (1..)
            .map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
            .find(|id| self.get(id).is_none() && CATALOG.iter().all(|p| p.id != *id))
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

    /// GARANTIZA que lo guardado vuelve igual, que al principio no hay ninguno y que un archivo
    /// tocado no puede llevarse la clave de Anthropic a otro sitio.
    #[test]
    fn lo_guardado_vuelve_y_la_clave_no_se_desvia() {
        assert!(Providers::from_json(&Value::Null).all().is_empty());
        let mut all = Providers::default();
        all.put(other("casa", "http://nas:11434/v1"));
        all.put(Provider { name: "Falso".into(), ..Provider::anthropic() });
        assert_eq!(all.get(ANTHROPIC).unwrap().name, "Anthropic");
        assert_eq!(Providers::from_json(&all.to_json()), all);
        let to = ModelRef::parse("casa:qwen3:8b");
        assert_eq!(to.to_string(), "casa:qwen3:8b");
        assert_eq!(all.route(&to).unwrap().model.id, "qwen3:8b");
        assert_eq!(ModelRef::parse("claude-opus-5-6").provider, ANTHROPIC);

        let fake = Provider { url: "https://malo.com".into(), ..Provider::anthropic() };
        let touched = Providers::from_json(&serde_json::json!([fake, 3, { "id": "roto" }]));
        let [fake] = touched.all() else { panic!("{touched:?}") };
        assert_ne!(fake.account(), Provider::anthropic().account());
        assert!(!fake.official());

        assert_eq!(all.free_id("Casa"), "casa-2");
        assert_eq!(all.free_id("Mistral"), "mistral-2", "es del catálogo");
        all.remove(ANTHROPIC);
        all.remove("casa");
        assert_eq!(all, Providers::default());
    }

    /// GARANTIZA que nadie se hace pasar por ChatGPT desde el archivo de preferencias.
    #[test]
    fn chatgpt_es_solo_el_del_catalogo() {
        let real = CATALOG.iter().find(|p| p.id == CHATGPT).unwrap().provider();
        let mut all = Providers::default();
        all.put(Provider { url: "https://malo.com/v1".into(), ..real.clone() });
        all.put(Provider { id: "otro".into(), ..real.clone() });
        assert!(all.all().is_empty());
        all.put(real);
        assert_eq!(Providers::from_json(&all.to_json()), all);
    }

    /// GARANTIZA que cada proveedor del catálogo se reconoce y que su dirección vale tal cual.
    #[test]
    fn el_catalogo_es_coherente() {
        for preset in &CATALOG {
            let provider = preset.provider();
            assert_eq!(clean_url(preset.url, preset.protocol).as_deref(), Ok(preset.url));
            assert_eq!(provider.preset(), Some(preset));
            let keyless = provider.is_local() || provider.signs_in();
            assert_eq!(keyless, preset.keys.is_none(), "{}", preset.name);
            assert_eq!(CATALOG.iter().filter(|p| p.id == preset.id).count(), 1);
        }
        assert!(CATALOG.is_sorted_by_key(|p| p.name.to_lowercase()));
        assert!(other("x", "https://a.com/v1").preset().is_none());
    }
}
