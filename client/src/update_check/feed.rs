//! La respuesta de la API de Releases de GitLab (change `instalador-escritorio`, lote 7).
//!
//! Endpoint: `GET /projects/:id/releases/permalink/latest` (documentacion oficial de GitLab,
//! «Get the latest release»). Solo se leen `tag_name`, `_links.self` y `upcoming_release`; el
//! resto de la respuesta se ignora, de modo que GitLab puede anadir campos sin romper el aviso.
//!
//! Todo lo que no cuadre es un `FeedError`, nunca un panico: un fallo aqui es SILENCIO para el
//! usuario (spec update-notice, «respuesta malformada»).

/// Lo que hace falta de una Release para avisar de ella.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    /// `tag_name`: la etiqueta de la Release (`v0.2.0`).
    pub tag: String,
    /// `_links.self`: la pagina HTML de la Release (siempre `https://`).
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
    /// Release con `released_at` en el futuro (`upcoming_release`): aun no existe para el usuario.
    Upcoming,
}

/// Interpreta el cuerpo de `releases/permalink/latest`.
pub fn parse_latest_release(json: &str) -> Result<ReleaseInfo, FeedError> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| FeedError::Malformed(e.to_string()))?;
    let Some(object) = value.as_object() else {
        return Err(FeedError::Malformed("la respuesta no es un objeto JSON".to_string()));
    };
    if object.get("upcoming_release").and_then(serde_json::Value::as_bool) == Some(true) {
        return Err(FeedError::Upcoming);
    }
    let text = |value: Option<&serde_json::Value>, name: &'static str| {
        value
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .ok_or(FeedError::MissingField(name))
    };
    let tag = text(object.get("tag_name"), "tag_name")?;
    let url = text(object.get("_links").and_then(|l| l.get("self")), "_links.self")?;
    if !url.starts_with("https://") {
        return Err(FeedError::UnsafeUrl(url));
    }
    Ok(ReleaseInfo { tag, url })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Forma documentada de `GET /projects/:id/releases/permalink/latest` (docs.gitlab.com/api/
    /// releases, version 19): construida a mano a partir de la documentacion, NO capturada del
    /// proyecto (el repositorio es privado hoy y no se hacen peticiones reales). Lleva todos los
    /// campos que GitLab devuelve para que el parser pruebe que IGNORA lo que no usa.
    const GITLAB_LATEST: &str = r###"{
      "name": "Origami Patterns 0.2.0",
      "tag_name": "v0.2.0",
      "description": "## Novedades\n\n- Aviso de actualizacion\n- Instalador de escritorio",
      "created_at": "2026-12-01T10:14:22.381Z",
      "released_at": "2026-12-01T10:14:22.381Z",
      "upcoming_release": false,
      "author": {
        "id": 1, "username": "autor", "name": "Autor", "state": "active", "locked": false,
        "avatar_url": "https://gitlab.com/uploads/-/system/user/avatar/1/avatar.png",
        "web_url": "https://gitlab.com/autor"
      },
      "commit": {
        "id": "1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c",
        "short_id": "1f2e3d4c",
        "title": "chore(release): 0.2.0",
        "created_at": "2026-12-01T10:10:00.000Z",
        "parent_ids": ["0a1b2c3d4e5f60718293a4b5c6d7e8f901234567"],
        "message": "chore(release): 0.2.0\n",
        "author_name": "Autor",
        "authored_date": "2026-12-01T10:10:00.000Z",
        "committer_name": "Autor",
        "committed_date": "2026-12-01T10:10:00.000Z",
        "web_url": "https://gitlab.com/recyclators/origami-patterns/-/commit/1f2e3d4c"
      },
      "milestones": [],
      "commit_path": "/recyclators/origami-patterns/-/commit/1f2e3d4c5b6a79881f2e3d4c5b6a79881f2e3d4c",
      "tag_path": "/recyclators/origami-patterns/-/tags/v0.2.0",
      "assets": {
        "count": 5,
        "sources": [
          {"format": "zip", "url": "https://gitlab.com/recyclators/origami-patterns/-/archive/v0.2.0/origami-patterns-v0.2.0.zip"},
          {"format": "tar.gz", "url": "https://gitlab.com/recyclators/origami-patterns/-/archive/v0.2.0/origami-patterns-v0.2.0.tar.gz"}
        ],
        "links": [
          {"id": 1, "name": "origami-patterns_0.2.0_x64-setup.exe", "url": "https://gitlab.com/api/v4/projects/1/packages/generic/origami-patterns/0.2.0/origami-patterns_0.2.0_x64-setup.exe", "direct_asset_url": "https://gitlab.com/recyclators/origami-patterns/-/releases/v0.2.0/downloads/origami-patterns_0.2.0_x64-setup.exe", "link_type": "package"}
        ]
      },
      "evidences": [
        {"sha": "760d6cdfb0879c3ffedec13af470e0f71cf52c6cde4d", "filepath": "https://gitlab.com/recyclators/origami-patterns/evidences/1.json", "collected_at": "2026-12-01T10:14:22.600Z"}
      ],
      "_links": {
        "closed_issues_url": "https://gitlab.com/recyclators/origami-patterns/-/issues?release_tag=v0.2.0&scope=all&state=closed",
        "closed_merge_requests_url": "https://gitlab.com/recyclators/origami-patterns/-/merge_requests?release_tag=v0.2.0&scope=all&state=closed",
        "edit_url": "https://gitlab.com/recyclators/origami-patterns/-/releases/v0.2.0/edit",
        "merged_merge_requests_url": "https://gitlab.com/recyclators/origami-patterns/-/merge_requests?release_tag=v0.2.0&scope=all&state=merged",
        "opened_issues_url": "https://gitlab.com/recyclators/origami-patterns/-/issues?release_tag=v0.2.0&scope=all&state=opened",
        "opened_merge_requests_url": "https://gitlab.com/recyclators/origami-patterns/-/merge_requests?release_tag=v0.2.0&scope=all&state=opened",
        "self": "https://gitlab.com/recyclators/origami-patterns/-/releases/v0.2.0"
      }
    }"###;

    #[test]
    fn la_respuesta_de_gitlab_da_la_etiqueta_y_el_enlace_de_la_release() {
        assert_eq!(
            parse_latest_release(GITLAB_LATEST),
            Ok(ReleaseInfo {
                tag: "v0.2.0".to_string(),
                url: "https://gitlab.com/recyclators/origami-patterns/-/releases/v0.2.0"
                    .to_string(),
            })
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
    fn el_mensaje_de_error_de_gitlab_no_es_una_release() {
        // 404 sin releases: GitLab contesta {"message":"404 Not found"}.
        assert_eq!(
            parse_latest_release(r#"{"message":"404 Not found"}"#),
            Err(FeedError::MissingField("tag_name"))
        );
    }

    #[test]
    fn faltan_o_no_son_texto_los_campos_que_se_usan() {
        let sin_enlace = r#"{"tag_name":"v1.0.0","_links":{"edit_url":"https://x/edit"}}"#;
        assert_eq!(parse_latest_release(sin_enlace), Err(FeedError::MissingField("_links.self")));
        let sin_links = r#"{"tag_name":"v1.0.0"}"#;
        assert_eq!(parse_latest_release(sin_links), Err(FeedError::MissingField("_links.self")));
        let etiqueta_numerica = r#"{"tag_name":7,"_links":{"self":"https://x/r"}}"#;
        assert_eq!(
            parse_latest_release(etiqueta_numerica),
            Err(FeedError::MissingField("tag_name"))
        );
        let etiqueta_vacia = r#"{"tag_name":"  ","_links":{"self":"https://x/r"}}"#;
        assert_eq!(parse_latest_release(etiqueta_vacia), Err(FeedError::MissingField("tag_name")));
    }

    #[test]
    fn un_enlace_que_no_es_https_no_se_acepta() {
        for url in
            ["http://x/r", "javascript:alert(1)", "file:///C:/Windows/System32/calc.exe", "x"]
        {
            let json = format!(r#"{{"tag_name":"v1.0.0","_links":{{"self":"{url}"}}}}"#);
            assert_eq!(parse_latest_release(&json), Err(FeedError::UnsafeUrl(url.to_string())));
        }
    }

    #[test]
    fn una_release_futura_no_cuenta_como_publicada() {
        let json =
            r#"{"tag_name":"v9.0.0","upcoming_release":true,"_links":{"self":"https://x/r"}}"#;
        assert_eq!(parse_latest_release(json), Err(FeedError::Upcoming));
    }
}
