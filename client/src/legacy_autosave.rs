//! Migración del autoguardado global de ANTES de los proyectos (PM-MIG-1).
//!
//! Hasta ahora el editor escribía `origami-autosave.origami` junto al directorio
//! de trabajo: un único archivo para todo, sin nombre, que dependía de desde
//! dónde se lanzara la aplicación. Quien lo tenga no debe perder lo que había
//! dentro. Al arrancar con proyectos, ese archivo (o los archivos, si se lanzó
//! desde sitios distintos) se ofrece al almacén, que lo importa como
//! «Recuperado» UNA vez por (origen, contenido).
//!
//! Reglas que no se negocian:
//! - el original NO se toca jamás (ni se borra ni se modifica): aquí solo se LEE;
//! - dos rutas que son el mismo archivo (un `..` de más, un enlace) cuentan una
//!   sola vez: se comparan tras `canonicalize`;
//! - el cliente solo RECOGE los bytes; decidir si valen (válido, no vacío,
//!   repetido) es del almacén.
//!
//! La fuente web es `localStorage["origami-autosave"]` (T21.5, PS-WEB-3): con OPFS
//! disponible se ofrece al almacén igual que en escritorio y NO se borra (la decisión
//! de si vale la toma el almacén). Sin OPFS (modo memoria) no se migra: ese
//! `localStorage` sigue siendo la red de seguridad y se recupera con «Sesión anterior».

use bevy::prelude::*;
use std::path::{Path, PathBuf};

use crate::project_store::StoreClientRes;
use crate::projects_ui::ProjectsScreenRes;

/// El nombre que usaba el autoguardado global en escritorio.
pub const LEGACY_FILE: &str = "origami-autosave.origami";

/// Un autoguardado antiguo ya leído.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LegacySource {
    /// De dónde salió (la ruta canónica): junto con la huella, evita migrarlo dos veces.
    pub origin: String,
    pub bytes: Vec<u8>,
}

/// De dónde sale el autoguardado de la web: junto con la huella evita migrarlo dos veces.
pub const WEB_ORIGIN: &str = "localStorage:origami-autosave";

/// El autoguardado antiguo de la web, a partir de lo que dijo `localStorage` (texto
/// del `.origami`). Vacío o ausente ⇒ nada que ofrecer. No decide si es válido.
pub fn web_source(raw: Option<String>) -> Option<LegacySource> {
    let text = raw?;
    (!text.trim().is_empty())
        .then(|| LegacySource { origin: WEB_ORIGIN.to_string(), bytes: text.into_bytes() })
}

/// Qué toca hacer con la migración de la web en este momento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebMigration {
    /// El navegador aún está decidiendo qué almacén usa.
    Wait,
    /// Hay OPFS y no se ha migrado en esta carga: ofrecerlo al almacén.
    Run,
    /// Ya se hizo, o no hay almacén donde migrar (modo memoria).
    Skip,
}

pub fn web_migration_step(
    mode: &crate::project_store::web_logic::StorageMode,
    done: bool,
) -> WebMigration {
    use crate::project_store::web_logic::StorageMode;
    match (mode, done) {
        (_, true) | (StorageMode::Memory { .. }, _) => WebMigration::Skip,
        (StorageMode::Probing, false) => WebMigration::Wait,
        (StorageMode::Opfs, false) => WebMigration::Run,
    }
}

/// Los autoguardados antiguos que hay en estas carpetas, sin repetir el mismo
/// archivo aunque se llegue a él por rutas distintas. Un archivo ilegible se
/// salta (no hay nada que ofrecer); nunca se modifica.
pub fn collect_sources(dirs: &[PathBuf]) -> Vec<LegacySource> {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut sources = Vec::new();
    for dir in dirs {
        let candidate = dir.join(LEGACY_FILE);
        let Ok(canonical) = std::fs::canonicalize(&candidate) else { continue };
        if !canonical.is_file() || seen.contains(&canonical) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&canonical) else { continue };
        seen.push(canonical.clone());
        sources.push(LegacySource { origin: origin_of(&canonical), bytes });
    }
    sources
}

fn origin_of(path: &Path) -> String {
    path.display().to_string()
}

/// Dónde buscaba el autoguardado antiguo: el directorio de trabajo (de donde se
/// lanzó) y la carpeta del ejecutable.
pub fn legacy_dirs() -> Vec<PathBuf> {
    let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    legacy_dirs_from(std::env::current_dir().ok(), exe_dir, cfg!(debug_assertions))
}

