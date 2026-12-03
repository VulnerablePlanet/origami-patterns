//! A donde se consulta y con que topes (change `actualizacion-automatica`, lote 1). Logica PURA.

use std::time::Duration;

/// El feed de versiones: UNICO sitio que lo declara (una guarda de `packaging_guards.rs` lo
/// comprueba). `https`, sin puerto ni credenciales.
pub const UPDATE_FEED_URL: &str =
    "https://vulnerableplanet.github.io/updates/origami-patterns/latest.json";

/// Host de las paginas de Releases: el UNICO al que se abre un enlace del aviso.
const NOTICE_HOST: &str = "github.com";

/// Host del feed: el UNICO permitido para la URL INICIAL de la consulta.
pub const UPDATE_FEED_HOST: &str = "vulnerableplanet.github.io";

/// Tope del cuerpo del feed.
pub const FEED_MAX_BYTES: u64 = 64 * 1024;
/// Tiempo maximo de toda la consulta del feed.
pub const FEED_TIMEOUT: Duration = Duration::from_secs(10);
/// Tope del paquete descargado.
pub const PACKAGE_MAX_BYTES: u64 = 128 * 1024 * 1024;
/// Tiempo maximo para conectar (feed y paquete).
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Tiempo maximo para recibir el cuerpo del paquete.
pub const PACKAGE_BODY_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// Redirecciones que se siguen como maximo.
pub const MAX_REDIRECTS: u32 = 5;

/// ¿La URL INICIAL pertenece al host del feed? Un host distinto se rechaza SIN hacer peticion.
pub fn initial_host_allowed(url: &str) -> bool {
    matches!(
        split_url(url),
        Some(("https", authority, _)) if authority.eq_ignore_ascii_case(UPDATE_FEED_HOST)
    )
}

/// Parte `esquema://autoridad/resto`. `None` si no lleva `://` o si la URL trae espacios,
/// controles o `\` (un navegador o un cliente HTTP los normalizan de formas distintas).
fn split_url(url: &str) -> Option<(&str, &str, &str)> {
    if url.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') {
        return None;
    }
    let (scheme, rest) = url.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    Some((scheme, authority, tail))
}

/// Que reglas de transporte se aplican a cada salto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportRule {
    /// Produccion: `https` en cada salto, sin credenciales ni puerto.
    Https,
    /// Solo el modo de depuracion del E2E: ademas admite `http` HACIA loopback.
    LoopbackHttp,
}

/// Que hacer con una respuesta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hop {
    /// Seguir esta URL (ya validada y absoluta).
    Follow(String),
    /// La respuesta es la definitiva: leer su cuerpo.
    Final,
}

/// Por que un salto (o la respuesta) no se acepta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HopError {
    /// El destino es `http` (y no es loopback con la regla de depuracion).
    Insecure,
    /// El destino lleva `usuario@`.
    Credentials,
    /// El destino lleva un puerto explicito.
    Port,
    /// Esquema que no es `http`/`https`.
    BadScheme,
    /// No es una URL, o trae espacios, controles o `\`.
    BadUrl,
    /// Un 3xx sin `Location`.
    MissingLocation,
    /// `Location` que no es absoluta `https` ni ruta absoluta.
    BadLocation,
    /// Ya se siguieron `MAX_REDIRECTS` saltos.
    TooManyHops,
    /// Un estado que no es 2xx ni redireccion (404, 429, 5xx...).
    Status(u16),
}

