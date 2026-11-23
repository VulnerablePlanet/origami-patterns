//! Archivos recibidos como argumentos de arranque (change `instalador-escritorio`,
//! lote 2): doble clic en un `.origami`, «Abrir con…» o `origami-patterns archivo`.
//!
//! La lógica (extraer rutas, clasificar, decidir qué abrir) es PURA y se prueba sin
//! ventana. La E/S (existencia de archivos, canonicalización de rutas) vive en
//! [`resolve_targets`] y [`files_from_args`] (esta solo pregunta si el archivo existe);
//! el sistema [`dispatch_launch_args`] es el único que toca la aplicación.
//!
//! Solo escritorio: la web no recibe argumentos.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use project_store::store::PROJECT_FILE;
use project_store::ProjectId;

use crate::file_drop::DropRes;
use crate::folder_settings::FolderSettingsRes;
use crate::project_store::StoreClientRes;
pub use crate::projects_ui::decide_abrir_tras_importar;
use crate::projects_ui::{Level, ProjectsScreenRes};

/// Extensiones que se aceptan por argumento (spec `desktop-launch`).
pub const LAUNCH_EXTENSIONS: [&str; 5] = ["origami", "cp", "fold", "svg", "pdf"];

/// Lo que salió de los argumentos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchFiles {
    /// Archivos existentes con extensión soportada, en el orden recibido.
    pub paths: Vec<PathBuf>,
    /// Argumentos que no son banderas y se descartaron (no existen o no se soportan).
    pub ignored: Vec<String>,
}

/// ¿Tiene la ruta una extensión soportada (sin distinguir mayúsculas)?
fn has_supported_extension(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| LAUNCH_EXTENSIONS.iter().any(|s| s.eq_ignore_ascii_case(e)))
}

/// Decodifica `%XX`. `None` si el resultado no es UTF-8 o hay un `%` mal formado.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = text.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// `file:///C:/a%20b.cp` → `C:/a b.cp`; `file:///home/x.cp` → `/home/x.cp`.
fn path_from_file_url(arg: &str) -> Option<PathBuf> {
    let rest = arg.strip_prefix("file://")?;
    // `file://localhost/ruta` es la misma ruta que `file:///ruta`.
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let decoded = percent_decode(rest)?;
    // En Windows la ruta viene como `/C:/...`: se quita la barra inicial.
    let b = decoded.as_bytes();
    let windows_drive = b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':';
    let path = if windows_drive { &decoded[1..] } else { decoded.as_str() };
    Some(PathBuf::from(path))
}

/// Extrae los archivos de los argumentos del proceso (`std::env::args_os()`).
///
/// Ignora `argv[0]`, las banderas (`-…`, incluidas las `--appimage-*` del AppImage y
/// `--`), acepta URL `file://` (las que entrega `%U` de un `.desktop`) y rutas con
/// espacios, y NUNCA entra en pánico con argumentos que no son UTF-8.
pub fn files_from_args<I: IntoIterator<Item = OsString>>(args: I) -> LaunchFiles {
    let mut out = LaunchFiles::default();
    for arg in args.into_iter().skip(1) {
        let text = arg.to_string_lossy();
        if text.starts_with('-') {
            continue;
        }
        let path = match arg.to_str() {
            Some(s) if s.starts_with("file://") => match path_from_file_url(s) {
                Some(p) => p,
                None => {
                    out.ignored.push(text.into_owned());
                    continue;
                }
            },
            _ => PathBuf::from(&arg),
        };
        if has_supported_extension(&path) && path.is_file() {
            out.paths.push(path);
        } else {
            out.ignored.push(text.into_owned());
        }
    }
    out
}

/// Qué hay que hacer con un archivo recibido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchTarget {
    /// Un proyecto de la carpeta configurada: se abre.
    OpenProject(ProjectId),
    /// Cualquier otro archivo: se importa por la tubería del arrastre.
    Import(PathBuf),
}

