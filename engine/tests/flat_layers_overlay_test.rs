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

/// El grafo es FIEL a las líneas de entrada: cada extremo de un segmento está sobre la recta
/// de cada línea que el segmento lleva (no se han fundido rectas distintas) y los segmentos de
/// cada línea la cubren de punta a punta (no se ha perdido ningún tramo).
fn assert_fiel(name: &str, l: &[[Pt; 2]], got: &engine::flat_layers::overlay::PointsSegments) {
    const TOL: f64 = 1e-9;
    let mut tramos: Vec<Vec<(f64, f64)>> = vec![Vec::new(); l.len()];
    for (s, lines) in got.segments_edges.iter().enumerate() {
        for &li in lines {
            let [a, b] = l[li];
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len = (dx * dx + dy * dy).sqrt();
            let (ux, uy) = (dx / len, dy / len);
            let ts: Vec<f64> = got.segments_points[s]
                .iter()
                .map(|&q| {
                    let p = got.points[q];
                    let (px, py) = (p[0] - a[0], p[1] - a[1]);
                    let fuera = (px * uy - py * ux).abs();
                    assert!(
                        fuera < TOL,
                        "{name}: el segmento {s} se aparta {fuera:e} de la línea {li}"
                    );
                    px * ux + py * uy
                })
                .collect();
            tramos[li].push((ts[0].min(ts[1]), ts[0].max(ts[1])));
        }
    }
    for (li, t) in tramos.iter_mut().enumerate() {
        let [a, b] = l[li];
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        t.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut hasta = 0.0f64;
        for &(i, f) in t.iter() {
            assert!(i <= hasta + TOL, "{name}: la línea {li} tiene un hueco en [{hasta}, {i}]");
            hasta = hasta.max(f);
        }
        assert!(hasta >= len - TOL, "{name}: la línea {li} queda cubierta hasta {hasta} de {len}");
    }
    // Y es un grafo PLANO: ningún punto cae en el interior de un segmento (un cruce o un
    // extremo que el barrido no partió).
    for (s, &[a, b]) in got.segments_points.iter().enumerate() {
        let (p, q) = (got.points[a], got.points[b]);
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let len = (dx * dx + dy * dy).sqrt();
        for (c, r) in got.points.iter().enumerate() {
            let (rx, ry) = (r[0] - p[0], r[1] - p[1]);
            let t = (rx * dx + ry * dy) / len;
            let fuera = (rx * dy - ry * dx).abs() / len;
            assert!(
                c == a || c == b || t <= TOL || t >= len - TOL || fuera >= TOL,
                "{name}: el punto {c} cae dentro del segmento {s} (a {fuera:e} de su recta)"
            );
        }
    }
    // Ni dos segmentos se CRUZAN por su interior (un cruce que el barrido no vio).
    let lado = |p: Pt, q: Pt, r: Pt| {
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        ((r[0] - p[0]) * dy - (r[1] - p[1]) * dx) / (dx * dx + dy * dy).sqrt()
    };
    for (s, &[a, b]) in got.segments_points.iter().enumerate() {
        for (t, &[c, d]) in got.segments_points.iter().enumerate().skip(s + 1) {
            let (p, q, r, w) = (got.points[a], got.points[b], got.points[c], got.points[d]);
            let (rc, wc) = (lado(p, q, r), lado(p, q, w));
            let (pc, qc) = (lado(r, w, p), lado(r, w, q));
            let cruzan = rc.abs() > TOL
                && wc.abs() > TOL
                && pc.abs() > TOL
                && qc.abs() > TOL
                && (rc > 0.0) != (wc > 0.0)
                && (pc > 0.0) != (qc > 0.0);
            assert!(!cruzan, "{name}: los segmentos {s} y {t} se cruzan por su interior");
        }
    }
}

