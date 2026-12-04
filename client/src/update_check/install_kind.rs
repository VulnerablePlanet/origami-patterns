//! Como esta instalada la app (change `actualizacion-automatica`). Solo escritorio.
//!
//! El TIPO (`InstallKind`) lo recibe `decide` para saber si ofrece «Actualizar ahora». La deteccion
//! (lote 3) es PURA sobre hechos del sistema inyectados; su cableado en el driver llega con el
//! manejador del boton (lote 4): mientras no lo haya, produccion usa `Unmanaged` y el boton nunca
//! se muestra.

use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::linux_integration::appimage_from_env;

/// El tipo de instalacion, del que depende lo que se ofrece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    /// Windows instalado con el instalador NSIS: se puede actualizar desde la app.
    Nsis,
    /// AppImage en un archivo escribible: se puede actualizar desde la app.
    AppImage,
    /// Instalado con el `.deb`: solo aviso (lo gestiona el gestor de paquetes).
    Deb,
    /// Ejecucion de desarrollo o instalacion que no se puede tocar: solo aviso.
    Unmanaged,
}

// ---------------------------------------------------------------------------------------------
// Deteccion (change `actualizacion-automatica`, lote 3). La LOGICA es pura: recibe los hechos del
// sistema ya leidos (`InstallFacts`) y decide. Leer el sistema es el adaptador fino
// `InstallFacts::from_system` (abajo): asi las reglas se prueban en cualquier plataforma.
// ---------------------------------------------------------------------------------------------

/// Sistema operativo, inyectado (no `cfg!`) para probar las reglas de Linux desde Windows y al reves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    Linux,
    Other,
}

/// Lo que el adaptador sabe del archivo al que apunta `APPIMAGE`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppImageFile {
    /// Es un archivo regular (no un directorio, no un enlace roto, no un dispositivo).
    pub is_file: bool,
    /// El archivo no tiene NINGUN bit de escritura (la spec: «archivo de solo lectura»).
    pub read_only: bool,
    /// Se puede crear un archivo en su carpeta: sin eso el `rename` atomico no es posible.
    pub dir_writable: bool,
}

/// Los hechos del sistema de los que depende el tipo de instalacion. El adaptador los entrega ya
/// CANONICALIZADOS (enlaces simbolicos resueltos): aqui las rutas se comparan por componentes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallFacts {
    pub os: Os,
    /// El ejecutable en marcha (`current_exe`), si se pudo averiguar.
    pub current_exe: Option<PathBuf>,
    /// Existe `uninstall.exe` en la carpeta del ejecutable (lo escribe el instalador NSIS).
    pub uninstaller_beside_exe: bool,
    /// `$APPIMAGE`, ya sin vacios (`linux_integration::appimage_from_env`).
    pub appimage: Option<PathBuf>,
    /// `$APPDIR`: donde el runtime de AppImage monta el contenido del paquete.
    pub appdir: Option<PathBuf>,
    /// Lo que se sabe del archivo de `appimage` (`None` = no existe).
    pub appimage_file: Option<AppImageFile>,
}

/// El resultado de clasificar: el tipo y, SOLO si es `AppImage`, el archivo a sustituir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    pub kind: InstallKind,
    pub appimage: Option<PathBuf>,
}

/// El tipo de instalacion segun los hechos. Nunca hace panico.
pub fn install_kind(facts: &InstallFacts) -> InstallKind {
    classify(facts).kind
}

/// El archivo `.AppImage` que se sustituiria al actualizar: `Some` solo si `install_kind` es
/// `AppImage`. El tipo se queda sin datos (`Copy`, lo usan `decide` y el driver) y la ruta se
/// pide aparte: es lo mas simple que sirve al lote 4.
pub fn appimage_target(facts: &InstallFacts) -> Option<PathBuf> {
    classify(facts).appimage
}

