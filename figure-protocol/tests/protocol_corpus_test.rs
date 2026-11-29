//! Corpus local del usuario por el protocolo (cambio `estado-plano-con-capas`, W.2/W.3).
//!
//! Todo `#[ignore]`: lee los FOLD exportados de `ORIGAMI_FOLD_DIR` (nunca van al repo) y se salta
//! con un mensaje si no estan. Comprueba las huellas doradas de Bookman y GenericMan16 POR EL
//! CABLE, los culpables de hutao (Unsatisfiable, poligonos de caras del CP convexificado) y
//! dragon (NotFlat, puntos en vertices del CP) y mide el tamano de los mensajes.

use engine::cp::CreasePattern;
use figure_protocol::{
    decode, encode, fingerprint, run_job, CulpritGeom, FigureReport, FigureRequest, FigureVerdict,
    PROTOCOL,
};
use std::path::PathBuf;

fn load(name: &str) -> Option<CreasePattern> {
    let dir = std::env::var_os("ORIGAMI_FOLD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Users\sergi\OneDrive\Pictures\origami\fold-255c3e0"));
    let Ok(text) = std::fs::read_to_string(dir.join(format!("{name}.fold"))) else {
        eprintln!("SALTADO: no existe {name}.fold en {}", dir.display());
        return None;
    };
    Some(formats::fold::from_fold(&text).unwrap_or_else(|e| panic!("{name}: {e:?}")).cp)
}

fn request(cp: CreasePattern) -> FigureRequest {
    FigureRequest { protocol: PROTOCOL, job: 1, cp, work_cap: None, thickness: None }
}

#[test]
#[ignore = "corpus local: lee los FOLD exportados de ORIGAMI_FOLD_DIR"]
fn huellas_doradas_del_corpus_por_el_cable_y_tamano_de_los_mensajes() {
    for (name, golden) in
        // Por el protocolo la figura se calcula en la numeracion CANONICA del patron (`canon`):
        // la malla sale con otro orden de puntos y triangulos que la del motor sobre el FOLD tal
        // cual (antes, 0xffd5a5885e5ffca6 y 0x6c6181590ed8ffd7, las de `formats`).
        [("bookman", 0x21a0928d210f2594u64), ("genericman16", 0xb51be4dd24bcf4d7u64)]
    {
        let Some(cp) = load(name) else { return };
        let req = request(cp);
        let req_bytes = encode(&req);
        let req2: FigureRequest = decode(&req_bytes).unwrap();
        assert_eq!(req2, req, "{name}: la peticion no vuelve bit a bit");
        let report = run_job(&req2, |_, _| {}, || true).unwrap();
        let rep_bytes = encode(&report);
        let back: FigureReport = decode(&rep_bytes).unwrap();
        assert_eq!(back, report, "{name}: el informe no vuelve bit a bit");
        assert_eq!(encode(&back), rep_bytes);
        let FigureVerdict::Figure(m) = &back.verdict else { panic!("{name}: sin figura") };
        eprintln!(
            "TAMANO {name}: peticion {} bytes, informe {} bytes (puntos {}, nodos {}, triangulos {})",
            req_bytes.len(),
            rep_bytes.len(),
            m.points.len(),
            m.nodes.len(),
            m.triangles.len()
        );
        assert_eq!(fingerprint(m), golden, "{name}: huella dorada por el cable");
    }
}

#[test]
#[ignore = "corpus local: lee los FOLD exportados de ORIGAMI_FOLD_DIR"]
fn hutao_es_unsatisfiable_con_poligonos_y_dragon_es_not_flat_con_puntos() {
    if let Some(cp) = load("hutao") {
        let report = run_job(&request(cp.clone()), |_, _| {}, || true).unwrap();
        let FigureVerdict::Unsatisfiable { culprits, constraint } = &report.verdict else {
            panic!("hutao debia ser Unsatisfiable: {:?}", report.verdict)
        };
        eprintln!("hutao: {constraint}; {} culpables", culprits.len());
        assert!(!culprits.is_empty());
        let convex = engine::flat_diagnosis::convexify(&cp, 1.94e-7).unwrap();
        for c in culprits {
            let CulpritGeom::Polygon(poly) = &c.geom else { panic!("{c:?}") };
            assert!(
                convex.faces.iter().any(|f| {
                    let p: Vec<[f64; 2]> = f
                        .vertices
                        .iter()
                        .map(|&v| [convex.vertices[v].position.x, convex.vertices[v].position.y])
                        .collect();
                    p == *poly
                }),
                "el poligono no es una cara del CP convexificado"
            );
        }
    }
    if let Some(cp) = load("dragon_drop_cp") {
        let report = run_job(&request(cp.clone()), |_, _| {}, || true).unwrap();
        let FigureVerdict::NotFlat { culprits } = &report.verdict else {
            panic!("dragon debia ser NotFlat: {:?}", report.verdict)
        };
        eprintln!("dragon: {} culpables", culprits.len());
        assert!(!culprits.is_empty());
        for c in culprits {
            if let CulpritGeom::Point(p) = &c.geom {
                assert!(
                    cp.vertices.iter().any(|v| [v.position.x, v.position.y] == *p),
                    "un culpable punto no esta en un vertice del CP"
                );
            }
        }
    }
}
