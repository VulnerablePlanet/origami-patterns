//! Los fallos: qué ha pasado, si se arregla solo y qué puede hacer quien usa la aplicación.

use std::time::Duration;

use anthropic::{ApiErrorKind, Error};
use serde_json::Value;

use crate::key::ApiKey;

/// Un fallo, para enseñarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub text: String,
    /// Lo que dijo el servicio, sin traducir.
    pub detail: Option<String>,
    pub fix: Fix,
}

/// Lo que lo arregla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    Retry,
    /// La clave o la dirección.
    Settings,
    OtherModel,
    NewChat,
    /// Los límites del plan de ChatGPT, en su página.
    Usage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    NoKey,
    BadKey,
    /// Hay que entrar otra vez en ChatGPT.
    SignIn,
    /// Se ha llegado al límite del plan, o al que el usuario puso a esta aplicación.
    PlanLimit,
    /// Esta cuenta no puede usar su plan fuera de ChatGPT.
    PlanOff,
    NoCredit,
    Forbidden,
    NoModel,
    TooLong,
    RateLimit,
    Busy,
    Timeout,
    Network,
    /// Acabó sin decir nada.
    Empty,
    /// Se cortó a mitad.
    Cut,
    NoTools,
    NoImages,
    OutputLimit,
    Steps,
    /// Muchos intentos seguidos sin conseguir nada.
    Stuck,
    Rejected,
    Broken,
}

#[derive(Debug, Clone)]
pub(crate) struct Failure {
    pub kind: Kind,
    detail: Option<String>,
    /// Cuánto pide esperar el servicio.
    pub after: Option<Duration>,
}

impl From<Kind> for Failure {
    fn from(kind: Kind) -> Self {
        Failure { kind, detail: None, after: None }
    }
}

const MAX_DETAIL: usize = 600;

impl Failure {
    pub fn new(kind: Kind, detail: impl Into<String>) -> Failure {
        Failure { detail: Some(detail.into()).filter(|d| !d.is_empty()), ..kind.into() }
    }

    /// ¿Merece la pena repetir la misma petición sin que nadie toque nada?
    pub fn passes(&self) -> bool {
        use Kind::*;
        matches!(self.kind, RateLimit | Busy | Timeout | Network | Empty | Cut)
    }

    /// `who` es el nombre del proveedor. Hay servicios que repiten la clave en el error.
    pub fn explain(self, who: &str, local: bool, key: Option<&ApiKey>) -> Problem {
        use Kind::*;
        let (text, fix) = match self.kind {
            NoKey => (format!("Falta la clave de {who}."), Fix::Settings),
            BadKey => (format!("{who} no reconoce la clave."), Fix::Settings),
            SignIn => (format!("Vuelve a entrar en {who} para seguir."), Fix::Settings),
            PlanLimit => (
                "Has llegado al límite de tu plan de ChatGPT o al que tiene esta aplicación."
                    .into(),
                Fix::Usage,
            ),
            PlanOff => (
                "ChatGPT no deja usar el plan de esta cuenta en otras aplicaciones.".into(),
                Fix::OtherModel,
            ),
            NoCredit => (
                format!("Tu cuenta de {who} no tiene saldo. Añádelo en su página."),
                Fix::OtherModel,
            ),
            Forbidden => (format!("Tu clave de {who} no tiene permiso para esto."), Fix::Settings),
            NoModel => (format!("{who} no encuentra este modelo."), Fix::OtherModel),
            TooLong => {
                ("La conversación es demasiado larga para este modelo.".into(), Fix::NewChat)
            }
            RateLimit => {
                (format!("Has llegado al límite de uso de {who}. Espera un poco."), Fix::Retry)
            }
            Busy => (format!("{who} está saturado o tiene un problema."), Fix::Retry),
            Timeout => (format!("{who} no ha contestado a tiempo."), Fix::Retry),
            Network if local => {
                (format!("{who} no contesta. Comprueba que está encendido."), Fix::Retry)
            }
            Network => (
                format!("No se ha podido hablar con {who}. Comprueba la conexión a internet."),
                Fix::Retry,
            ),
            Empty => ("El modelo ha contestado en blanco.".into(), Fix::Retry),
            Cut => ("La respuesta se ha cortado.".into(), Fix::Retry),
            NoTools => (
                "Este modelo no sabe usar herramientas, y sin ellas no puede tocar el patrón."
                    .into(),
                Fix::OtherModel,
            ),
            NoImages => ("Este modelo no entiende imágenes.".into(), Fix::OtherModel),
            OutputLimit => (
                "La respuesta era demasiado larga y se ha cortado. Pide algo más pequeño.".into(),
                Fix::Retry,
            ),
            Steps => (
                format!("Me he parado tras {} pasos para no gastar de más.", crate::MAX_STEPS),
                Fix::Retry,
            ),
            Stuck => (
                format!(
                    "Me he parado: han fallado {} intentos seguidos y seguir solo gastaría más. Puedes \
                     continuar, o pedir algo más sencillo.",
                    crate::MAX_FAILURES
                ),
                Fix::Retry,
            ),
            Rejected => (format!("{who} ha rechazado la petición."), Fix::Retry),
            Broken => (format!("No se entiende lo que contesta {who}."), Fix::Settings),
        };
        let detail = self.detail.map(|d| {
            let d = key.map_or(d.clone(), |k| d.replace(k.expose(), "••••"));
            d.chars().take(MAX_DETAIL).collect()
        });
        Problem { text, detail, fix }
    }
}

impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        let (kind, after, said) = match &e {
            Error::Api(e) => (Some(e.kind()), e.retry_after(), e.message().unwrap_or_default()),
            // Un error a mitad de la respuesta.
            Error::Event(e) => {
                let kind = by_kind(e.kind()).unwrap_or(Kind::Cut);
                return Failure { after: e.retry_after(), ..Failure::new(kind, e.to_string()) };
            }
            Error::Timeout(_) => return Kind::Timeout.into(),
            Error::Connection(e) => return Failure::new(Kind::Network, e.to_string()),
            other => return Failure::new(Kind::Broken, other.to_string()),
        };
        // Algunos llegan como petición incorrecta (400), sin código propio.
        let kind = by_words(said).or_else(|| kind.and_then(by_kind)).unwrap_or(Kind::Rejected);
        Failure { after, ..Failure::new(kind, said) }
    }
}

fn by_kind(kind: ApiErrorKind) -> Option<Kind> {
    Some(match kind {
        ApiErrorKind::Authentication => Kind::BadKey,
        ApiErrorKind::PaymentRequired => Kind::NoCredit,
        ApiErrorKind::PermissionDenied => Kind::Forbidden,
        ApiErrorKind::NotFound => Kind::NoModel,
        ApiErrorKind::ContentTooLarge => Kind::TooLong,
        ApiErrorKind::RateLimit => Kind::RateLimit,
        ApiErrorKind::RequestTimeout | ApiErrorKind::GatewayTimeout => Kind::Timeout,
        ApiErrorKind::Overloaded
        | ApiErrorKind::InternalServerError
        | ApiErrorKind::ServiceUnavailable => Kind::Busy,
        _ => return None,
    })
}

/// Lo que solo se distingue por el texto. Antes que el código: quedarse sin saldo llega a veces
/// como «demasiadas peticiones», y repetirla no lo arregla.
fn by_words(said: &str) -> Option<Kind> {
    let said = said.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| said.contains(w));
    if has(&["credit balance", "insufficient_quota", "insufficient balance", "current quota"]) {
        Some(Kind::NoCredit)
    } else if has(&["prompt is too long", "context_length_exceeded", "maximum context"])
        || (has(&["context"]) && has(&["exceed", "too long", "larger than", "overflow"]))
    {
        Some(Kind::TooLong)
    } else if has(&["support tools", "support tool", "tool use is not", "support function"]) {
        Some(Kind::NoTools)
    } else if has(&["image"])
        && has(&["not support", "unsupported", "does not accept", "no endpoints"])
    {
        Some(Kind::NoImages)
    } else {
        None
    }
}

/// Un código HTTP de un servicio compatible con OpenAI, con lo que venía dentro.
pub(crate) fn of_status(status: u16, body: &str, after: Option<Duration>) -> Failure {
    let said = said(body);
    let kind = by_words(&said).unwrap_or(match status {
        401 => Kind::BadKey,
        402 => Kind::NoCredit,
        403 => Kind::Forbidden,
        404 => Kind::NoModel,
        408 | 504 | 524 => Kind::Timeout,
        413 => Kind::TooLong,
        429 => Kind::RateLimit,
        500.. => Kind::Busy,
        _ => Kind::Rejected,
    });
    let said = if said.is_empty() { format!("HTTP {status}") } else { said };
    Failure { after, ..Failure::new(kind, said) }
}

