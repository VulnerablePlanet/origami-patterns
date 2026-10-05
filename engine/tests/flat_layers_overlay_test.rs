//! Tests de `engine::flat_layers::overlay` (lote F1-A, tarea 1A.4).
//!
//! El ORÁCULO es Flat-Folder mismo: `fixtures/flat_layers_overlay_oracle.json` guarda la
//! salida de su JS (commit d500048) sobre arreglos sintéticos de cuerdas de un cuadrado;
//! el port debe reproducir puntos, segmentos, `eps_i`, caras y adyacencias EXACTAMENTE
//! (los flotantes viajan como cadenas con la representación más corta que los reproduce y
//! se leen con `str::parse`, así que la comparación es bit a bit).

use engine::flat_layers::math::Pt;
use engine::flat_layers::overlay::{
    edges_faces_to_ef_fe, lines_eps_to_points_segments, lines_to_points_segments,
    points_segments_to_faces, OverlayError,
};
use serde_json::Value;

fn oracle() -> Value {
    let text = include_str!("fixtures/flat_layers_overlay_oracle.json");
    serde_json::from_str(text).expect("el oráculo es JSON válido")
}

/// Las coordenadas son CADENAS: `serde_json` sin `float_roundtrip` redondea mal 1 ulp.
fn pt(v: &Value) -> Pt {
    [v[0].as_str().unwrap().parse().unwrap(), v[1].as_str().unwrap().parse().unwrap()]
}

fn lines(v: &Value) -> Vec<[Pt; 2]> {
    v.as_array().unwrap().iter().map(|l| [pt(&l[0]), pt(&l[1])]).collect()
}

fn usizes(v: &Value) -> Vec<usize> {
    v.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect()
}

fn nested(v: &Value) -> Vec<Vec<usize>> {
    v.as_array().unwrap().iter().map(usizes).collect()
}

fn pairs(v: &Value) -> Vec<[usize; 2]> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|p| [p[0].as_u64().unwrap() as usize, p[1].as_u64().unwrap() as usize])
        .collect()
}

fn check_fixture(name: &str) {
    let root = oracle();
    let fx = &root["fixtures"][name];
    let l = lines(&fx["L"]);
    let r = &fx["r"];
    let got = lines_to_points_segments(&l).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let want_p: Vec<Pt> = r["P"].as_array().unwrap().iter().map(pt).collect();
    assert_eq!(got.points, want_p, "{name}: puntos");
    assert_eq!(got.segments_points, pairs(&r["SP"]), "{name}: segmentos");
    assert_eq!(got.segments_edges, nested(&r["SE"]), "{name}: líneas por segmento");
    assert_eq!(got.eps_i as u64, r["eps_i"].as_u64().unwrap(), "{name}: eps_i");
    let (vv, cp) = points_segments_to_faces(&got.points, &got.segments_points);
    assert_eq!(vv, nested(&r["VV"]), "{name}: adyacencia angular");
    assert_eq!(cp, nested(&r["CP"]), "{name}: celdas");
    let (sc, cs) = edges_faces_to_ef_fe(&got.segments_points, &cp).expect("segmentos de celdas");
    assert_eq!(sc, nested(&r["SC"]), "{name}: segmentos -> celdas");
    assert_eq!(cs, nested(&r["CS"]), "{name}: celdas -> segmentos");
}

#[test]
fn cuerdas_8_coinciden_con_flat_folder() {
    check_fixture("chords8");
}

#[test]
fn cuerdas_14_con_eps_adaptativo_coinciden_con_flat_folder() {
    check_fixture("chords14");
}

#[test]
fn abanico_de_cuerdas_con_extremos_compartidos_coincide_con_flat_folder() {
    check_fixture("fan");
}

#[test]
fn cuerdas_30_coinciden_con_flat_folder() {
    check_fixture("chords30");
}

#[test]
fn lineas_colineales_solapadas_se_funden_en_un_segmento() {
    check_fixture("overlap");
    // El segmento del medio lleva las DOS líneas (aristas plegadas una sobre otra).
    let root = oracle();
    let l = lines(&root["fixtures"]["overlap"]["L"]);
    let got = lines_to_points_segments(&l).unwrap();
    assert!(got.segments_edges.iter().any(|se| se == &vec![4, 5]));
}

#[test]
fn el_eps_adaptativo_es_el_de_flat_folder() {
    let root = oracle();
    for (name, eps_i) in
        [("chords8", 3u64), ("chords14", 7), ("chords30", 9), ("fan", 5), ("overlap", 3)]
    {
        let l = lines(&root["fixtures"][name]["L"]);
        let got = lines_to_points_segments(&l).unwrap();
        assert_eq!(got.eps_i as u64, eps_i, "{name}");
        // Con el eps fijado a mano se reproduce lo mismo (L_eps_2_V_EV_EL).
        let d = engine::flat_layers::math::min_line_length(&l);
        let eps = d / (1u64 << got.eps_i) as f64;
        let (p, sp, se) = lines_eps_to_points_segments(&l, eps).expect("estable");
        assert_eq!((p, sp, se), (got.points, got.segments_points, got.segments_edges));
    }
}

#[test]
fn una_linea_suelta_no_tiene_grafo_estable_y_nunca_entra_en_panico() {
    // Flat-Folder: un extremo suelto no cierra el barrido («Precision Error»).
    assert_eq!(lines_to_points_segments(&[[[0.0, 0.0], [1.0, 1.0]]]), Err(OverlayError::Unstable));
    assert_eq!(lines_to_points_segments(&[]), Err(OverlayError::Empty));
    let nan = [[[0.0, 0.0], [f64::NAN, 1.0]]];
    assert_eq!(lines_to_points_segments(&nan), Err(OverlayError::NonFinite));
    let inf = [[[0.0, 0.0], [f64::INFINITY, 1.0]]];
    assert_eq!(lines_to_points_segments(&inf), Err(OverlayError::NonFinite));
    // Línea de longitud 0: eps = 0, no hay grafo estable.
    let zero = [[[1.0, 1.0], [1.0, 1.0]]];
    assert!(lines_to_points_segments(&zero).is_err());
}

#[test]
fn una_cara_con_una_arista_que_no_existe_es_un_error_no_un_panico() {
    let ev = [[0usize, 1], [1, 2]];
    let fv = vec![vec![0usize, 1, 2]]; // la arista 2-0 no está en `ev`
    assert_eq!(
        edges_faces_to_ef_fe(&ev, &fv),
        Err(OverlayError::MissingEdge { face: 0, v1: 2, v2: 0 })
    );
}

#[test]
fn ef_fe_de_un_triangulo_y_un_cuadrado_adyacentes() {
    // Cuadrado 0,1,2,3 antihorario y triángulo 1,4,2 pegado a la arista 1-2.
    let ev = [[0usize, 1], [1, 2], [2, 3], [0, 3], [1, 4], [2, 4]];
    let fv = vec![vec![0usize, 1, 2, 3], vec![1, 4, 2]];
    let (ef, fe) = edges_faces_to_ef_fe(&ev, &fv).unwrap();
    // Arista 1-2 (índice 1): la cara 0 la recorre 1->2 (v2>v1: c=1), la cara 1 la recorre
    // 2->1 (v2<v1: c=0).
    assert_eq!(ef[1], vec![1, 0]);
    // Bordes: una sola cara.
    assert_eq!(ef[0], vec![0]);
    assert_eq!(ef[4], vec![1]);
    assert_eq!(fe[0], vec![0, 1, 2, 3]);
    assert_eq!(fe[1], vec![4, 5, 1]);
}
