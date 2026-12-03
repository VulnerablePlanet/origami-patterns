//! El manifiesto de versiones `latest.json` (change `actualizacion-automatica`, lote 1).
//!
//! Vive en GitHub Pages y es compatible con cargo-packager: `version`, `notes`, `pub_date`,
//! `platforms.<os>-<arch>.{url,signature,format}` y el campo propio `page`. Solo se leen
//! `version`, `page` y la entrada de la plataforma en ejecucion; el resto se ignora, de modo que
//! el feed puede anadir campos sin romper el aviso.
//!
//! Todo lo que no cuadre es un `FeedError`, nunca un panico: un fallo aqui es SILENCIO para el
//! usuario (spec update-notice, «respuesta malformada»).

use super::version::Version;

/// Por que un manifiesto no sirve para avisar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeedError {
    /// No es JSON, o no es un objeto.
    Malformed(String),
    /// Falta un campo, o no es texto.
    MissingField(&'static str),
    /// `version` es un prelanzamiento (`0.3.0-rc.1`): no es una version estable.
    Prerelease,
    /// `version` no es `X.Y.Z` (`latest`, `1.2`...).
    InvalidVersion(String),
}

/// Formato del paquete que anuncia el manifiesto para esta plataforma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageFormat {
    Nsis,
    AppImage,
}

/// El paquete de ESTA plataforma tal como lo anuncia el manifiesto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformEntry {
    /// `https://...`: de donde bajar el paquete.
    pub url: String,
    /// Base64 del texto minisign (formato de cargo-packager).
    pub signature: String,
    pub format: PackageFormat,
}

/// Lo que hace falta del manifiesto para avisar y, en su caso, actualizar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// La version, ya interpretada: estable y `X.Y.Z`.
    pub version: Version,
    /// Pagina de la version (`page`): SIN validar todavia; la decision la pasa por
    /// `is_allowed_notice_url` antes de ofrecerla.
    pub page: Option<String>,
    /// El paquete de esta plataforma, si el manifiesto trae uno usable.
    pub platform: Option<PlatformEntry>,
}

/// Clave de `platforms` de la plataforma en ejecucion.
pub fn platform_key() -> &'static str {
    if cfg!(all(windows, target_arch = "x86_64")) {
        "windows-x86_64"
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "linux-x86_64"
    } else {
        "sin-soporte"
    }
}

/// Interpreta `latest.json` para la plataforma `platform_key`. Lee SOLO `version`, `page` y la
/// entrada de `platforms`; todo lo demas (`notes`, `pub_date`, `draft`, campos nuevos) se ignora.
///
/// Un manifiesto sin `version` util se descarta. Un paquete NO usable (sin entrada para esta
/// plataforma, `url` que no es `https`, firma vacia o que no es base64, formato desconocido)
/// no tumba el aviso: la version se anuncia, pero sin oferta de instalar.
pub fn parse_manifest(json: &str, platform_key: &str) -> Result<Manifest, FeedError> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| FeedError::Malformed(e.to_string()))?;
    let Some(object) = value.as_object() else {
        return Err(FeedError::Malformed("el manifiesto no es un objeto JSON".to_string()));
    };
    fn text(v: Option<&serde_json::Value>) -> Option<&str> {
        v.and_then(serde_json::Value::as_str)
    }
    let raw_version = text(object.get("version")).ok_or(FeedError::MissingField("version"))?;
    let version = Version::parse(raw_version)
        .ok_or_else(|| FeedError::InvalidVersion(raw_version.to_string()))?;
    if version.pre {
        return Err(FeedError::Prerelease);
    }
    let page = text(object.get("page")).map(str::to_string);
    let platform = match object.get("platforms").and_then(|p| p.get(platform_key)) {
        Some(entry) => parse_platform(entry)?,
        None => None,
    };
    Ok(Manifest { version, page, platform })
}

