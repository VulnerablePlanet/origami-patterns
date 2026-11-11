//! El guardado de emergencia al ocultarse o cerrarse la página (T21.3, PM-AUTO-1 web).

use super::*;
use crate::project_store::{StoreEnvelope, StoreReply};
use engine::planar::SegmentAssignment;
use project_store::{Fingerprint, IdSource, ProjectId, RandomIdsForTests};

fn pid() -> ProjectId {
    RandomIdsForTests::new(91).new_id()
}

fn limpio() -> EditorDocument {
    EditorDocument::default()
}

fn sucio() -> EditorDocument {
    let mut d = EditorDocument::default();
    d.add_crease((0.1, 0.1), (0.9, 0.9), SegmentAssignment::Mountain).unwrap().unwrap();
    d
}

fn sesion(writable: bool) -> ProjectSessionRes {
    ProjectSessionRes::begin(pid(), writable, Fingerprint::of(b"v1"), limpio(), None).named("G")
}

fn guarda(request: Option<StoreRequest>) -> (ProjectId, Option<Fingerprint>, EditorDocument) {
    match request {
        Some(StoreRequest::Save { id, expected, document, thumb, .. }) => {
            assert_eq!(
                thumb,
                ThumbPolicy::Skip,
                "sin miniatura: no cabe en el tiempo de la página"
            );
            (id, expected, *document)
        }
        otra => panic!("se esperaba un Save, llegó {otra:?}"),
    }
}

#[test]
fn con_cambios_pide_guardar_ya_en_su_proyecto_con_la_huella() {
    let s = sesion(true);
    let doc = sucio();
    let (id, expected, document) = guarda(s.hide_save(&doc, None));
    assert_eq!(id, pid());
    assert_eq!(expected, Some(Fingerprint::of(b"v1")));
    assert_eq!(document, doc);
}

#[test]
fn sin_cambios_no_pide_nada() {
    assert_eq!(sesion(true).hide_save(&limpio(), None), None);
}

#[test]
fn en_solo_lectura_o_sin_proyecto_no_guarda() {
    assert_eq!(sesion(false).hide_save(&sucio(), None), None);
    assert_eq!(ProjectSessionRes::default().hide_save(&sucio(), None), None);
}

#[test]
fn con_un_guardado_en_vuelo_no_pide_otro() {
    let mut s = sesion(true);
    let doc = sucio();
    assert!(s.tick(AUTOSAVE_PERIOD_SECS + 1.0, &doc, None).is_some());
    s.attach(ReqId(5));
    assert_eq!(s.hide_save(&doc, None), None);
}

#[test]
fn con_un_problema_que_bloquea_el_autoguardado_tampoco() {
    let mut s = sesion(true);
    let doc = sucio();
    s.tick(AUTOSAVE_PERIOD_SECS + 1.0, &doc, None).unwrap();
    s.attach(ReqId(5));
    let conflicto = Err(StoreError::Conflict { current: Fingerprint::of(b"otro") });
    assert!(s.on_reply(&StoreEnvelope { id: ReqId(5), result: conflicto }));
    assert_eq!(s.hide_save(&doc, None), None, "no se pisa lo de otra pestaña");
}

#[test]
fn pedirlo_no_cambia_el_estado_de_la_sesion() {
    let s = sesion(true);
    let doc = sucio();
    s.hide_save(&doc, None);
    assert!(!s.has_in_flight(), "solo adoptarlo lo marca en vuelo");
    assert!(s.hide_save(&doc, None).is_some(), "se puede pedir otra vez");
}

#[test]
fn adoptarlo_lo_deja_en_vuelo_y_su_respuesta_pone_al_dia_la_huella() {
    let mut s = sesion(true);
    let doc = sucio();
    let request = s.hide_save(&doc, None).unwrap();
    assert!(s.adopt_hide_save(ReqId(9), &request));
    assert!(s.has_in_flight());
    assert_eq!(s.in_flight_req(), Some(ReqId(9)));
    assert_eq!(s.hide_save(&doc, None), None, "ya hay uno en vuelo");

    let nueva = Fingerprint::of(b"v2");
    let saved = project_store::Saved {
        fingerprint: nueva,
        meta: crate::projects_ui::tests_thumbs_support::proyecto(pid(), 1).meta,
        cache_stale: false,
    };
    let reply = StoreEnvelope { id: ReqId(9), result: Ok(StoreReply::Saved(saved)) };
    assert!(s.on_reply(&reply));
    assert_eq!(s.fingerprint(), Some(nueva));
    assert!(!s.is_dirty(&doc, None), "lo guardado es lo que hay en pantalla");
}

#[test]
fn adoptar_con_otro_en_vuelo_no_hace_nada() {
    let mut s = sesion(true);
    let doc = sucio();
    s.tick(AUTOSAVE_PERIOD_SECS + 1.0, &doc, None).unwrap();
    s.attach(ReqId(5));
    let request = StoreRequest::Session;
    assert!(!s.adopt_hide_save(ReqId(9), &request));
    assert_eq!(s.in_flight_req(), Some(ReqId(5)));
}

#[test]
fn adoptar_algo_que_no_es_un_guardado_no_hace_nada() {
    let mut s = sesion(true);
    assert!(!s.adopt_hide_save(ReqId(9), &StoreRequest::List));
    assert!(!s.has_in_flight());
}