fn classify(facts: &InstallFacts) -> Detected {
    let unmanaged = Detected { kind: InstallKind::Unmanaged, appimage: None };
    let Some(exe) = facts.current_exe.as_deref() else { return unmanaged };
    // Un `..` permitiria colar una ruta «dentro» de otra al compararla por componentes.
    if has_parent_dir(exe) || !exe.has_root() {
        return unmanaged;
    }
    // Ejecucion de desarrollo (`cargo run`/`cargo test`): nunca se toca.
    if in_cargo_target(exe) {
        return unmanaged;
    }
    match facts.os {
        Os::Windows if facts.uninstaller_beside_exe => {
            Detected { kind: InstallKind::Nsis, appimage: None }
        }
        Os::Linux => {
            if let Some(appimage) = owned_appimage(facts, exe) {
                let writable = facts
                    .appimage_file
                    .as_ref()
                    .is_some_and(|f| f.is_file && !f.read_only && f.dir_writable);
                return if writable {
                    Detected { kind: InstallKind::AppImage, appimage: Some(appimage.to_path_buf()) }
                } else {
                    // Es nuestro pero no se puede sustituir: aviso con enlace, sin boton.
                    unmanaged
                };
            }
            if exe.starts_with("/usr") {
                return Detected { kind: InstallKind::Deb, appimage: None };
            }
            unmanaged
        }
        _ => unmanaged,
    }
}

/// `APPIMAGE` si es DE ESTA aplicacion. Un programa lanzado desde otro AppImage HEREDA `APPIMAGE`
/// y sustituir ese archivo seria pisar OTRO programa; lo que distingue lo propio es que el
/// ejecutable viva dentro de `APPDIR` (el montaje de SU paquete). Sin `APPDIR`, nunca.
fn owned_appimage<'a>(facts: &'a InstallFacts, exe: &Path) -> Option<&'a Path> {
    let appimage = facts.appimage.as_deref()?;
    let appdir = facts.appdir.as_deref()?;
    if !appimage.has_root()
        || !appdir.has_root()
        || has_parent_dir(appimage)
        || has_parent_dir(appdir)
    {
        return None;
    }
    // `APPDIR=/` contendria cualquier ejecutable: se exige un montaje de verdad (>= 2 niveles).
    let depth = appdir.components().filter(|c| matches!(c, Component::Normal(_))).count();
    if depth < 2 {
        return None;
    }
    // `Path::starts_with` compara COMPONENTES: `/tmp/.mount_ab` no esta dentro de `/tmp/.mount_a`.
    exe.starts_with(appdir).then_some(appimage)
}

fn has_parent_dir(path: &Path) -> bool {
    path.components().any(|c| matches!(c, Component::ParentDir))
}

/// ¿El ejecutable vive en un directorio de salida de cargo (`target/<perfil>/...`)? Una carpeta
/// llamada `target` sin mas no basta (un usuario puede llamarla asi): debe seguirle el perfil, o
/// el triple de compilacion y luego el perfil.
fn in_cargo_target(exe: &Path) -> bool {
    const PROFILES: [&str; 3] = ["debug", "release", "ci"];
    let parts: Vec<_> = exe.components().filter_map(|c| c.as_os_str().to_str()).collect();
    parts.iter().enumerate().any(|(i, p)| {
        *p == "target"
            && (parts.get(i + 1).is_some_and(|n| PROFILES.contains(n))
                || parts.get(i + 2).is_some_and(|n| PROFILES.contains(n)))
    })
}

impl InstallFacts {
    /// Lee el sistema real: SOLO lee (variables de entorno y metadatos), no escribe nada salvo la
    /// sonda de `dir_writable`, que no deja archivos (ver alli).
    pub fn from_system() -> Self {
        Self::from_parts(
            if cfg!(windows) {
                Os::Windows
            } else if cfg!(target_os = "linux") {
                Os::Linux
            } else {
                Os::Other
            },
            std::env::current_exe().ok(),
            std::env::var_os("APPIMAGE"),
            std::env::var_os("APPDIR"),
        )
    }

    /// El adaptador con el entorno inyectado: lee del disco (canonicaliza, mira el archivo y su
    /// carpeta) pero NO del entorno del proceso, para poder probarlo sin tocar variables globales.
    pub fn from_parts(
        os: Os,
        current_exe: Option<PathBuf>,
        appimage_var: Option<OsString>,
        appdir_var: Option<OsString>,
    ) -> Self {
        // Un fallo al canonicalizar deja la ruta tal cual: la logica pura la rechaza si no sirve
        // (relativa) y, si sirve pero no coincide con la canonica de otra, no se gestiona: seguro.
        let canon = |p: PathBuf| fs::canonicalize(&p).unwrap_or(p);
        let current_exe = current_exe.map(canon);
        let appimage = appimage_from_env(appimage_var).map(canon);
        let appdir = appimage_from_env(appdir_var).map(canon);
        let uninstaller_beside_exe = os == Os::Windows
            && current_exe
                .as_deref()
                .and_then(Path::parent)
                .is_some_and(|dir| dir.join(UNINSTALLER).is_file());
        let appimage_file = appimage.as_deref().and_then(appimage_file_facts);
        InstallFacts { os, current_exe, uninstaller_beside_exe, appimage, appdir, appimage_file }
    }
}

