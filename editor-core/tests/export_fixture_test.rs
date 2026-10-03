//! Exportador de fixtures para los tests del motor. NO corre en la suite: se
//! invoca a mano cuando hay que regenerar el fichero.

use editor_core::generators;

/// Exporta el waterbomb 3×3 (celda 0.3, como `branch_test`) a
/// `engine/tests/fixtures/waterbomb_3x3.json`, en el mismo formato que
/// `miura_3x3.json`: el `CreasePattern` serializado por el propio motor.
///
/// El fixture existe para que los tests del motor ejerciten el patrón que más
/// cuesta plegar sin depender de editor-core (el motor no lo puede importar).
///
/// Regenerar: `cargo test -p editor-core --test export_fixture_test -- --ignored`.
#[test]
#[ignore = "regenera un fixture; ejecutar a mano"]
fn exporta_waterbomb_3x3() {
    let cp = generators::waterbomb(3, 0.3)
        .expect("generador válido")
        .to_crease_pattern()
        .expect("el patrón debe planarizar");
    let json = serde_json::to_string_pretty(&cp).expect("serializable");
    let ruta = concat!(env!("CARGO_MANIFEST_DIR"), "/../engine/tests/fixtures/waterbomb_3x3.json");
    std::fs::write(ruta, json + "\n").expect("escribir el fixture");
}

/// Exporta el waterbomb 6×6 (85 vértices) a `waterbomb_6x6.json`, COMPACTO: es
/// la malla más grande con la que se mide el coste del Newton (el 3×3 son 25
/// vértices y no deja ver cómo escala el ensamblado ni el Cholesky).
#[test]
#[ignore = "regenera un fixture; ejecutar a mano"]
fn exporta_waterbomb_6x6() {
    let cp = generators::waterbomb(6, 0.3)
        .expect("generador válido")
        .to_crease_pattern()
        .expect("el patrón debe planarizar");
    let json = serde_json::to_string(&cp).expect("serializable");
    let ruta = concat!(env!("CARGO_MANIFEST_DIR"), "/../engine/tests/fixtures/waterbomb_6x6.json");
    std::fs::write(
        ruta,
        json + "
",
    )
    .expect("escribir el fixture");
}
