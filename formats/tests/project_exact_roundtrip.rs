//! `load_project` lee los `f64` EXACTOS (sonda C.11 convertida en test).
//!
//! Con el lector por defecto de `serde_json` (sin `float_roundtrip`) el 99 % de
//! los documentos de 10 pliegues aleatorios y el 100 % de los de 100 y 900 NO
//! volvían iguales tras `save_project → load_project`: ≈ 9,4 % de los `f64`
//! aleatorios cambiaban en el último bit. Estos tests fijan el contrato nuevo.

use editor_core::document::EditorDocument;
use engine::planar::SegmentAssignment;
use formats::project::{load_project, save_project, ProjectError, ViewPrefs};

/// LCG (Knuth MMIX) con semilla fija: determinista, sin dependencias.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 ^ (self.0 >> 29)
    }

    /// Uniforme en [0, 1) con 53 bits: coordenadas con mantisa llena, el caso
    /// en que el camino rápido del lector por defecto se equivoca.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn random_document(rng: &mut Lcg, creases: usize) -> EditorDocument {
    let size = 2.0;
    let mut d = EditorDocument::new(size, 16).unwrap();
    let mut added = 0;
    while added < creases {
        let a = (rng.unit() * size, rng.unit() * size);
        let b = (rng.unit() * size, rng.unit() * size);
        let assignment = if rng.next().is_multiple_of(2) {
            SegmentAssignment::Mountain
        } else {
            SegmentAssignment::Valley
        };
        if let Ok(Some(_)) = d.add_crease(a, b, assignment) {
            added += 1;
        }
    }
    d
}

/// C.11: `load(save(d)) == d` y la re-serialización es idéntica byte a byte.
#[test]
fn documentos_aleatorios_vuelven_iguales_bit_a_bit() {
    let mut rng = Lcg(0xC11);
    for (pliegues, documentos) in [(10usize, 40usize), (100, 20), (900, 4)] {
        let mut discrepancias = 0;
        for _ in 0..documentos {
            let d = random_document(&mut rng, pliegues);
            let view = Some(ViewPrefs { center: (rng.unit(), rng.unit()), half_extent: 0.5 });
            let json = save_project("aleatorio", &d, view);
            let cargado = load_project(&json).expect("carga");
            if cargado.document != d || cargado.view != view {
                discrepancias += 1;
                continue;
            }
            let otra_vez = save_project("aleatorio", &cargado.document, cargado.view);
            if otra_vez != json {
                discrepancias += 1;
            }
        }
        assert_eq!(discrepancias, 0, "{pliegues} pliegues: {discrepancias}/{documentos} difieren");
    }
}

/// Un `.origami` escrito por la build anterior (mismo formato v1; solo cambia
/// el LECTOR) abre: aquí con otra disposición del texto (compacto, sin
/// indentación), que el escritor actual no produce pero un editor externo sí.
#[test]
fn un_origami_compacto_de_otra_mano_abre_igual() {
    let mut rng = Lcg(7);
    let d = random_document(&mut rng, 25);
    let bonito = save_project("viejo", &d, None);
    let valor: serde_json::Value = serde_json::from_str(&bonito).unwrap();
    let compacto = serde_json::to_string(&valor).unwrap();
    assert_ne!(compacto, bonito);
    let cargado = load_project(&compacto).expect("abre");
    assert_eq!(cargado.name, "viejo");
    assert_eq!(cargado.document.elements().len(), d.elements().len());
}

/// `NaN` e `Infinity` NO son JSON: se rechazan, como antes. Un desborde
/// (`1e400`) también: nunca entra un infinito al documento.
#[test]
fn nan_infinity_y_desbordes_se_rechazan() {
    let d = EditorDocument::new(2.0, 16).unwrap();
    let json = save_project("x", &d, Some(ViewPrefs { center: (0.0, 0.0), half_extent: 1.0 }));
    for malo in ["NaN", "Infinity", "-Infinity", "1e400"] {
        let roto = json.replacen("\"half_extent\": 1.0", &format!("\"half_extent\": {malo}"), 1);
        assert_ne!(roto, json);
        assert!(matches!(load_project(&roto), Err(ProjectError::Json(_))), "{malo}");
    }
}

/// Un error de sintaxis llega con línea y columna (el usuario puede ubicarlo).
#[test]
fn los_errores_de_json_dicen_donde() {
    let Err(ProjectError::Json(msg)) = load_project("{\n  \"version\": ?\n}") else {
        panic!("debía ser un error de JSON");
    };
    assert!(msg.contains("línea 2"), "{msg}");
}

/// Medición T1.4 (NO corre por defecto; sin sentido en debug):
/// `cargo test -p formats --release --test project_exact_roundtrip -- --ignored --nocapture`.
/// Compara el lector exacto con `serde_json::from_str` sobre ~343 KB (900 pliegues).
#[test]
#[ignore = "medición: usar --release --ignored --nocapture"]
fn coste_de_carga_de_900_pliegues() {
    use std::time::Instant;
    let mut rng = Lcg(900);
    let d = random_document(&mut rng, 900);
    let json = save_project("grande", &d, None);
    let repeticiones = 50;

    let t = Instant::now();
    for _ in 0..repeticiones {
        std::hint::black_box(load_project(std::hint::black_box(&json)).unwrap());
    }
    let exacto = t.elapsed() / repeticiones;

    let t = Instant::now();
    for _ in 0..repeticiones {
        std::hint::black_box(
            serde_json::from_str::<formats::project::ProjectFile>(std::hint::black_box(&json))
                .unwrap(),
        );
    }
    let estandar = t.elapsed() / repeticiones;

    println!(
        "MEDIDA: {} bytes; load_project (exacto + integridad) {:?}; serde_json::from_str {:?}",
        json.len(),
        exacto,
        estandar
    );
}
