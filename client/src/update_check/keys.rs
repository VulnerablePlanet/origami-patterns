//! Claves publicas con las que se verifican las actualizaciones (change `actualizacion-automatica`,
//! lote 2).
//!
//! Son DOS (D4): la PRINCIPAL, con la que firma el CI en cada release, y la RESERVA, que vive
//! fuera de linea. Si la principal se pierde o se filtra, un release firmado con la reserva sigue
//! siendo aceptado por las apps ya instaladas, sin obligar a reinstalar a mano. Se prueban en ese
//! orden.
//!
//! Se EMBEBEN desde `packaging/keys/*.pub` (la unica copia versionada) con `include_str!`: lo
//! que hay en el repositorio es, por construccion, lo que hay en el binario. Solo las publicas;
//! las privadas no entran jamas en el repositorio.

use minisign_verify::PublicKey;

use super::endpoints::{TransportRule, UPDATE_FEED_URL};

/// La clave principal, tal como esta en `packaging/keys/principal.pub`.
pub const PRINCIPAL_PUB: &str = include_str!("../../../packaging/keys/principal.pub");
/// La clave de reserva, tal como esta en `packaging/keys/reserva.pub`.
pub const RESERVA_PUB: &str = include_str!("../../../packaging/keys/reserva.pub");

/// Las claves de produccion, en orden de prueba: principal y luego reserva.
///
/// Un `.pub` que no parsease es un error de EMPAQUETADO, no de ejecucion: lo caza el test
/// `las_dos_claves_embebidas_parsean_y_van_principal_primero` antes de que llegue a un binario. Si
/// aun asi ocurriera, esa clave se omite: con menos claves la verificacion solo se vuelve MAS
/// estricta (nunca acepta algo de mas), y sin ninguna `verify_package` devuelve `NoKeys`.
pub fn embedded_keys() -> Vec<PublicKey> {
    [PRINCIPAL_PUB, RESERVA_PUB].iter().filter_map(|text| PublicKey::decode(text).ok()).collect()
}

/// A donde se consulta, con que claves se verifica y con que regla de transporte.
#[derive(Debug, Clone)]
pub struct UpdateEndpoints {
    pub feed_url: String,
    pub keys: Vec<PublicKey>,
    pub rule: TransportRule,
}

/// Produccion: el feed fijo, las dos claves embebidas y `https` estricto.
pub fn production_endpoints() -> UpdateEndpoints {
    UpdateEndpoints {
        feed_url: UPDATE_FEED_URL.to_string(),
        keys: embedded_keys(),
        rule: TransportRule::Https,
    }
}

/// Elige los destinos. En una build de DEPURACION con las dos variables de prueba definidas (ver
/// `prueba`), usa esas; en cualquier otro caso, y SIEMPRE en una build de release, los de
/// produccion. `get_env` se inyecta: ni el codigo ni los tests tocan el entorno del proceso.
pub fn select_endpoints(get_env: &dyn Fn(&str) -> Option<String>) -> UpdateEndpoints {
    #[cfg(debug_assertions)]
    {
        if let Some(prueba) = prueba::test_endpoints_from(get_env) {
            return prueba;
        }
    }
    // En release el lector de entorno no se mira: ese codigo ni existe.
    #[cfg(not(debug_assertions))]
    let _ = get_env;
    production_endpoints()
}

/// Modo de depuracion del E2E (D10): SOLO existe con `debug_assertions`. En una build de release
/// este modulo entero desaparece del binario (medido: un literal bajo `cfg(debug_assertions)` no
/// aparece con `debug-assertions = false`), de modo que ninguna variable de entorno puede desviar
/// la consulta ni cambiar la clave de confianza de la app que usan las personas.
#[cfg(debug_assertions)]
pub mod prueba {
    use super::super::endpoints::validate_url;
    use super::*;

    /// Feed de prueba (por ejemplo `http://127.0.0.1:8000/latest.json`).
    pub const ENV_FEED: &str = "ORIGAMI_UPDATE_TEST_FEED";
    /// Clave publica de prueba: el `.pub` completo o solo su linea base64.
    pub const ENV_PUBKEY: &str = "ORIGAMI_UPDATE_TEST_PUBKEY";

    /// Los destinos de prueba, o `None`. Hacen falta LAS DOS variables, validas: con una sola, o
    /// con una que no sirve (URL que la regla de loopback no admite, clave que no parsea), se
    /// ignoran AMBAS y se queda produccion. Con ellas: ese feed, SOLO esa clave (la embebida no se
    /// acepta) y `http` solo hacia loopback.
    pub fn test_endpoints_from(
        get_env: &dyn Fn(&str) -> Option<String>,
    ) -> Option<UpdateEndpoints> {
        let valor = |nombre| get_env(nombre).filter(|v| !v.trim().is_empty());
        let feed_url = valor(ENV_FEED)?;
        let clave = valor(ENV_PUBKEY)?;
        validate_url(&feed_url, TransportRule::LoopbackHttp).ok()?;
        // El archivo `.pub` entero (dos lineas) o solo la linea de la clave.
        let key =
            PublicKey::decode(&clave).or_else(|_| PublicKey::from_base64(clave.trim())).ok()?;
        Some(UpdateEndpoints { feed_url, keys: vec![key], rule: TransportRule::LoopbackHttp })
    }

