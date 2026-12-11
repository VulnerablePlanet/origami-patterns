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
fn el_resumen_de_un_archivo_de_arranque_viaja_con_el_proyecto_abierto() {
    use super::tests::pump;
    let (mut state, mut c) = con_hilo();
    state.import_batch(vec![fold("a.fold")], true, &mut c);
    hasta_terminar(&mut state, &mut c);
    state.open_after_import_if_ready(&mut c);
    let open = pump(&mut state, &mut c).expect("se abre");
    assert!(open.writable);
    let mensaje = open.message.expect("el resumen llega al editor");
    assert!(mensaje.contains("Se importó una copia de «a.fold»"), "{mensaje}");
    // Se entrega UNA vez: ni queda pendiente ni sale por el canal de los arrastres.
    assert_eq!(state.report_after_open, None);
    assert_eq!(state.take_import_report(), None);
}

#[test]
fn el_aviso_de_solo_lectura_va_primero_y_el_resumen_se_conserva() {
    use super::tests::pump;
    use project_store::block_on::block_on;
    use project_store::Locks;
    let (mut state, mut c) = con_hilo();
    state.import_batch(vec![fold("a.fold")], true, &mut c);
    hasta_terminar(&mut state, &mut c);
    let id = state.open_after_import.expect("se abre");
    let otra = c.inline_locks().unwrap().peer("otra ventana");
    block_on(otra.acquire(id)).unwrap().unwrap();
    state.open_after_import_if_ready(&mut c);
    let open = pump(&mut state, &mut c).expect("abre para mirar");
    assert!(!open.writable);
    let mensaje = open.message.expect("mensaje");
    let lectura = mensaje.find("solo lectura").expect("avisa de solo lectura");
    let resumen = mensaje.find("Se importó una copia de").expect("conserva el resumen");
    assert!(lectura < resumen, "el aviso de solo lectura va primero: {mensaje}");
}

#[test]
fn con_varios_archivos_el_resumen_no_se_filtra_al_proyecto_que_se_abre_a_mano() {
    use super::tests::pump;
    let (mut state, mut c) = con_hilo();
    state.import_batch(vec![fold("a.fold"), fold("b.fold")], true, &mut c);
    hasta_terminar(&mut state, &mut c);
    listed(&mut state, &mut c);
    assert_eq!(state.report_after_open, None, "no se abre ninguno: nadie recibe el resumen");
    let id = state.cards(UtcMillis(0))[0].id;
    assert!(state.open_project(id, &mut c));
    let open = pump(&mut state, &mut c).expect("se abre a mano");
    assert_eq!(open.message, None, "el resumen de varios se queda en la lista");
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
    // El aviso de a.fold ya lo retiro la importacion siguiente (E.1: solo vive el ultimo
    // lote); el resumen que viaja con la apertura dice a CUAL de los dos se abre.
    assert!(
        state.report_after_open.as_ref().is_some_and(|(_, t)| t.contains("copia de «a.fold»")),
        "se abre el de arranque (a.fold), no el arrastre: {:?}",
        state.report_after_open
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