/// La decision pura de [`legacy_dirs`]. El cwd SOLO cuenta en desarrollo
/// (`include_cwd`) y va primero: en una release un `origami-autosave.origami`
/// suelto en el directorio desde donde se lance NO se lee. Sin repetir carpeta.
pub fn legacy_dirs_from(
    cwd: Option<PathBuf>,
    exe_dir: Option<PathBuf>,
    include_cwd: bool,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(cwd) = cwd.filter(|_| include_cwd) {
        dirs.push(cwd);
    }
    if let Some(exe_dir) = exe_dir {
        if !dirs.contains(&exe_dir) {
            dirs.push(exe_dir);
        }
    }
    dirs
}

/// Ofrece al almacén lo que se encuentre. Se llama cuando el almacén acaba de
/// arrancar; las respuestas las recoge la pantalla de proyectos.
pub fn start_migration(world: &mut World) {
    start_migration_from(world, collect_sources(&legacy_dirs()));
}

/// Como [`start_migration`] pero con las fuentes ya recogidas.
pub fn start_migration_from(world: &mut World, sources: Vec<LegacySource>) {
    if sources.is_empty() {
        return;
    }
    let Some(mut client) = world.remove_non_send_resource::<StoreClientRes>() else { return };
    {
        let mut state = world.get_resource_or_init::<ProjectsScreenRes>();
        for source in sources {
            state.submit_migration(&mut client, source.origin, source.bytes);
        }
    }
    world.insert_non_send_resource(client);
}

#[cfg(test)]
mod tests {
    use super::*;

    // --- carpetas candidatas (P1) ---------------------------------------------

    fn pb(s: &str) -> PathBuf {
        PathBuf::from(s)
    }

    #[test]
    fn legacy_dirs_from_release_excluye_el_cwd() {
        let dirs = legacy_dirs_from(Some(pb("/cwd")), Some(pb("/exe")), false);
        assert_eq!(dirs, vec![pb("/exe")]);
    }

    #[test]
    fn legacy_dirs_from_desarrollo_incluye_el_cwd_primero() {
        let dirs = legacy_dirs_from(Some(pb("/cwd")), Some(pb("/exe")), true);
        assert_eq!(dirs, vec![pb("/cwd"), pb("/exe")]);
    }

    #[test]
    fn legacy_dirs_from_no_duplica_el_cwd_igual_al_ejecutable() {
        let dirs = legacy_dirs_from(Some(pb("/mismo")), Some(pb("/mismo")), true);
        assert_eq!(dirs, vec![pb("/mismo")]);
        // Sin cwd (la web no tiene) o sin ejecutable, solo queda lo que haya.
        assert_eq!(legacy_dirs_from(None, Some(pb("/exe")), true), vec![pb("/exe")]);
        assert_eq!(legacy_dirs_from(Some(pb("/cwd")), None, true), vec![pb("/cwd")]);
        assert!(legacy_dirs_from(Some(pb("/cwd")), None, false).is_empty());
    }

    /// [G] `legacy_dirs` (la de produccion) delega en la pura con el perfil.
    fn legacy_dirs_delega_con_el_perfil(src: &str) -> bool {
        let Some(start) = src.find("pub fn legacy_dirs()") else { return false };
        let body = &src[start..];
        let body = &body[..body.find("\n}").unwrap_or(body.len())];
        body.contains("legacy_dirs_from(") && body.contains("cfg!(debug_assertions)")
    }

    #[test]
    fn legacy_dirs_pasa_cfg_debug_assertions_a_la_funcion_pura() {
        let src = include_str!("legacy_autosave.rs");
        assert!(legacy_dirs_delega_con_el_perfil(src), "legacy_dirs no delega con el perfil");
        // Copias mutadas: la guarda debe detectar cada rotura.
        assert!(!legacy_dirs_delega_con_el_perfil(&src.replace("cfg!(debug_assertions)", "true")));
        let ini = src.find("pub fn legacy_dirs()").unwrap();
        let fin = ini + src[ini..].find("\n}").unwrap() + 2;
        let sin_delegar = format!(
            "{}pub fn legacy_dirs() -> Vec<PathBuf> {{\n    Vec::new() // cfg!(debug_assertions)\n}}\n{}",
            &src[..ini],
            &src[fin..]
        );
        assert!(!legacy_dirs_delega_con_el_perfil(&sin_delegar));
    }