    /// Lo mismo, leyendo el entorno real del proceso.
    pub fn test_endpoints() -> Option<UpdateEndpoints> {
        test_endpoints_from(&|name| std::env::var(name).ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ID de la clave (el que minisign imprime): los 8 bytes tras el algoritmo `Ed`, en hexadecimal
    /// y con el byte menos significativo ultimo (los guarda en little-endian).
    fn key_id_hex(pub_text: &str) -> String {
        use base64::Engine as _;
        let body = pub_text.lines().nth(1).expect("segunda linea: la clave");
        let raw = base64::engine::general_purpose::STANDARD.decode(body.trim()).unwrap();
        assert_eq!(&raw[..2], b"Ed", "algoritmo Ed25519");
        raw[2..10].iter().rev().map(|b| format!("{b:02X}")).collect()
    }

    #[test]
    fn las_dos_claves_embebidas_parsean_y_van_principal_primero() {
        let keys = embedded_keys();
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0], PublicKey::decode(PRINCIPAL_PUB).expect("la principal parsea"));
        assert_eq!(keys[1], PublicKey::decode(RESERVA_PUB).expect("la reserva parsea"));
        assert_ne!(keys[0], keys[1], "dos claves distintas");
    }

    #[test]
    fn los_id_son_los_de_las_dos_claves_generadas_en_la_tarea_0_2() {
        assert_eq!(key_id_hex(PRINCIPAL_PUB), "AF05B142A5A6D8FB");
        assert_eq!(key_id_hex(RESERVA_PUB), "B2FAB7F68D6C076D");
        // El ID del comentario (sin firmar) coincide con el de la clave: nadie las cambio a mano.
        for (texto, id) in [(PRINCIPAL_PUB, "AF05B142A5A6D8FB"), (RESERVA_PUB, "B2FAB7F68D6C076D")]
        {
            assert_eq!(
                texto.lines().next().unwrap(),
                format!("untrusted comment: minisign public key {id}")
            );
        }
    }

    #[cfg(debug_assertions)]
    mod modo_de_depuracion {
        use super::*;
        use crate::update_check::keys::prueba::{test_endpoints_from, ENV_FEED, ENV_PUBKEY};
        use std::collections::HashMap;

        const PUB_PRUEBA: &str = include_str!("testdata/prueba-principal.pub");
        const FEED: &str = "http://127.0.0.1:8000/latest.json";

        fn entorno(pares: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
            let mapa: HashMap<String, String> =
                pares.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            move |nombre| mapa.get(nombre).cloned()
        }

        #[test]
        fn con_las_dos_variables_usa_ese_feed_solo_esa_clave_y_loopback() {
            let env = entorno(&[(ENV_FEED, FEED), (ENV_PUBKEY, PUB_PRUEBA)]);
            let e =
                test_endpoints_from(&env).expect("con las dos variables hay destinos de prueba");
            assert_eq!(e.feed_url, FEED);
            assert_eq!(e.rule, TransportRule::LoopbackHttp);
            assert_eq!(e.keys, vec![PublicKey::decode(PUB_PRUEBA).unwrap()]);
            // SOLO esa clave: ninguna de las embebidas.
            for embebida in embedded_keys() {
                assert!(!e.keys.contains(&embebida));
            }
        }

        #[test]
        fn la_clave_puede_darse_como_el_archivo_entero_o_solo_la_linea_base64() {
            let linea = PUB_PRUEBA.lines().nth(1).unwrap();
            let env = entorno(&[(ENV_FEED, FEED), (ENV_PUBKEY, linea)]);
            let e = test_endpoints_from(&env).expect("la linea sola sirve");
            // Sin el comentario (sin firmar) del archivo: la misma clave, no el mismo texto.
            assert_eq!(e.keys, vec![PublicKey::from_base64(linea).unwrap()]);
        }

        #[test]
        fn con_una_sola_variable_o_ninguna_se_ignoran_ambas() {
            assert!(test_endpoints_from(&entorno(&[(ENV_FEED, FEED)])).is_none());
            assert!(test_endpoints_from(&entorno(&[(ENV_PUBKEY, PUB_PRUEBA)])).is_none());
            assert!(test_endpoints_from(&entorno(&[])).is_none());
            // Vacia equivale a no definida.
            assert!(test_endpoints_from(&entorno(&[(ENV_FEED, ""), (ENV_PUBKEY, PUB_PRUEBA)]))
                .is_none());
            assert!(
                test_endpoints_from(&entorno(&[(ENV_FEED, FEED), (ENV_PUBKEY, "  ")])).is_none()
            );
        }

        #[test]
        fn un_valor_que_no_sirve_tambien_las_deja_ignoradas() {
            for feed in [
                "http://evil.example/latest.json",
                "http://127.0.0.1.evil.example/latest.json",
                "ftp://127.0.0.1/latest.json",
                "http://usuario@127.0.0.1/latest.json",
                "no es una url",
            ] {
                let env = entorno(&[(ENV_FEED, feed), (ENV_PUBKEY, PUB_PRUEBA)]);
                assert!(test_endpoints_from(&env).is_none(), "{feed}");
            }
            let env = entorno(&[(ENV_FEED, FEED), (ENV_PUBKEY, "esto no es una clave")]);
            assert!(test_endpoints_from(&env).is_none());
        }

        #[test]
        fn select_endpoints_en_depuracion_usa_las_de_prueba_o_las_de_produccion() {
            let con = entorno(&[(ENV_FEED, FEED), (ENV_PUBKEY, PUB_PRUEBA)]);
            let e = select_endpoints(&con);
            assert_eq!(e.feed_url, FEED);
            assert_eq!(e.keys.len(), 1);
            let sin = select_endpoints(&entorno(&[]));
            assert_eq!(sin.feed_url, UPDATE_FEED_URL);
            assert_eq!(sin.rule, TransportRule::Https);
            assert_eq!(sin.keys, embedded_keys());
        }
    }
}
