//! La respuesta de la API de Releases de GitHub (change `migracion-github`, lote 3).
//!
//! Endpoint: `GET /repos/{owner}/{repo}/releases/latest` (documentacion oficial de GitHub,
//! «Get the latest release»). Solo se leen `tag_name`, `html_url`, `draft` y `prerelease`; el
//! resto de la respuesta se ignora, de modo que GitHub puede anadir campos sin romper el aviso.
//!
//! Todo lo que no cuadre es un `FeedError`, nunca un panico: un fallo aqui es SILENCIO para el
//! usuario (spec update-notice, «respuesta malformada»).

/// Lo que hace falta de una Release para avisar de ella.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// `tag_name`: la etiqueta de la Release (`v0.2.0`).
    pub tag: String,
    /// `html_url`: la pagina HTML de la Release (siempre `https://`).
    pub url: String,
}

/// Por que una respuesta no sirve para avisar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedError {
    /// No es JSON, o no es un objeto.
    Malformed(String),
    /// Falta un campo, o no es texto.
    MissingField(&'static str),
    /// El enlace no es `https://`: no se abre (viene de la red, no se fia).
    UnsafeUrl(String),
    /// Release con `draft: true`: aun no esta publicada para el usuario.
    Draft,
    /// Release con `prerelease: true`: no es una version estable.
    Prerelease,
}