/// Lo mismo con el plan de ChatGPT, que tiene códigos propios.
pub(crate) fn of_plan(status: u16, body: &str, after: Option<Duration>) -> Failure {
    let failure = of_status(status, body, after);
    let said = said(body);
    let has = |words: &[&str]| words.iter().any(|w| said.contains(w));
    let kind = if has(&["usage_limit_exceeded", "usage_limit_reached"]) {
        Kind::PlanLimit
    } else if has(&["user_not_eligible", "chatpass_v2_"]) {
        Kind::PlanOff
    } else if has(&["unsupported_capability", "route_not_supported"]) {
        Kind::Rejected
    } else if has(&["rate_limit_exceeded"]) {
        Kind::RateLimit
    } else {
        match failure.kind {
            Kind::BadKey => Kind::SignIn,
            Kind::Forbidden => Kind::PlanOff,
            other => other,
        }
    };
    Failure { kind, ..failure }
}

/// El mensaje de un error, en cualquiera de las formas en que lo mandan. Con su código, que a
/// veces es lo único que lo distingue.
pub(crate) fn said(body: &str) -> String {
    let Ok(mut json) = serde_json::from_str::<Value>(body) else {
        // Una página web de error no le dice nada a nadie.
        let page = body.trim_start().starts_with('<');
        return if page { String::new() } else { body.trim().to_string() };
    };
    if let Some(first) = json.get_mut(0) {
        json = first.take();
    }
    let error = json.get("error").unwrap_or(&json);
    let message = error
        .as_str()
        .or_else(|| error["message"].as_str())
        .or_else(|| json["message"].as_str())
        .or_else(|| json["detail"].as_str())
        .unwrap_or_default();
    // OpenRouter guarda aquí lo que dijo el servicio de verdad.
    let inner = error["metadata"]["raw"].as_str().unwrap_or_default();
    let parts = [message, inner, error["code"].as_str().unwrap_or_default()];
    parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA que cada fallo se reconoce por lo que es, venga como venga, y que solo se repite
    /// lo que puede arreglarse solo.
    #[test]
    fn los_fallos_se_distinguen() {
        for (status, body, kind, passes) in [
            (401, r#"{"error":{"message":"bad key"}}"#, Kind::BadKey, false),
            (429, r#"{"error":{"message":"slow down"}}"#, Kind::RateLimit, true),
            (
                429,
                r#"{"error":{"message":"x","code":"insufficient_quota"}}"#,
                Kind::NoCredit,
                false,
            ),
            (400, r#"{"error":"m does not support tools"}"#, Kind::NoTools, false),
            (400, r#"[{"error":{"message":"maximum context length is 8"}}]"#, Kind::TooLong, false),
            (400, r#"{"error":{"message":"image input is not supported"}}"#, Kind::NoImages, false),
            (502, "<html>", Kind::Busy, true),
            (404, "", Kind::NoModel, false),
            (418, "{}", Kind::Rejected, false),
        ] {
            let failure = of_status(status, body, None);
            assert_eq!((failure.kind, failure.passes()), (kind, passes), "{status} {body}");
        }
    }

    /// GARANTIZA que el límite del plan no se repite solo y que lo pasajero no cierra la sesión.
    #[test]
    fn los_fallos_del_plan_se_distinguen() {
        for (status, code, kind, passes) in [
            (429, "subscription_sharing_usage_limit_exceeded", Kind::PlanLimit, false),
            (500, "subscription_sharing_usage_limit_exceeded", Kind::PlanLimit, false),
            (503, "subscription_sharing_usage_unavailable", Kind::Busy, true),
            (403, "subscription_sharing_user_not_eligible", Kind::PlanOff, false),
            (400, "subscription_sharing_unsupported_capability", Kind::Rejected, false),
            (401, "subscription_sharing_invalid_user", Kind::SignIn, false),
        ] {
            let failure = of_plan(status, &format!(r#"{{"error":{{"code":"{code}"}}}}"#), None);
            assert_eq!((failure.kind, failure.passes()), (kind, passes), "{code}");
        }
        assert_eq!(of_plan(403, r#"{"detail":"region"}"#, None).kind, Kind::PlanOff);
    }

    /// GARANTIZA que la clave no aparece en pantalla aunque el servicio la repita.
    #[test]
    fn el_detalle_no_lleva_la_clave() {
        let key = ApiKey::new("sk-secreta").unwrap();
        let failure = of_status(401, r#"{"error":{"message":"bad key sk-secreta"}}"#, None);
        let problem = failure.explain("X", false, Some(&key));
        assert_eq!(problem.detail.as_deref(), Some("bad key ••••"));
        assert_eq!(problem.fix, Fix::Settings);
    }
}
