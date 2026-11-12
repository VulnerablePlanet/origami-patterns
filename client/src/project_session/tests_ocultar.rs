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
    // Un Save de verdad: lo que lo frena es el guardado en vuelo, no el tipo.
    let request = sesion(true).hide_save(&doc, None).unwrap();
    assert!(!s.adopt_hide_save(ReqId(9), &request));
    assert_eq!(s.in_flight_req(), Some(ReqId(5)));
}

#[test]
fn durante_la_despedida_no_hay_guardado_de_emergencia() {
    let mut s = sesion(true);
    let doc = sucio();
    assert!(s.hide_save(&doc, None).is_some());
    assert!(s.begin_leave(AfterLeave::ToProjects));
    assert_eq!(s.hide_save(&doc, None), None, "la despedida ya guarda por su cuenta");
}

#[test]
fn adoptar_algo_que_no_es_un_guardado_no_hace_nada() {
    let mut s = sesion(true);
    assert!(!s.adopt_hide_save(ReqId(9), &StoreRequest::List));
    assert!(!s.has_in_flight());
}

#[test]
fn la_clave_solo_cambia_con_lo_que_afecta_a_la_peticion() {
    let mut s = sesion(true);
    let k0 = s.hide_key();
    assert_eq!(s.hide_key(), k0, "leerla no la cambia");
    // El reloj del autoguardado corre cada fotograma y NO afecta a la petición.
    s.tick(0.1, &limpio(), None);
    assert_eq!(s.hide_key(), k0);
    // Un guardado en vuelo sí.
    let doc = sucio();
    assert!(s.tick(AUTOSAVE_PERIOD_SECS + 1.0, &doc, None).is_some());
    s.attach(ReqId(5));
    let k1 = s.hide_key();
    assert_ne!(k1, k0);
    // Su respuesta (huella nueva, nada en vuelo) también.
    let saved = project_store::Saved {
        fingerprint: Fingerprint::of(b"v2"),
        meta: crate::projects_ui::tests_thumbs_support::proyecto(pid(), 1).meta,
        cache_stale: false,
    };
    s.on_reply(&StoreEnvelope { id: ReqId(5), result: Ok(StoreReply::Saved(saved)) });
    assert_ne!(s.hide_key(), k1);
    assert_ne!(sesion(false).hide_key(), k0, "solo lectura");
}

#[test]
fn lo_preparado_es_actual_solo_si_coincide_todo() {
    let s = sesion(true);
    let doc = sucio();
    let req = s.hide_save(&doc, None).unwrap();
    assert!(s.hide_request_is_current(&req, &doc, None));
    let mut otro = doc.clone();
    otro.add_crease((0.2, 0.2), (0.4, 0.8), SegmentAssignment::Valley).unwrap().unwrap();
    assert!(!s.hide_request_is_current(&req, &otro, None), "documento distinto");
    let distinta = ProjectSessionRes::begin(pid(), true, Fingerprint::of(b"v9"), limpio(), None);
    assert!(!distinta.hide_request_is_current(&req, &doc, None), "huella distinta");
    assert!(!s.hide_request_is_current(&StoreRequest::List, &doc, None));
}

#[test]
fn cada_condicion_de_la_peticion_cambia_la_clave() {
    let base = sesion(true).hide_key();
    // Otro proyecto (misma huella, mismo modo).
    let otro = ProjectSessionRes::begin(
        RandomIdsForTests::new(92).new_id(),
        true,
        Fingerprint::of(b"v1"),
        limpio(),
        None,
    );
    assert_ne!(otro.hide_key(), base, "id");
    // Otra huella, sin nada en vuelo.
    let huella = ProjectSessionRes::begin(pid(), true, Fingerprint::of(b"v7"), limpio(), None);
    assert_ne!(huella.hide_key(), base, "huella");
    // Un problema que bloquea (el conflicto deja en vuelo y huella como estaban).
    let mut s = sesion(true);
    let doc = sucio();
    s.tick(AUTOSAVE_PERIOD_SECS + 1.0, &doc, None).unwrap();
    s.attach(ReqId(5));
    let conflicto = Err(StoreError::Conflict { current: Fingerprint::of(b"otro") });
    assert!(s.on_reply(&StoreEnvelope { id: ReqId(5), result: conflicto }));
    assert_ne!(s.hide_key(), base, "bloqueo por conflicto");
    // Despedida en curso.
    let mut s = sesion(true);
    assert!(s.begin_leave(AfterLeave::ToProjects));
    assert_ne!(s.hide_key(), base, "despedida");
}

#[test]
fn lo_preparado_deja_de_ser_actual_si_cambia_el_proyecto_o_la_vista() {
    let s = sesion(true);
    let doc = sucio();
    let vista = Some(ViewPrefs { center: (0.5, 0.5), half_extent: 1.0 });
    let req = s.hide_save(&doc, vista).unwrap();
    assert!(s.hide_request_is_current(&req, &doc, vista));
    let otra_vista = Some(ViewPrefs { center: (0.5, 0.5), half_extent: 2.0 });
    assert!(!s.hide_request_is_current(&req, &doc, otra_vista), "vista distinta");
    assert!(!s.hide_request_is_current(&req, &doc, None), "sin vista");
    let otro = ProjectSessionRes::begin(
        RandomIdsForTests::new(92).new_id(),
        true,
        Fingerprint::of(b"v1"),
        limpio(),
        None,
    );
    assert!(!otro.hide_request_is_current(&req, &doc, vista), "otro proyecto");
}

/// Medición (no es un test de corrección): coste POR FOTOGRAMA del guardado de
/// emergencia con un documento grande, antes (clonar cada fotograma) y después
/// (clave + `plan`). `cargo test -p client --release -- --ignored --nocapture medicion_hide`
#[test]
#[ignore = "medicion: ejecutar en release"]
fn medicion_hide_coste_por_fotograma() {
    use crate::web_tabs::HideArming;
    use std::time::Instant;
    let mut doc = EditorDocument::default();
    let mut puestos = 0;
    for i in 0..900 {
        let y = 0.05 + 0.9 * (i as f64) / 900.0;
        if matches!(doc.add_crease((0.05, y), (0.95, y), SegmentAssignment::Mountain), Ok(Some(_)))
        {
            puestos += 1;
        }
    }
    let s = sesion(true);
    let n = 200u32;

    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(s.hide_save(&doc, None));
    }
    let antes = t.elapsed().as_secs_f64() * 1e3 / f64::from(n);

    let armed = s.hide_save(&doc, None).unwrap();
    let mut arming = HideArming::default();
    arming.plan(&s.hide_key(), false, false, || false);
    arming.record(true);
    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(arming.plan(&s.hide_key(), false, true, || false));
    }
    let quieto = t.elapsed().as_secs_f64() * 1e3 / f64::from(n);

    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(s.hide_request_is_current(&armed, &doc, None));
    }
    let espurio = t.elapsed().as_secs_f64() * 1e3 / f64::from(n);
    println!(
        "MEDICION hide ({puestos} pliegues): antes {antes:.4} ms/fotograma; \
         despues quieto {quieto:.6} ms; aviso espurio (comparar) {espurio:.4} ms"
    );
}
