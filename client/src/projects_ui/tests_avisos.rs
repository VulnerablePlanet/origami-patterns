//! L19c LOW 5–8 y 10 sobre la pantalla de proyectos: los avisos no se acumulan, la
//! carga fallida se puede reintentar, un almacén mudo no deja «Abriendo…» eterno, los
//! avisos con «Deshacer» corren en las dos pantallas, y los casos de «ya no existe».

use super::tests::{client, existing, listed, pump};
use super::*;

// ---- Avisos de la lista: sin acumulación ----

#[test]
fn los_avisos_no_crecen_sin_limite_y_se_queda_el_mas_reciente() {
    let mut state = ProjectsScreenRes::default();
    for n in 0..40 {
        state.push_notice(Level::Warning, format!("aviso {n}"), None);
    }
    assert!(state.notices().len() <= MAX_NOTICES, "{}", state.notices().len());
    assert_eq!(state.notices().last().unwrap().text, "aviso 39");
}

#[test]
fn un_aviso_repetido_se_agrupa_en_vez_de_duplicarse() {
    let mut state = ProjectsScreenRes::default();
    state.push_failure("No se pudo leer tu lista de proyectos.", "x");
    state.push_failure("No se pudo leer tu lista de proyectos.", "x");
    state.push_failure("No se pudo leer tu lista de proyectos.", "x");
    assert_eq!(state.notices().len(), 1);
}

#[test]
fn los_avisos_informativos_caducan_y_los_de_error_se_quedan() {
    let mut state = ProjectsScreenRes::default();
    state.push_notice(Level::Info, "Se importó «A».", None);
    state.push_notice(Level::Error, "No se pudo importar B.", None);
    state.tick_notices(NOTICE_INFO_SECS - 1.0);
    assert_eq!(state.notices().len(), 2, "aún no caduca");
    state.tick_notices(2.0);
    assert_eq!(state.notices().len(), 1, "el informativo caducó");
    assert_eq!(state.notices()[0].level, Level::Error);
}

// ---- «Cargando tus proyectos…» con error y reintento ----

#[test]
fn si_la_lista_falla_deja_de_decir_cargando_y_ofrece_reintentar() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    state.visit(&mut c);
    // La respuesta de la lista es un error (disco que no contesta, carpeta ilegible…).
    let list = *state.tags.iter().find(|(_, t)| **t == Tag::List).unwrap().0;
    state.on_reply(
        &StoreEnvelope { id: list, result: Err(StoreError::Io("disco caído".into())) },
        &mut c,
    );
    assert!(state.load_failed());
    assert!(!state.is_loaded());
    // Reintentar vuelve a pedir la lista y quita el error.
    state.apply_intent(Intent::RetryList, 0.0, &mut c);
    assert!(!state.load_failed());
    pump(&mut state, &mut c);
    assert!(state.is_loaded());
}

// ---- Un almacén que no contesta no deja «Abriendo…» eterno ----

#[test]
fn si_el_almacen_no_contesta_abrir_termina_con_aviso_y_salida() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    assert!(state.open_project(id, &mut c));
    // No se entregan las respuestas: el hilo del almacén «murió».
    assert!(state.is_busy());
    state.tick_flow(FLOW_TIMEOUT_SECS - 1.0);
    assert!(state.is_busy(), "aún se espera");
    state.tick_flow(2.0);
    assert!(!state.is_busy(), "se acabó la espera: se puede volver a intentar");
    assert!(
        state.notices().iter().any(|n| n.text.contains("no responde")),
        "{:?}",
        state.notices()
    );
    // Si la respuesta llegara tarde, ya no mete al usuario en un proyecto que no pidió.
    assert!(pump(&mut state, &mut c).is_none());
}

#[test]
fn crear_sin_respuesta_tambien_termina() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    assert!(state.new_project(0.0, &mut c));
    state.tick_flow(FLOW_TIMEOUT_SECS + 1.0);
    assert!(!state.is_busy());
}

// ---- «Deshacer» ----

#[test]
fn deshacer_tras_purgar_el_proyecto_lo_dice_claro() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    state.delete_project(id, &mut c);
    pump(&mut state, &mut c);
    assert_eq!(state.toasts.items().len(), 1);
    // Otra ventana (o el plazo) lo purga para siempre.
    c.submit(StoreRequest::Purge { id });
    c.drain();
    let toast = state.toasts.items()[0].id;
    state.press_toast(toast, &mut c);
    pump(&mut state, &mut c);
    let aviso = state.notices().iter().map(|n| n.text.as_str()).collect::<Vec<_>>().join(" | ");
    assert!(
        aviso.contains("para siempre") && aviso.contains("Grulla"),
        "mensaje claro, no un error técnico: {aviso}"
    );
}

#[test]
fn abrir_algo_que_ya_no_existe_refresca_la_lista() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let id = existing(&mut c, "Grulla");
    listed(&mut state, &mut c);
    // Desaparece del almacén mientras la lista aún lo enseña.
    c.submit(StoreRequest::Trash { id });
    c.submit(StoreRequest::Purge { id });
    c.drain();
    assert!(state.open_project(id, &mut c));
    pump(&mut state, &mut c);
    assert!(state.list_stale, "la lista quedó vieja: hay que releerla");
    assert!(!state.is_busy());
}

// ---- El reloj corre en las dos pantallas ----

#[test]
fn los_avisos_con_deshacer_siguen_corriendo_en_el_editor() {
    let mut app = crate::app_screen::tests::app(); // arranca en el editor
    app.init_resource::<Time>().init_resource::<ProjectsScreenRes>();
    app.add_systems(Update, projects_clock);
    assert!(matches!(
        app.world().resource::<crate::app_screen::AppScreenRes>().screen(),
        crate::app_screen::AppScreen::Editor(_)
    ));
    let id = project_store::RandomIdsForTests::new(9);
    let id = project_store::IdSource::new_id(&id);
    app.world_mut().resource_mut::<ProjectsScreenRes>().toasts.push_undo("Se eliminó «X».", id);
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_secs_f32(crate::toasts::UNDO_SECS + 1.0));
    app.update();
    assert!(
        app.world().resource::<ProjectsScreenRes>().toasts.items().is_empty(),
        "el aviso caducó aunque no se esté en la lista"
    );
}

// ---- Errores de trabajo en segundo plano (el `init` del almacén) ----

#[test]
fn un_error_del_arranque_del_almacen_se_muestra() {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let env = StoreEnvelope {
        id: ReqId::BACKGROUND,
        result: Err(StoreError::Io("no se pudo barrer la carpeta".into())),
    };
    state.on_reply(&env, &mut c);
    let aviso = &state.notices()[0];
    assert!(aviso.text.contains("arrancar"), "{aviso:?}");
    assert!(aviso.details.as_deref().is_some_and(|d| d.contains("barrer")), "{aviso:?}");
    // Lo que sale bien en segundo plano no avisa de nada.
    let bien = StoreEnvelope {
        id: ReqId::BACKGROUND,
        result: Ok(StoreReply::MetaPersisted { written: 2 }),
    };
    state.on_reply(&bien, &mut c);
    assert_eq!(state.notices().len(), 1);
}
