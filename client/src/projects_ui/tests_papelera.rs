//! La máquina de estados de la papelera: eliminar con «Deshacer», la vista
//! «Papelera», eliminar definitivamente y vaciar (T15.2 / T15.3). Sin egui.

use super::tests::{client, existing, listed, pump};
use super::*;
use crate::toasts::{ToastAction, UNDO_SECS};
use project_store::block_on::block_on;
use project_store::{VPath, Vfs};

fn nombres(state: &ProjectsScreenRes) -> Vec<String> {
    let mut v: Vec<_> = state.cards(UtcMillis(0)).into_iter().map(|c| c.name).collect();
    v.sort();
    v
}

/// Lo que el almacén tiene de verdad (no lo que cree el estado): (nombre, ¿en papelera?).
fn en_el_almacen(c: &mut StoreClientRes) -> Vec<(String, bool)> {
    c.submit(StoreRequest::List);
    let Ok(StoreReply::Listed(lista)) = c.drain().pop().unwrap().result else { panic!("List") };
    let mut v: Vec<_> = lista
        .iter()
        .map(|p| (p.meta.name.as_str().to_string(), p.meta.trashed_at.is_some()))
        .collect();
    v.sort();
    v
}

/// Marca un proyecto como eliminado hace `dias` días (sin pasar por el reloj).
fn eliminado_hace(c: &mut StoreClientRes, id: ProjectId, dias: i64) {
    let path = VPath::root().join(&id.as_dir_name()).unwrap().join("meta.json").unwrap();
    let vfs = c.inline_store().unwrap().vfs();
    let bytes = block_on(vfs.read(&path)).unwrap().unwrap().unwrap();
    let mut meta: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let ahora =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()
            as i64;
    meta["trashed_at"] = serde_json::json!(ahora - dias * 86_400_000);
    block_on(vfs.write_atomic(&path, serde_json::to_string(&meta).unwrap().as_bytes()))
        .unwrap()
        .unwrap();
}

fn tres() -> (ProjectsScreenRes, StoreClientRes, [ProjectId; 3]) {
    let (mut state, mut c) = (ProjectsScreenRes::default(), client());
    let ids = [existing(&mut c, "Grulla"), existing(&mut c, "Rana"), existing(&mut c, "Barco")];
    listed(&mut state, &mut c);
    (state, c, ids)
}

#[test]
fn eliminar_va_a_la_papelera_sin_dialogo_y_ofrece_deshacer() {
    let (mut state, mut c, [grulla, ..]) = tres();
    assert!(state.delete_project(grulla, &mut c));
    assert!(state.confirming().is_none(), "sin diálogo");
    pump(&mut state, &mut c);
    assert_eq!(nombres(&state), ["Barco", "Rana"], "sale de la lista");
    assert!(en_el_almacen(&mut c).contains(&("Grulla".to_string(), true)));
    let toasts = state.toasts.items();
    assert_eq!(toasts.len(), 1);
    assert!(toasts[0].text.contains("Grulla"), "{}", toasts[0].text);
    assert_eq!(toasts[0].action, Some(ToastAction::Undo(grulla)));
}

#[test]
fn deshacer_lo_devuelve_a_la_lista_y_solo_una_vez() {
    let (mut state, mut c, [grulla, ..]) = tres();
    state.delete_project(grulla, &mut c);
    pump(&mut state, &mut c);
    let toast = state.toasts.items()[0].id;
    state.press_toast(toast, &mut c);
    pump(&mut state, &mut c);
    assert_eq!(nombres(&state), ["Barco", "Grulla", "Rana"]);
    assert!(en_el_almacen(&mut c).iter().all(|(_, en_papelera)| !en_papelera));
    // Un segundo clic en el mismo aviso no pide otro restore.
    state.press_toast(toast, &mut c);
    assert!(c.drain().is_empty(), "el aviso ya se consumió");
}

#[test]
fn varias_eliminaciones_acumulan_avisos_y_cada_deshacer_es_suyo() {
    let (mut state, mut c, [grulla, rana, _]) = tres();
    state.delete_project(grulla, &mut c);
    state.delete_project(rana, &mut c);
    pump(&mut state, &mut c);
    assert_eq!(state.toasts.items().len(), 2);
    let de_rana =
        state.toasts.items().iter().find(|t| t.action == Some(ToastAction::Undo(rana))).unwrap().id;
    state.press_toast(de_rana, &mut c);
    pump(&mut state, &mut c);
    assert_eq!(nombres(&state), ["Barco", "Rana"], "solo volvió Rana");
    assert_eq!(state.toasts.items().len(), 1, "el de Grulla sigue disponible");
}

