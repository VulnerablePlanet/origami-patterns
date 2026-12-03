//! Cuando preguntar y cuando avisar (change `instalador-escritorio`, lote 7). Logica PURA.

use super::feed::{FeedError, ReleaseInfo};
use super::version::{is_newer, Version};

/// Variable de entorno para apagar la consulta sin tocar la configuracion.
pub const OPT_OUT_ENV: &str = "ORIGAMI_NO_UPDATE_CHECK";

/// Lo que se le dice al usuario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyNotice {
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
pub fn decide_legacy(
    local: Version,
    fetched: Result<ReleaseInfo, FeedError>,
    dismissed: Option<&str>,
) -> LegacyNotice {
    let Ok(release) = fetched else {
        return LegacyNotice::Nothing;
    };
    let Some(remote) = Version::parse(&release.tag) else {
        return LegacyNotice::Nothing;
    };
    if !is_newer(remote, local) || dismissed == Some(release.tag.as_str()) {
        return LegacyNotice::Nothing;
    }
    LegacyNotice::NewVersion(release)
}

use super::endpoints::is_allowed_notice_url;
use super::feed::{Manifest, PackageFormat};
use super::install_kind::InstallKind;

/// Lo que se le ofrece al usuario de una version nueva.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// La etiqueta (`v0.2.0`), la misma que se guarda como «no avisar de esta».
    pub tag: String,
    /// El enlace de «Ver la versión»: ya validado con `is_allowed_notice_url`, o `None`.
    pub page: Option<String>,
    /// ¿Se muestra «Actualizar ahora»? Solo en una instalacion que lo admite y con un paquete
    /// de formato coherente.
    pub install: bool,
}

/// Lo que se le dice al usuario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    Nothing,
    NewVersion(Offer),
}