/// MEDIDO (tarea 2.0): con el criterio de Flat-Folder (el `eps` más grueso de tres seguidos
/// con los MISMOS conteos de puntos y segmentos) este abanico plegado (`[14,7,3,3,9]`×5°,
/// V·M·V·V, sin girar) elegía `eps = d/8`, que funde dos cuerdas que forman 5° entre sí (se
/// apartan 2,3e-2 de su recta) y da 12 puntos y 21 segmentos, los mismos conteos que el grafo
/// bueno de `d/16` y `d/32`. El resolvedor de capas perdía con ello una restricción
/// taco-tortilla y decía `Solved` donde no hay plegado.
#[test]
fn el_eps_adaptativo_no_funde_rectas_distintas_aunque_los_conteos_coincidan() {
    let l: Vec<[Pt; 2]> = vec![
        [[0.0, 0.0], [1.0, 0.0]],
        [[1.0, 0.0], [0.3420201433256688, 0.9396926207859083]],
        [[0.3420201433256688, 0.9396926207859083], [0.819152044288992, 0.5735764363510462]],
        [[0.819152044288992, 0.5735764363510462], [0.6427876096865396, 0.766044443118978]],
        [[0.6427876096865396, 0.766044443118978], [0.8191520442889921, 0.5735764363510459]],
        [[0.8191520442889921, 0.5735764363510459], [0.1736481776669307, 0.9848077530122082]],
        [[0.1736481776669307, 0.9848077530122082], [0.0, 0.0]],
        [[0.0, 0.0], [0.3420201433256688, 0.9396926207859083]],
        [[0.0, 0.0], [0.819152044288992, 0.5735764363510462]],
        [[0.0, 0.0], [0.6427876096865396, 0.766044443118978]],
        [[0.0, 0.0], [0.8191520442889921, 0.5735764363510459]],
    ];
    let got = lines_to_points_segments(&l).expect("grafo");
    assert_fiel("abanico 14-7-3-3-9", &l, &got);
    assert_eq!((got.points.len(), got.segments_points.len()), (12, 21));
}

/// MEDIDO (tarea 2.0): en este abanico plegado (`[7,9,11,9]`×5°, todo valle, girado 2,5 rad)
/// los `eps` `d/64`, `d/128` y `d/256` dan el MISMO grafo equivocado: el pliegue casi
/// horizontal (línea 6) pierde su último tramo y con él el cruce con la cuerda 4 (9 puntos y
/// 15 segmentos en vez de 10 y 18). Al ser estable se elegía, y las restricciones salían con
/// un par de caras que no es variable (`MissingVariable`).
#[test]
fn el_eps_adaptativo_no_acepta_un_grafo_que_pierde_un_tramo_de_linea() {
    let l: Vec<[Pt; 2]> = vec![
        [[0.0, 0.0], [-0.8011436155469337, 0.5984721441039564]],
        [[-0.8011436155469337, 0.5984721441039564], [-0.999527950114862, 0.030722580281969104]],
        [[-0.999527950114862, 0.030722580281969104], [-0.6850488466587795, 0.7284971363646365]],
        [[-0.6850488466587795, 0.7284971363646365], [-0.9896777947047055, -0.14331037181038478]],
        [[-0.9896777947047055, -0.14331037181038478], [-0.8011436155469336, 0.5984721441039565]],
        [[-0.8011436155469336, 0.5984721441039565], [0.0, 0.0]],
        [[0.0, 0.0], [-0.999527950114862, 0.030722580281969104]],
        [[0.0, 0.0], [-0.6850488466587795, 0.7284971363646365]],
        [[0.0, 0.0], [-0.9896777947047055, -0.14331037181038478]],
    ];
    let got = lines_to_points_segments(&l).expect("grafo");
    assert_fiel("abanico 7-9-11-9", &l, &got);
    assert_eq!((got.points.len(), got.segments_points.len()), (10, 18));
}