/// Interpreta el cuerpo de `releases/latest`.
pub fn parse_latest_release(json: &str) -> Result<ReleaseInfo, FeedError> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| FeedError::Malformed(e.to_string()))?;
    let Some(object) = value.as_object() else {
        return Err(FeedError::Malformed("la respuesta no es un objeto JSON".to_string()));
    };
    // Solo un `true` rechaza: un campo ausente, nulo o de otro tipo no es un borrador.
    let is_true = |name: &str| object.get(name).and_then(serde_json::Value::as_bool) == Some(true);
    if is_true("draft") {
        return Err(FeedError::Draft);
    }
    if is_true("prerelease") {
        return Err(FeedError::Prerelease);
    }
    let text = |name: &'static str| {
        object
            .get(name)
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .ok_or(FeedError::MissingField(name))
    };
    let tag = text("tag_name")?;
    let url = text("html_url")?;
    if !url.starts_with("https://") {
        return Err(FeedError::UnsafeUrl(url));
    }
    Ok(ReleaseInfo { tag, url })
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://github.com/VulnerablePlanet/origami-patterns/releases/tag/v0.2.0";

    /// Forma documentada de `GET /repos/{owner}/{repo}/releases/latest` (docs.github.com/rest/
    /// releases/releases, version 2026-03-10): construida a mano a partir de la documentacion,
    /// NO capturada del repositorio (es privado hoy y no se hacen peticiones reales). Lleva los
    /// campos que GitHub devuelve para que el parser pruebe que IGNORA lo que no usa.
    const GITHUB_LATEST: &str = r###"{
      "url": "https://api.github.com/repos/VulnerablePlanet/origami-patterns/releases/1",
      "assets_url": "https://api.github.com/repos/VulnerablePlanet/origami-patterns/releases/1/assets",
      "upload_url": "https://uploads.github.com/repos/VulnerablePlanet/origami-patterns/releases/1/assets{?name,label}",
      "html_url": "https://github.com/VulnerablePlanet/origami-patterns/releases/tag/v0.2.0",
      "id": 1,
      "author": {
        "login": "autor", "id": 1, "type": "User", "site_admin": false,
        "html_url": "https://github.com/autor"
      },
      "node_id": "RE_kwDOExample",
      "tag_name": "v0.2.0",
      "target_commitish": "main",
      "name": "Origami Patterns 0.2.0",
      "draft": false,
      "immutable": false,
      "prerelease": false,
      "created_at": "2026-12-01T10:10:00Z",
      "published_at": "2026-12-01T10:14:22Z",
      "assets": [
        {
          "url": "https://api.github.com/repos/VulnerablePlanet/origami-patterns/releases/assets/1",
          "id": 1, "name": "origami-patterns_0.2.0_x64-setup.exe", "state": "uploaded",
          "content_type": "application/octet-stream", "size": 1024, "download_count": 0,
          "browser_download_url": "https://github.com/VulnerablePlanet/origami-patterns/releases/download/v0.2.0/origami-patterns_0.2.0_x64-setup.exe"
        }
      ],
      "tarball_url": "https://api.github.com/repos/VulnerablePlanet/origami-patterns/tarball/v0.2.0",
      "zipball_url": "https://api.github.com/repos/VulnerablePlanet/origami-patterns/zipball/v0.2.0",
      "body": "Novedades: aviso de actualizacion e instalador de escritorio"
    }"###;

    #[test]
    fn la_respuesta_de_github_da_la_etiqueta_y_el_enlace_de_la_release() {
        assert_eq!(
            parse_latest_release(GITHUB_LATEST),
            Ok(ReleaseInfo { tag: "v0.2.0".to_string(), url: URL.to_string() })
        );
    }

    #[test]
    fn solo_con_tag_name_y_html_url_ya_vale() {
        let json = format!(r#"{{"tag_name":"v0.2.0","html_url":"{URL}"}}"#);
        assert_eq!(
            parse_latest_release(&json),
            Ok(ReleaseInfo { tag: "v0.2.0".to_string(), url: URL.to_string() })
        );
    }

    #[test]
    fn un_json_malformado_se_descarta_sin_panico() {
        for bad in ["", "{", "<html>502 Bad Gateway</html>", "null", "[]", "42", "\"v1.0.0\""] {
            assert!(
                matches!(parse_latest_release(bad), Err(FeedError::Malformed(_))),
                "`{bad}` deberia ser Malformed"
            );
        }
    }

    #[test]
    fn el_mensaje_de_error_de_github_no_es_una_release() {
        // Sin releases (o repo privado sin acceso): GitHub contesta 404 {"message":"Not Found"}.
        assert_eq!(
            parse_latest_release(
                r#"{"message":"Not Found","documentation_url":"https://docs.github.com/rest","status":"404"}"#
            ),
            Err(FeedError::MissingField("tag_name"))
        );
        assert_eq!(
            parse_latest_release(r#"{"message":"Not Found"}"#),
            Err(FeedError::MissingField("tag_name"))
        );
    }

    #[test]
    fn faltan_o_no_son_texto_los_campos_que_se_usan() {
        let sin_enlace = r#"{"tag_name":"v1.0.0"}"#;
        assert_eq!(parse_latest_release(sin_enlace), Err(FeedError::MissingField("html_url")));
        let enlace_numerico = r#"{"tag_name":"v1.0.0","html_url":7}"#;
        assert_eq!(parse_latest_release(enlace_numerico), Err(FeedError::MissingField("html_url")));
        let enlace_nulo = r#"{"tag_name":"v1.0.0","html_url":null}"#;
        assert_eq!(parse_latest_release(enlace_nulo), Err(FeedError::MissingField("html_url")));
        let sin_etiqueta = r#"{"html_url":"https://x/r"}"#;
        assert_eq!(parse_latest_release(sin_etiqueta), Err(FeedError::MissingField("tag_name")));
        let etiqueta_numerica = r#"{"tag_name":7,"html_url":"https://x/r"}"#;
        assert_eq!(
            parse_latest_release(etiqueta_numerica),
            Err(FeedError::MissingField("tag_name"))
        );
        let etiqueta_vacia = r#"{"tag_name":"  ","html_url":"https://x/r"}"#;
        assert_eq!(parse_latest_release(etiqueta_vacia), Err(FeedError::MissingField("tag_name")));
    }

    #[test]
    fn un_enlace_que_no_es_https_no_se_acepta() {
        for url in
            ["http://x/r", "javascript:alert(1)", "file:///C:/Windows/System32/calc.exe", "x"]
        {
            let json = format!(r#"{{"tag_name":"v1.0.0","html_url":"{url}"}}"#);
            assert_eq!(parse_latest_release(&json), Err(FeedError::UnsafeUrl(url.to_string())));
        }
    }

    #[test]
    fn un_borrador_no_cuenta_como_publicado() {
        let json = format!(r#"{{"tag_name":"v9.0.0","html_url":"{URL}","draft":true}}"#);
        assert_eq!(parse_latest_release(&json), Err(FeedError::Draft));
    }

    #[test]
    fn un_prelanzamiento_no_cuenta_como_estable() {
        let json = format!(r#"{{"tag_name":"v9.0.0-rc.1","html_url":"{URL}","prerelease":true}}"#);
        assert_eq!(parse_latest_release(&json), Err(FeedError::Prerelease));
    }

    #[test]
    fn solo_un_true_rechaza_un_false_o_un_valor_raro_no() {
        for extra in [
            r#""draft":false,"prerelease":false"#,
            r#""draft":null,"prerelease":null"#,
            r#""draft":"true","prerelease":"true""#,
            r#""draft":1,"prerelease":1"#,
        ] {
            let json = format!(r#"{{"tag_name":"v0.2.0","html_url":"{URL}",{extra}}}"#);
            assert!(parse_latest_release(&json).is_ok(), "{extra}");
        }
    }
}