/// Clasifica un archivo YA canonicalizado frente a la raíz YA canonicalizada.
///
/// Es «dentro» solo si es `<raíz>/<uuid-v4>/project.origami` (la carpeta del proyecto,
/// hija DIRECTA de la raíz; `ProjectId::parse` es la barrera contra rutas raras).
pub fn classify(file_canon: &Path, root_canon: &Path) -> LaunchTarget {
    let inside = (|| {
        if file_canon.file_name()? != PROJECT_FILE {
            return None;
        }
        let dir = file_canon.parent()?;
        if dir.parent()? != root_canon {
            return None;
        }
        ProjectId::parse(dir.file_name()?.to_str()?).ok()
    })();
    match inside {
        Some(id) => LaunchTarget::OpenProject(id),
        None => LaunchTarget::Import(file_canon.to_path_buf()),
    }
}

/// Lo que hay que hacer con todo el lote de argumentos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchPlan {
    /// El proyecto que se abre ya (solo si el lote es un único `.origami` de la raíz).
    pub open: Option<ProjectId>,
    /// Proyectos de la raíz de un lote de varios: se avisan con enlace, no se abren.
    pub listed: Vec<ProjectId>,
    /// Archivos que se importan.
    pub imports: Vec<PathBuf>,
    /// Abrir el proyecto resultante al terminar la importación (D5: lote de UN archivo).
    pub open_after_import: bool,
}

/// Decide qué hacer con los objetivos de un lote.
pub fn plan_launch(targets: Vec<LaunchTarget>) -> LaunchPlan {
    let single = targets.len() == 1;
    let mut plan = LaunchPlan::default();
    for target in targets {
        match target {
            LaunchTarget::OpenProject(id) if single => plan.open = Some(id),
            LaunchTarget::OpenProject(id) => plan.listed.push(id),
            LaunchTarget::Import(path) => plan.imports.push(path),
        }
    }
    plan.open_after_import = single && !plan.imports.is_empty();
    plan
}

/// Canonicaliza (adaptador: toca el disco) y clasifica. Un archivo que no se puede
/// canonicalizar se importa tal cual: la tubería de lectura dirá por qué falla.
pub fn resolve_targets(files: &[PathBuf], root: &Path) -> Vec<LaunchTarget> {
    let root_canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    files
        .iter()
        .map(|f| match f.canonicalize() {
            Ok(canon) => classify(&canon, &root_canon),
            Err(_) => LaunchTarget::Import(f.clone()),
        })
        .collect()
}

/// Los archivos recibidos al arrancar, hasta que se despachan (una sola vez).
#[derive(Resource, Debug, Default)]
pub struct LaunchArgsRes {
    files: Option<Vec<PathBuf>>,
}

impl LaunchArgsRes {
    pub fn new(files: Vec<PathBuf>) -> Self {
        LaunchArgsRes { files: (!files.is_empty()).then_some(files) }
    }

    /// Lo que queda por despachar.
    pub fn pending(&self) -> usize {
        self.files.as_ref().map_or(0, Vec::len)
    }
}

/// Despacha los argumentos UNA vez, cuando ya hay almacén y raíz resuelta.
pub fn dispatch_launch_args(
    mut args: ResMut<LaunchArgsRes>,
    mut state: ResMut<ProjectsScreenRes>,
    drop: Res<DropRes>,
    folder: Option<Res<FolderSettingsRes>>,
    client: Option<NonSendMut<StoreClientRes>>,
) {
    if args.files.is_none() {
        return;
    }
    let (Some(mut client), Some(folder)) = (client, folder) else { return };
    let Some(files) = args.files.take() else { return };
    let targets = resolve_targets(&files, &folder.env().current_root);
    let plan = plan_launch(targets);
    for id in &plan.listed {
        let text =
            "Ese proyecto ya está en tu carpeta; no se abre porque llegaron varios archivos.";
        state.push_notice(Level::Info, text, Some(*id));
    }
    if let Some(id) = plan.open {
        if !state.open_project(id, &mut client) {
            state.push_notice(Level::Warning, "No se pudo abrir el proyecto indicado.", None);
        }
    }
    if !plan.imports.is_empty() {
        drop.start_reading_launch(plan.imports, plan.open_after_import);
    }
}

