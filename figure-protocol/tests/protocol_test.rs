//! Protocolo de la figura final (cambio `estado-plano-con-capas`, tareas W.2 y W.3).
//!
//! * `fingerprint(run_job(..))` es la huella DORADA de la figura del motor (las mismas del
//!   golden de `formats`), tambien POR EL CABLE binario (W.3);
//! * `decode(encode(x)) == x` bit a bit (CP sintetico con -0.0, subnormales, 0.1+0.2, y el
//!   informe del waterbomb 5);
//! * culpables en coordenadas de papel;
//! * cancelacion y progreso;
//! * el tope de trabajo da `TooHard`.

use editor_core::generators;
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use figure_protocol::{
    decode, encode, fingerprint, run_job, CulpritCause, CulpritGeom, FigureReport, FigureRequest,
    FigureVerdict, PhaseTag, WorkerMsg, PROTOCOL,
};
use nalgebra::Point2;

#[path = "../../editor-core/tests/support/miura_mal_asignado.rs"]
mod miura_support;
use miura_support::miura_mal_asignado;

fn cp_of(
    doc: Result<editor_core::document::EditorDocument, generators::GeneratorError>,
    what: &str,
) -> CreasePattern {
    doc.unwrap_or_else(|e| panic!("{what}: {e}"))
        .to_crease_pattern()
        .unwrap_or_else(|e| panic!("{what} no planariza: {e}"))
}

fn generated() -> Vec<(&'static str, CreasePattern)> {
    vec![
        ("acordeon", cp_of(generators::accordion(4, 2, 3, 1.0), "acordeon")),
        ("miura_4x4", cp_of(generators::miura(4, 4, 0.9, 0.6, 0.5), "miura")),
        ("tree_star_5", cp_of(generators::tree_star(5, 1.0), "tree_star")),
        ("waterbomb_3", cp_of(generators::waterbomb(3, 1.0), "waterbomb 3")),
        ("waterbomb_5", cp_of(generators::waterbomb(5, 1.0), "waterbomb 5")),
    ]
}

/// Las mismas huellas que `formats/tests/flat_figure_golden_test.rs` (grabadas tras comparar
/// Windows y Docker `rust:1.97.1`).
const GOLDEN_GENERATED: &[(&str, u64)] = &[
    ("acordeon", 0x9b60e23a99845dc6),
    ("miura_4x4", 0xc5f2604fa7ec2d52),
    ("tree_star_5", 0x02e969cf12695e38),
    ("waterbomb_3", 0x17601f13e136bcbc),
    ("waterbomb_5", 0xd62da0bc3628f8de),
];

fn request(job: u64, cp: CreasePattern) -> FigureRequest {
    FigureRequest { protocol: PROTOCOL, job, cp, work_cap: None, thickness: None }
}

fn report_of(req: &FigureRequest) -> FigureReport {
    run_job(req, |_, _| {}, || true).expect("sin cancelar siempre hay informe")
}

fn mesh_fingerprint(report: &FigureReport) -> u64 {
    match &report.verdict {
        FigureVerdict::Figure(m) => fingerprint(m),
        other => panic!("debia dar figura y dio {other:?}"),
    }
}

#[test]
fn la_huella_de_run_job_es_la_dorada_de_los_generados() {
    let mut actual = Vec::new();
    for (name, cp) in generated() {
        actual.push((name, mesh_fingerprint(&report_of(&request(1, cp)))));
    }
    let table: String =
        actual.iter().map(|(n, h)| format!("    (\"{n}\", {h:#018x}),\n")).collect();
    assert_eq!(actual, GOLDEN_GENERATED, "huellas actuales:\n{table}");
}

#[test]
fn el_cable_conserva_la_huella_dorada_del_waterbomb_5() {
    // W.3: la guardia del cable. El CP viaja por encode/decode (como al worker) y el informe
    // vuelve por encode/decode; la huella sigue siendo la dorada. Con serde_json (sin
    // float_roundtrip) el CP del waterbomb 5 cambia 36 de 282 floats y la huella no coincide.
    let cp = cp_of(generators::waterbomb(5, 1.0), "waterbomb 5");
    let req = request(7, cp);
    let req2: FigureRequest = decode(&encode(&req)).expect("la peticion vuelve");
    assert_eq!(req2, req);
    let report = report_of(&req2);
    let back: FigureReport = decode(&encode(&report)).expect("el informe vuelve");
    assert_eq!(back, report);
    assert_eq!(mesh_fingerprint(&back), 0xd62da0bc3628f8de);
}

