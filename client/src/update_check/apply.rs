//! Aplicar la actualizacion cuando la aplicacion YA se cerro (change `actualizacion-automatica`,
//! lote 4; D6-D8 del diseno). Solo escritorio.
//!
//! Corre en `main`, despues de que `app.run()` vuelva y con el `World` ya soltado: el almacen
//! termino su cola, `lock.json` no existe y el bloqueo del sistema esta libre. No hay ventana ni
//! bucle de eventos, asi que un fallo se cuenta con un dialogo nativo.
//!
//! Regla comun: hasta el paso que instala, la version instalada no se toca; y lo que se lanza se
//! vuelve a verificar leyendolo del DISCO justo antes (pudo pasar un antivirus, o cualquiera).
//!
//! Lanzar el proceso y ensenar el dialogo entran inyectados: los tests no lanzan nada.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use bevy::log::error;
use minisign_verify::PublicKey;

use super::handoff::{Staged, UpdateHandoff, UpdatePlan};
use super::signature::Proof;
use super::stage::{StagedAppImage, StagedNsis};

/// Los argumentos del instalador: pasivo (`/P`), sin recrear el acceso directo del escritorio que el
/// usuario pudo borrar (`/NS`) y relanzando la aplicacion al terminar (`/R`).
pub const NSIS_ARGS: [&str; 3] = ["/P", "/NS", "/R"];

/// Que proceso se lanza. Datos puros: lo que se comprueba en los tests es lo que se ejecuta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    /// Ruta ABSOLUTA del ejecutable: ni `PATH` ni shell.
    pub program: PathBuf,
    pub args: Vec<OsString>,
    /// Carpeta de trabajo; `None` = la heredada.
    pub current_dir: Option<PathBuf>,
    /// Variables que cambian respecto al entorno heredado (`None` = se quita).
    pub env: Vec<(OsString, Option<OsString>)>,
}

/// Lanza el proceso y NO espera a que termine.
pub type SpawnFn<'a> = dyn Fn(&Launch) -> io::Result<()> + 'a;

/// Por que no se completo la actualizacion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyError {
    /// Lo preparado ya no esta, no se puede leer o no verifica: no se lanza ni se sustituye nada.
    Unusable(String),
    /// No se pudo sustituir el AppImage: el original sigue como estaba.
    Replace(String),
    /// El sistema no lanzo el instalador: la version instalada sigue como estaba.
    Launch(String),
    /// El AppImage nuevo YA esta instalado, pero no se pudo abrir.
    InstalledNotOpened(String),
}

/// Lo que se le cuenta al usuario cuando falla con la aplicacion ya cerrada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailureNotice {
    pub text: String,
    /// Pagina de la version (ya validada) para descargarla a mano, o ninguna.
    pub page: Option<String>,
}

/// Lanza el instalador NSIS preparado, si lo que hay EN DISCO sigue siendo lo que se verifico.
pub fn apply_nsis(
    staged: &StagedNsis,
    keys: &[PublicKey],
    spawn: &SpawnFn<'_>,
) -> Result<(), ApplyError> {
    recheck(&staged.path, staged.proof(), keys)?;
    spawn(&Launch {
        program: staged.path.clone(),
        args: NSIS_ARGS.map(OsString::from).to_vec(),
        current_dir: None,
        env: Vec::new(),
    })
    .map_err(|e| ApplyError::Launch(e.to_string()))
}

/// Sustituye el AppImage por el `.part` ya verificado (un `rename`: atomico, sin estado intermedio) y
/// abre el nuevo. `vars` es el entorno de este proceso.
pub fn apply_appimage(
    staged: &StagedAppImage,
    keys: &[PublicKey],
    vars: &[(OsString, OsString)],
    spawn: &SpawnFn<'_>,
) -> Result<(), ApplyError> {
    recheck(&staged.part, staged.proof(), keys)?;
    // El UNICO paso que toca lo instalado. Misma carpeta, mismo sistema de archivos: o esta el viejo
    // entero o esta el nuevo entero. El proceso viejo sigue vivo sobre su inodo, ya sin nombre.
    fs::rename(&staged.part, &staged.target).map_err(|e| ApplyError::Replace(e.to_string()))?;
    spawn(&Launch {
        program: staged.target.clone(),
        args: Vec::new(),
        // `AppRun` hizo `chdir` a `$APPDIR/usr`: heredar esa carpeta dejaria al proceso nuevo dentro
        // de un montaje que desaparece cuando este termina.
        current_dir: staged.target.parent().map(Path::to_path_buf),
        env: relaunch_env(vars),
    })
    .map_err(|e| ApplyError::InstalledNotOpened(e.to_string()))
}