/// Decide que hacer con la respuesta `status` obtenida de `cur`. PURA: la politica de saltos
/// entera vive aqui, el transporte solo la ejecuta. `hops_done` son los saltos ya seguidos.
pub fn next_hop(
    cur: &str,
    status: u16,
    location: Option<&str>,
    rule: TransportRule,
    hops_done: u32,
) -> Result<Hop, HopError> {
    if (200..300).contains(&status) {
        return Ok(Hop::Final);
    }
    if !is_redirect(status) {
        return Err(HopError::Status(status));
    }
    if hops_done >= MAX_REDIRECTS {
        return Err(HopError::TooManyHops);
    }
    let location = location.ok_or(HopError::MissingLocation)?;
    let next = if location.contains("://") {
        location.to_string()
    } else if location.starts_with('/')
        && !location.starts_with("//")
        && !location.starts_with("/\\")
    {
        // Ruta absoluta: mismo esquema y autoridad que la URL actual.
        let (scheme, authority, _) = split_url(cur).ok_or(HopError::BadUrl)?;
        format!("{scheme}://{authority}{location}")
    } else {
        return Err(HopError::BadLocation);
    };
    validate_url(&next, rule)?;
    Ok(Hop::Follow(next))
}

/// Los estados de redireccion que se siguen. Un 300 o un 304 no llevan destino que seguir.
fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

/// Los hosts que admite `http` con la regla de depuracion. EXACTOS: `127.0.0.1.evil.example` no.
fn is_loopback(host: &str) -> bool {
    host == "127.0.0.1" || host == "[::1]" || host.eq_ignore_ascii_case("localhost")
}

/// Separa `host` y puerto explicito de una autoridad sin credenciales (`[::1]:8000` incluido).
fn split_host_port(authority: &str) -> (&str, Option<&str>) {
    let colon = if authority.starts_with('[') {
        authority.find(']').and_then(|close| authority[close..].find(':').map(|i| close + i))
    } else {
        authority.find(':')
    };
    match colon {
        Some(i) => (&authority[..i], Some(&authority[i + 1..])),
        None => (authority, None),
    }
}

/// La regla de un destino: `https`, sin credenciales y sin puerto explicito. Con
/// `LoopbackHttp`, ademas, `http` hacia loopback (con puerto: es el servidor del E2E).
pub fn validate_url(url: &str, rule: TransportRule) -> Result<(), HopError> {
    let (scheme, authority, _) = split_url(url).ok_or(HopError::BadUrl)?;
    let http = scheme.eq_ignore_ascii_case("http");
    if !http && !scheme.eq_ignore_ascii_case("https") {
        return Err(HopError::BadScheme);
    }
    if http && rule != TransportRule::LoopbackHttp {
        return Err(HopError::Insecure);
    }
    if authority.contains('@') {
        return Err(HopError::Credentials);
    }
    if authority.is_empty() {
        return Err(HopError::BadUrl);
    }
    let (host, port) = split_host_port(authority);
    if http {
        if !is_loopback(host) {
            return Err(HopError::Insecure);
        }
        let valid = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
        if port.is_some_and(|p| !valid(p)) {
            return Err(HopError::Port);
        }
    } else if port.is_some() {
        return Err(HopError::Port);
    }
    Ok(())
}

