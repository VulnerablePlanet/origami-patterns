//! Tests de la gramática y del contrato del dataset (Fase 1.2).
//!
//! Cubren: (a) expansión determinista, (b) roundtrip params↔vector, (c) validez
//! ≥ 70 % de un lote sembrado SIN post-procesado, (d) toda muestra válida vuelve
//! a pasar `validate_crease_pattern`.

use data::grammar::{expand, GrammarError, GrammarParams, PARAM_DIM};
use engine::validate::{validate_crease_pattern, ValidationConfig};
use rand::rngs::StdRng;
use rand::SeedableRng;

fn cp_json(params: &GrammarParams) -> String {
    serde_json::to_string(&expand(params).unwrap()).unwrap()
}

/// (a) Determinismo: mismos parámetros → exactamente el mismo crease pattern.
#[test]
fn expand_is_deterministic() {
    let params = GrammarParams {
        n_cols_faces: 3,
        n_rows_faces: 2,
        beta_base: 1.25,
        beta_slope: 0.02,
        rho_drive: 0.9,
        scale: 1.1,
        width_ratio: 1.2,
        drive_sign: 1.0,
    };
    assert_eq!(cp_json(&params), cp_json(&params));
}

/// (a bis) Determinismo del muestreo: misma semilla → misma secuencia de CPs.
#[test]
fn sampling_is_deterministic() {
    let mut a = StdRng::seed_from_u64(2024);
    let mut b = StdRng::seed_from_u64(2024);
    for _ in 0..30 {
        let pa = GrammarParams::sample(&mut a);
        let pb = GrammarParams::sample(&mut b);
        assert_eq!(pa, pb);
        assert_eq!(cp_json(&pa), cp_json(&pb));
    }
}

/// (b) Roundtrip `GrammarParams → Vec<f64> → GrammarParams`: discretos exactos,
/// continuos hasta epsilon, dimensión fija.
#[test]
fn params_vector_roundtrip() {
    let mut rng = StdRng::seed_from_u64(99);
    for _ in 0..500 {
        let p = GrammarParams::sample(&mut rng);
        let v = p.to_vector();
        assert_eq!(v.len(), PARAM_DIM, "dimensión fija del vector");
        assert!(v.iter().all(|x| (0.0..=1.0).contains(x)), "vector en [0,1]");

        let q = GrammarParams::from_vector(&v).unwrap();
        assert_eq!(q.n_cols_faces, p.n_cols_faces);
        assert_eq!(q.n_rows_faces, p.n_rows_faces);
        assert_eq!(q.drive_sign, p.drive_sign);
        assert!((q.beta_base - p.beta_base).abs() < 1e-9);
        assert!((q.beta_slope - p.beta_slope).abs() < 1e-9);
        assert!((q.rho_drive - p.rho_drive).abs() < 1e-9);
        assert!((q.scale - p.scale).abs() < 1e-9);
        assert!((q.width_ratio - p.width_ratio).abs() < 1e-9);
    }
}

/// (b bis) Todo vector de `[0,1]^PARAM_DIM` decodifica a parámetros legales y
/// expande sin pánico (contrato con el VAE: el cubo unidad es dominio total).
#[test]
fn arbitrary_unit_vector_decodes_and_expands() {
    let mut rng = StdRng::seed_from_u64(7);
    for _ in 0..500 {
        let v: Vec<f64> = (0..PARAM_DIM).map(|_| rand::Rng::gen::<f64>(&mut rng)).collect();
        let p = GrammarParams::from_vector(&v).unwrap();
        assert!(expand(&p).is_ok(), "expand debe tener éxito para params legales");
    }
}

/// (b ter) `from_vector` rechaza dimensiones incorrectas.
#[test]
fn from_vector_rejects_wrong_dimension() {
    let short = vec![0.5; PARAM_DIM - 1];
    assert_eq!(
        GrammarParams::from_vector(&short),
        Err(GrammarError::VectorDim {
            got: PARAM_DIM - 1,
            expected: PARAM_DIM
        })
    );
}

/// (c) + (d) Un lote de 50 muestras con semilla fija alcanza ≥ 70 % de validez
/// SIN post-procesado, y toda muestra marcada válida vuelve a pasar el validador.
///
/// El umbral duro es la DoD (≥ 70 %); la banda estrecha es guardia de regresión
/// del valor medido con `seed = 42` (43/50 = 86 %). Si esta banda se rompe, se
/// AJUSTAN LOS RANGOS de la gramática, nunca los validadores.
#[test]
fn seeded_batch_reaches_validity_floor_and_revalidates() {
    let mut rng = StdRng::seed_from_u64(42);
    let config = ValidationConfig::default();
    let n = 50usize;
    let mut valid = 0usize;

    for _ in 0..n {
        let params = GrammarParams::sample(&mut rng);
        let cp = expand(&params).expect("expand no debe fallar en el rango muestreado");
        let report = validate_crease_pattern(&cp, &config);
        if report.is_valid {
            valid += 1;
            // (d) Re-ejecución: una muestra marcada válida DEBE volver a pasar.
            let recheck = validate_crease_pattern(&cp, &config);
            assert!(recheck.is_valid, "muestra válida no revalida como válida");
        }
    }

    let pct = 100.0 * valid as f64 / n as f64;
    assert!(pct >= 70.0, "validez {pct:.1}% por debajo del piso de la DoD (70%)");
    assert!(
        (78.0..=94.0).contains(&pct),
        "validez {pct:.1}% fuera de la banda de regresión esperada (~86%)"
    );
}
