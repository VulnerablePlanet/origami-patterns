//! Culpables de un patron sin figura: los fallos LOCALES (los que el usuario corrige primero)
//! viajan antes que las caras del conflicto de capas, y salen ordenados por gravedad.

use editor_core::generators;
use engine::cp::{CreaseAssignment, CreasePattern};
use figure_protocol::{
    run_job, CulpritCause, CulpritGeom, FigureReport, FigureRequest, FigureVerdict, PROTOCOL,
};

fn cp_of(
    doc: Result<editor_core::document::EditorDocument, generators::GeneratorError>,
) -> CreasePattern {
    doc.expect("generador").to_crease_pattern().expect("planariza")
}

fn report_of(cp: CreasePattern) -> FigureReport {
    let req = FigureRequest { protocol: PROTOCOL, job: 1, cp, work_cap: None, thickness: None };
    run_job(&req, |_, _| {}, || true).expect("sin cancelar siempre hay informe")
}

/// Un Miura plano-plegable al que se le invierte UN pliegue de un vertice interior: ese vertice
/// queda con las montanas y valles descompensados, y las capas se contradicen. Devuelve el
/// patron y el vertice.
fn miura_con_un_pliegue_invertido() -> (CreasePattern, usize) {
    let mut cp = cp_of(generators::miura(4, 4, 0.9, 0.6, 0.5));
    let v = (0..cp.vertices.len())
        .find(|&v| {
            !cp.vertices[v].is_boundary
                && cp.creases.iter().filter(|c| c.v0 == v || c.v1 == v).count() == 4
        })
        .expect("hay un vertice interior de grado 4");
    let c = cp
        .creases
        .iter()
        .position(|c| (c.v0 == v || c.v1 == v) && c.assignment.is_fold())
        .expect("un pliegue incidente");
    cp.creases[c].assignment = match cp.creases[c].assignment {
        CreaseAssignment::Mountain => CreaseAssignment::Valley,
        _ => CreaseAssignment::Mountain,
    };
    (cp, v)
}

#[test]
fn el_vertice_mal_asignado_viaja_antes_que_las_caras_del_conflicto() {
    let (cp, v) = miura_con_un_pliegue_invertido();
    let p = [cp.vertices[v].position.x, cp.vertices[v].position.y];
    let report = report_of(cp);
    let FigureVerdict::Unsatisfiable { culprits, .. } = &report.verdict else {
        panic!("debia ser Unsatisfiable: {:?}", report.verdict)
    };
    let first = culprits.first().expect("hay culpables");
    assert_eq!(first.cause, CulpritCause::Maekawa, "primero el vertice: {culprits:?}");
    assert_eq!(first.geom, CulpritGeom::Point(p));
    let faces = culprits.iter().filter(|c| c.cause == CulpritCause::UnsatisfiableFace).count();
    assert!(faces > 0, "las caras del conflicto siguen ahi");
    let ultimo_local =
        culprits.iter().rposition(|c| c.cause != CulpritCause::UnsatisfiableFace).unwrap();
    let primera_cara =
        culprits.iter().position(|c| c.cause == CulpritCause::UnsatisfiableFace).unwrap();
    assert!(ultimo_local < primera_cara, "todos los locales antes que las caras");
}

fn incidentes(cp: &CreasePattern, v: usize) -> Vec<usize> {
    (0..cp.creases.len()).filter(|&c| cp.creases[c].v0 == v || cp.creases[c].v1 == v).collect()
}

fn interiores_de_grado_4(cp: &CreasePattern) -> Vec<usize> {
    (0..cp.vertices.len())
        .filter(|&v| !cp.vertices[v].is_boundary && incidentes(cp, v).len() == 4)
        .collect()
}

fn pos(cp: &CreasePattern, v: usize) -> [f64; 2] {
    [cp.vertices[v].position.x, cp.vertices[v].position.y]
}

/// Orden de gravedad que el informe promete: estructurales, grado impar, Maekawa, Kawasaki, otros
/// fallos locales, holonomia.
fn gravedad(cause: CulpritCause) -> u8 {
    match cause {
        CulpritCause::OddDegree => 1,
        CulpritCause::Maekawa => 2,
        CulpritCause::Kawasaki => 3,
        CulpritCause::LocalFlatFold => 4,
        CulpritCause::Holonomy => 5,
        CulpritCause::Curve => 6,
        _ => 0,
    }
}