/// ¿Se puede abrir `url` como «Ver la versión» del aviso de la version `version` (`0.2.0`, sin
/// `v`)? SOLO `https://github.com/<seg>/<seg>/releases/tag/v<version>`: host EXACTO, segmentos de
/// `[A-Za-z0-9._-]`, sin credenciales, puerto, `..` ni `\`. La regla es generica: el binario no
/// nombra ningun repositorio. El enlace viene de la red y se abre en el navegador: no se fia.
pub fn is_allowed_notice_url(url: &str, version: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    if url.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') {
        return false;
    }
    // La version sale de un `Version` ya interpretado (`X.Y.Z`): se vuelve a acotar aqui porque
    // se compara tal cual con la etiqueta.
    if version.is_empty() || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return false;
    }
    // Host EXACTO: sin `userinfo` (`@`), sin puerto (`:`), sin subdominios ni punto final.
    let Some((host, path)) = rest.split_once('/') else { return false };
    if host != NOTICE_HOST {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    let [owner, repo, "releases", "tag", tag] = segments.as_slice() else { return false };
    let segment_ok = |s: &str| {
        !s.is_empty()
            && s != "."
            && !s.contains("..")
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    segment_ok(owner) && segment_ok(repo) && *tag == format!("v{version}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_url_del_feed_es_https_sin_puerto_ni_credenciales_y_del_host_esperado() {
        assert_eq!(
            UPDATE_FEED_URL,
            "https://vulnerableplanet.github.io/updates/origami-patterns/latest.json"
        );
        let resto = UPDATE_FEED_URL.strip_prefix("https://").expect("https");
        let (autoridad, ruta) = resto.split_once('/').expect("lleva ruta");
        assert_eq!(autoridad, UPDATE_FEED_HOST);
        assert_eq!(UPDATE_FEED_HOST, "vulnerableplanet.github.io");
        assert!(!autoridad.contains(['@', ':']), "sin credenciales ni puerto: {autoridad}");
        assert_eq!(ruta, "updates/origami-patterns/latest.json");
    }

    #[test]
    fn los_topes_son_los_del_diseno() {
        assert_eq!(FEED_MAX_BYTES, 64 * 1024);
        assert_eq!(FEED_TIMEOUT, Duration::from_secs(10));
        assert_eq!(PACKAGE_MAX_BYTES, 128 * 1024 * 1024);
        assert_eq!(CONNECT_TIMEOUT, Duration::from_secs(10));
        assert_eq!(PACKAGE_BODY_TIMEOUT, Duration::from_secs(15 * 60));
        assert_eq!(MAX_REDIRECTS, 5);
    }

    #[test]
    fn la_url_inicial_del_feed_se_acepta() {
        assert!(initial_host_allowed(UPDATE_FEED_URL));
        assert!(initial_host_allowed("https://vulnerableplanet.github.io/otra/ruta.json"));
    }

    #[test]
    fn un_host_inicial_distinto_se_rechaza() {
        for url in [
            "https://github.com/updates/origami-patterns/latest.json",
            "https://vulnerableplanet.github.io.evil.example/latest.json",
            "https://evil.example/vulnerableplanet.github.io/latest.json",
            "https://vulnerableplanet.github.io@evil.example/latest.json",
            "https://evilvulnerableplanet.github.io/latest.json",
            "https://vulnerableplanet.github.io:8443/latest.json",
            "http://vulnerableplanet.github.io/latest.json",
            "",
        ] {
            assert!(!initial_host_allowed(url), "{url:?}");
        }
    }

    const CUR: &str = "https://vulnerableplanet.github.io/updates/origami-patterns/latest.json";

    fn salto(location: Option<&str>) -> Result<Hop, HopError> {
        next_hop(CUR, 302, location, TransportRule::Https, 0)
    }

    #[test]
    fn un_salto_a_http_se_rechaza() {
        assert_eq!(salto(Some("http://defunkt.io/")), Err(HopError::Insecure));
        assert_eq!(salto(Some("http://vulnerableplanet.github.io/x")), Err(HopError::Insecure));
    }

    #[test]
    fn un_salto_con_credenciales_se_rechaza() {
        assert_eq!(salto(Some("https://usuario@host.example/x")), Err(HopError::Credentials));
        assert_eq!(salto(Some("https://usuario:clave@host.example/x")), Err(HopError::Credentials));
        assert_eq!(salto(Some("https://github.com@evil.example/x")), Err(HopError::Credentials));
    }

    #[test]
    fn un_salto_con_puerto_explicito_se_rechaza() {
        assert_eq!(salto(Some("https://host.example:8443/x")), Err(HopError::Port));
        assert_eq!(salto(Some("https://host.example:443/x")), Err(HopError::Port));
    }

    #[test]
    fn un_esquema_raro_se_rechaza() {
        for loc in ["ftp://host.example/x", "file:///C:/Windows/notepad.exe", "javascript:alert(1)"]
        {
            assert!(
                matches!(salto(Some(loc)), Err(HopError::BadScheme | HopError::BadLocation)),
                "{loc}"
            );
        }
        assert_eq!(salto(Some("ftp://host.example/x")), Err(HopError::BadScheme));
    }

    #[test]
    fn un_3xx_sin_location_se_rechaza() {
        for status in [301, 302, 303, 307, 308] {
            assert_eq!(
                next_hop(CUR, status, None, TransportRule::Https, 0),
                Err(HopError::MissingLocation),
                "{status}"
            );
        }
    }

    #[test]
    fn una_location_absoluta_https_se_sigue_conservando_la_ruta() {
        let cur = "https://parkr.github.io/x/y.json";
        let sigue = |loc: &str| next_hop(cur, 301, Some(loc), TransportRule::Https, 0);
        assert_eq!(
            sigue("https://www.parkermoore.de/x/y.json"),
            Ok(Hop::Follow("https://www.parkermoore.de/x/y.json".to_string()))
        );
        assert_eq!(
            sigue("https://release-assets.githubusercontent.com/a/b?sig=1"),
            Ok(Hop::Follow("https://release-assets.githubusercontent.com/a/b?sig=1".to_string()))
        );
    }

    #[test]
    fn una_ruta_absoluta_se_resuelve_contra_el_origen_actual() {
        assert_eq!(
            next_hop(CUR, 302, Some("/otra/ruta.json"), TransportRule::Https, 0),
            Ok(Hop::Follow("https://vulnerableplanet.github.io/otra/ruta.json".to_string()))
        );
        assert_eq!(
            next_hop("https://a.example/p/q?x=1", 308, Some("/z?y=2"), TransportRule::Https, 0),
            Ok(Hop::Follow("https://a.example/z?y=2".to_string()))
        );
    }

    #[test]
    fn una_location_relativa_vacia_o_de_otro_origen_implicito_se_rechaza() {
        for loc in ["x/y.json", "./x", "../x", "", "   ", "//evil.example/x", r"/\evil.example"] {
            assert_eq!(salto(Some(loc)), Err(HopError::BadLocation), "{loc:?}");
        }
    }

    #[test]
    fn una_respuesta_2xx_es_la_definitiva() {
        for status in [200, 201, 204, 299] {
            assert_eq!(next_hop(CUR, status, None, TransportRule::Https, 0), Ok(Hop::Final));
        }
        // Un `Location` en un 200 no se sigue.
        assert_eq!(
            next_hop(CUR, 200, Some("http://evil.example/"), TransportRule::Https, 0),
            Ok(Hop::Final)
        );
    }

    #[test]
    fn un_estado_de_error_no_es_ni_definitivo_ni_redireccion() {
        for status in [300, 304, 400, 403, 404, 429, 500, 503] {
            assert_eq!(
                next_hop(CUR, status, Some("https://a.example/"), TransportRule::Https, 0),
                Err(HopError::Status(status)),
                "{status}"
            );
        }
    }

    #[test]
    fn el_sexto_salto_aborta() {
        let sigue =
            |hechos| next_hop(CUR, 302, Some("https://a.example/"), TransportRule::Https, hechos);
        for hechos in 0..MAX_REDIRECTS {
            assert!(matches!(sigue(hechos), Ok(Hop::Follow(_))), "salto {}", hechos + 1);
        }
        assert_eq!(sigue(MAX_REDIRECTS), Err(HopError::TooManyHops));
        assert_eq!(sigue(MAX_REDIRECTS + 3), Err(HopError::TooManyHops));
    }

    fn con_loopback(location: &str) -> Result<Hop, HopError> {
        next_hop(CUR, 302, Some(location), TransportRule::LoopbackHttp, 0)
    }

    #[test]
    fn la_regla_de_depuracion_admite_http_solo_hacia_loopback() {
        for url in [
            "http://127.0.0.1:8000/updates/origami-patterns/latest.json",
            "http://127.0.0.1/latest.json",
            "http://localhost:8000/latest.json",
            "http://LOCALHOST:8000/latest.json",
            "http://[::1]:8000/latest.json",
        ] {
            assert_eq!(con_loopback(url), Ok(Hop::Follow(url.to_string())), "{url}");
        }
    }

    #[test]
    fn la_regla_de_depuracion_rechaza_un_host_que_solo_lo_parece() {
        for url in [
            "http://127.0.0.1.evil.example/x",
            "http://localhost.evil.example/x",
            "http://evillocalhost/x",
            "http://evil.example/x",
            "http://128.0.0.1/x",
            "http://127.0.0.2/x",
        ] {
            assert_eq!(con_loopback(url), Err(HopError::Insecure), "{url}");
        }
        assert_eq!(con_loopback("http://localhost@evil.example/x"), Err(HopError::Credentials));
        assert_eq!(con_loopback("http://127.0.0.1:80@evil.example/x"), Err(HopError::Credentials));
        assert_eq!(con_loopback("http://127.0.0.1:abc/x"), Err(HopError::Port));
        assert_eq!(con_loopback("http://127.0.0.1:8000.evil.example/x"), Err(HopError::Port));
        assert_eq!(con_loopback("http://127.0.0.1:/x"), Err(HopError::Port));
    }

    #[test]
    fn la_regla_de_produccion_no_admite_http_ni_a_loopback() {
        for url in ["http://127.0.0.1:8000/x", "http://localhost/x", "http://[::1]/x"] {
            assert_eq!(
                next_hop(CUR, 302, Some(url), TransportRule::Https, 0),
                Err(HopError::Insecure),
                "{url}"
            );
        }
    }

    #[test]
    fn la_regla_de_depuracion_sigue_exigiendo_https_sin_puerto_fuera_de_loopback() {
        assert_eq!(con_loopback("https://host.example:8443/x"), Err(HopError::Port));
        assert_eq!(con_loopback("https://u@host.example/x"), Err(HopError::Credentials));
        assert_eq!(
            con_loopback("https://host.example/x"),
            Ok(Hop::Follow("https://host.example/x".to_string()))
        );
    }

    #[test]
    fn una_ruta_absoluta_desde_un_origen_loopback_conserva_http_y_puerto() {
        assert_eq!(
            next_hop(
                "http://127.0.0.1:8000/a",
                301,
                Some("/b/c.json"),
                TransportRule::LoopbackHttp,
                0
            ),
            Ok(Hop::Follow("http://127.0.0.1:8000/b/c.json".to_string()))
        );
    }

    const REPO: &str = "https://github.com/owner-x/repo.y_z";

    #[test]
    fn se_acepta_la_pagina_de_la_release_de_esa_version() {
        for (url, version) in [
            ("https://github.com/owner-x/repo.y_z/releases/tag/v0.2.0", "0.2.0"),
            ("https://github.com/a/b/releases/tag/v10.20.30", "10.20.30"),
            ("https://github.com/A.b-c/D_e.f/releases/tag/v0.0.1", "0.0.1"),
        ] {
            assert!(is_allowed_notice_url(url, version), "{url}");
        }
    }

    #[test]
    fn se_rechaza_otra_version_otra_ruta_o_el_sitio_de_pages() {
        for (url, version) in [
            (format!("{REPO}/releases/tag/v0.1.0"), "0.2.0"),
            (format!("{REPO}/releases/tag/v0.2.0"), "0.2.1"),
            (format!("{REPO}/releases/tag/0.2.0"), "0.2.0"),
            (format!("{REPO}/releases/tag/v0.2.0-rc.1"), "0.2.0"),
            (format!("{REPO}/releases/tag/v0.2.0/"), "0.2.0"),
            (format!("{REPO}/releases/tag/v0.2.0?x=1"), "0.2.0"),
            (format!("{REPO}/releases/tag/v0.2.0#x"), "0.2.0"),
            (format!("{REPO}/releases/v0.2.0"), "0.2.0"),
            (format!("{REPO}/releases/download/v0.2.0/x.exe"), "0.2.0"),
            (format!("{REPO}/issues/1"), "0.2.0"),
            (format!("{REPO}/releases"), "0.2.0"),
            (format!("{REPO}"), "0.2.0"),
            ("https://github.com/owner-x/releases/tag/v0.2.0".to_string(), "0.2.0"),
            ("https://github.com/a/b/c/releases/tag/v0.2.0".to_string(), "0.2.0"),
            (
                "https://vulnerableplanet.github.io/updates/origami-patterns/latest.json"
                    .to_string(),
                "0.2.0",
            ),
            ("https://vulnerableplanet.github.io/releases/tag/v0.2.0".to_string(), "0.2.0"),
            (String::new(), "0.2.0"),
        ] {
            assert!(!is_allowed_notice_url(&url, version), "{url} / {version}");
        }
    }

    #[test]
    fn se_rechaza_un_host_disfrazado() {
        for url in [
            "https://github.com.evil.example/a/b/releases/tag/v0.2.0",
            "https://github.com@evil.example/a/b/releases/tag/v0.2.0",
            "https://x@github.com/a/b/releases/tag/v0.2.0",
            "https://gist.github.com/a/b/releases/tag/v0.2.0",
            "https://www.github.com/a/b/releases/tag/v0.2.0",
            "https://evilgithub.com/a/b/releases/tag/v0.2.0",
            "https://github.com./a/b/releases/tag/v0.2.0",
            "https://evil.example/github.com/a/b/releases/tag/v0.2.0",
            "https://evil.example?u=https://github.com/a/b/releases/tag/v0.2.0",
        ] {
            assert!(!is_allowed_notice_url(url, "0.2.0"), "{url}");
        }
    }

    #[test]
    fn se_rechaza_http_puerto_credenciales_y_escapes_de_ruta() {
        for url in [
            "http://github.com/a/b/releases/tag/v0.2.0",
            "HTTP://github.com/a/b/releases/tag/v0.2.0",
            "https://github.com:8443/a/b/releases/tag/v0.2.0",
            "https://github.com:443/a/b/releases/tag/v0.2.0",
            "https://u:p@github.com/a/b/releases/tag/v0.2.0",
            "https://github.com/../b/releases/tag/v0.2.0",
            "https://github.com/a/../releases/tag/v0.2.0",
            "https://github.com/./b/releases/tag/v0.2.0",
            "https://github.com/a/b../releases/tag/v0.2.0",
            r"https://github.com\@evil.example/a/b/releases/tag/v0.2.0",
            r"https://github.com/a\b/releases/tag/v0.2.0",
            "https://github.com/%2e%2e/b/releases/tag/v0.2.0",
            "https://github.com/a/%2E%2E/releases/tag/v0.2.0",
            "https://github.com/a/b%2f/releases/tag/v0.2.0",
            "https://github.com/a b/c/releases/tag/v0.2.0",
            "https://github.com/a/b\n/releases/tag/v0.2.0",
            "https://github.com/\u{f1}/b/releases/tag/v0.2.0",
            "https://github.com/a/b:c/releases/tag/v0.2.0",
            "https://github.com//b/releases/tag/v0.2.0",
        ] {
            assert!(!is_allowed_notice_url(url, "0.2.0"), "{url:?}");
        }
    }

    #[test]
    fn la_regla_no_nombra_ningun_repositorio() {
        // Genericidad: cualquier `<owner>/<repo>` valido pasa; no hay lista.
        for repo in ["VulnerablePlanet/origami-patterns", "otro/proyecto", "a.b/c_d-e"] {
            let url = format!("https://github.com/{repo}/releases/tag/v1.2.3");
            assert!(is_allowed_notice_url(&url, "1.2.3"), "{url}");
        }
    }
}