/// Abre el proyecto que una importación del arranque dejó listo (D5).
pub fn open_after_import(
    mut state: ResMut<ProjectsScreenRes>,
    client: Option<NonSendMut<StoreClientRes>>,
) {
    let Some(mut client) = client else { return };
    state.open_after_import_if_ready(&mut client);
}

pub struct LaunchArgsPlugin;

impl Plugin for LaunchArgsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LaunchArgsRes>()
            .add_systems(Update, (dispatch_launch_args, open_after_import).chain());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn crear(dir: &Path, nombre: &str) -> PathBuf {
        let p = dir.join(nombre);
        std::fs::write(&p, b"x").unwrap();
        p
    }

    #[test]
    fn argumentos_mixtos_devuelven_solo_los_existentes_soportados_en_orden() {
        let dir = tempfile::tempdir().unwrap();
        let a = crear(dir.path(), "a.cp");
        let c = crear(dir.path(), "c.origami");
        let _b = crear(dir.path(), "b.txt");
        let args = vec![
            OsString::from("origami-patterns"),
            OsString::from("--x"),
            a.clone().into_os_string(),
            dir.path().join("b.txt").into_os_string(),
            c.clone().into_os_string(),
            dir.path().join("no_existe.fold").into_os_string(),
        ];
        let out = files_from_args(args);
        assert_eq!(out.paths, vec![a, c]);
        assert_eq!(out.ignored.len(), 2, "{:?}", out.ignored);
    }

    #[test]
    fn solo_argv0_es_arranque_normal() {
        assert_eq!(files_from_args(os(&["origami-patterns"])), LaunchFiles::default());
        assert_eq!(files_from_args(Vec::<OsString>::new()), LaunchFiles::default());
    }

    #[test]
    fn las_banderas_del_appimage_y_el_doble_guion_se_ignoran_sin_ruido() {
        let out =
            files_from_args(os(&["x", "--appimage-extract", "--appimage-offset", "--", "-v"]));
        assert_eq!(out, LaunchFiles::default());
    }

    #[test]
    fn la_extension_no_distingue_mayusculas() {
        let dir = tempfile::tempdir().unwrap();
        let f = crear(dir.path(), "Dibujo.FOLD");
        let out = files_from_args(vec![OsString::from("x"), f.clone().into_os_string()]);
        assert_eq!(out.paths, vec![f]);
    }

    #[test]
    fn rutas_con_espacios_llegan_enteras() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("mi carpeta");
        std::fs::create_dir(&sub).unwrap();
        let f = crear(&sub, "mi patron.cp");
        let out = files_from_args(vec![OsString::from("x"), f.clone().into_os_string()]);
        assert_eq!(out.paths, vec![f]);
    }

    #[test]
    fn url_file_se_decodifica_con_porcentajes_y_espacios() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("mi carpeta");
        std::fs::create_dir(&sub).unwrap();
        let f = crear(&sub, "mi patron.cp");
        // Construye la URL como la hace un gestor de archivos: barras y `%20`.
        let ruta = f.to_string_lossy().replace('\\', "/").replace(' ', "%20");
        let url = if ruta.starts_with('/') {
            format!("file://{ruta}")
        } else {
            format!("file:///{ruta}")
        };
        let out = files_from_args(vec![OsString::from("x"), OsString::from(url)]);
        assert_eq!(out.paths.len(), 1, "{:?}", out);
        assert_eq!(out.paths[0].canonicalize().unwrap(), f.canonicalize().unwrap());
    }

    #[test]
    fn url_file_malformada_se_ignora() {
        let out = files_from_args(os(&["x", "file:///a%zz.cp", "file://%ff%fe.cp"]));
        assert!(out.paths.is_empty());
        assert_eq!(out.ignored.len(), 2);
    }

    #[test]
    fn la_letra_de_unidad_de_una_url_de_windows_pierde_la_barra_inicial() {
        assert_eq!(
            path_from_file_url("file:///C:/Users/a%20b/x.cp"),
            Some(PathBuf::from("C:/Users/a b/x.cp"))
        );
        assert_eq!(path_from_file_url("file:///home/x.cp"), Some(PathBuf::from("/home/x.cp")));
    }

    #[test]
    fn argumentos_que_no_son_utf8_no_entran_en_panico() {
        #[cfg(unix)]
        let raro = {
            use std::os::unix::ffi::OsStringExt;
            OsString::from_vec(vec![b'a', 0xFF, b'.', b'c', b'p'])
        };
        #[cfg(windows)]
        let raro = {
            use std::os::windows::ffi::OsStringExt;
            OsString::from_wide(&[0x61, 0xD800, 0x2E, 0x63, 0x70])
        };
        let out = files_from_args(vec![OsString::from("x"), raro]);
        assert!(out.paths.is_empty());
        assert_eq!(out.ignored.len(), 1);
    }

    fn id() -> ProjectId {
        use project_store::{IdSource, RandomIdsForTests};
        RandomIdsForTests::new(7).new_id()
    }

    #[test]
    fn classify_dentro_de_la_raiz_abre_el_proyecto() {
        let raiz = Path::new("/r");
        let id = id();
        let f = raiz.join(id.as_dir_name()).join("project.origami");
        assert_eq!(classify(&f, raiz), LaunchTarget::OpenProject(id));
    }

    #[test]
    fn classify_carpeta_con_uuid_invalido_o_con_puntos_es_importacion() {
        let raiz = Path::new("/r");
        for dir in ["plegado", "..", "ABCDEF00-0000-4000-8000-000000000000"] {
            let f = raiz.join(dir).join("project.origami");
            assert_eq!(classify(&f, raiz), LaunchTarget::Import(f.clone()), "{dir}");
        }
    }

    #[test]
    fn classify_nieta_de_la_raiz_y_otro_nombre_y_fuera_son_importacion() {
        let raiz = Path::new("/r");
        let id = id();
        let nieta = raiz.join("a").join(id.as_dir_name()).join("project.origami");
        let otro_nombre = raiz.join(id.as_dir_name()).join("otro.origami");
        let fuera = Path::new("/otra").join(id.as_dir_name()).join("project.origami");
        for f in [nieta, otro_nombre, fuera] {
            assert_eq!(classify(&f, raiz), LaunchTarget::Import(f.clone()));
        }
    }

    #[test]
    fn resolve_targets_canoniza_el_punto_punto_y_decide_igual_que_la_ruta_directa() {
        let dir = tempfile::tempdir().unwrap();
        let raiz = dir.path().join("raiz");
        let id = id();
        let carpeta = raiz.join(id.as_dir_name());
        std::fs::create_dir_all(&carpeta).unwrap();
        std::fs::create_dir_all(raiz.join("x")).unwrap();
        let f = crear(&carpeta, "project.origami");
        let torcida = raiz.join("x").join("..").join(id.as_dir_name()).join("project.origami");
        assert_eq!(resolve_targets(&[f], &raiz), vec![LaunchTarget::OpenProject(id)]);
        assert_eq!(resolve_targets(&[torcida], &raiz), vec![LaunchTarget::OpenProject(id)]);
    }

    #[test]
    fn resolve_targets_de_un_archivo_inexistente_lo_deja_para_importar() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("no_esta.cp");
        assert_eq!(
            resolve_targets(std::slice::from_ref(&f), dir.path()),
            vec![LaunchTarget::Import(f)]
        );
    }

    #[test]
    fn decide_abrir_solo_con_un_archivo_y_un_proyecto() {
        assert!(decide_abrir_tras_importar(1, 1));
        assert!(!decide_abrir_tras_importar(1, 0), "el unico archivo fallo");
        assert!(!decide_abrir_tras_importar(2, 2), "varios: se queda en la lista");
        assert!(!decide_abrir_tras_importar(2, 1));
        assert!(!decide_abrir_tras_importar(0, 0));
    }

    #[test]
    fn plan_un_origami_de_la_raiz_se_abre() {
        let id = id();
        let plan = plan_launch(vec![LaunchTarget::OpenProject(id)]);
        assert_eq!(plan, LaunchPlan { open: Some(id), ..Default::default() });
    }

    #[test]
    fn plan_un_solo_archivo_externo_se_importa_y_se_abre_despues() {
        let plan = plan_launch(vec![LaunchTarget::Import("a.cp".into())]);
        assert_eq!(plan.imports, vec![PathBuf::from("a.cp")]);
        assert!(plan.open_after_import);
        assert_eq!(plan.open, None);
    }

    #[test]
    fn plan_varios_archivos_no_abre_nada_y_avisa_los_proyectos_de_la_raiz() {
        let id = id();
        let plan = plan_launch(vec![
            LaunchTarget::Import("a.cp".into()),
            LaunchTarget::OpenProject(id),
            LaunchTarget::Import("b.fold".into()),
        ]);
        assert_eq!(plan.open, None);
        assert_eq!(plan.listed, vec![id]);
        assert_eq!(plan.imports.len(), 2);
        assert!(!plan.open_after_import);
    }

    #[test]
    fn plan_sin_objetivos_es_arranque_normal() {
        assert_eq!(plan_launch(Vec::new()), LaunchPlan::default());
    }

    // --- El sistema `dispatch_launch_args` (adaptador) ---------------------------------

    fn app_de_arranque(raiz: &Path, archivos: Vec<PathBuf>) -> App {
        use crate::folder_settings::FolderEnv;
        let env = FolderEnv {
            current_root: raiz.to_path_buf(),
            default_dir: None,
            config_dir: None,
            install_dir: PathBuf::new(),
        };
        let mut app = App::new();
        app.insert_resource(LaunchArgsRes::new(archivos))
            .insert_resource(FolderSettingsRes::new(env, None))
            .init_resource::<DropRes>()
            .init_resource::<ProjectsScreenRes>()
            .add_systems(Update, dispatch_launch_args);
        app
    }

    #[test]
    fn el_despacho_espera_al_almacen_y_solo_ocurre_una_vez() {
        let dir = tempfile::tempdir().unwrap();
        let f = crear(dir.path(), "a.cp");
        let mut app = app_de_arranque(&dir.path().join("raiz"), vec![f]);
        app.update(); // sin StoreClientRes
        assert_eq!(app.world().resource::<LaunchArgsRes>().pending(), 1, "se perdio sin cliente");
        app.world_mut().insert_non_send_resource(StoreClientRes::inline());
        app.update();
        assert_eq!(app.world().resource::<LaunchArgsRes>().pending(), 0);
        app.update(); // no vuelve a despachar
        let drop = app.world().resource::<DropRes>();
        let limite = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut leidos = Vec::new();
        while leidos.is_empty() && std::time::Instant::now() < limite {
            leidos.extend(drop.take_ready());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(leidos.len(), 1, "exactamente una lectura");
        assert_eq!(leidos[0].origin, crate::file_drop::BatchOrigin::Launch { open_after: true });
        assert_eq!(leidos[0].files[0].name, "a.cp");
    }

    #[test]
    fn un_origami_de_la_raiz_abre_el_proyecto_con_el_camino_existente() {
        let dir = tempfile::tempdir().unwrap();
        let raiz = dir.path().join("raiz");
        let id = id();
        let carpeta = raiz.join(id.as_dir_name());
        std::fs::create_dir_all(&carpeta).unwrap();
        let f = crear(&carpeta, "project.origami");
        let mut app = app_de_arranque(&raiz, vec![f]);
        app.world_mut().insert_non_send_resource(StoreClientRes::inline());
        app.update();
        // El almacen en memoria no conoce ese id: el intento de abrir llega a `Acquire`.
        assert!(app.world().resource::<ProjectsScreenRes>().is_busy(), "no empezo a abrirlo");
        assert!(app.world().resource::<DropRes>().take_ready().is_empty(), "no se importa");
    }
}