/// Decide el aviso a partir del manifiesto. Un manifiesto invalido es SIEMPRE `Nothing`; una
/// version igual, menor o descartada no avisa, una mayor que la descartada si.
pub fn decide(
    local: Version,
    manifest: Result<Manifest, FeedError>,
    dismissed: Option<&str>,
    kind: InstallKind,
) -> Notice {
    let Ok(manifest) = manifest else {
        return Notice::Nothing;
    };
    let remote = manifest.version;
    let tag = format!("v{}.{}.{}", remote.major, remote.minor, remote.patch);
    if !is_newer(remote, local) || dismissed == Some(tag.as_str()) {
        return Notice::Nothing;
    }
    let number = &tag[1..];
    let page = manifest.page.filter(|url| is_allowed_notice_url(url, number));
    // «Actualizar ahora» solo con un paquete de ESTA plataforma cuyo formato encaja con como
    // esta instalada la app: un instalador NSIS no sirve a un AppImage ni al reves.
    let install = matches!(
        (kind, manifest.platform.map(|p| p.format)),
        (InstallKind::Nsis, Some(PackageFormat::Nsis))
            | (InstallKind::AppImage, Some(PackageFormat::AppImage))
    );
    Notice::NewVersion(Offer { tag, page, install })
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
            decide_legacy(local(), Ok(release("v0.2.0")), None),
            LegacyNotice::NewVersion(release("v0.2.0"))
        );
    }

    #[test]
    fn la_misma_version_o_una_anterior_no_avisa() {
        assert_eq!(decide_legacy(local(), Ok(release("v0.1.0")), None), LegacyNotice::Nothing);
        assert_eq!(decide_legacy(local(), Ok(release("v0.0.9")), None), LegacyNotice::Nothing);
    }

    #[test]
    fn una_etiqueta_que_no_es_version_no_avisa() {
        assert_eq!(decide_legacy(local(), Ok(release("latest")), None), LegacyNotice::Nothing);
    }

    #[test]
    fn la_version_descartada_no_vuelve_a_avisar() {
        assert_eq!(
            decide_legacy(local(), Ok(release("v0.2.0")), Some("v0.2.0")),
            LegacyNotice::Nothing
        );
    }

    #[test]
    fn una_version_aun_mas_nueva_que_la_descartada_si_avisa() {
        assert_eq!(
            decide_legacy(local(), Ok(release("v0.3.0")), Some("v0.2.0")),
            LegacyNotice::NewVersion(release("v0.3.0"))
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
            assert_eq!(decide_legacy(local(), Err(err), None), LegacyNotice::Nothing);
        }
    }

    mod manifiesto {
        use super::super::*;
        use crate::update_check::feed::{Manifest, PackageFormat, PlatformEntry};
        use crate::update_check::install_kind::InstallKind;

        fn v(s: &str) -> Version {
            Version::parse(s).unwrap()
        }

        const PAGE_0_2_0: &str = "https://github.com/o/r/releases/tag/v0.2.0";

        fn manifiesto(
            version: &str,
            formato: Option<PackageFormat>,
            page: Option<&str>,
        ) -> Manifest {
            Manifest {
                version: v(version),
                page: page.map(str::to_string),
                platform: formato.map(|format| PlatformEntry {
                    url: "https://github.com/o/r/releases/download/x".to_string(),
                    signature: "dGVzdA==".to_string(),
                    format,
                }),
            }
        }

        fn aviso(tipo: InstallKind, formato: Option<PackageFormat>, page: Option<&str>) -> Notice {
            decide(v("0.1.0"), Ok(manifiesto("0.2.0", formato, page)), None, tipo)
        }

        fn oferta(install: bool, page: Option<&str>) -> Notice {
            Notice::NewVersion(Offer {
                tag: "v0.2.0".to_string(),
                page: page.map(str::to_string),
                install,
            })
        }

        #[test]
        fn una_version_mayor_avisa_con_su_etiqueta() {
            assert_eq!(
                aviso(InstallKind::Unmanaged, None, Some(PAGE_0_2_0)),
                oferta(false, Some(PAGE_0_2_0))
            );
        }

        #[test]
        fn igual_o_menor_no_avisa() {
            for remota in ["0.1.0", "0.0.9", "0.1.0"] {
                let m = manifiesto(remota, Some(PackageFormat::Nsis), None);
                assert_eq!(
                    decide(v("0.1.0"), Ok(m), None, InstallKind::Nsis),
                    Notice::Nothing,
                    "{remota}"
                );
            }
            let m = manifiesto("0.1.9", Some(PackageFormat::Nsis), None);
            assert_eq!(decide(v("0.2.0"), Ok(m), None, InstallKind::Nsis), Notice::Nothing);
            // Y la mayor, con los mismos datos, si avisa: la prueba no es trivial.
            let m = manifiesto("0.2.1", Some(PackageFormat::Nsis), None);
            assert!(matches!(
                decide(v("0.2.0"), Ok(m), None, InstallKind::Nsis),
                Notice::NewVersion(_)
            ));
        }

        #[test]
        fn nsis_y_appimage_con_formato_coherente_ofrecen_instalar() {
            assert_eq!(
                aviso(InstallKind::Nsis, Some(PackageFormat::Nsis), None),
                oferta(true, None)
            );
            assert_eq!(
                aviso(InstallKind::AppImage, Some(PackageFormat::AppImage), None),
                oferta(true, None)
            );
        }

        #[test]
        fn deb_y_sin_gestion_solo_avisan() {
            for tipo in [InstallKind::Deb, InstallKind::Unmanaged] {
                for formato in [PackageFormat::Nsis, PackageFormat::AppImage] {
                    assert_eq!(aviso(tipo, Some(formato), None), oferta(false, None), "{tipo:?}");
                }
            }
        }

        #[test]
        fn un_formato_incoherente_con_la_instalacion_solo_avisa() {
            assert_eq!(
                aviso(InstallKind::Nsis, Some(PackageFormat::AppImage), None),
                oferta(false, None)
            );
            assert_eq!(
                aviso(InstallKind::AppImage, Some(PackageFormat::Nsis), None),
                oferta(false, None)
            );
        }

        #[test]
        fn sin_paquete_para_la_plataforma_solo_avisa() {
            assert_eq!(aviso(InstallKind::Nsis, None, None), oferta(false, None));
            assert_eq!(aviso(InstallKind::AppImage, None, None), oferta(false, None));
        }

        #[test]
        fn la_version_descartada_no_vuelve_a_avisar_pero_una_mas_nueva_si() {
            let m = || Ok(manifiesto("0.2.0", None, None));
            assert_eq!(decide(v("0.1.0"), m(), Some("v0.2.0"), InstallKind::Nsis), Notice::Nothing);
            assert_eq!(
                decide(v("0.1.0"), m(), Some("v0.1.5"), InstallKind::Nsis),
                oferta(false, None)
            );
            let mas_nueva = Ok(manifiesto("0.3.0", None, None));
            assert!(matches!(
                decide(v("0.1.0"), mas_nueva, Some("v0.2.0"), InstallKind::Nsis),
                Notice::NewVersion(Offer { ref tag, .. }) if tag == "v0.3.0"
            ));
        }

        #[test]
        fn un_enlace_que_no_pasa_la_regla_deja_el_aviso_sin_ver_la_version() {
            for page in [
                "https://github.com/o/r/releases/tag/v0.1.0",
                "https://github.com.evil.example/o/r/releases/tag/v0.2.0",
                "https://vulnerableplanet.github.io/updates/origami-patterns/latest.json",
                "http://github.com/o/r/releases/tag/v0.2.0",
                "javascript:alert(1)",
                "",
            ] {
                assert_eq!(
                    aviso(InstallKind::Unmanaged, None, Some(page)),
                    oferta(false, None),
                    "{page:?}"
                );
            }
        }

        #[test]
        fn cualquier_manifiesto_invalido_es_silencio() {
            for err in [
                FeedError::Malformed("x".into()),
                FeedError::MissingField("version"),
                FeedError::InvalidVersion("latest".into()),
                FeedError::Prerelease,
            ] {
                assert_eq!(decide(v("0.1.0"), Err(err), None, InstallKind::Nsis), Notice::Nothing);
            }
        }
    }
}
