//! Cuando preguntar y cuando avisar (change `instalador-escritorio`, lote 7). Logica PURA.

use super::feed::{FeedError, ReleaseInfo};
use super::version::{is_newer, Version};

/// Variable de entorno para apagar la consulta sin tocar la configuracion.
pub const OPT_OUT_ENV: &str = "ORIGAMI_NO_UPDATE_CHECK";

/// Lo que se le dice al usuario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    Nothing,
    NewVersion(ReleaseInfo),
}

/// ¿Hay que hacer la consulta? Solo con el ajuste del usuario activo Y sin opt-out por entorno.
/// Cualquier valor de `ORIGAMI_NO_UPDATE_CHECK` apaga la consulta salvo vacio, `0` o `false`.
pub fn should_check(enabled: bool, env_opt_out: Option<&str>) -> bool {
    let opted_out = env_opt_out.is_some_and(|v| {
        let v = v.trim();
        !(v.is_empty() || v == "0" || v.eq_ignore_ascii_case("false"))
    });
    enabled && !opted_out
}

/// Decide el aviso. Un error de la consulta o de su lectura es SIEMPRE `Nothing` (el usuario no
/// debe enterarse de un fallo de red); la version descartada no vuelve a avisar, una mas nueva si.
pub fn decide(
    local: Version,
    fetched: Result<ReleaseInfo, FeedError>,
    dismissed: Option<&str>,
) -> Notice {
    let Ok(release) = fetched else {
        return Notice::Nothing;
    };
    let Some(remote) = Version::parse(&release.tag) else {
        return Notice::Nothing;
    };
    if !is_newer(remote, local) || dismissed == Some(release.tag.as_str()) {
        return Notice::Nothing;
    }
    Notice::NewVersion(release)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update_check::feed::{FeedError, ReleaseInfo};
    use crate::update_check::version::Version;

    fn local() -> Version {
        Version::parse("0.1.0").unwrap()
    }

    fn release(tag: &str) -> ReleaseInfo {
        ReleaseInfo { tag: tag.to_string(), url: format!("https://example.test/releases/{tag}") }
    }

    #[test]
    fn con_el_ajuste_activo_y_sin_variable_se_consulta() {
        assert!(should_check(true, None));
    }

    #[test]
    fn con_el_ajuste_apagado_no_se_consulta_nunca() {
        assert!(!should_check(false, None));
        assert!(!should_check(false, Some("")));
    }

    #[test]
    fn la_variable_de_entorno_apaga_la_consulta() {
        for on in ["1", "true", "yes", "cualquier cosa"] {
            assert!(!should_check(true, Some(on)), "ORIGAMI_NO_UPDATE_CHECK={on}");
        }
    }

    #[test]
    fn una_variable_vacia_o_en_cero_no_cuenta_como_opt_out() {
        for off in ["", "  ", "0", "false", "FALSE"] {
            assert!(should_check(true, Some(off)), "ORIGAMI_NO_UPDATE_CHECK={off:?}");
        }
    }

    #[test]
    fn una_version_nueva_se_avisa_con_su_release() {
        assert_eq!(
            decide(local(), Ok(release("v0.2.0")), None),
            Notice::NewVersion(release("v0.2.0"))
        );
    }

    #[test]
    fn la_misma_version_o_una_anterior_no_avisa() {
        assert_eq!(decide(local(), Ok(release("v0.1.0")), None), Notice::Nothing);
        assert_eq!(decide(local(), Ok(release("v0.0.9")), None), Notice::Nothing);
    }

    #[test]
    fn una_etiqueta_que_no_es_version_no_avisa() {
        assert_eq!(decide(local(), Ok(release("latest")), None), Notice::Nothing);
    }

    #[test]
    fn la_version_descartada_no_vuelve_a_avisar() {
        assert_eq!(decide(local(), Ok(release("v0.2.0")), Some("v0.2.0")), Notice::Nothing);
    }

    #[test]
    fn una_version_aun_mas_nueva_que_la_descartada_si_avisa() {
        assert_eq!(
            decide(local(), Ok(release("v0.3.0")), Some("v0.2.0")),
            Notice::NewVersion(release("v0.3.0"))
        );
    }

    #[test]
    fn cualquier_error_es_silencio() {
        for err in [
            FeedError::Malformed("x".into()),
            FeedError::MissingField("tag_name"),
            FeedError::UnsafeUrl("http://x".into()),
            FeedError::Draft,
            FeedError::Prerelease,
        ] {
            assert_eq!(decide(local(), Err(err), None), Notice::Nothing);
        }
    }
}
