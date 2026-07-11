// Tests del lector de dataset JSONL del contrato.

use ai_service::dataset::Dataset;

#[test]
fn filters_invalid_and_detects_dim() {
    // 3 válidas + 1 inválida, todas D = 3.
    let jsonl = r#"
{"params": [0.1, 0.2, 0.3], "valid": true}
{"params": [0.4, 0.5, 0.6], "valid": false}
{"params": [0.7, 0.8, 0.9], "valid": true}
{"params": [0.0, 0.1, 0.2], "valid": true, "cp": {"foo": 1}, "stages": {"a": 2}}
"#;
    let ds = Dataset::from_str(jsonl).unwrap();
    assert_eq!(ds.input_dim, 3);
    // La inválida se descarta: quedan 3.
    assert_eq!(ds.len(), 3);
}

#[test]
fn rejects_inconsistent_dimension() {
    let jsonl = "{\"params\": [0.1, 0.2], \"valid\": true}\n{\"params\": [0.1, 0.2, 0.3], \"valid\": true}\n";
    let err = Dataset::from_str(jsonl);
    assert!(err.is_err(), "debería rechazar dimensiones inconsistentes");
}

#[test]
fn split_is_deterministic() {
    let samples: Vec<Vec<f32>> = (0..100)
        .map(|i| vec![i as f32, (i * 2) as f32, (i * 3) as f32])
        .collect();
    let ds = Dataset::from_vecs(samples).unwrap();

    let (t1, v1) = ds.split(0.2, 42);
    let (t2, v2) = ds.split(0.2, 42);

    assert_eq!(v1.len(), 20);
    assert_eq!(t1.len(), 80);
    // Mismo seed ⇒ mismo split, byte a byte.
    assert_eq!(v1.samples(), v2.samples());
    assert_eq!(t1.samples(), t2.samples());

    // Distinto seed ⇒ (con altísima probabilidad) split distinto.
    let (_t3, v3) = ds.split(0.2, 7);
    assert_ne!(v1.samples(), v3.samples());
}