/// MEDIDO (tarea 2.0): abanico `[10,7,4,4,6,2,3]`×5° todo valle sobre papel CUADRADO, girado
/// 2,5 rad. Las líneas 13 y 16 son dos pliegues plegados sobre la MISMA recta, casi
/// horizontal (pendiente 0,031), y de longitudes distintas. Con `d/8`, `d/16` y `d/32` el
/// barrido da el mismo grafo (17 puntos, 28 segmentos) en el que el segmento de las dos pasa
/// por encima del extremo de la 16 y de un cruce sin partirse; el bueno (17 y 30) sale de `d/64`
/// a `d/2^23`. Las restricciones salían con un par que no es variable (`MissingVariable`).
#[test]
fn el_eps_adaptativo_no_acepta_un_segmento_que_pasa_por_encima_de_un_punto() {
    let l: Vec<[Pt; 2]> = vec![
        [[0.0, 0.0], [-0.8011436155469337, 0.5984721441039564]],
        [[-0.8011436155469337, 0.5984721441039564], [-1.5143749433503835, -0.3562936379080164]],
        [[-1.5143749433503835, -0.3562936379080164], [-2.2360549607360443, 0.007629716097464989]],
        [[-2.2360549607360443, 0.007629716097464989], [-1.8645778771155328, 0.7442891945699219]],
        [[-1.8645778771155328, 0.7442891945699219], [-2.0695749568160684, 0.06361271113331812]],
        [[-2.0695749568160684, 0.06361271113331812], [-2.1758640358681784, 0.515379178290551]],
        [[-2.1758640358681784, 0.515379178290551], [-1.6192110394026211, 0.6463453713287988]],
        [[-1.6192110394026211, 0.6463453713287988], [-1.091988625564666, -0.15812549981388418]],
        [[-1.091988625564666, -0.15812549981388418], [-1.0347874784080342, 0.031806355566658506]],
        [[-1.0347874784080342, 0.031806355566658506], [-0.9734214500053816, -0.2290211358574163]],
        [[-0.9734214500053816, -0.2290211358574163], [0.0, 0.0]],
        [[0.0, 0.0], [-1.5143749433503835, -0.3562936379080164]],
        [[0.0, 0.0], [-1.8645778771155328, 0.7442891945699219]],
        [[0.0, 0.0], [-2.0695749568160684, 0.06361271113331812]],
        [[0.0, 0.0], [-1.6192110394026211, 0.6463453713287988]],
        [[0.0, 0.0], [-1.091988625564666, -0.15812549981388418]],
        [[0.0, 0.0], [-1.0347874784080342, 0.031806355566658506]],
    ];
    let got = lines_to_points_segments(&l).expect("grafo");
    assert_fiel("cuadrado 10-7-4-4-6-2-3", &l, &got);
    assert_eq!((got.points.len(), got.segments_points.len()), (17, 30));
}

