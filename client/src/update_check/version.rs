//! Versiones y etiquetas de release (change `instalador-escritorio`, lote 6).
//!
//! STD PURO, SIN `crate::`: este archivo lo compila tambien `rustc --test` suelto en el job
//! `release:check-tag` del CI (segundos, sin Bevy), asi que no puede depender de nada del crate.
//! El lote 7 lo amplia con `Version`/`is_newer` (el aviso de actualizacion).

/// Una version `X.Y.Z` (con `-prerrelease` opcional, que solo importa para ordenar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// `true` si lleva sufijo `-rc1`, `-beta`...: es ANTERIOR a la misma `X.Y.Z` final.
    pub pre: bool,
}

impl Version {
    /// Acepta `1.2.3` y `v1.2.3` (y `1.2.3-rc1`). Todo lo demas es `None`: `latest`, `1.2`,
    /// `1.2.3.4`, `1.2.3+build`, numeros que no caben en `u64`... Nunca hace panico.
    pub fn parse(s: &str) -> Option<Version> {
        let s = s.strip_prefix('v').unwrap_or(s);
        let (core, pre) = match s.split_once('-') {
            Some((core, pre)) => {
                let ok = !pre.is_empty()
                    && pre.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
                if !ok {
                    return None;
                }
                (core, true)
            }
            None => (s, false),
        };
        if !is_x_y_z(core) {
            return None;
        }
        let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
        Some(Version { major: parts.next()??, minor: parts.next()??, patch: parts.next()??, pre })
    }

    /// `X.Y.Z`, sin `v` ni prerrelease.
    pub fn number(&self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.patch)
    }

    /// Clave de orden: una final (`pre == false`) pesa mas que su prerrelease.
    fn key(&self) -> (u64, u64, u64, bool) {
        (self.major, self.minor, self.patch, !self.pre)
    }
}

/// `true` si `remote` es estrictamente mas nueva que `local`.
pub fn is_newer(remote: Version, local: Version) -> bool {
    remote.key() > local.key()
}

/// Por que una etiqueta no vale para publicar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagError {
    /// No tiene la forma `vX.Y.Z`: no es una etiqueta de release (no dispara el pipeline).
    NotAReleaseTag(String),
    /// Tiene la forma, pero no es `v<version del workspace>`.
    Mismatch { tag: String, expected: String },
}

/// `true` si `s` es `X.Y.Z` con tres numeros decimales sin signo (sin prerrelease ni build).
fn is_x_y_z(s: &str) -> bool {
    let mut parts = s.split('.');
    let ok = (0..3).all(|_| {
        parts.next().is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    });
    ok && parts.next().is_none()
}

/// Acepta SOLO `v<version>`: la etiqueta debe tener la forma `vX.Y.Z` y su numero coincidir con
/// la version del workspace (spec release-pipeline, «etiqueta igual a version»).
pub fn tag_matches(tag: &str, version: &str) -> Result<(), TagError> {
    let Some(number) = tag.strip_prefix('v').filter(|n| is_x_y_z(n)) else {
        return Err(TagError::NotAReleaseTag(tag.to_string()));
    };
    if number == version {
        Ok(())
    } else {
        Err(TagError::Mismatch { tag: tag.to_string(), expected: format!("v{version}") })
    }
}

