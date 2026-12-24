//! Las claves de API del usuario y dónde se guardan: una por proveedor.

use keyring::{Entry, Error};

/// Una clave. Su `Debug` no la enseña, para que no acabe en el registro.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// `None` si no puede ser una clave: vacía o con caracteres que no caben en una cabecera.
    pub fn new(text: &str) -> Option<ApiKey> {
        let text = text.trim();
        let ok = !text.is_empty() && text.bytes().all(|b| b.is_ascii_graphic());
        ok.then(|| ApiKey(text.to_string()))
    }

    /// Lo que hay escrito en un campo: `None` si está vacío, o por qué no puede ser una clave.
    /// Lo que se pega mal suele ser la línea entera de un archivo de configuración.
    pub fn typed(text: &str) -> Result<Option<ApiKey>, &'static str> {
        if text.is_empty() {
            return Ok(None);
        }
        let line = text.trim();
        if line.is_empty() {
            return Err("La clave está en blanco.");
        }
        let quoted = line.len() > 1
            && ['"', '\'', '`'].iter().any(|q| line.starts_with(*q) && line.ends_with(*q));
        // «ABCD==» es una clave que acaba así, no una asignación.
        let assigned = line.split_once('=').is_some_and(|(name, value)| {
            name.starts_with(|c: char| c.is_ascii_uppercase())
                && name.bytes().all(|b| matches!(b, b'A'..=b'Z' | b'0'..=b'9' | b'_'))
                && !value.is_empty()
                && !value.starts_with('=')
        });
        match ApiKey::new(line).filter(|_| !quoted && !assigned) {
            Some(key) => Ok(Some(key)),
            None => Err("Eso no parece una clave. Copia solo la clave, sin comillas ni espacios."),
        }
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiKey(••••)")
    }
}

/// Dónde se recuerdan las claves. `account` es [`crate::Provider::account`]. Puede tardar o pedir permiso al usuario: se llama fuera del hilo de
/// la ventana. Los errores son para enseñarlos.
pub trait KeyStore: Send + Sync + 'static {
    fn load(&self, account: &str) -> Result<Option<ApiKey>, String>;
    fn save(&self, account: &str, key: &ApiKey) -> Result<(), String>;
    fn forget(&self, account: &str) -> Result<(), String>;
}

/// El almacén de credenciales del sistema, cifrado con la sesión del usuario.
pub struct SystemStore;

const SERVICE: &str = "origami-patterns";

fn entry(account: &str) -> Result<Entry, String> {
    Entry::new(SERVICE, account).map_err(explain)
}

/// Sin `{:?}` ni el texto de los errores que llevan dentro lo que había guardado.
fn explain(e: Error) -> String {
    match e {
        Error::NoStorageAccess(_) => "el almacén de credenciales está bloqueado".to_string(),
        Error::NoDefaultStore => "este sistema no tiene almacén de credenciales".to_string(),
        Error::PlatformFailure(why) => format!("el almacén de credenciales ha fallado: {why}"),
        _ => "el almacén de credenciales no ha podido con la clave".to_string(),
    }
}

impl KeyStore for SystemStore {
    fn load(&self, account: &str) -> Result<Option<ApiKey>, String> {
        match entry(account)?.get_password() {
            Ok(text) => Ok(ApiKey::new(&text)),
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(explain(e)),
        }
    }

    fn save(&self, account: &str, key: &ApiKey) -> Result<(), String> {
        entry(account)?.set_password(key.expose()).map_err(explain)
    }

    fn forget(&self, account: &str) -> Result<(), String> {
        match entry(account)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(explain(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA que la clave no sale por un `{:?}` y que lo que no es una clave no se acepta.
    #[test]
    fn la_clave_no_se_ensena_y_se_limpia() {
        let key = ApiKey::new("  sk-prueba\n").unwrap();
        assert_eq!(key.expose(), "sk-prueba");
        assert!(!format!("{key:?}").contains("prueba"));
        for bad in ["", "   ", "dos palabras", "clavé", "a\nb"] {
            assert_eq!(ApiKey::new(bad), None, "{bad:?}");
        }
    }

    /// GARANTIZA que se avisa de lo que se pega mal sin rechazar claves raras pero buenas.
    #[test]
    fn se_avisa_de_una_clave_mal_pegada() {
        assert_eq!(ApiKey::typed(""), Ok(None));
        for bad in
            ["  ", "OPENAI_API_KEY=sk-1", "\"sk-1\"", "'a'", "Bearer sk-1", "sk-1\nsk-2", "ñ"]
        {
            assert!(ApiKey::typed(bad).is_err(), "{bad}");
        }
        for good in [" sk-1 \n", "ABCD==", "sk-a=b", "x"] {
            assert_eq!(ApiKey::typed(good), Ok(ApiKey::new(good)), "{good}");
        }
    }
}