/// El desinstalador que escribe el instalador NSIS junto al ejecutable
/// (`WriteUninstaller "$INSTDIR\uninstall.exe"` en `packaging/nsis/installer.nsi`).
const UNINSTALLER: &str = "uninstall.exe";

/// Los hechos de un archivo `APPIMAGE`, o `None` si no se puede ni mirar (no existe).
fn appimage_file_facts(path: &Path) -> Option<AppImageFile> {
    let meta = fs::metadata(path).ok()?;
    let dir_writable =
        path.parent().is_some_and(|dir| dir_writable(dir, &super::stage::part_path(path)));
    Some(AppImageFile {
        is_file: meta.is_file(),
        read_only: meta.permissions().readonly(),
        dir_writable,
    })
}

/// Se puede crear un archivo en `dir`: la unica prueba fiable (ACL, montajes de solo lectura...)
/// es intentarlo. La sonda es `probe` (el `.part` del AppImage, `create_new`: no pisa ni sigue un
/// enlace) y se borra al momento; si el borrado fallara, quedaria un `.part` que la limpieza del
/// arranque recoge. Un `probe` que YA existe (otra instancia preparando) cuenta como escribible y
/// NO se toca. Si la sonda acierta y luego la escritura real falla, es un error normal de
/// `stage_appimage`: el original sigue intacto.
pub fn dir_writable(dir: &Path, probe: &Path) -> bool {
    use std::io::ErrorKind;
    debug_assert_eq!(probe.parent(), Some(dir));
    match fs::OpenOptions::new().write(true).create_new(true).open(probe) {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(probe);
            true
        }
        Err(e) => e.kind() == ErrorKind::AlreadyExists,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linux(exe: &str) -> InstallFacts {
        InstallFacts {
            os: Os::Linux,
            current_exe: Some(PathBuf::from(exe)),
            uninstaller_beside_exe: false,
            appimage: None,
            appdir: None,
            appimage_file: None,
        }
    }

    const MONTAJE: &str = "/tmp/.mount_origamAbC123";
    const MI_EXE: &str = "/tmp/.mount_origamAbC123/usr/bin/origami-patterns";
    const MI_APPIMAGE: &str = "/home/ana/Apps/Origami.AppImage";

    fn escribible() -> Option<AppImageFile> {
        Some(AppImageFile { is_file: true, read_only: false, dir_writable: true })
    }

    /// Un AppImage propio y escribible: la base de las variaciones.
    fn appimage_propio() -> InstallFacts {
        InstallFacts {
            appimage: Some(PathBuf::from(MI_APPIMAGE)),
            appdir: Some(PathBuf::from(MONTAJE)),
            appimage_file: escribible(),
            ..linux(MI_EXE)
        }
    }

    #[test]
    fn windows_con_el_desinstalador_junto_al_ejecutable_es_nsis() {
        let f = InstallFacts {
            os: Os::Windows,
            current_exe: Some(PathBuf::from(
                r"C:\Users\ana\AppData\Local\Origami Patterns\origami-patterns.exe",
            )),
            uninstaller_beside_exe: true,
            appimage: None,
            appdir: None,
            appimage_file: None,
        };
        assert_eq!(install_kind(&f), InstallKind::Nsis);
        assert_eq!(appimage_target(&f), None);
    }

    #[test]
    fn windows_sin_desinstalador_no_se_gestiona() {
        let f = InstallFacts {
            os: Os::Windows,
            current_exe: Some(PathBuf::from(r"C:\apps\origami-patterns.exe")),
            uninstaller_beside_exe: false,
            appimage: None,
            appdir: None,
            appimage_file: None,
        };
        assert_eq!(install_kind(&f), InstallKind::Unmanaged);
    }

    #[test]
    fn windows_en_el_directorio_de_salida_de_cargo_no_se_gestiona_aunque_haya_desinstalador() {
        let f = InstallFacts {
            os: Os::Windows,
            current_exe: Some(PathBuf::from(
                r"C:\Projects\origami\target\debug\origami-patterns.exe",
            )),
            uninstaller_beside_exe: true,
            appimage: None,
            appdir: None,
            appimage_file: None,
        };
        assert_eq!(install_kind(&f), InstallKind::Unmanaged);
    }

    #[test]
    fn linux_con_appimage_propio_y_escribible_es_appimage_y_dice_cual() {
        let f = appimage_propio();
        assert_eq!(install_kind(&f), InstallKind::AppImage);
        assert_eq!(appimage_target(&f), Some(PathBuf::from(MI_APPIMAGE)));
    }

    #[test]
    fn un_appimage_que_no_se_puede_sustituir_degrada_a_aviso() {
        let casos = [
            (
                "carpeta no escribible",
                AppImageFile { is_file: true, read_only: false, dir_writable: false },
            ),
            (
                "archivo de solo lectura",
                AppImageFile { is_file: true, read_only: true, dir_writable: true },
            ),
            (
                "no es un archivo regular",
                AppImageFile { is_file: false, read_only: false, dir_writable: true },
            ),
        ];
        for (nombre, file) in casos {
            let f = InstallFacts { appimage_file: Some(file), ..appimage_propio() };
            assert_eq!(install_kind(&f), InstallKind::Unmanaged, "{nombre}");
            assert_eq!(appimage_target(&f), None, "{nombre}");
        }
        // `APPIMAGE` apunta a algo que no existe.
        let f = InstallFacts { appimage_file: None, ..appimage_propio() };
        assert_eq!(install_kind(&f), InstallKind::Unmanaged);
    }

    #[test]
    fn sin_appimage_o_con_la_variable_vacia_no_es_appimage() {
        // `appimage_from_env` ya convierte el vacio en `None`: llega asi.
        let f = InstallFacts { appimage: None, ..appimage_propio() };
        assert_eq!(install_kind(&f), InstallKind::Unmanaged);
    }

    #[test]
    fn el_ejecutable_bajo_usr_es_deb() {
        assert_eq!(install_kind(&linux("/usr/bin/origami-patterns")), InstallKind::Deb);
        assert_eq!(install_kind(&linux("/usr/local/bin/origami-patterns")), InstallKind::Deb);
        // Por componentes, no por texto: `/usr2` no es `/usr`.
        assert_eq!(install_kind(&linux("/usr2/bin/origami-patterns")), InstallKind::Unmanaged);
        assert_eq!(
            install_kind(&linux("/home/ana/usr/bin/origami-patterns")),
            InstallKind::Unmanaged
        );
    }

    #[test]
    fn la_ejecucion_bajo_target_no_se_gestiona() {
        for exe in [
            "/home/ana/origami/target/debug/origami-patterns",
            "/home/ana/origami/target/release/origami-patterns",
            "/home/ana/origami/target/ci/origami-patterns",
            "/home/ana/origami/target/x86_64-unknown-linux-gnu/release/origami-patterns",
        ] {
            assert_eq!(install_kind(&linux(exe)), InstallKind::Unmanaged, "{exe}");
        }
        // Una carpeta que se llame `target` sin ser de cargo no impide detectar un AppImage.
        let f = InstallFacts {
            current_exe: Some(PathBuf::from("/home/target/montaje/usr/bin/origami-patterns")),
            appdir: Some(PathBuf::from("/home/target/montaje")),
            ..appimage_propio()
        };
        assert_eq!(install_kind(&f), InstallKind::AppImage);
    }

    #[test]
    fn un_appimage_heredado_de_otra_aplicacion_nunca_es_appimage() {
        // Lanzada desde un terminal que es OTRO AppImage: `APPIMAGE` y `APPDIR` son de aquel.
        let ajeno = InstallFacts {
            appimage: Some(PathBuf::from("/home/ana/Apps/Otro.AppImage")),
            appdir: Some(PathBuf::from("/tmp/.mount_otroXyZ987")),
            ..linux("/home/ana/bin/origami-patterns")
        };
        assert_eq!(
            install_kind(&InstallFacts { appimage_file: escribible(), ..ajeno.clone() }),
            InstallKind::Unmanaged
        );
        // Sin `APPDIR` (la app no la define, o la perdio): nunca.
        let sin_appdir = InstallFacts { appdir: None, ..appimage_propio() };
        assert_eq!(install_kind(&sin_appdir), InstallKind::Unmanaged);
        assert_eq!(appimage_target(&sin_appdir), None);
        // Desde un `.deb` (bajo /usr) con la variable heredada: es Deb, no AppImage.
        let deb = InstallFacts {
            current_exe: Some(PathBuf::from("/usr/bin/origami-patterns")),
            ..appimage_propio()
        };
        assert_eq!(install_kind(&deb), InstallKind::Deb);
        assert_eq!(appimage_target(&deb), None);
    }

    #[test]
    fn appdir_se_compara_por_componentes_y_no_por_prefijo_de_texto() {
        // `/tmp/.mount_origamAbC123` es prefijo de texto de `/tmp/.mount_origamAbC1234/...`.
        let f = InstallFacts {
            current_exe: Some(PathBuf::from("/tmp/.mount_origamAbC1234/usr/bin/origami-patterns")),
            ..appimage_propio()
        };
        assert_eq!(install_kind(&f), InstallKind::Unmanaged);
    }

    #[test]
    fn un_appdir_demasiado_amplio_o_relativo_no_vale() {
        for appdir in ["/", "/tmp", "tmp/.mount_x", ""] {
            let f = InstallFacts { appdir: Some(PathBuf::from(appdir)), ..appimage_propio() };
            assert_eq!(install_kind(&f), InstallKind::Unmanaged, "APPDIR={appdir:?}");
        }
        // `APPIMAGE` relativo: no se sabe que archivo es.
        let f =
            InstallFacts { appimage: Some(PathBuf::from("Origami.AppImage")), ..appimage_propio() };
        assert_eq!(install_kind(&f), InstallKind::Unmanaged);
    }

    #[test]
    fn un_punto_punto_no_cuela_una_ruta_dentro_de_appdir() {
        let f = InstallFacts {
            current_exe: Some(PathBuf::from("/tmp/.mount_origamAbC123/../../home/ana/bin/otro")),
            ..appimage_propio()
        };
        assert_eq!(install_kind(&f), InstallKind::Unmanaged);
        let g = InstallFacts {
            appdir: Some(PathBuf::from("/tmp/.mount_origamAbC123/usr/../..")),
            ..appimage_propio()
        };
        assert_eq!(install_kind(&g), InstallKind::Unmanaged);
    }

    #[test]
    fn sin_ejecutable_conocido_u_en_otro_sistema_no_se_gestiona() {
        let f = InstallFacts { current_exe: None, ..appimage_propio() };
        assert_eq!(install_kind(&f), InstallKind::Unmanaged);
        let g = InstallFacts { os: Os::Other, ..appimage_propio() };
        assert_eq!(install_kind(&g), InstallKind::Unmanaged);
    }

    // --- 3.2: el adaptador fino ----------------------------------------------------------------

    #[test]
    fn bajo_cargo_test_el_ejecutable_vive_en_target_y_no_se_gestiona() {
        let facts = InstallFacts::from_system();
        // (El directorio de salida puede estar redirigido con `CARGO_TARGET_DIR`: el tipo sale
        // `Unmanaged` igualmente, porque no hay desinstalador, ni `APPIMAGE` propio, ni `/usr`.)
        assert!(facts.current_exe.is_some(), "current_exe en el test");
        assert_eq!(install_kind(&facts), InstallKind::Unmanaged);
        assert_eq!(appimage_target(&facts), None);
    }

    /// Un montaje falso: `<raiz>/mount/usr/bin/origami-patterns` y `<raiz>/apps/X.AppImage`.
    fn montaje(raiz: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let appdir = raiz.join("mount-x");
        let exe = appdir.join("usr").join("bin").join("origami-patterns");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, b"exe").unwrap();
        let apps = raiz.join("apps");
        fs::create_dir_all(&apps).unwrap();
        let appimage = apps.join("Origami.AppImage");
        fs::write(&appimage, b"appimage").unwrap();
        (appdir, exe, appimage)
    }

    #[test]
    fn from_parts_con_un_appimage_real_y_propio_lo_reconoce() {
        let raiz = tempfile::tempdir().unwrap();
        let (appdir, exe, appimage) = montaje(raiz.path());
        let facts = InstallFacts::from_parts(
            Os::Linux,
            Some(exe),
            Some(appimage.clone().into_os_string()),
            Some(appdir.into_os_string()),
        );
        assert_eq!(install_kind(&facts), InstallKind::AppImage);
        // La ruta es la CANONICA del archivo.
        assert_eq!(appimage_target(&facts), Some(fs::canonicalize(&appimage).unwrap()));
        // Y la sonda de escritura no dejo nada en la carpeta.
        let restos: Vec<_> = fs::read_dir(appimage.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(restos, [OsString::from("Origami.AppImage")]);
    }

    #[test]
    fn from_parts_con_la_variable_heredada_de_otro_programa_no_es_appimage() {
        let raiz = tempfile::tempdir().unwrap();
        let (_appdir, exe, appimage) = montaje(raiz.path());
        // `APPDIR` de otro montaje: el ejecutable no esta dentro.
        let otro = raiz.path().join("mount-de-otro");
        fs::create_dir_all(&otro).unwrap();
        let facts = InstallFacts::from_parts(
            Os::Linux,
            Some(exe.clone()),
            Some(appimage.clone().into_os_string()),
            Some(otro.into_os_string()),
        );
        assert_eq!(install_kind(&facts), InstallKind::Unmanaged);
        // Sin `APPDIR` y con la variable vacia.
        let sin = InstallFacts::from_parts(
            Os::Linux,
            Some(exe.clone()),
            Some(appimage.into_os_string()),
            None,
        );
        assert_eq!(install_kind(&sin), InstallKind::Unmanaged);
        let vacia = InstallFacts::from_parts(
            Os::Linux,
            Some(exe),
            Some(OsString::new()),
            Some(OsString::new()),
        );
        assert_eq!(vacia.appimage, None);
        assert_eq!(vacia.appdir, None);
    }

    #[test]
    fn from_parts_con_un_appimage_inexistente_o_directorio_no_es_appimage() {
        let raiz = tempfile::tempdir().unwrap();
        let (appdir, exe, appimage) = montaje(raiz.path());
        fs::remove_file(&appimage).unwrap();
        let facts = |ruta: &Path| {
            InstallFacts::from_parts(
                Os::Linux,
                Some(exe.clone()),
                Some(ruta.as_os_str().to_owned()),
                Some(appdir.clone().into_os_string()),
            )
        };
        assert_eq!(install_kind(&facts(&appimage)), InstallKind::Unmanaged);
        fs::create_dir(&appimage).unwrap();
        assert_eq!(install_kind(&facts(&appimage)), InstallKind::Unmanaged);
    }

    #[test]
    fn from_parts_en_windows_busca_el_desinstalador_junto_al_ejecutable() {
        let raiz = tempfile::tempdir().unwrap();
        let exe = raiz.path().join("origami-patterns.exe");
        fs::write(&exe, b"exe").unwrap();
        let sin = InstallFacts::from_parts(Os::Windows, Some(exe.clone()), None, None);
        assert!(!sin.uninstaller_beside_exe);
        assert_eq!(install_kind(&sin), InstallKind::Unmanaged);
        fs::write(raiz.path().join("uninstall.exe"), b"u").unwrap();
        let con = InstallFacts::from_parts(Os::Windows, Some(exe), None, None);
        assert!(con.uninstaller_beside_exe);
        assert_eq!(install_kind(&con), InstallKind::Nsis);
    }

    #[test]
    fn la_sonda_de_escritura_acierta_en_una_carpeta_escribible_y_no_deja_nada() {
        let dir = tempfile::tempdir().unwrap();
        let sonda = dir.path().join(".x.update.part");
        assert!(dir_writable(dir.path(), &sonda));
        assert!(!sonda.exists());
        // Una carpeta que no existe no es escribible.
        assert!(!dir_writable(
            &dir.path().join("no-existe"),
            &dir.path().join("no-existe").join(".p")
        ));
        // Un `.part` ajeno ya presente no se pisa ni se borra.
        fs::write(&sonda, b"de otra instancia").unwrap();
        assert!(dir_writable(dir.path(), &sonda));
        assert_eq!(fs::read(&sonda).unwrap(), b"de otra instancia");
    }

    #[cfg(unix)]
    #[test]
    fn la_sonda_de_escritura_falla_en_una_carpeta_de_solo_lectura() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let ro = dir.path().join("ro");
        fs::create_dir(&ro).unwrap();
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o555)).unwrap();
        // Como root el sistema no respeta el permiso: no hay nada que comprobar.
        let root = fs::File::create(ro.join("prueba-root")).is_ok();
        if !root {
            assert!(!dir_writable(&ro, &ro.join(".x.update.part")));
        }
        fs::set_permissions(&ro, fs::Permissions::from_mode(0o755)).unwrap();
    }
}
