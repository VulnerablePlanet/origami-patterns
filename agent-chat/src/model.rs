//! Los modelos de Claude que vienen puestos y lo que cuestan.

use anthropic::types::beta::messages::BetaUsage;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Model {
    #[default]
    Opus,
    Sonnet,
    Haiku,
}

/// Dólares por millón de tokens.
struct Price {
    input: f64,
    cache_read: f64,
    output: f64,
}

/// Escribir en la caché cuesta esto por el precio de entrada (duración de 5 minutos).
const CACHE_WRITE: f64 = 1.25;
/// A partir de aquí Haiku cambia de tarifa.
const LONG_PROMPT: u64 = 100_000;

impl Model {
    pub const ALL: [Model; 3] = [Model::Opus, Model::Sonnet, Model::Haiku];

    /// El identificador de la API.
    pub fn id(self) -> &'static str {
        match self {
            Model::Opus => "claude-opus-5-6",
            Model::Sonnet => "claude-sonnet-5-6",
            Model::Haiku => "claude-haiku-5-5",
        }
    }

    pub fn from_id(id: &str) -> Option<Model> {
        Model::ALL.into_iter().find(|m| m.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Model::Opus => "Claude Opus 5.6",
            Model::Sonnet => "Claude Sonnet 5.6",
            Model::Haiku => "Claude Haiku 5.5",
        }
    }

    /// Si un filtro de seguridad rechaza la petición, ¿puede contestar otro modelo?
    pub(crate) fn has_fallback(self) -> bool {
        self != Model::Haiku
    }

    fn price(self, prompt: u64) -> Price {
        match self {
            Model::Opus => Price { input: 4.0, cache_read: 0.20, output: 20.0 },
            Model::Sonnet => Price { input: 2.0, cache_read: 0.10, output: 10.0 },
            Model::Haiku if prompt > LONG_PROMPT => {
                Price { input: 0.50, cache_read: 0.05, output: 2.50 }
            }
            Model::Haiku => Price { input: 0.10, cache_read: 0.01, output: 0.50 },
        }
    }
}

/// Lo gastado. El coste es APROXIMADO: el que vale es el de la factura del proveedor.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Usage {
    pub tokens: u64,
    /// Lo que se sabe que cuesta.
    pub dollars: f64,
    /// Tokens de modelos cuyo precio no se conoce.
    pub unpriced: u64,
}

impl Usage {
    /// Lo que dice Anthropic. Sin `model`, o si no es de los conocidos, no se inventa un precio.
    pub(crate) fn of(model: Option<Model>, usage: &BetaUsage) -> Usage {
        let count = |n: i64| u64::try_from(n).unwrap_or(0);
        let fresh = count(usage.input_tokens);
        let written = count(usage.cache_creation_input_tokens.unwrap_or(0));
        let read = count(usage.cache_read_input_tokens.unwrap_or(0));
        let output = count(usage.output_tokens);
        let prompt = fresh + written + read;
        let Some(model) = model else { return Usage::counted(prompt + output, None) };
        let price = model.price(prompt);
        let input = fresh as f64 + written as f64 * CACHE_WRITE;
        let millions =
            input * price.input + read as f64 * price.cache_read + output as f64 * price.output;
        Usage::counted(prompt + output, Some(millions / 1e6))
    }

    pub(crate) fn counted(tokens: u64, dollars: Option<f64>) -> Usage {
        let unpriced = if dollars.is_none() { tokens } else { 0 };
        Usage { tokens, dollars: dollars.unwrap_or(0.0), unpriced }
    }
}

impl std::ops::AddAssign for Usage {
    fn add_assign(&mut self, more: Usage) {
        self.tokens += more.tokens;
        self.dollars += more.dollars;
        self.unpriced += more.unpriced;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(input: i64, written: i64, read: i64, output: i64) -> BetaUsage {
        serde_json::from_value(serde_json::json!({
            "input_tokens": input, "cache_creation_input_tokens": written,
            "cache_read_input_tokens": read, "output_tokens": output,
        }))
        .unwrap()
    }

    /// GARANTIZA que cada tipo de token se cobra a su precio.
    #[test]
    fn el_coste_sale_de_la_tarifa() {
        let million = 1_000_000;
        let cost = |m, u| (Usage::of(Some(m), &u).dollars * 1000.0).round() / 1000.0;
        assert_eq!(cost(Model::Opus, usage(million, 0, 0, 0)), 4.0);
        assert_eq!(cost(Model::Opus, usage(0, million, 0, 0)), 5.0);
        assert_eq!(cost(Model::Opus, usage(0, 0, million, 0)), 0.2);
        assert_eq!(cost(Model::Sonnet, usage(0, 0, 0, million)), 10.0);
        assert_eq!(cost(Model::Haiku, usage(100_000, 0, 0, 0)), 0.01);
        assert_eq!(cost(Model::Haiku, usage(200_000, 0, 0, 0)), 0.1, "tarifa de prompt largo");
        let unknown = Usage::of(None, &usage(1, 2, 3, 4));
        assert_eq!((unknown.tokens, unknown.unpriced), (10, 10));
    }

    #[test]
    fn el_identificador_guardado_se_recupera() {
        for m in Model::ALL {
            assert_eq!(Model::from_id(m.id()), Some(m));
        }
        assert_eq!(Model::from_id("claude-2"), None);
    }
}