const NAN_PAYLOAD: u64 = 0x7ff8_0000_0000_1234;

/// Un CP sintetico con los floats que un cable inexacto estropea.
fn nasty_cp() -> CreasePattern {
    let floats = [
        -0.0,
        0.0,
        0.1 + 0.2,
        f64::MIN_POSITIVE / 4.0, // subnormal
        f64::from_bits(1),       // el menor subnormal
        f64::MAX,
        f64::MIN_POSITIVE,
        1.0 / 3.0,
        f64::from_bits(NAN_PAYLOAD), // NaN con payload
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    let n = floats.len();
    let vertices = floats
        .iter()
        .enumerate()
        .map(|(i, &x)| Vertex {
            position: Point2::new(x, floats[(i + 3) % n]),
            is_boundary: i % 2 == 0,
        })
        .collect();
    let creases = (0..n)
        .map(|i| Crease {
            v0: i,
            v1: (i + 1) % n,
            assignment: CreaseAssignment::Mountain,
            target_fold_angle: floats[(i + 5) % n],
        })
        .collect();
    CreasePattern { vertices, creases, faces: vec![Face { vertices: vec![0, 1, 2] }] }
}

#[test]
fn la_peticion_va_y_vuelve_bit_a_bit() {
    let mut req = request(u64::MAX, nasty_cp());
    req.thickness = Some(-0.0);
    req.work_cap = Some(u64::MAX);
    let bytes = encode(&req);
    let back: FigureRequest = decode(&bytes).expect("decodifica");
    assert_eq!(back, req, "igualdad bit a bit");
    assert_eq!(encode(&back), bytes, "re-codificar da los mismos bytes");
    assert_eq!(back.thickness.map(f64::to_bits), Some((-0.0f64).to_bits()));
    assert_eq!(back.cp.vertices[0].position.x.to_bits(), (-0.0f64).to_bits());
    assert_eq!(back.cp.vertices[8].position.x.to_bits(), NAN_PAYLOAD);
    assert_eq!(back.cp.vertices[4].position.x.to_bits(), 1);
    // La igualdad bit a bit distingue lo que `==` de f64 confundiria.
    let mut otro = req.clone();
    otro.cp.vertices[0].position.x = 0.0;
    assert_ne!(otro, req, "-0.0 y 0.0 son bits distintos");
}

#[test]
fn el_informe_del_waterbomb_5_va_y_vuelve_bit_a_bit_y_los_mensajes_tambien() {
    let report = report_of(&request(3, cp_of(generators::waterbomb(5, 1.0), "waterbomb 5")));
    let bytes = encode(&report);
    let back: FigureReport = decode(&bytes).unwrap();
    assert_eq!(back, report);
    assert_eq!(encode(&back), bytes);
    for msg in [
        WorkerMsg::Ready { protocol: PROTOCOL },
        WorkerMsg::Progress { job: 3, phase: PhaseTag::Search, units: 12 },
        WorkerMsg::Done { job: 3, report },
        WorkerMsg::Crashed { job: None, message: "ñandú".into() },
    ] {
        let b = encode(&msg);
        assert_eq!(decode::<WorkerMsg>(&b).unwrap(), msg);
    }
}

#[test]
fn bytes_basura_o_truncados_son_error_nunca_panico() {
    let report = report_of(&request(3, cp_of(generators::waterbomb(3, 1.0), "waterbomb 3")));
    let bytes = encode(&report);
    for cut in [0, 1, bytes.len() / 2, bytes.len() - 1] {
        assert!(decode::<FigureReport>(&bytes[..cut]).is_err(), "truncado a {cut}");
    }
    let mut extra = bytes.clone();
    extra.push(0);
    assert!(decode::<FigureReport>(&extra).is_err(), "bytes sobrantes");
    for seed in 0..64u8 {
        let junk: Vec<u8> =
            (0..200u32).map(|i| (i as u8).wrapping_mul(seed).wrapping_add(seed)).collect();
        let _ = decode::<FigureReport>(&junk);
        let _ = decode::<FigureRequest>(&junk);
        let _ = decode::<WorkerMsg>(&junk);
    }
}

// ------------------------------------------------------------------ culpables

fn polygon_of(cp: &CreasePattern, face: usize) -> Vec<[f64; 2]> {
    cp.faces[face]
        .vertices
        .iter()
        .map(|&v| [cp.vertices[v].position.x, cp.vertices[v].position.y])
        .collect()
}

#[test]
fn un_vertice_perturbado_da_culpables_dentro_de_su_vecindad_cerrada() {
    // #2353 F0(b): el informe CONTIENE v y esta contenido en N[v]. Culpables en coordenadas de
    // papel: puntos que son posiciones de v o de sus vecinos.
    let mut cp = cp_of(generators::waterbomb(5, 1.0), "waterbomb 5");
    let degree =
        |cp: &CreasePattern, v: usize| cp.creases.iter().filter(|c| c.v0 == v || c.v1 == v).count();
    let v = (0..cp.vertices.len())
        .find(|&v| !cp.vertices[v].is_boundary && degree(&cp, v) >= 4)
        .expect("hay un vertice interior de grado >= 4");
    cp.vertices[v].position.x += 0.013;
    cp.vertices[v].position.y -= 0.007;
    let mut vecindad = vec![v];
    for c in &cp.creases {
        if c.v0 == v {
            vecindad.push(c.v1);
        } else if c.v1 == v {
            vecindad.push(c.v0);
        }
    }
    let pos = |u: usize| [cp.vertices[u].position.x, cp.vertices[u].position.y];
    let report = report_of(&request(1, cp.clone()));
    let FigureVerdict::NotFlat { culprits } = &report.verdict else {
        panic!("un vertice perturbado no es plegable plano: {:?}", report.verdict)
    };
    assert!(!culprits.is_empty());
    let mut contiene_v = false;
    for c in culprits {
        let CulpritGeom::Point(p) = &c.geom else { panic!("se esperaban puntos: {c:?}") };
        assert!(vecindad.iter().any(|&u| pos(u) == *p), "{c:?} fuera de N[v]");
        contiene_v |= *p == pos(v);
        assert!(!c.text.is_empty());
        assert!(matches!(
            c.cause,
            CulpritCause::Holonomy
                | CulpritCause::LocalFlatFold
                | CulpritCause::Kawasaki
                | CulpritCause::Maekawa
                | CulpritCause::OddDegree
                // El vecino de borde de `v`: mover `v` desplaza el pliegue que los une y el abanico
                // de ese vertice de borde deja de aplanarse. Sigue dentro de N[v].
                | CulpritCause::BorderFan
        ));
    }
    assert!(contiene_v, "el culpable v falta");
}

#[test]
fn un_miura_mal_asignado_es_unsatisfiable_con_poligonos_de_caras_del_cp_convexificado() {
    // Miura beta = 1.2 es el fixture «mal asignado» (Unsatisfiable TacoTortilla, caras 0,1,4).
    let cp =
        miura_mal_asignado(cp_of(generators::miura(4, 4, 1.2, 0.6, 0.5), "miura beta 1.2"), 0.5);
    let report = report_of(&request(2, cp.clone()));
    let FigureVerdict::Unsatisfiable { culprits, constraint } = &report.verdict else {
        panic!("debia ser Unsatisfiable: {:?}", report.verdict)
    };
    assert!(!constraint.is_empty());
    assert!(!culprits.is_empty());
    let convex = engine::flat_diagnosis::convexify(&cp, 1.94e-7).unwrap();
    // Los vertices que fallan por si solos (puntos) van ANTES de las caras del conflicto.
    let (locales, caras): (Vec<_>, Vec<_>) =
        culprits.iter().partition(|c| c.cause != CulpritCause::UnsatisfiableFace);
    assert!(!locales.is_empty() && !caras.is_empty());
    assert!(locales.iter().all(|c| matches!(c.geom, CulpritGeom::Point(_))), "{locales:?}");
    assert_eq!(
        culprits.iter().take(locales.len()).map(|c| &c.cause).collect::<Vec<_>>(),
        locales.iter().map(|c| &c.cause).collect::<Vec<_>>(),
        "los locales, primero"
    );
    for c in caras {
        assert_eq!(c.cause, CulpritCause::UnsatisfiableFace);
        let CulpritGeom::Polygon(poly) = &c.geom else { panic!("poligono esperado: {c:?}") };
        assert!(
            (0..convex.faces.len()).any(|f| polygon_of(&convex, f) == *poly),
            "el poligono no es una cara del CP convexificado: {c:?}"
        );
    }
}

#[test]
fn un_crease_degenerado_es_un_culpable_segmento() {
    let mut cp = cp_of(generators::waterbomb(3, 1.0), "waterbomb 3");
    let c = cp.creases.iter().position(|c| c.assignment.is_fold()).unwrap();
    let (a, b) = (cp.creases[c].v0, cp.creases[c].v1);
    cp.vertices[b].position = cp.vertices[a].position;
    let report = report_of(&request(1, cp));
    let FigureVerdict::NotFlat { culprits } = &report.verdict else {
        panic!("{:?}", report.verdict)
    };
    assert!(culprits
        .iter()
        .any(|c| c.cause == CulpritCause::DegenerateCrease
            && matches!(c.geom, CulpritGeom::Segment(_))));
}

// ------------------------------------------------- cancelacion, progreso y tope

#[test]
fn keep_going_false_corta_en_la_siguiente_frontera_y_devuelve_none() {
    let req = request(1, cp_of(generators::waterbomb(5, 1.0), "waterbomb 5"));
    // Nunca arranca.
    assert!(run_job(&req, |_, _| {}, || false).is_none());
    // Corta tras N consultas: ni un paso mas.
    let mut preguntas = 0;
    let mut avances = 0;
    let out = run_job(
        &req,
        |_, _| avances += 1,
        || {
            preguntas += 1;
            preguntas <= 2
        },
    );
    assert!(out.is_none());
    assert_eq!(preguntas, 3, "se consulta entre pasos y se para en la primera negativa");
    assert_eq!(avances, 2, "dos pasos hechos antes de cortar");
}

#[test]
fn el_progreso_es_monotono_y_las_fases_van_en_orden() {
    let req = request(1, cp_of(generators::waterbomb(5, 1.0), "waterbomb 5"));
    let mut vistos: Vec<(PhaseTag, u64)> = Vec::new();
    let report = run_job(&req, |p, u| vistos.push((p, u)), || true).unwrap();
    assert!(!vistos.is_empty());
    assert!(vistos.windows(2).all(|w| w[0].0 <= w[1].0 && w[0].1 <= w[1].1), "{vistos:?}");
    assert!(vistos.last().unwrap().1 <= report.units);
    assert_eq!(report.job, 1);
}

#[test]
fn con_tope_cero_es_too_hard_y_sin_malla() {
    let mut req = request(5, cp_of(generators::waterbomb(5, 1.0), "waterbomb 5"));
    req.work_cap = Some(0);
    let report = report_of(&req);
    match report.verdict {
        FigureVerdict::TooHard { explored, .. } => assert_eq!(explored, 0),
        other => panic!("con tope 0 debia ser TooHard: {other:?}"),
    }
}

#[test]
fn el_informe_de_la_figura_lleva_volteo_estirado_y_notas() {
    let report = report_of(&request(1, cp_of(generators::waterbomb(3, 1.0), "waterbomb 3")));
    let FigureVerdict::Figure(m) = report.verdict else { panic!() };
    assert!(m.thickness > 0.0);
    assert_eq!(m.nodes.len() as u64, m.stats.nodes);
    assert_eq!(m.triangles.len() as u64, m.stats.triangles);
    assert!(m.triangles.iter().all(|t| (t[0] as usize) < m.face_flipped.len()));
    assert!(m.bar_strain.is_some_and(|s| (0.0..0.02).contains(&s)));
}

#[test]
fn el_texto_de_un_culpable_local_no_imprime_floats_con_todos_sus_digitos() {
    // Medido en W.7 (Chromium contra nativo): el motor (`flat_fold`, que usa `atan2`) da el residuo
    // de Kawasaki y los sectores con distinto ULTIMO digito en wasm y en nativo. Si el texto los
    // imprime enteros (`{:?}`), el informe `Done` de un patron no plano difiere byte a byte entre
    // plataformas. El texto debe redondear (`{:.3e}`, como el resto de culpables).
    let mut cp = cp_of(generators::waterbomb(5, 1.0), "waterbomb 5");
    let v = (0..cp.vertices.len())
        .find(|&v| !cp.vertices[v].is_boundary)
        .expect("hay un vertice interior");
    cp.vertices[v].position.x += 0.013;
    cp.vertices[v].position.y -= 0.007;
    let report = report_of(&request(1, cp));
    let FigureVerdict::NotFlat { culprits } = &report.verdict else {
        panic!("{:?}", report.verdict)
    };
    let locales: Vec<_> = culprits
        .iter()
        .filter(|c| {
            matches!(
                c.cause,
                CulpritCause::LocalFlatFold
                    | CulpritCause::Kawasaki
                    | CulpritCause::Maekawa
                    | CulpritCause::OddDegree
            )
        })
        .collect();
    assert!(!locales.is_empty(), "debia haber culpables locales");
    for c in locales {
        let mut run = 0usize;
        let mut longest = 0usize;
        for ch in c.text.chars() {
            run = if ch.is_ascii_digit() || ch == '.' { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        assert!(longest <= 6, "numero con demasiados digitos en: {}", c.text);
    }
}