/// Un caso literal: nombre, líneas y (puntos, segmentos) del grafo bueno.
type Caso = (&'static str, Vec<[Pt; 2]>, (usize, usize));

/// MEDIDO (tarea 2.0b): abanicos plegados todo valle con dos sectores contiguos de 2 unidades
/// (10°), sobre el polígono inscrito y girados 2,5 rad. Cerca del vértice del abanico, donde
/// los pliegues están a menos de `eps` unos de otros, tres `eps` seguidos (`d/16`, `d/32`,
/// `d/64` en el primero; `d/8`…`d/32` en los otros dos) dan el MISMO grafo equivocado: un
/// punto espurio a ~1 `eps` del vértice y un segmento corto que lleva cuatro líneas de
/// direcciones distintas (a 10° unas de otras), entre ellas las dos aristas de la MISMA cara.
/// La racha de grafos idénticos lo daba por bueno; las restricciones salían con una cara
/// repetida (`TacoTaco [2,3,3,4]` / `[0,1,1,2]`: `MissingVariable`). Los extremos lejanos de
/// esas líneas se apartan de la recta de las otras 0,34 (15-125 `eps`); en el grafo bueno, 1e-15.
#[test]
fn el_eps_adaptativo_no_acepta_un_segmento_con_lineas_que_no_son_colineales() {
    let casos: [Caso; 3] = [
        (
            "inscrito 12-7-5-2-2-8 girado 2,5",
            vec![
                [[0.0, 0.0], [-0.8011436155469337, 0.5984721441039564]],
                [
                    [-0.8011436155469337, 0.5984721441039564],
                    [-0.9188638880248347, -0.3945746510913798],
                ],
                [
                    [-0.9188638880248347, -0.3945746510913798],
                    [-0.9790079545463255, 0.20382204231883194],
                ],
                [
                    [-0.9790079545463255, 0.20382204231883194],
                    [-0.9734214500053817, -0.2290211358574144],
                ],
                [
                    [-0.9734214500053817, -0.2290211358574144],
                    [-0.998402093802536, -0.056508929300707736],
                ],
                [
                    [-0.998402093802536, -0.056508929300707736],
                    [-0.9734214500053818, -0.22902113585741354],
                ],
                [
                    [-0.9734214500053818, -0.22902113585741354],
                    [-0.8928960410749239, 0.4502628785861964],
                ],
                [[-0.8928960410749239, 0.4502628785861964], [0.0, 0.0]],
                [[0.0, 0.0], [-0.9188638880248347, -0.3945746510913798]],
                [[0.0, 0.0], [-0.9790079545463255, 0.20382204231883194]],
                [[0.0, 0.0], [-0.9734214500053817, -0.2290211358574144]],
                [[0.0, 0.0], [-0.998402093802536, -0.056508929300707736]],
                [[0.0, 0.0], [-0.9734214500053818, -0.22902113585741354]],
            ],
            (17, 31),
        ),
        (
            "inscrito 10-2-2-6-8-8 girado 2,5",
            vec![
                [[0.0, 0.0], [-0.8011436155469337, 0.5984721441039564]],
                [
                    [-0.8011436155469337, 0.5984721441039564],
                    [-0.9734214500053815, -0.22902113585741504],
                ],
                [
                    [-0.9734214500053815, -0.22902113585741504],
                    [-0.9984020938025358, -0.05650892930070933],
                ],
                [
                    [-0.9984020938025358, -0.05650892930070933],
                    [-0.9734214500053812, -0.22902113585741535],
                ],
                [
                    [-0.9734214500053812, -0.22902113585741535],
                    [-0.957518272222052, 0.2883726033466016],
                ],
                [
                    [-0.957518272222052, 0.2883726033466016],
                    [-0.9188638880248345, -0.39457465109138057],
                ],
                [
                    [-0.9188638880248345, -0.39457465109138057],
                    [-0.9575182722220521, 0.2883726033466016],
                ],
                [[-0.9575182722220521, 0.2883726033466016], [0.0, 0.0]],
                [[0.0, 0.0], [-0.9734214500053815, -0.22902113585741504]],
                [[0.0, 0.0], [-0.9984020938025358, -0.05650892930070933]],
                [[0.0, 0.0], [-0.9734214500053812, -0.22902113585741535]],
                [[0.0, 0.0], [-0.957518272222052, 0.2883726033466016]],
                [[0.0, 0.0], [-0.9188638880248345, -0.39457465109138057]],
            ],
            (12, 21),
        ),
        (
            "inscrito 10-2-2-6-4-4-8 girado 2,5",
            vec![
                [[0.0, 0.0], [-0.8011436155469337, 0.5984721441039564]],
                [
                    [-0.8011436155469337, 0.5984721441039564],
                    [-0.9734214500053815, -0.22902113585741504],
                ],
                [
                    [-0.9734214500053815, -0.22902113585741504],
                    [-0.9984020938025358, -0.05650892930070933],
                ],
                [
                    [-0.9984020938025358, -0.05650892930070933],
                    [-0.9734214500053812, -0.22902113585741535],
                ],
                [
                    [-0.9734214500053812, -0.22902113585741535],
                    [-0.957518272222052, 0.2883726033466016],
                ],
                [
                    [-0.957518272222052, 0.2883726033466016],
                    [-0.998402093802536, -0.056508929300709165],
                ],
                [
                    [-0.998402093802536, -0.056508929300709165],
                    [-0.9575182722220519, 0.2883726033466026],
                ],
                [
                    [-0.9575182722220519, 0.2883726033466026],
                    [-0.918863888024835, -0.3945746510913796],
                ],
                [[-0.918863888024835, -0.3945746510913796], [0.0, 0.0]],
                [[0.0, 0.0], [-0.9734214500053815, -0.22902113585741504]],
                [[0.0, 0.0], [-0.9984020938025358, -0.05650892930070933]],
                [[0.0, 0.0], [-0.9734214500053812, -0.22902113585741535]],
                [[0.0, 0.0], [-0.957518272222052, 0.2883726033466016]],
                [[0.0, 0.0], [-0.998402093802536, -0.056508929300709165]],
                [[0.0, 0.0], [-0.9575182722220519, 0.2883726033466026]],
            ],
            (12, 22),
        ),
    ];
    for (name, l, conteos) in casos {
        let got = lines_to_points_segments(&l).expect("grafo");
        assert_fiel(name, &l, &got);
        assert_eq!((got.points.len(), got.segments_points.len()), conteos, "{name}");
    }
}

/// MEDIDO (tarea 2.0b): abanico `[6,12,3,5,3,7]`×5° todo valle, polígono inscrito, girado
/// 0,37 rad. Con `d/1024`, `d/2048` y `d/4096` el barrido da el MISMO grafo (22 puntos, 41
/// segmentos) en el que el tramo de la cuerda 6 y el del pliegue 9 se CRUZAN sin un punto en
/// el cruce (a 3,5e-4 de un punto y 1,3e-3 del otro: más de `eps`); el bueno (23 y 43) es
/// estable de `d/8192` a `d/2^27`. Ningún punto cae dentro de un segmento, así que la
/// comprobación de planaridad de la 2.0 no lo veía; las restricciones salían con un par que no
/// es variable (`TacoTortilla [1,2,3]`: `MissingVariable`).
#[test]
fn el_eps_adaptativo_no_acepta_dos_segmentos_que_se_cruzan_sin_punto() {
    let l: Vec<[Pt; 2]> = vec![
        [[0.0, 0.0], [0.9323273456060345, 0.361615431964962]],
        [[0.9323273456060345, 0.361615431964962], [0.6266114499552589, 0.7793318232851576]],
        [[0.6266114499552589, 0.7793318232851576], [0.9882268819202208, -0.15299552232087688]],
        [[0.9882268819202208, -0.15299552232087688], [0.9941520224719096, 0.10798961160691206]],
        [[0.9941520224719096, 0.10798961160691206], [0.9466461014078928, -0.3222749737246718]],
        [[0.9466461014078928, -0.3222749737246718], [0.9978008186656034, -0.0662836802708768]],
        [[0.9978008186656034, -0.0662836802708768], [0.7793318232851569, -0.62661144995526]],
        [[0.7793318232851569, -0.62661144995526], [0.0, 0.0]],
        [[0.0, 0.0], [0.6266114499552589, 0.7793318232851576]],
        [[0.0, 0.0], [0.9882268819202208, -0.15299552232087688]],
        [[0.0, 0.0], [0.9941520224719096, 0.10798961160691206]],
        [[0.0, 0.0], [0.9466461014078928, -0.3222749737246718]],
        [[0.0, 0.0], [0.9978008186656034, -0.0662836802708768]],
    ];
    let got = lines_to_points_segments(&l).expect("grafo");
    assert_fiel("inscrito 6-12-3-5-3-7 girado 0,37", &l, &got);
    assert_eq!((got.points.len(), got.segments_points.len()), (23, 43));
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