/// Un Miura con TRES defectos en vertices lejanos: uno con un pliegue que ya no lo es (grado
/// impar), otro con un pliegue invertido (Maekawa) y otro desplazado (Kawasaki).
fn miura_con_tres_defectos() -> (CreasePattern, [usize; 3]) {
    let mut cp = cp_of(generators::miura(4, 4, 0.9, 0.6, 0.5));
    let mut vs = interiores_de_grado_4(&cp);
    vs.sort_by(|&a, &b| {
        let (pa, pb) = (pos(&cp, a), pos(&cp, b));
        (pa[0] + pa[1] * 7.0).total_cmp(&(pb[0] + pb[1] * 7.0))
    });
    // Tres vertices que no son vecinos entre si.
    let vecinos = |cp: &CreasePattern, a: usize, b: usize| {
        incidentes(cp, a).iter().any(|&c| cp.creases[c].v0 == b || cp.creases[c].v1 == b)
    };
    let mut elegidos: Vec<usize> = Vec::new();
    for &v in &vs {
        if elegidos.iter().all(|&u| !vecinos(&cp, u, v)) {
            elegidos.push(v);
        }
        if elegidos.len() == 3 {
            break;
        }
    }
    let [impar, maekawa, kawasaki] = [elegidos[0], elegidos[1], elegidos[2]];
    let c = incidentes(&cp, impar)[0];
    cp.creases[c].assignment = CreaseAssignment::Flat;
    let c = incidentes(&cp, maekawa)[0];
    cp.creases[c].assignment = match cp.creases[c].assignment {
        CreaseAssignment::Mountain => CreaseAssignment::Valley,
        _ => CreaseAssignment::Mountain,
    };
    cp.vertices[kawasaki].position.x += 0.013;
    cp.vertices[kawasaki].position.y -= 0.007;
    (cp, [impar, maekawa, kawasaki])
}

/// Los pliegues curvos se nombran como tales, y detrás de lo que sí hay que corregir.
#[test]
fn un_ovalo_no_es_un_error_del_dibujo() {
    use editor_core::document::EditorDocument;
    use engine::planar::SegmentAssignment::{Mountain, Valley};
    let mut doc = EditorDocument::new(4.0, 8).unwrap();
    let en = |k: usize| {
        let a = std::f64::consts::TAU * (k % 24) as f64 / 24.0;
        (1.3 + a.cos(), 2.0 + 1.6 * a.sin())
    };
    for k in 0..24 {
        doc.add_crease(en(k), en(k + 1), Mountain).unwrap().unwrap();
    }
    let causas = |doc: &EditorDocument| -> Vec<CulpritCause> {
        let report = report_of(doc.to_crease_pattern().unwrap());
        let FigureVerdict::NotFlat { culprits } = report.verdict else {
            panic!("debia ser NotFlat: {:?}", report.verdict)
        };
        culprits.iter().map(|c| c.cause).collect()
    };
    let solo_curvas = report_of(doc.to_crease_pattern().unwrap()).verdict;
    assert_eq!(solo_curvas, FigureVerdict::Curved);
    doc.add_crease((3.0, 0.0), (3.0, 4.0), Mountain).unwrap().unwrap();
    doc.add_crease((3.0, 2.0), (4.0, 2.0), Valley).unwrap().unwrap();
    let con_error = causas(&doc);
    assert_ne!(con_error[0], CulpritCause::Curve, "{con_error:?}");
    assert_eq!(con_error.iter().filter(|&&c| c == CulpritCause::Curve).count(), 24);
}

#[test]
fn los_culpables_de_un_patron_roto_salen_por_causa_y_gravedad() {
    let (cp, [impar, maekawa, kawasaki]) = miura_con_tres_defectos();
    let report = report_of(cp.clone());
    let FigureVerdict::NotFlat { culprits } = &report.verdict else {
        panic!("debia ser NotFlat: {:?}", report.verdict)
    };
    let causas: Vec<CulpritCause> = culprits.iter().map(|c| c.cause).collect();
    assert!(
        causas.windows(2).all(|w| gravedad(w[0]) <= gravedad(w[1])),
        "fuera de orden de gravedad: {causas:?}"
    );
    let causa_en = |v: usize| -> Vec<CulpritCause> {
        culprits
            .iter()
            .filter(|c| c.geom == CulpritGeom::Point(pos(&cp, v)))
            .map(|c| c.cause)
            .collect()
    };
    assert_eq!(causa_en(impar), vec![CulpritCause::OddDegree], "grado impar, una sola vez");
    assert_eq!(causa_en(maekawa), vec![CulpritCause::Maekawa]);
    assert_eq!(causa_en(kawasaki), vec![CulpritCause::Kawasaki], "su holonomia es la misma causa");
    assert_eq!(culprits[0].cause, CulpritCause::OddDegree);
}

