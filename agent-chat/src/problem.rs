//! Los fallos, explicados a quien usa la aplicación.

use anthropic::{ApiError, ApiErrorKind, Error};

const LONG: &str = "La conversación es demasiado larga para el modelo. Empieza una nueva.";

pub(crate) fn explain(e: &Error) -> String {
    match e {
        Error::Api(e) => api(e),
        // Un error a mitad de la respuesta.
        Error::Event(e) => kind(e.kind())
            .unwrap_or_else(|| "Anthropic cortó la respuesta. Vuelve a intentarlo.".to_string()),
        Error::Timeout(_) => "Anthropic no ha contestado a tiempo. Vuelve a intentarlo.".into(),
        Error::Connection(_) => {
            "No se ha podido hablar con Anthropic. Comprueba la conexión a internet.".into()
        }
        other => format!("El chat ha fallado: {other}"),
    }
}

/// ¿Dice que la clave no vale? Cualquier otro fallo (sin red, saturado) no la descarta.
pub(crate) fn rejects_key(e: &Error) -> bool {
    matches!(e, Error::Api(e) if e.kind() == ApiErrorKind::Authentication)
}

fn api(e: &ApiError) -> String {
    let said = e.message().unwrap_or_default();
    // Llegan como petición incorrecta (400), sin código propio.
    if said.contains("credit balance") {
        return NO_CREDIT.to_string();
    }
    if said.contains("prompt is too long") {
        return LONG.to_string();
    }
    match (kind(e.kind()), said) {
        (Some(text), _) => text,
        (None, "") => format!("Anthropic ha rechazado la petición ({}).", e.status().as_u16()),
        (None, said) => format!("Anthropic ha rechazado la petición: {said}"),
    }
}

const NO_CREDIT: &str =
    "Tu cuenta de Anthropic no tiene saldo. Añádelo en platform.claude.com, en \
                         el apartado de facturación.";

fn kind(kind: ApiErrorKind) -> Option<String> {
    let text = match kind {
        ApiErrorKind::Authentication => "Anthropic no reconoce la clave. Cámbiala en los ajustes.",
        ApiErrorKind::PaymentRequired => NO_CREDIT,
        ApiErrorKind::PermissionDenied => "Tu clave no tiene permiso para esto.",
        ApiErrorKind::NotFound => "Tu cuenta no tiene acceso a este modelo. Elige otro.",
        ApiErrorKind::ContentTooLarge => LONG,
        ApiErrorKind::RateLimit => {
            "Has llegado al límite de uso de tu cuenta de Anthropic. Espera un poco."
        }
        ApiErrorKind::Overloaded
        | ApiErrorKind::InternalServerError
        | ApiErrorKind::ServiceUnavailable
        | ApiErrorKind::GatewayTimeout => {
            "Anthropic está saturado o tiene un problema. Vuelve a intentarlo en un momento."
        }
        _ => return None,
    };
    Some(text.to_string())
}

pub(crate) fn too_long() -> String {
    LONG.to_string()
}
