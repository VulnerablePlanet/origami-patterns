//! LOW 2 (L19c): decodificar lo que se importa (PNG, PDF, SVG…) NO ocurre en el hilo
//! que pinta. `import_files` reparte el trabajo a un hilo y el sistema de sondeo lo
//! recoge; mientras tanto la lista dice que está importando. Y hay un tope de archivos
//! por lote: el resto se avisa, no se traga en silencio.

use super::tests::{client, listed};
use super::*;
use std::time::{Duration, Instant};

const FOLD: &str = r#"{"vertices_coords":[[0,0],[1,0],[1,1],[0,1]],"edges_vertices":[[0,1],[1,2],[2,3],[3,0],[0,2]],"edges_assignment":["B","B","B","B","V"]}"#;

fn fold(nombre: &str) -> IncomingFile {
    IncomingFile { name: nombre.into(), bytes: Ok(FOLD.as_bytes().to_vec()) }
}

/// Un estado cuyo planificador va en un HILO (como en la app real).
fn con_hilo() -> (ProjectsScreenRes, StoreClientRes) {
    let mut state = ProjectsScreenRes::default();
    state.use_planning_thread();
    (state, client())
}

/// Sondea hasta que acaba todo (el hilo + las respuestas del almacén) o se agota el tope.
fn hasta_terminar(state: &mut ProjectsScreenRes, c: &mut StoreClientRes) {
    let limite = Instant::now() + Duration::from_secs(20);
    while state.importing() > 0 && Instant::now() < limite {
        state.poll_planned(c);
        for e in c.drain() {
            state.on_reply(&e, c);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(state.importing(), 0, "la importación no terminó");
}

#[test]
fn importar_no_decodifica_ni_pide_nada_al_almacen_en_el_hilo_que_llama() {
    let (mut state, mut c) = con_hilo();
    state.import_files(vec![fold("a.fold"), fold("b.fold")], &mut c);
    assert_eq!(state.importing(), 2, "dos archivos en marcha");
    assert!(c.drain().is_empty(), "nada llega al almacén hasta que el hilo termina de decodificar");
    assert_eq!(state.importing_text().as_deref(), Some("Importando 2 archivos…"));
}

#[test]
fn lo_decodificado_por_el_hilo_acaba_creando_los_proyectos() {
    let (mut state, mut c) = con_hilo();
    state.import_files(vec![fold("a.fold"), fold("b.fold")], &mut c);
    hasta_terminar(&mut state, &mut c);
    listed(&mut state, &mut c);
    assert_eq!(state.cards(UtcMillis(0)).len(), 2);
    assert_eq!(state.importing_text(), None);
    assert!(
        state.notices().iter().any(|n| n.text.contains("Se importaron 2")),
        "{:?}",
        state.notices()
    );
}

#[test]
fn un_archivo_ilegible_o_invalido_se_cuenta_sin_parar_al_resto() {
    let (mut state, mut c) = con_hilo();
    let roto = IncomingFile { name: "roto.fold".into(), bytes: Ok(b"{ no es un patron".to_vec()) };
    let mal = IncomingFile { name: "carpeta".into(), bytes: Err("es una carpeta".into()) };
    state.import_files(vec![fold("a.fold"), roto, mal], &mut c);
    hasta_terminar(&mut state, &mut c);
    listed(&mut state, &mut c);
    assert_eq!(state.cards(UtcMillis(0)).len(), 1);
    assert!(state
        .notices()
        .iter()
        .any(|n| n.level == Level::Error && n.text.contains("2 archivos")));
}

#[test]
fn mas_archivos_que_el_tope_se_avisa_y_solo_se_importa_el_tope() {
    let (mut state, mut c) = con_hilo();
    let muchos: Vec<_> = (0..MAX_IMPORT_FILES + 5).map(|i| fold(&format!("p{i}.fold"))).collect();
    state.import_files(muchos, &mut c);
    assert_eq!(state.importing(), MAX_IMPORT_FILES);
    hasta_terminar(&mut state, &mut c);
    listed(&mut state, &mut c);
    assert_eq!(state.cards(UtcMillis(0)).len(), MAX_IMPORT_FILES);
    let aviso = state.notices().iter().find(|n| n.level == Level::Warning && n.text.contains("5"));
    assert!(
        aviso.is_some_and(|n| n.text.contains("solo")),
        "avisa del resto: {:?}",
        state.notices()
    );
}

// --- Argumentos de arranque (instalador-escritorio, lote 2, D5) ---------------------

#[test]
fn un_archivo_de_arranque_que_crea_un_proyecto_lo_deja_listo_para_abrir() {
    let (mut state, mut c) = con_hilo();
    state.import_batch(vec![fold("a.fold")], true, &mut c);
    hasta_terminar(&mut state, &mut c);
    let id = state.open_after_import.expect("un archivo y un proyecto: se abre");
    assert!(
        state.notices().iter().any(|n| n.text.contains("copia de «a.fold»")),
        "{:?}",
        state.notices()
    );
    state.open_after_import_if_ready(&mut c);
    assert_eq!(state.open_after_import, None, "se consume una sola vez");
    assert_eq!(state.flow, Flow::Opening(id), "empezo a abrirlo");
}

#[test]
fn varios_archivos_de_arranque_se_importan_sin_abrir_ninguno() {
    let (mut state, mut c) = con_hilo();
    state.import_batch(vec![fold("a.fold"), fold("b.fold")], true, &mut c);
    hasta_terminar(&mut state, &mut c);
    assert_eq!(state.open_after_import, None);
    state.open_after_import_if_ready(&mut c);
    assert_eq!(state.flow, Flow::Idle);
    assert!(state.notices().iter().any(|n| n.text.contains("Se importaron 2")));
}

#[test]
fn un_archivo_soltado_nunca_se_abre_solo() {
    let (mut state, mut c) = con_hilo();
    state.import_files(vec![fold("a.fold")], &mut c);
    hasta_terminar(&mut state, &mut c);
    assert_eq!(state.open_after_import, None, "el arrastre no pidio abrir");
}

#[test]
fn si_el_unico_archivo_de_arranque_falla_no_se_abre_nada() {
    let (mut state, mut c) = con_hilo();
    let roto = IncomingFile { name: "roto.cp".into(), bytes: Err("no se pudo leer".into()) };
    state.import_batch(vec![roto], true, &mut c);
    hasta_terminar(&mut state, &mut c);
    assert_eq!(state.open_after_import, None);
}

// --- El origen del lote viaja con los archivos (corrección del lote 2) ---------------

/// Causa raíz: `take_ready` fusionaba todos los lotes listos y la expectativa de «abrir
/// tras importar» se emparejaba por TAMAÑO. Con el lote del arranque (1 archivo) y un
/// arrastre (1 archivo) en el mismo drenaje llegaban 2 archivos, la expectativa no se
/// consumía y quedaba colgada: el SIGUIENTE arrastre de uno se habría abierto solo.
#[test]
fn un_arrastre_junto_al_arranque_no_deja_colgada_la_apertura_del_siguiente() {
    use crate::file_drop::{deliver_dropped, DropRes};
    use crate::folder_settings::{FolderEnv, FolderSettingsRes};
    use crate::launch_args::{dispatch_launch_args, LaunchArgsRes};

    let dir = tempfile::tempdir().unwrap();
    let escribir = |nombre: &str| {
        let p = dir.path().join(nombre);
        std::fs::write(&p, FOLD).unwrap();
        p
    };
    let (a, b, c) = (escribir("a.fold"), escribir("b.fold"), escribir("c.fold"));
    let env = FolderEnv {
        current_root: dir.path().join("raiz"),
        default_dir: None,
        config_dir: None,
        install_dir: std::path::PathBuf::new(),
    };
    let mut state = ProjectsScreenRes::default();
    state.use_planning_thread();
    let mut app = App::new();
    app.insert_resource(LaunchArgsRes::new(vec![a]))
        .insert_resource(FolderSettingsRes::new(env, None))
        .init_resource::<DropRes>()
        .insert_resource(state)
        .add_systems(Update, dispatch_launch_args);
    app.world_mut().insert_non_send_resource(client());
    app.update(); // despacha el lote de arranque (a.fold) y empieza a leerlo

    // Un arrastre de UN archivo; esperamos a que ambos lotes estén listos en el canal.
    app.world().resource::<DropRes>().start_reading(vec![b]);
    std::thread::sleep(Duration::from_millis(500));
    app.add_systems(Update, deliver_dropped);
    app.update(); // un solo drenaje con los dos lotes
    terminar_en_app(&mut app);

    let state = app.world().resource::<ProjectsScreenRes>();
    assert!(state.open_after_import.is_some(), "el lote de ARRANQUE de un archivo se abre");
    assert!(
        state.notices().iter().any(|n| n.text.contains("copia de «a.fold»")),
        "se abre el de arranque (a.fold), no el arrastre: {:?}",
        state.notices()
    );
    assert!(
        !state.notices().iter().any(|n| n.text.contains("copia de «b.fold»")),
        "el arrastre NO se abre solo: {:?}",
        state.notices()
    );

    // Un arrastre posterior de UN archivo tampoco se abre solo.
    app.world_mut().resource_mut::<ProjectsScreenRes>().open_after_import = None;
    app.world().resource::<DropRes>().start_reading(vec![c]);
    std::thread::sleep(Duration::from_millis(500));
    app.update();
    terminar_en_app(&mut app);
    let state = app.world().resource::<ProjectsScreenRes>();
    assert_eq!(state.open_after_import, None, "una expectativa colgada abrio el arrastre");
}

/// Sondea el planificador y las respuestas del almacén de una `App` hasta terminar.
fn terminar_en_app(app: &mut App) {
    app.world_mut().resource_scope(|world, mut state: Mut<ProjectsScreenRes>| {
        let mut c = world.non_send_resource_mut::<StoreClientRes>();
        hasta_terminar(&mut state, &mut c);
    });
}