/// El patron con otra numeracion de vertices, pliegues y caras (permutaciones deterministas, no
/// triviales: ni la identidad ni la inversa).
fn renumerado(cp: &CreasePattern, paso: usize) -> CreasePattern {
    let perm = |n: usize| -> Vec<usize> {
        // nuevo indice -> viejo; `paso` coprimo con `n` => permutacion
        let paso = (0..).map(|k| paso + k).find(|p| gcd(*p, n) == 1).unwrap();
        (0..n).map(|i| (i * paso + 1) % n).collect()
    };
    fn gcd(a: usize, b: usize) -> usize {
        if b == 0 {
            a
        } else {
            gcd(b, a % b)
        }
    }
    let pv = perm(cp.vertices.len());
    let mut inv = vec![0; pv.len()];
    for (new, &old) in pv.iter().enumerate() {
        inv[old] = new;
    }
    let mut out = cp.clone();
    out.vertices = pv.iter().map(|&o| cp.vertices[o].clone()).collect();
    out.creases = perm(cp.creases.len())
        .iter()
        .map(|&o| {
            let mut c = cp.creases[o].clone();
            c.v0 = inv[c.v0];
            c.v1 = inv[c.v1];
            c
        })
        .collect();
    out.faces = perm(cp.faces.len())
        .iter()
        .map(|&o| {
            let mut f = cp.faces[o].clone();
            f.vertices.iter_mut().for_each(|v| *v = inv[*v]);
            f
        })
        .collect();
    out
}

#[test]
fn el_orden_de_los_culpables_no_depende_de_la_numeracion_de_entrada() {
    let (cp, _) = miura_con_tres_defectos();
    let secuencia = |cp: CreasePattern| -> Vec<(CulpritCause, CulpritGeom)> {
        match report_of(cp).verdict {
            FigureVerdict::NotFlat { culprits } => {
                culprits.into_iter().map(|c| (c.cause, c.geom)).collect()
            }
            other => panic!("debia ser NotFlat: {other:?}"),
        }
    };
    let base = secuencia(cp.clone());
    assert!(base.len() >= 3);
    for paso in [3, 5, 11] {
        assert_eq!(secuencia(renumerado(&cp, paso)), base, "numeracion {paso}");
    }
}

// --- Defectos del BORDE (D4 de `secuencia-plegado-3d`) ---

use editor_core::document::EditorDocument;
use engine::planar::SegmentAssignment;

/// Papel de 9x4 con dos pliegues perpendiculares de lado a lado, en x = 5 y x = 6 (tramos de 5, 1
/// y 3). Sin vertices interiores: el unico fallo posible es de capas. Con la misma M/V es la
/// tira rota de Hu Tao (el tramo corto queda entre dos largos del mismo lado: se cruzan), y el
/// borde de arriba y el de abajo la tienen; con M/V opuestas es un crimp y pliega.
fn papel_con_tira(a: SegmentAssignment, b: SegmentAssignment) -> CreasePattern {
    let mut doc = EditorDocument::with_rect_paper(9.0, 4.0, 1).unwrap();
    doc.add_crease((5.0, 0.0), (5.0, 4.0), a).unwrap();
    doc.add_crease((6.0, 0.0), (6.0, 4.0), b).unwrap();
    doc.to_crease_pattern().expect("planariza")
}

fn culpables_de(verdict: FigureVerdict) -> Vec<figure_protocol::Culprit> {
    match verdict {
        FigureVerdict::NotFlat { culprits }
        | FigureVerdict::Unsatisfiable { culprits, .. }
        | FigureVerdict::Pinch { culprits } => culprits,
        otro => panic!("sin figura debia haber culpables: {otro:?}"),
    }
}

#[test]
fn una_tira_rota_del_borde_sale_antes_que_las_caras_del_conflicto() {
    let cp = papel_con_tira(SegmentAssignment::Valley, SegmentAssignment::Valley);
    let culprits = culpables_de(report_of(cp).verdict);
    let tiras: Vec<_> = culprits.iter().filter(|c| c.cause == CulpritCause::BorderStrip).collect();
    // Una en el lado de abajo y otra en el de arriba.
    assert_eq!(tiras.len(), 2, "{culprits:?}");
    // El editor coloca los puntos con ~1e-11 de error: se compara con tolerancia.
    let segmento_en = |y: f64| {
        tiras.iter().any(|c| match &c.geom {
            CulpritGeom::Segment([a, b]) => {
                let cerca =
                    |p: &[f64; 2], x: f64| (p[0] - x).abs() < 1e-9 && (p[1] - y).abs() < 1e-9;
                cerca(a, 5.0) && cerca(b, 6.0)
            }
            _ => false,
        })
    };
    assert!(segmento_en(0.0) && segmento_en(4.0), "{tiras:?}");
    assert!(tiras.iter().all(|c| c.text.contains("tira")), "{tiras:?}");
    let ultima_tira = culprits.iter().rposition(|c| c.cause == CulpritCause::BorderStrip).unwrap();
    let primera_cara = culprits
        .iter()
        .position(|c| c.cause == CulpritCause::UnsatisfiableFace)
        .expect("las caras del conflicto siguen ahi");
    assert!(ultima_tira < primera_cara, "las tiras van delante de las caras: {culprits:?}");
}