/// ¿Sirve todavia lo que un plan dejo en disco? (reintentar sin volver a descargarlo).
pub fn recheck_staged(plan: &UpdatePlan) -> Result<(), ApplyError> {
    match plan.staged() {
        Staged::Nsis(nsis) => recheck(&nsis.path, nsis.proof(), plan.keys()),
        Staged::AppImage(appimage) => recheck(&appimage.part, appimage.proof(), plan.keys()),
    }
}

/// Vuelve a verificar lo que HAY en disco: un archivo normal, en ruta absoluta, cuya firma y version
/// siguen siendo las que se aceptaron antes de cerrar.
fn recheck(path: &Path, proof: &Proof, keys: &[PublicKey]) -> Result<(), ApplyError> {
    let unusable = |why: String| ApplyError::Unusable(format!("{}: {why}", path.display()));
    if !path.is_absolute() {
        return Err(unusable("la ruta no es absoluta".to_string()));
    }
    let meta = fs::symlink_metadata(path).map_err(|e| unusable(e.to_string()))?;
    if !meta.is_file() {
        return Err(unusable("no es un archivo normal".to_string()));
    }
    let bytes = fs::read(path).map_err(|e| unusable(e.to_string()))?;
    proof.recheck(&bytes, keys).map_err(|e| unusable(format!("ya no verifica: {e:?}")))
}

/// Las variables que el runtime del AppImage (tipo 2) define para SU proceso: `setenv` de `APPIMAGE`,
/// `ARGV0`, `APPDIR` y `OWD` en `runtime.c`. El nuevo define las suyas; heredar las viejas solo
/// puede confundir (p. ej. a `InstallFacts` si el nuevo arrancara sin runtime).
const APPIMAGE_RUNTIME_VARS: [&str; 4] = ["APPIMAGE", "APPDIR", "ARGV0", "OWD"];

/// Lo que hay que cambiar del entorno heredado para abrir el AppImage nuevo.
///
/// Ademas de las variables del runtime, `AppRun` ANTEPONE rutas de su montaje (`$APPDIR/usr/...`) a
/// `PATH`, `LD_LIBRARY_PATH`, `XDG_DATA_DIRS`, `PYTHONHOME`, `GSETTINGS_SCHEMA_DIR`... Ese montaje
/// desaparece cuando este proceso termina. En vez de mantener una lista, se quita de CUALQUIER
/// variable con forma de lista (`a:b:c`) todo elemento que este dentro de `APPDIR`, y se conserva lo
/// que el usuario tuviera. Solo se tocan las variables que lo contienen.
pub fn relaunch_env(vars: &[(OsString, OsString)]) -> Vec<(OsString, Option<OsString>)> {
    // Un `APPDIR` raro (`/`, `/tmp`, relativo) no es un montaje: limpiar por el se llevaria lo ajeno.
    let appdir =
        vars.iter().find(|(k, _)| k == "APPDIR").map(|(_, v)| PathBuf::from(v)).filter(|p| {
            p.has_root()
                && p.components().filter(|c| matches!(c, Component::Normal(_))).count() >= 2
        });
    let mut changes = Vec::new();
    for (name, value) in vars {
        if APPIMAGE_RUNTIME_VARS.iter().any(|v| name == v) {
            changes.push((name.clone(), None));
            continue;
        }
        let (Some(appdir), Some(text)) = (&appdir, value.to_str()) else { continue };
        let inside = |part: &str| Path::new(part).starts_with(appdir);
        if !text.split(':').any(inside) {
            continue;
        }
        // Los elementos vacios tambien se van: `AppRun` deja uno al final cuando la variable no
        // existia, y en `LD_LIBRARY_PATH` o `PATH` significa «la carpeta actual».
        let kept: Vec<&str> = text.split(':').filter(|p| !p.is_empty() && !inside(p)).collect();
        let kept = (!kept.is_empty()).then(|| OsString::from(kept.join(":")));
        changes.push((name.clone(), kept));
    }
    changes
}