/// «Cerrar durante los 8 s»: el aviso caduca y nadie lo deshizo; el proyecto SIGUE
/// en la papelera (la eliminación nunca esperó a nada).
#[test]
fn si_se_cierra_durante_los_8_segundos_sigue_en_la_papelera() {
    let (mut state, mut c, [grulla, ..]) = tres();
    state.delete_project(grulla, &mut c);
    pump(&mut state, &mut c);
    // En el almacén ya estaba en la papelera ANTES de que corra ningún segundo.
    assert!(en_el_almacen(&mut c).contains(&("Grulla".to_string(), true)));
    state.toasts.tick(UNDO_SECS / 2.0, &[]);
    assert_eq!(state.toasts.items().len(), 1);
    state.toasts.tick(UNDO_SECS, &[]);
    assert!(state.toasts.items().is_empty());
    assert!(en_el_almacen(&mut c).contains(&("Grulla".to_string(), true)), "sigue en la papelera");
}

#[test]
fn eliminar_algo_que_ya_no_existe_avisa_y_no_ofrece_deshacer() {
    let (mut state, mut c, [grulla, ..]) = tres();
    c.submit(StoreRequest::Trash { id: grulla });
    c.submit(StoreRequest::Purge { id: grulla });
    c.drain();
    state.delete_project(grulla, &mut c);
    pump(&mut state, &mut c);
    assert!(state.toasts.items().is_empty());
    assert!(state.notices().iter().any(|n| n.level == Level::Error));
}

#[test]
fn no_se_elimina_el_proyecto_que_se_esta_abriendo() {
    let (mut state, mut c, [grulla, ..]) = tres();
    assert!(state.open_project(grulla, &mut c));
    assert!(!state.delete_project(grulla, &mut c));
    pump(&mut state, &mut c);
    assert!(en_el_almacen(&mut c).iter().all(|(_, en_papelera)| !en_papelera));
}

#[test]
fn abrir_la_papelera_purga_lo_vencido_y_enseña_el_resto_con_sus_dias() {
    let (mut state, mut c, [grulla, rana, barco]) = tres();
    for id in [grulla, rana, barco] {
        c.submit(StoreRequest::Trash { id });
    }
    c.drain();
    eliminado_hace(&mut c, grulla, 31); // vencido
    eliminado_hace(&mut c, rana, 10);
    state.show_trash(&mut c);
    pump(&mut state, &mut c);
    assert_eq!(state.view(), ListView::Trash);
    let filas = state.trash_rows(now_ms());
    let nombres: Vec<_> = filas.iter().map(|f| f.name.as_str()).collect();
    assert!(!nombres.contains(&"Grulla"), "lo vencido se purgó al abrir: {nombres:?}");
    assert!(nombres.contains(&"Rana") && nombres.contains(&"Barco"));
    let rana = filas.iter().find(|f| f.name == "Rana").unwrap();
    assert_eq!(rana.days_left, 20);
    assert_eq!(en_el_almacen(&mut c).len(), 2, "Grulla desapareció de verdad");
}

#[test]
fn restaurar_desde_la_papelera_lo_devuelve_a_la_lista() {
    let (mut state, mut c, [grulla, ..]) = tres();
    state.delete_project(grulla, &mut c);
    pump(&mut state, &mut c);
    state.show_trash(&mut c);
    pump(&mut state, &mut c);
    assert_eq!(state.trash_rows(now_ms()).len(), 1);
    state.restore_project(grulla, &mut c);
    pump(&mut state, &mut c);
    assert!(state.trash_rows(now_ms()).is_empty());
    state.show_projects();
    assert_eq!(state.view(), ListView::Projects);
    assert_eq!(nombres(&state), ["Barco", "Grulla", "Rana"]);
}

