//! Cable binario exacto y huella de la malla.

use crate::FigureMesh;
use serde::de::DeserializeOwned;
use serde::Serialize;

/// Un mensaje que no se pudo decodificar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireError(pub String);

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "mensaje del cable ilegible: {}", self.0)
    }
}

impl std::error::Error for WireError {}

/// Codifica un mensaje: postcard, con los `f64` como sus 8 bytes little-endian (los bits).
/// Nunca entra en panico: un valor que no se pudiera serializar da un vector vacio, que
/// [`decode`] rechaza.
pub fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_stdvec(value).unwrap_or_default()
}

/// Decodifica un mensaje. Estricto: los bytes sobrantes son un error (un mensaje truncado o
/// pegado a otro no se acepta a medias). Nunca entra en panico con bytes arbitrarios.
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, WireError> {
    match postcard::take_from_bytes::<T>(bytes) {
        Ok((value, [])) => Ok(value),
        Ok((_, rest)) => Err(WireError(format!("{} bytes sobrantes", rest.len()))),
        Err(e) => Err(WireError(e.to_string())),
    }
}

/// FNV-1a de 64 bits sobre palabras de 64 bits (la misma de las huellas doradas del motor,
/// `formats/tests/flat_figure_golden_test.rs`).
struct Fnv(u64);

impl Fnv {
    fn new() -> Fnv {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
    fn mix(&mut self, x: u64) {
        for i in 0..8 {
            self.0 = (self.0 ^ ((x >> (8 * i)) & 0xff)).wrapping_mul(0x0100_0000_01b3);
        }
    }
}

/// Huella de la malla: grosor, puntos (x, y) como bits, nodos (punto, k) y triangulos. Es
/// IDENTICA a la huella dorada de la figura del motor: un cambio en un solo bit la rompe.
pub fn fingerprint(mesh: &FigureMesh) -> u64 {
    let mut h = Fnv::new();
    h.mix(mesh.thickness.to_bits());
    h.mix(mesh.points.len() as u64);
    for p in &mesh.points {
        h.mix(p[0].to_bits());
        h.mix(p[1].to_bits());
    }
    h.mix(mesh.nodes.len() as u64);
    for n in &mesh.nodes {
        h.mix(u64::from(n[0]));
        h.mix(u64::from(n[1]));
    }
    h.mix(mesh.triangles.len() as u64);
    for t in &mesh.triangles {
        for &x in t {
            h.mix(u64::from(x));
        }
    }
    h.0
}