impl ApplyError {
    /// ¿Quedo instalada la version nueva a pesar del error?
    fn installed(&self) -> bool {
        matches!(self, ApplyError::InstalledNotOpened(_))
    }

    /// Lo que lee el usuario. El detalle tecnico va al registro, no aqui.
    fn text(&self) -> &'static str {
        match self {
            ApplyError::Unusable(_) => {
                "No se pudo actualizar: el paquete descargado ya no está en el disco o ha \
                 cambiado desde que se comprobó, y no se ha usado.\n\nTu versión instalada sigue \
                 intacta."
            }
            ApplyError::Replace(_) => {
                "No se pudo actualizar: no se ha podido sustituir el archivo de la aplicación.\n\n\
                 Tu versión instalada sigue intacta."
            }
            ApplyError::Launch(_) => {
                "No se pudo actualizar: el sistema no ha dejado abrir el instalador.\n\n\
                 Tu versión instalada sigue intacta."
            }
            ApplyError::InstalledNotOpened(_) => {
                "La versión nueva ya está instalada, pero no se ha podido volver a abrir la \
                 aplicación.\n\nÁbrela tú como siempre."
            }
        }
    }
}

/// Aplica la actualizacion comprometida, si la hay. Se llama SIEMPRE al salir: un cierre normal no
/// tiene plan comprometido y aqui no pasa nada.
pub fn apply_after_exit(
    handoff: &UpdateHandoff,
    vars: &[(OsString, OsString)],
    spawn: &SpawnFn<'_>,
    dialog: &dyn Fn(&FailureNotice),
) {
    let Some(mut plan) = handoff.take_committed() else { return };
    let result = match plan.staged() {
        Staged::Nsis(nsis) => apply_nsis(nsis, plan.keys(), spawn),
        Staged::AppImage(appimage) => apply_appimage(appimage, plan.keys(), vars, spawn),
    };
    // Lanzado o ya colocado en su sitio, el archivo no es nuestro. En cualquier otro caso, soltar el
    // plan (al salir de aqui) borra lo que se habia preparado.
    if result.as_ref().map_or_else(ApplyError::installed, |()| true) {
        plan.disown_file();
    }
    let Err(error) = result else { return };
    error!("la actualizacion no se completo: {error:?}");
    dialog(&FailureNotice {
        text: error.text().to_string(),
        // Si ya esta instalada no hay nada que descargar a mano.
        page: plan.page().filter(|_| !error.installed()).map(str::to_string),
    });
}