#[test]
fn eliminar_definitivamente_pide_confirmacion_y_cancelar_no_borra() {
    let (mut state, mut c, [grulla, ..]) = tres();
    state.delete_project(grulla, &mut c);
    pump(&mut state, &mut c);
    state.show_trash(&mut c);
    pump(&mut state, &mut c);
    state.ask_purge(grulla);
    assert_eq!(
        state.confirming(),
        Some(&Confirm::Purge { id: grulla, name: "Grulla".into(), elsewhere: false })
    );
    assert!(c.drain().is_empty(), "preguntar no pide nada al almacén");
    state.confirm_no();
    assert!(state.confirming().is_none());
    assert_eq!(en_el_almacen(&mut c).len(), 3, "no se borró nada");
}

#[test]
fn confirmar_borra_para_siempre_solo_ese_proyecto() {
    let (mut state, mut c, [grulla, rana, _]) = tres();
    state.delete_project(grulla, &mut c);
    state.delete_project(rana, &mut c);
    pump(&mut state, &mut c);
    state.show_trash(&mut c);
    pump(&mut state, &mut c);
    state.ask_purge(grulla);
    state.confirm_yes(&mut c);
    pump(&mut state, &mut c);
    assert!(state.confirming().is_none());
    let filas: Vec<_> = state.trash_rows(now_ms()).into_iter().map(|f| f.name).collect();
    assert_eq!(filas, ["Rana"]);
    let almacen = en_el_almacen(&mut c);
    assert_eq!(almacen.len(), 2);
    assert!(!almacen.iter().any(|(n, _)| n == "Grulla"));
}

#[test]
fn vaciar_la_papelera_borra_todo_lo_eliminado_y_nada_mas() {
    let (mut state, mut c, [grulla, rana, _]) = tres();
    state.delete_project(grulla, &mut c);
    state.delete_project(rana, &mut c);
    pump(&mut state, &mut c);
    state.show_trash(&mut c);
    pump(&mut state, &mut c);
    state.ask_empty_trash();
    assert_eq!(state.confirming(), Some(&Confirm::EmptyTrash { count: 2, elsewhere: 0 }));
    assert_eq!(en_el_almacen(&mut c).len(), 3, "preguntar no borra");
    state.confirm_yes(&mut c);
    pump(&mut state, &mut c);
    assert!(state.trash_rows(now_ms()).is_empty());
    assert_eq!(en_el_almacen(&mut c), [("Barco".to_string(), false)], "el activo queda");
    assert!(state.notices().is_empty(), "y no se intentó borrar el activo: {:?}", state.notices());
}

#[test]
fn vaciar_una_papelera_vacia_no_pregunta() {
    let (mut state, mut c, _) = tres();
    state.show_trash(&mut c);
    pump(&mut state, &mut c);
    state.ask_empty_trash();
    assert!(state.confirming().is_none());
}

#[test]
fn exportar_desde_la_papelera_entrega_el_archivo_guardado() {
    let (mut state, mut c, [grulla, ..]) = tres();
    state.delete_project(grulla, &mut c);
    pump(&mut state, &mut c);
    state.export_project(grulla, &mut c);
    pump(&mut state, &mut c);
    let (file_name, bytes) = state.take_export().expect("hay export");
    assert_eq!(file_name, "Grulla.origami");
    c.submit(StoreRequest::Export { id: grulla });
    let Ok(StoreReply::Exported(en_disco)) = c.drain().pop().unwrap().result else {
        panic!("Exported")
    };
    assert_eq!(bytes, en_disco);
    assert!(state.take_export().is_none(), "se entrega una vez");
}

/// Borrar para siempre solo existe para lo que ya está en la papelera: un proyecto
/// activo no se puede purgar por esta vía.
#[test]
fn no_se_puede_pedir_borrar_para_siempre_un_proyecto_activo() {
    let (mut state, mut c, [grulla, ..]) = tres();
    state.ask_purge(grulla);
    assert!(state.confirming().is_none());
    state.confirm_yes(&mut c);
    assert!(c.drain().is_empty());
}

// ---- Peticiones del usuario (botones y teclas) ----

const SUPR: ListKeys = ListKeys { delete: true, f2: false };

#[test]
fn supr_elimina_la_tarjeta_con_el_foco_solo_en_la_lista() {
    let id = existing(&mut client(), "x");
    assert_eq!(key_intent(ListView::Projects, Some(id), SUPR, false), Some(Intent::Delete(id)));
    assert_eq!(key_intent(ListView::Projects, None, SUPR, false), None, "sin tarjeta con foco");
    assert_eq!(
        key_intent(ListView::Projects, Some(id), ListKeys::default(), false),
        None,
        "sin pulsar"
    );
    assert_eq!(key_intent(ListView::Trash, Some(id), SUPR, false), None, "en la papelera, no");
}