/// `version = "..."` de la seccion `[workspace.package]` de un `Cargo.toml` raiz. Se corta en la
/// siguiente seccion para no confundirla con la de `[workspace.dependencies]` o `[package]`.
pub fn workspace_version(cargo_toml: &str) -> Option<&str> {
    let mut inside = false;
    for line in cargo_toml.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[workspace.package]";
            continue;
        }
        if !inside {
            continue;
        }
        if let Some(rest) = line.strip_prefix("version") {
            let value = rest.trim_start().strip_prefix('=')?.trim();
            return value.strip_prefix('"')?.split('"').next();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap_or_else(|| panic!("`{s}` deberia ser una version"))
    }

    #[test]
    fn una_version_remota_mayor_es_mas_nueva_con_o_sin_prefijo_v() {
        assert!(is_newer(v("v0.2.0"), v("0.1.0")));
        assert!(is_newer(v("0.1.1"), v("0.1.0")));
        assert!(is_newer(v("1.0.0"), v("0.99.99")));
        // Se compara por numero, no por texto: 0.10.0 es mayor que 0.9.0.
        assert!(is_newer(v("0.10.0"), v("0.9.0")));
    }

    #[test]
    fn una_version_igual_o_anterior_no_es_mas_nueva() {
        assert!(!is_newer(v("0.1.0"), v("0.1.0")));
        assert!(!is_newer(v("v0.1.0"), v("0.1.0")));
        assert!(!is_newer(v("0.0.9"), v("0.1.0")));
    }

    #[test]
    fn un_prelanzamiento_es_anterior_a_su_version_final() {
        assert!(!is_newer(v("0.2.0-rc1"), v("0.2.0")));
        assert!(is_newer(v("0.2.0"), v("0.2.0-rc1")));
        assert!(is_newer(v("0.2.0-rc1"), v("0.1.9")));
        assert!(!is_newer(v("0.2.0-rc1"), v("0.2.0-rc1")));
    }

    #[test]
    fn una_version_invalida_no_se_interpreta_y_no_hace_panico() {
        for bad in
            ["latest", "", "v", "1", "1.2", "1.2.3.4", "1.2.x", "-1.2.3", "1.2.3-", "1.2.3+b"]
        {
            assert_eq!(Version::parse(bad), None, "`{bad}` no es una version");
        }
        // Un numero desmesurado no desborda: se rechaza.
        assert_eq!(Version::parse("99999999999999999999999.0.0"), None);
    }

    #[test]
    fn el_prefijo_v_es_opcional_y_en_minuscula() {
        assert_eq!(v("v1.2.3"), v("1.2.3"));
        assert_eq!(Version::parse("V1.2.3"), None);
    }

    #[test]
    fn la_etiqueta_igual_a_la_version_es_valida() {
        assert_eq!(tag_matches("v0.2.0", "0.2.0"), Ok(()));
    }

    #[test]
    fn una_etiqueta_distinta_de_la_version_se_rechaza() {
        assert_eq!(
            tag_matches("v0.2.1", "0.2.0"),
            Err(TagError::Mismatch { tag: "v0.2.1".into(), expected: "v0.2.0".into() })
        );
    }

    #[test]
    fn una_etiqueta_ajena_al_formato_no_es_de_release() {
        assert_eq!(tag_matches("foo", "0.2.0"), Err(TagError::NotAReleaseTag("foo".into())));
    }

    #[test]
    fn el_formato_exige_v_y_tres_numeros() {
        for bad in ["0.2.0", "v0.2", "v0.2.0.1", "v0.2.x", "v0.2.0-rc1", "V0.2.0", "", "v"] {
            assert!(
                matches!(tag_matches(bad, "0.2.0"), Err(TagError::NotAReleaseTag(_))),
                "`{bad}` no deberia ser una etiqueta de release"
            );
        }
    }

    #[test]
    fn workspace_version_lee_la_seccion_workspace_package() {
        let toml = "[workspace]\nmembers = [\"a\"]\n\n[workspace.package]\nversion = \"1.2.3\"\nlicense = \"MIT\"\n";
        assert_eq!(workspace_version(toml), Some("1.2.3"));
    }

    #[test]
    fn workspace_version_ignora_version_de_otras_secciones() {
        let toml = "[workspace.dependencies]\nfoo = { version = \"9.9.9\" }\nversion = \"8.8.8\"\n\n[workspace.package]\nlicense = \"MIT\"\n\n[package]\nversion = \"7.7.7\"\n";
        assert_eq!(workspace_version(toml), None);
    }

    #[test]
    fn workspace_version_del_repo_es_un_semver() {
        let v = workspace_version(include_str!("../../../Cargo.toml"))
            .expect("el Cargo.toml raiz declara [workspace.package] version");
        assert!(tag_matches(&format!("v{v}"), v).is_ok(), "`{v}` no es X.Y.Z");
    }

    /// Dentro de `release:check-tag` hay `CI_COMMIT_TAG`: la etiqueta DEBE ser `v<version>` del
    /// workspace (spec release-pipeline, «no coincide»: falla antes de empaquetar). Fuera de una
    /// etiqueta (local, MR, rama) no hay variable y la prueba no comprueba nada.
    #[test]
    fn la_etiqueta_de_ci_coincide() {
        let Ok(tag) = std::env::var("CI_COMMIT_TAG") else {
            return;
        };
        if tag.is_empty() {
            return;
        }
        let version = workspace_version(include_str!("../../../Cargo.toml"))
            .expect("el Cargo.toml raiz declara [workspace.package] version");
        if let Err(e) = tag_matches(&tag, version) {
            panic!(
                "la etiqueta `{tag}` no coincide con la version del workspace `{version}`: {e:?}"
            );
        }
    }
}