/// La entrada de una plataforma: `Err` si `url` o `signature` no son texto; `Ok(None)` si son
/// texto pero no sirven para instalar.
fn parse_platform(entry: &serde_json::Value) -> Result<Option<PlatformEntry>, FeedError> {
    use base64::Engine as _;
    let field = |name: &'static str| {
        entry.get(name).and_then(serde_json::Value::as_str).ok_or(FeedError::MissingField(name))
    };
    let url = field("url")?;
    let signature = field("signature")?;
    let format = match entry.get("format").and_then(serde_json::Value::as_str) {
        Some("nsis") => PackageFormat::Nsis,
        Some("appimage") => PackageFormat::AppImage,
        _ => return Ok(None),
    };
    let signature_ok = !signature.trim().is_empty()
        && base64::engine::general_purpose::STANDARD.decode(signature.trim()).is_ok();
    if !url.starts_with("https://") || !signature_ok {
        return Ok(None);
    }
    Ok(Some(PlatformEntry {
        url: url.to_string(),
        signature: signature.trim().to_string(),
        format,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRMA: &str = "dGVzdA=="; // base64("test")
    const URL_WIN: &str = "https://github.com/o/r/releases/download/v0.2.0/setup.exe";
    const URL_LIN: &str = "https://github.com/o/r/releases/download/v0.2.0/app.AppImage";

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    fn minimo(version: &str) -> String {
        format!(
            r#"{{"version":"{version}","platforms":{{"windows-x86_64":{{"url":"{URL_WIN}","signature":"{FIRMA}","format":"nsis"}}}}}}"#
        )
    }

    fn entrada_win() -> PlatformEntry {
        PlatformEntry {
            url: URL_WIN.to_string(),
            signature: FIRMA.to_string(),
            format: PackageFormat::Nsis,
        }
    }

    #[test]
    fn un_manifiesto_minimo_da_la_version_y_el_paquete_de_la_plataforma() {
        assert_eq!(
            parse_manifest(&minimo("0.2.0"), "windows-x86_64"),
            Ok(Manifest { version: v("0.2.0"), page: None, platform: Some(entrada_win()) })
        );
    }

    #[test]
    fn page_y_los_campos_desconocidos_se_ignoran_y_cada_plataforma_da_la_suya() {
        let json = format!(
            r#"{{
              "version": "0.2.0", "notes": "Origami Patterns v0.2.0", "pub_date": "2026-12-01T10:00:00Z",
              "page": "https://github.com/o/r/releases/tag/v0.2.0", "campo_nuevo": {{"a": [1, 2]}},
              "draft": true, "prerelease": true,
              "platforms": {{
                "windows-x86_64": {{"url": "{URL_WIN}", "signature": "{FIRMA}", "format": "nsis", "extra": 1}},
                "linux-x86_64": {{"url": "{URL_LIN}", "signature": "{FIRMA}", "format": "appimage"}},
                "darwin-aarch64": 7
              }}
            }}"#
        );
        let page = Some("https://github.com/o/r/releases/tag/v0.2.0".to_string());
        assert_eq!(
            parse_manifest(&json, "windows-x86_64"),
            Ok(Manifest { version: v("0.2.0"), page: page.clone(), platform: Some(entrada_win()) })
        );
        assert_eq!(
            parse_manifest(&json, "linux-x86_64"),
            Ok(Manifest {
                version: v("0.2.0"),
                page,
                platform: Some(PlatformEntry {
                    url: URL_LIN.to_string(),
                    signature: FIRMA.to_string(),
                    format: PackageFormat::AppImage,
                }),
            })
        );
    }

    #[test]
    fn una_version_con_v_se_acepta() {
        let m = parse_manifest(&minimo("v0.2.0"), "windows-x86_64").unwrap();
        assert_eq!(m.version, v("0.2.0"));
    }

    #[test]
    fn sin_entrada_para_la_plataforma_no_es_un_error_solo_no_hay_paquete() {
        let json = minimo("0.2.0");
        assert_eq!(
            parse_manifest(&json, "linux-x86_64"),
            Ok(Manifest { version: v("0.2.0"), page: None, platform: None })
        );
        let sin_plataformas = r#"{"version":"0.2.0"}"#;
        assert_eq!(
            parse_manifest(sin_plataformas, "windows-x86_64"),
            Ok(Manifest { version: v("0.2.0"), page: None, platform: None })
        );
    }

    #[test]
    fn una_version_ausente_no_textual_o_que_no_es_x_y_z_se_descarta() {
        assert_eq!(parse_manifest("{}", "windows-x86_64"), Err(FeedError::MissingField("version")));
        for malo in [r#"{"version":7}"#, r#"{"version":null}"#, r#"{"version":["0.2.0"]}"#] {
            assert_eq!(
                parse_manifest(malo, "windows-x86_64"),
                Err(FeedError::MissingField("version")),
                "{malo}"
            );
        }
        for texto in ["latest", "1.2", "1.2.3.4", "", "v", "1.2.3+build"] {
            let json = format!(r#"{{"version":"{texto}"}}"#);
            assert_eq!(
                parse_manifest(&json, "windows-x86_64"),
                Err(FeedError::InvalidVersion(texto.to_string())),
                "{texto:?}"
            );
        }
    }

    #[test]
    fn un_prelanzamiento_no_se_ofrece() {
        for version in ["0.3.0-rc.1", "v0.3.0-beta", "1.0.0-alpha.2"] {
            assert_eq!(
                parse_manifest(&minimo(version), "windows-x86_64"),
                Err(FeedError::Prerelease),
                "{version}"
            );
        }
    }

    #[test]
    fn un_paquete_que_no_es_usable_deja_el_aviso_sin_oferta_de_instalar() {
        let con = |url: &str, firma: &str, formato: &str| {
            format!(
                r#"{{"version":"0.2.0","platforms":{{"windows-x86_64":{{"url":"{url}","signature":"{firma}","format":"{formato}"}}}}}}"#
            )
        };
        for (url, firma, formato) in [
            ("http://github.com/o/r/setup.exe", FIRMA, "nsis"),
            ("ftp://github.com/o/r/setup.exe", FIRMA, "nsis"),
            ("", FIRMA, "nsis"),
            (URL_WIN, "", "nsis"),
            (URL_WIN, "   ", "nsis"),
            (URL_WIN, "esto no es base64!!", "nsis"),
            (URL_WIN, FIRMA, "exe"),
            (URL_WIN, FIRMA, "deb"),
            (URL_WIN, FIRMA, ""),
            (URL_WIN, FIRMA, "NSIS"),
        ] {
            assert_eq!(
                parse_manifest(&con(url, firma, formato), "windows-x86_64"),
                Ok(Manifest { version: v("0.2.0"), page: None, platform: None }),
                "{url:?} {firma:?} {formato:?}"
            );
        }
    }

    #[test]
    fn url_o_firma_no_textuales_descartan_el_manifiesto() {
        for entrada in [
            format!(r#"{{"url":7,"signature":"{FIRMA}","format":"nsis"}}"#),
            format!(r#"{{"signature":"{FIRMA}","format":"nsis"}}"#),
            format!(r#"{{"url":"{URL_WIN}","signature":null,"format":"nsis"}}"#),
            format!(r#"{{"url":"{URL_WIN}","format":"nsis"}}"#),
        ] {
            let json =
                format!(r#"{{"version":"0.2.0","platforms":{{"windows-x86_64":{entrada}}}}}"#);
            assert!(
                matches!(
                    parse_manifest(&json, "windows-x86_64"),
                    Err(FeedError::MissingField("url" | "signature"))
                ),
                "{entrada}"
            );
        }
    }

    #[test]
    fn la_respuesta_de_error_de_pages_no_es_un_manifiesto() {
        assert_eq!(
            parse_manifest(r#"{"message":"Not Found"}"#, "windows-x86_64"),
            Err(FeedError::MissingField("version"))
        );
    }

    #[test]
    fn un_json_malformado_se_descarta_sin_panico() {
        for malo in ["", "{", "<html>502 Bad Gateway</html>", "null", "[]", "42", "\"0.2.0\""] {
            assert!(
                matches!(parse_manifest(malo, "windows-x86_64"), Err(FeedError::Malformed(_))),
                "`{malo}`"
            );
        }
    }

    #[test]
    fn un_page_que_no_es_texto_se_trata_como_ausente() {
        let json = r#"{"version":"0.2.0","page":7}"#;
        assert_eq!(parse_manifest(json, "windows-x86_64").unwrap().page, None);
    }

    #[test]
    fn la_clave_de_plataforma_sale_del_sistema_en_ejecucion() {
        let esperada = if cfg!(all(windows, target_arch = "x86_64")) {
            "windows-x86_64"
        } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            "linux-x86_64"
        } else {
            "sin-soporte"
        };
        assert_eq!(platform_key(), esperada);
    }
}