#[test]
fn las_peticiones_del_usuario_se_ejecutan_en_el_estado() {
    let (mut state, mut c, [grulla, ..]) = tres();
    state.apply_intent(Intent::Delete(grulla), 0.0, &mut c);
    pump(&mut state, &mut c);
    assert_eq!(nombres(&state), ["Barco", "Rana"]);
    let toast = state.toasts.items()[0].id;
    state.apply_intent(Intent::UndoToast(toast), 0.0, &mut c);
    pump(&mut state, &mut c);
    assert_eq!(nombres(&state), ["Barco", "Grulla", "Rana"]);
    state.apply_intent(Intent::Delete(grulla), 0.0, &mut c);
    pump(&mut state, &mut c);
    state.apply_intent(Intent::ShowTrash, 0.0, &mut c);
    pump(&mut state, &mut c);
    assert_eq!(state.view(), ListView::Trash);
    state.apply_intent(Intent::AskPurge(grulla), 0.0, &mut c);
    assert!(state.confirming().is_some());
    state.apply_intent(Intent::ConfirmNo, 0.0, &mut c);
    assert!(state.confirming().is_none());
    state.apply_intent(Intent::Restore(grulla), 0.0, &mut c);
    pump(&mut state, &mut c);
    state.apply_intent(Intent::ShowProjects, 0.0, &mut c);
    assert_eq!((state.view(), nombres(&state).len()), (ListView::Projects, 3));
}

#[test]
fn cerrar_un_aviso_lo_quita_sin_restaurar() {
    let (mut state, mut c, [grulla, ..]) = tres();
    state.apply_intent(Intent::Delete(grulla), 0.0, &mut c);
    pump(&mut state, &mut c);
    let toast = state.toasts.items()[0].id;
    state.apply_intent(Intent::DismissToast(toast), 0.0, &mut c);
    assert!(state.toasts.items().is_empty());
    assert!(c.drain().is_empty());
}

#[test]
fn los_avisos_retenidos_por_el_pintado_no_gastan_tiempo() {
    let (mut state, mut c, [grulla, ..]) = tres();
    state.delete_project(grulla, &mut c);
    pump(&mut state, &mut c);
    let toast = state.toasts.items()[0].id;
    state.hold_toasts(vec![toast]);
    state.tick_toasts(100.0);
    assert_eq!(state.toasts.items().len(), 1, "con el cursor encima no caduca");
    // El pintado vuelve a anotar la retención cada fotograma: sin anotarla, corre.
    state.tick_toasts(UNDO_SECS);
    assert!(state.toasts.items().is_empty());
}

#[test]
fn el_foco_de_tarjeta_se_recuerda() {
    let mut state = ProjectsScreenRes::default();
    let id = existing(&mut client(), "x");
    state.focus_card(Some(id));
    assert_eq!(state.focused_card(), Some(id));
    state.focus_card(None);
    assert_eq!(state.focused_card(), None);
}

/// M3 (L19c): purgar lo que otra ventana tiene abierto avisa antes (esa ventana
/// seguiría editando algo que va a desaparecer).
#[test]
fn eliminar_definitivamente_avisa_si_otra_ventana_lo_tiene_abierto() {
    let (mut state, mut c, [grulla, rana, _]) = tres();
    state.delete_project(grulla, &mut c);
    state.delete_project(rana, &mut c);
    pump(&mut state, &mut c);
    state.show_trash(&mut c);
    pump(&mut state, &mut c);
    // Sin otra ventana: el texto de siempre, sin la advertencia.
    state.ask_purge(grulla);
    let normal = state.confirming().unwrap().text();
    assert!(!normal.contains("otra ventana"), "{normal}");
    // Con otra ventana encima de «Rana»:
    state.projects.iter_mut().find(|p| p.meta.id == rana).unwrap().locked_elsewhere = true;
    state.ask_purge(rana);
    let aviso = state.confirming().unwrap().text();
    assert!(aviso.contains("Rana") && aviso.contains("abierto en otra ventana"), "{aviso}");
    // Y vaciar la papelera cuenta cuántos están abiertos fuera.
    state.ask_empty_trash();
    let vaciar = state.confirming().unwrap().text();
    assert!(vaciar.contains("1 de ellos") && vaciar.contains("otra ventana"), "{vaciar}");
}