    fn escribir(dir: &Path, contenido: &[u8]) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let p = dir.join(LEGACY_FILE);
        std::fs::write(&p, contenido).unwrap();
        p
    }

    // --- fuente web (T21.5) ---------------------------------------------------

    #[test]
    fn la_fuente_web_lleva_los_bytes_y_su_origen() {
        let fuente = web_source(Some("contenido".to_string())).unwrap();
        assert_eq!(fuente.bytes, b"contenido");
        assert_eq!(fuente.origin, WEB_ORIGIN);
        // Va a `migrated.json` junto con la huella: cambiarlo duplicaría lo ya migrado.
        assert_eq!(WEB_ORIGIN, "localStorage:origami-autosave");
    }

    #[test]
    fn sin_autoguardado_o_vacio_no_hay_fuente_web() {
        assert_eq!(web_source(None), None);
        assert_eq!(web_source(Some(String::new())), None);
        assert_eq!(web_source(Some("  \n ".to_string())), None);
    }

    #[test]
    fn la_migracion_web_espera_al_almacen_y_solo_corre_con_opfs_una_vez() {
        use crate::project_store::web_logic::StorageMode;
        let memoria = StorageMode::Memory { reason: "x".into() };
        assert_eq!(web_migration_step(&StorageMode::Probing, false), WebMigration::Wait);
        assert_eq!(web_migration_step(&StorageMode::Opfs, false), WebMigration::Run);
        assert_eq!(web_migration_step(&StorageMode::Opfs, true), WebMigration::Skip);
        assert_eq!(web_migration_step(&memoria, false), WebMigration::Skip, "sin OPFS no se migra");
        assert_eq!(web_migration_step(&StorageMode::Probing, true), WebMigration::Skip);
    }

    fn app_de_migracion() -> App {
        use crate::app_screen::AppScreenPlugin;
        use crate::projects_ui::ProjectsPlugin;
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_non_send_resource(StoreClientRes::inline())
            .add_plugins((AppScreenPlugin, ProjectsPlugin));
        app
    }

    fn texto_de_autoguardado() -> String {
        let mut doc = editor_core::document::EditorDocument::default();
        doc.add_crease((0.1, 0.1), (0.9, 0.9), engine::planar::SegmentAssignment::Mountain)
            .unwrap()
            .unwrap();
        formats::project::save_project("autosave", &doc, None)
    }

    fn proyectos_en_el_almacen(app: &App) -> usize {
        let client = app.world().non_send_resource::<StoreClientRes>();
        let listados = project_store::block_on::block_on(client.inline_store().unwrap().list());
        listados.unwrap().unwrap().len()
    }

    /// El autoguardado de la web acaba como UN «Recuperado» con aviso y «Abrir»; ofrecerlo
    /// otra vez (cada carga de la página lo hará) no duplica nada.
    #[test]
    fn el_autoguardado_web_se_recupera_una_vez_aunque_se_ofrezca_siempre() {
        let mut app = app_de_migracion();
        let texto = texto_de_autoguardado();
        start_migration_from(
            app.world_mut(),
            web_source(Some(texto.clone())).into_iter().collect(),
        );
        for _ in 0..3 {
            app.update();
        }
        let avisos = app.world().resource::<ProjectsScreenRes>().notices().to_vec();
        assert_eq!(avisos.len(), 1, "{avisos:?}");
        assert!(avisos[0].text.contains("Recuperado") && avisos[0].open.is_some());
        assert_eq!(proyectos_en_el_almacen(&app), 1);

        // La página se recarga y vuelve a ofrecer el mismo texto.
        start_migration_from(app.world_mut(), web_source(Some(texto)).into_iter().collect());
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(proyectos_en_el_almacen(&app), 1, "repetida no duplica");
        assert_eq!(app.world().resource::<ProjectsScreenRes>().notices().len(), 1);
    }

    #[test]
    fn un_autoguardado_web_corrupto_avisa_y_no_crea_nada() {
        let mut app = app_de_migracion();
        start_migration_from(
            app.world_mut(),
            web_source(Some("{ esto no es un proyecto".to_string())).into_iter().collect(),
        );
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(proyectos_en_el_almacen(&app), 0);
        assert_eq!(app.world().resource::<ProjectsScreenRes>().notices().len(), 1);
    }

    #[test]
    fn sin_fuentes_la_migracion_web_no_toca_nada() {
        let mut app = app_de_migracion();
        start_migration_from(app.world_mut(), web_source(None).into_iter().collect());
        app.update();
        assert_eq!(proyectos_en_el_almacen(&app), 0);
    }

    #[test]
    fn sin_archivo_no_hay_fuentes() {
        let t = tempfile::tempdir().unwrap();
        assert!(collect_sources(&[t.path().to_path_buf()]).is_empty());
        assert!(collect_sources(&[t.path().join("no-existe")]).is_empty());
        assert!(collect_sources(&[]).is_empty());
    }

    #[test]
    fn recoge_el_archivo_con_su_ruta_canonica_como_origen() {
        let t = tempfile::tempdir().unwrap();
        let ruta = escribir(t.path(), b"contenido");
        let fuentes = collect_sources(&[t.path().to_path_buf()]);
        assert_eq!(fuentes.len(), 1);
        assert_eq!(fuentes[0].bytes, b"contenido");
        assert_eq!(fuentes[0].origin, origin_of(&std::fs::canonicalize(ruta).unwrap()));
    }

    /// cwd y carpeta del ejecutable pueden ser el mismo sitio escrito de dos
    /// maneras: el archivo se migra UNA vez.
    #[test]
    fn la_misma_carpeta_por_dos_rutas_cuenta_una_vez() {
        let t = tempfile::tempdir().unwrap();
        escribir(t.path(), b"x");
        let con_rodeo = t.path().join("sub").join("..");
        std::fs::create_dir_all(t.path().join("sub")).unwrap();
        let fuentes = collect_sources(&[t.path().to_path_buf(), con_rodeo]);
        assert_eq!(fuentes.len(), 1, "{fuentes:?}");
    }

    #[test]
    fn dos_carpetas_distintas_dan_dos_fuentes_con_origen_distinto() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        escribir(a.path(), b"uno");
        escribir(b.path(), b"dos");
        let fuentes = collect_sources(&[a.path().to_path_buf(), b.path().to_path_buf()]);
        assert_eq!(fuentes.len(), 2);
        assert_ne!(fuentes[0].origin, fuentes[1].origin);
        assert_eq!(fuentes[0].bytes, b"uno");
        assert_eq!(fuentes[1].bytes, b"dos");
    }

    /// Un directorio con ese nombre no es un autoguardado.
    #[test]
    fn un_directorio_con_ese_nombre_no_cuenta() {
        let t = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(t.path().join(LEGACY_FILE)).unwrap();
        assert!(collect_sources(&[t.path().to_path_buf()]).is_empty());
    }

    #[test]
    fn recoger_no_modifica_ni_borra_el_original() {
        let t = tempfile::tempdir().unwrap();
        let ruta = escribir(t.path(), b"intacto");
        let antes = std::fs::metadata(&ruta).unwrap().modified().unwrap();
        collect_sources(&[t.path().to_path_buf()]);
        assert_eq!(std::fs::read(&ruta).unwrap(), b"intacto");
        assert_eq!(std::fs::metadata(&ruta).unwrap().modified().unwrap(), antes);
    }

    /// De extremo a extremo: el archivo viejo en disco acaba como proyecto
    /// «Recuperado» con su aviso, y el original sigue donde estaba.
    #[test]
    fn el_archivo_viejo_acaba_como_recuperado_y_el_original_sigue_intacto() {
        use crate::app_screen::AppScreenPlugin;
        use crate::projects_ui::ProjectsPlugin;
        let t = tempfile::tempdir().unwrap();
        let mut doc = editor_core::document::EditorDocument::default();
        doc.add_crease((0.1, 0.1), (0.9, 0.9), engine::planar::SegmentAssignment::Mountain)
            .unwrap()
            .unwrap();
        let bytes = formats::project::save_project("autosave", &doc, None).into_bytes();
        let ruta = escribir(t.path(), &bytes);

        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_non_send_resource(StoreClientRes::inline())
            .add_plugins((AppScreenPlugin, ProjectsPlugin));
        let fuentes = collect_sources(&[t.path().to_path_buf()]);
        start_migration_from(app.world_mut(), fuentes);
        for _ in 0..3 {
            app.update();
        }
        let avisos = app.world().resource::<ProjectsScreenRes>().notices().to_vec();
        assert_eq!(avisos.len(), 1, "{avisos:?}");
        assert!(avisos[0].text.contains("Recuperado") && avisos[0].open.is_some());
        assert_eq!(std::fs::read(&ruta).unwrap(), bytes, "el original NO se toca");
    }
}