#[test]
fn una_tira_con_pliegues_opuestos_pliega_y_no_se_acusa() {
    let cp = papel_con_tira(SegmentAssignment::Valley, SegmentAssignment::Mountain);
    // Con figura certificada no hay culpables de ninguna clase: el borde NO cambia el veredicto.
    assert!(matches!(report_of(cp).verdict, FigureVerdict::Figure(_)));
}

#[test]
fn un_abanico_roto_del_borde_sale_como_culpable_en_su_vertice() {
    // Tres montes que salen de (4.5, 0) hasta el lado de arriba, a 60, 90 y 120 grados: sectores
    // 60/30/30/60 con las tres iguales (Big-Little-Big).
    let mut doc = EditorDocument::with_rect_paper(9.0, 4.0, 1).unwrap();
    for grados in [60.0_f64, 90.0, 120.0] {
        let r = grados.to_radians();
        let x = 4.5 + 4.0 * r.cos() / r.sin();
        doc.add_crease((4.5, 0.0), (x, 4.0), SegmentAssignment::Mountain).unwrap();
    }
    let culprits = culpables_de(report_of(doc.to_crease_pattern().expect("planariza")).verdict);
    let abanicos: Vec<_> = culprits.iter().filter(|c| c.cause == CulpritCause::BorderFan).collect();
    assert_eq!(abanicos.len(), 1, "{culprits:?}");
    let CulpritGeom::Point(p) = abanicos[0].geom else { panic!("{:?}", abanicos[0]) };
    assert!((p[0] - 4.5).abs() < 1e-9 && p[1].abs() < 1e-9, "{p:?}");
    assert!(culprits.iter().all(|c| c.cause != CulpritCause::BorderStrip));
}

#[test]
fn el_patron_roto_sin_borde_roto_no_gana_culpables_de_borde() {
    // El Miura del primer test: el borde esta sano, asi que la lista es la de siempre.
    let (cp, _) = miura_con_un_pliegue_invertido();
    let culprits = culpables_de(report_of(cp).verdict);
    assert!(
        culprits
            .iter()
            .all(|c| !matches!(c.cause, CulpritCause::BorderStrip | CulpritCause::BorderFan)),
        "{culprits:?}"
    );
}

#[test]
fn la_tira_va_tras_los_fallos_locales_y_antes_de_las_caras() {
    // La tira rota de siempre, mas un pliegue horizontal que cruza los dos verticales: los dos
    // cruces quedan con 2 montes y 2 valles (Maekawa).
    let mut doc = EditorDocument::with_rect_paper(9.0, 4.0, 1).unwrap();
    doc.add_crease((5.0, 0.0), (5.0, 4.0), SegmentAssignment::Valley).unwrap();
    doc.add_crease((6.0, 0.0), (6.0, 4.0), SegmentAssignment::Valley).unwrap();
    doc.add_crease((0.0, 2.0), (9.0, 2.0), SegmentAssignment::Mountain).unwrap();
    let culprits = culpables_de(report_of(doc.to_crease_pattern().unwrap()).verdict);
    let pos_tiras: Vec<usize> =
        (0..culprits.len()).filter(|&i| culprits[i].cause == CulpritCause::BorderStrip).collect();
    assert!(!pos_tiras.is_empty(), "{culprits:?}");
    let es_cara = |c: &figure_protocol::Culprit| {
        matches!(c.cause, CulpritCause::UnsatisfiableFace | CulpritCause::PinchFace)
    };
    let locales: Vec<usize> =
        (0..culprits.len()).filter(|&i| gravedad(culprits[i].cause) > 0).collect();
    assert!(!locales.is_empty(), "debia haber fallos locales: {culprits:?}");
    assert!(locales.iter().all(|l| pos_tiras.iter().all(|t| l < t)), "{culprits:?}");
    assert!(
        (0..culprits.len())
            .filter(|&i| es_cara(&culprits[i]))
            .all(|f| pos_tiras.iter().all(|t| t < &f)),
        "{culprits:?}"
    );
}