/// El lanzamiento real. No espera al proceso ni le conecta la entrada.
pub fn system_spawn(launch: &Launch) -> io::Result<()> {
    let mut command = Command::new(&launch.program);
    command.args(&launch.args).stdin(Stdio::null());
    if let Some(dir) = &launch.current_dir {
        command.current_dir(dir);
    }
    for (name, value) in &launch.env {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    command.spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;
    use std::cell::RefCell;

    /// Un `spawn` que anota lo que se le pide. `falla`: el sistema no lo lanza.
    #[derive(Default)]
    struct Lanzador {
        pedidos: RefCell<Vec<Launch>>,
        falla: bool,
    }

    impl Lanzador {
        fn que_falla() -> Self {
            Lanzador { falla: true, ..Default::default() }
        }
        fn spawn(&self, launch: &Launch) -> io::Result<()> {
            self.pedidos.borrow_mut().push(launch.clone());
            if self.falla {
                return Err(io::Error::other("lo bloqueo el antivirus (simulado)"));
            }
            Ok(())
        }
        fn pedidos(&self) -> Vec<Launch> {
            self.pedidos.borrow().clone()
        }
    }

    fn nsis(plan: &UpdatePlan) -> &StagedNsis {
        match plan.staged() {
            Staged::Nsis(n) => n,
            otro => panic!("no es NSIS: {otro:?}"),
        }
    }

    fn appimage(plan: &UpdatePlan) -> &StagedAppImage {
        match plan.staged() {
            Staged::AppImage(a) => a,
            otro => panic!("no es AppImage: {otro:?}"),
        }
    }

    /// Estropea un byte del archivo sin cambiar su tamano.
    fn altera(path: &Path) {
        let mut bytes = fs::read(path).unwrap();
        bytes[10] ^= 0xFF;
        fs::write(path, bytes).unwrap();
    }

    // --- 4.5: NSIS -----------------------------------------------------------------------------

    #[test]
    fn el_instalador_se_lanza_con_sus_tres_argumentos_exactos_y_ruta_absoluta() {
        let dir = tempfile::tempdir().unwrap();
        let (plan, file) = plan_nsis(dir.path(), None);
        let l = Lanzador::default();
        assert_eq!(apply_nsis(nsis(&plan), plan.keys(), &|x| l.spawn(x)), Ok(()));
        assert!(file.is_absolute());
        assert_eq!(
            l.pedidos(),
            [Launch {
                program: file,
                args: vec!["/P".into(), "/NS".into(), "/R".into()],
                current_dir: None,
                env: vec![],
            }]
        );
    }

    #[test]
    fn si_el_instalador_ya_no_esta_no_se_lanza_nada() {
        let dir = tempfile::tempdir().unwrap();
        let (plan, file) = plan_nsis(dir.path(), None);
        fs::remove_file(&file).unwrap(); // el antivirus lo borro
        let l = Lanzador::default();
        let r = apply_nsis(nsis(&plan), plan.keys(), &|x| l.spawn(x));
        assert!(matches!(r, Err(ApplyError::Unusable(_))), "{r:?}");
        assert!(l.pedidos().is_empty());
    }

    #[test]
    fn un_instalador_que_ya_no_verifica_no_se_lanza() {
        let dir = tempfile::tempdir().unwrap();
        let (plan, file) = plan_nsis(dir.path(), None);
        altera(&file);
        let l = Lanzador::default();
        let r = apply_nsis(nsis(&plan), plan.keys(), &|x| l.spawn(x));
        assert!(matches!(r, Err(ApplyError::Unusable(_))), "{r:?}");
        assert!(l.pedidos().is_empty());
    }

    /// Se re-verifica con las claves del plan (las que estaban en uso), no con otras.
    #[test]
    fn con_otras_claves_tampoco_se_lanza() {
        let dir = tempfile::tempdir().unwrap();
        let (plan, _) = plan_nsis(dir.path(), None);
        let embebidas = crate::update_check::keys::embedded_keys();
        for claves in [&embebidas[..], &[]] {
            let l = Lanzador::default();
            let r = apply_nsis(nsis(&plan), claves, &|x| l.spawn(x));
            assert!(matches!(r, Err(ApplyError::Unusable(_))), "{r:?}");
            assert!(l.pedidos().is_empty());
        }
    }

    #[test]
    fn si_el_sistema_no_lo_lanza_es_un_error_de_lanzamiento() {
        let dir = tempfile::tempdir().unwrap();
        let (plan, _) = plan_nsis(dir.path(), None);
        let l = Lanzador::que_falla();
        let r = apply_nsis(nsis(&plan), plan.keys(), &|x| l.spawn(x));
        assert!(matches!(&r, Err(ApplyError::Launch(why)) if why.contains("antivirus")), "{r:?}");
        assert_eq!(l.pedidos().len(), 1, "un solo intento");
    }

    // --- 4.6: AppImage -------------------------------------------------------------------------

    #[test]
    fn el_part_sustituye_al_appimage_conservando_el_nombre_y_se_abre_el_nuevo() {
        let dir = tempfile::tempdir().unwrap();
        let (plan, target, _) = plan_appimage(dir.path(), None);
        let l = Lanzador::default();
        // En el momento de abrirlo, el archivo YA es el nuevo.
        let al_abrir = RefCell::new(Vec::new());
        let r = apply_appimage(appimage(&plan), plan.keys(), &[], &|x| {
            *al_abrir.borrow_mut() = fs::read(&x.program).unwrap();
            l.spawn(x)
        });
        assert_eq!(r, Ok(()));
        assert_eq!(*al_abrir.borrow(), CARGA);
        assert_eq!(nombres(dir.path()), ["Origami Patterns.AppImage"], "ni .part ni otro nombre");
        assert_eq!(fs::read(&target).unwrap(), CARGA);
        assert_eq!(
            l.pedidos(),
            [Launch {
                program: target,
                args: vec![],
                // NO la heredada: `AppRun` hace `chdir` al montaje viejo, que desaparece.
                current_dir: Some(dir.path().to_path_buf()),
                env: vec![],
            }]
        );
    }

    #[cfg(unix)]
    #[test]
    fn el_appimage_nuevo_conserva_el_modo() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("App.AppImage");
        fs::write(&target, VIEJO).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o750)).unwrap();
        let staged = crate::update_check::stage::stage_appimage(
            &paquete_020(),
            &target,
            &keys(),
            &crate::update_check::stage::RealFs,
        )
        .unwrap();
        let l = Lanzador::default();
        assert_eq!(apply_appimage(&staged, &keys(), &[], &|x| l.spawn(x)), Ok(()));
        assert_eq!(fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o750);
        assert_eq!(fs::read(&target).unwrap(), CARGA);
    }

    #[test]
    fn un_part_alterado_o_ausente_deja_el_appimage_byte_a_byte_y_no_abre_nada() {
        for ausente in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let (plan, target, part) = plan_appimage(dir.path(), None);
            if ausente {
                fs::remove_file(&part).unwrap();
            } else {
                altera(&part);
            }
            let l = Lanzador::default();
            let r = apply_appimage(appimage(&plan), plan.keys(), &[], &|x| l.spawn(x));
            assert!(matches!(r, Err(ApplyError::Unusable(_))), "ausente={ausente}: {r:?}");
            assert_eq!(fs::read(&target).unwrap(), VIEJO);
            assert!(l.pedidos().is_empty());
        }
    }

    #[test]
    fn si_no_se_puede_sustituir_no_se_abre_nada() {
        let dir = tempfile::tempdir().unwrap();
        let (plan, target, _) = plan_appimage(dir.path(), None);
        // Donde estaba el AppImage hay ahora una carpeta con cosas: el `rename` no puede.
        fs::remove_file(&target).unwrap();
        fs::create_dir(&target).unwrap();
        fs::write(target.join("dentro"), b"x").unwrap();
        let l = Lanzador::default();
        let r = apply_appimage(appimage(&plan), plan.keys(), &[], &|x| l.spawn(x));
        assert!(matches!(r, Err(ApplyError::Replace(_))), "{r:?}");
        assert_eq!(fs::read(target.join("dentro")).unwrap(), b"x");
        assert!(l.pedidos().is_empty());
    }

    #[test]
    fn si_se_sustituyo_pero_no_se_abre_el_error_dice_que_ya_esta_instalado() {
        let dir = tempfile::tempdir().unwrap();
        let (plan, target, _) = plan_appimage(dir.path(), None);
        let l = Lanzador::que_falla();
        let r = apply_appimage(appimage(&plan), plan.keys(), &[], &|x| l.spawn(x));
        assert!(matches!(r, Err(ApplyError::InstalledNotOpened(_))), "{r:?}");
        assert_eq!(fs::read(&target).unwrap(), CARGA, "la version nueva YA esta instalada");
    }

    fn vars(pares: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pares.iter().map(|(k, v)| (k.into(), v.into())).collect()
    }

    /// El entorno que deja el AppImage en marcha (runtime de tipo 2 y `AppRun`, leidos de su codigo)
    /// apunta a un montaje que desaparece al salir.
    #[test]
    fn el_entorno_del_appimage_viejo_no_llega_al_nuevo() {
        let m = "/tmp/.mount_OrigamAbC123";
        let cambios = relaunch_env(&vars(&[
            ("APPDIR", m),
            ("APPIMAGE", "/home/ana/Apps/Origami.AppImage"),
            ("ARGV0", "./Origami.AppImage"),
            ("OWD", "/home/ana"),
            ("PATH", &format!("{m}/usr/bin/:{m}/usr/sbin/:/usr/local/bin:/usr/bin")),
            ("LD_LIBRARY_PATH", &format!("{m}/usr/lib/:{m}/usr/lib/x86_64-linux-gnu/:")),
            ("PYTHONHOME", &format!("{m}/usr/")),
            ("XDG_DATA_DIRS", &format!("{m}/usr/share/:/usr/share/")),
            // Nada de esto es del montaje.
            ("HOME", "/home/ana"),
            ("DISPLAY", ":0"),
            ("OTRA", "/tmp/.mount_OrigamAbC1234/no-es-el-mismo:/x"),
            ("RARA", "a::b"),
            ("APPIMAGE_EXTRACT_AND_RUN", "1"),
        ]));
        let quita = |k: &str| (OsString::from(k), None);
        let pone = |k: &str, v: &str| (OsString::from(k), Some(OsString::from(v)));
        assert_eq!(
            cambios,
            [
                quita("APPDIR"),
                quita("APPIMAGE"),
                quita("ARGV0"),
                quita("OWD"),
                pone("PATH", "/usr/local/bin:/usr/bin"),
                // Un elemento VACIO en LD_LIBRARY_PATH significa «la carpeta actual»: tampoco.
                quita("LD_LIBRARY_PATH"),
                quita("PYTHONHOME"),
                pone("XDG_DATA_DIRS", "/usr/share/"),
            ]
        );
    }

    #[test]
    fn sin_un_appdir_de_verdad_solo_se_quitan_las_variables_del_runtime() {
        let esperado = vec![(OsString::from("APPDIR"), None), (OsString::from("OWD"), None)];
        for appdir in ["/", "", "relativo/x", "/tmp"] {
            let cambios =
                relaunch_env(&vars(&[("APPDIR", appdir), ("OWD", "/x"), ("PATH", "/tmp/a:/b")]));
            assert_eq!(cambios, esperado, "{appdir:?}");
        }
        assert_eq!(relaunch_env(&vars(&[("PATH", "/usr/bin")])), vec![]);
    }

    #[test]
    fn el_appimage_nuevo_se_abre_con_ese_entorno() {
        let dir = tempfile::tempdir().unwrap();
        let (plan, _, _) = plan_appimage(dir.path(), None);
        let l = Lanzador::default();
        let entorno = vars(&[("APPIMAGE", "/viejo.AppImage"), ("HOME", "/home/ana")]);
        apply_appimage(appimage(&plan), plan.keys(), &entorno, &|x| l.spawn(x)).unwrap();
        assert_eq!(l.pedidos()[0].env, [(OsString::from("APPIMAGE"), None)]);
    }

    // --- 4.7: al salir -------------------------------------------------------------------------

    /// Llama a `apply_after_exit` y devuelve (lo lanzado, los dialogos).
    fn al_salir(h: &UpdateHandoff, l: &Lanzador) -> (Vec<Launch>, Vec<FailureNotice>) {
        let dialogos = RefCell::new(Vec::new());
        apply_after_exit(h, &[], &|x| l.spawn(x), &|n| dialogos.borrow_mut().push(n.clone()));
        (l.pedidos(), dialogos.into_inner())
    }

    fn comprometido(plan: UpdatePlan) -> UpdateHandoff {
        let h = UpdateHandoff::default();
        h.prepare(plan);
        h.commit();
        h
    }

    #[test]
    fn un_cierre_normal_no_aplica_nada_ni_con_un_plan_preparado() {
        let l = Lanzador::default();
        assert_eq!(al_salir(&UpdateHandoff::default(), &l), (vec![], vec![]));
        // Preparado sin comprometer (el usuario siguio editando y luego cerro).
        let dir = tempfile::tempdir().unwrap();
        let (plan, target, _) = plan_appimage(dir.path(), Some(PAGE_020));
        let h = UpdateHandoff::default();
        h.prepare(plan);
        assert_eq!(al_salir(&h, &l), (vec![], vec![]));
        assert_eq!(fs::read(&target).unwrap(), VIEJO);
    }

    #[test]
    fn un_instalador_lanzado_no_ensena_nada_y_conserva_su_archivo() {
        let dir = tempfile::tempdir().unwrap();
        let (plan, file) = plan_nsis(dir.path(), Some(PAGE_020));
        let h = comprometido(plan);
        let l = Lanzador::default();
        let (lanzado, dialogos) = al_salir(&h, &l);
        assert_eq!(lanzado.len(), 1);
        assert_eq!(dialogos, vec![]);
        assert!(file.exists(), "el instalador esta en marcha: su archivo no se borra");
        // Una segunda llamada no repite nada.
        assert_eq!(al_salir(&h, &Lanzador::default()), (vec![], vec![]));
    }

    #[test]
    fn un_appimage_aplicado_no_ensena_nada_y_el_archivo_nuevo_se_queda() {
        let dir = tempfile::tempdir().unwrap();
        let (plan, target, _) = plan_appimage(dir.path(), Some(PAGE_020));
        let (lanzado, dialogos) = al_salir(&comprometido(plan), &Lanzador::default());
        assert_eq!((lanzado.len(), dialogos), (1, vec![]));
        assert_eq!(fs::read(&target).unwrap(), CARGA);
        assert_eq!(nombres(dir.path()), ["Origami Patterns.AppImage"]);
    }

    #[test]
    fn un_fallo_se_cuenta_una_vez_con_el_enlace_si_lo_hay_y_la_version_sigue_intacta() {
        for (page, enlace) in [
            (Some(PAGE_020), Some(PAGE_020.to_string())),
            (None, None),
            (Some("https://evil.example/descarga"), None),
        ] {
            // NSIS que no se deja lanzar.
            let dir = tempfile::tempdir().unwrap();
            let (plan, file) = plan_nsis(dir.path(), page);
            let (_, dialogos) = al_salir(&comprometido(plan), &Lanzador::que_falla());
            assert_eq!(dialogos.len(), 1);
            assert_eq!(dialogos[0].page, enlace);
            assert!(dialogos[0].text.contains("No se pudo"), "{}", dialogos[0].text);
            assert!(dialogos[0].text.contains("intacta"), "{}", dialogos[0].text);
            assert!(!dialogos[0].text.contains("http"), "el enlace va aparte: ya validado");
            assert!(!file.exists(), "el instalador que no sirvio no se queda");

            // AppImage cuyo `.part` ya no verifica.
            let dir = tempfile::tempdir().unwrap();
            let (plan, target, part) = plan_appimage(dir.path(), page);
            altera(&part);
            let (lanzado, dialogos) = al_salir(&comprometido(plan), &Lanzador::default());
            assert_eq!((lanzado, dialogos.len()), (vec![], 1));
            assert_eq!(dialogos[0].page, enlace);
            assert!(dialogos[0].text.contains("intacta"), "{}", dialogos[0].text);
            assert_eq!(fs::read(&target).unwrap(), VIEJO);
            assert_eq!(nombres(dir.path()), ["Origami Patterns.AppImage"], "y sin restos");
        }
    }

    #[test]
    fn si_ya_esta_instalada_el_aviso_lo_dice_y_no_manda_a_descargarla() {
        let dir = tempfile::tempdir().unwrap();
        let (plan, target, _) = plan_appimage(dir.path(), Some(PAGE_020));
        let (_, dialogos) = al_salir(&comprometido(plan), &Lanzador::que_falla());
        assert_eq!(dialogos.len(), 1);
        let aviso = &dialogos[0];
        assert!(aviso.text.contains("ya está instalada"), "{}", aviso.text);
        assert!(aviso.text.contains("Ábrela"), "{}", aviso.text);
        assert!(!aviso.text.contains("No se pudo actualizar"), "{}", aviso.text);
        assert_eq!(aviso.page, None, "no hay nada que descargar");
        assert_eq!(fs::read(&target).unwrap(), CARGA);
    }
}
