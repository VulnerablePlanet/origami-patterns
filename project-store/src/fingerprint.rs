//! Huella de contenido: (longitud, FNV-1a 64) de los bytes de `project.origami`.
//!
//! Sirve a dos cosas, con la MISMA función y sin dependencias (nada de `sha2`):
//! la concurrencia optimista (`save` con `expected`) y la idempotencia de la
//! migración del autosave legado. FNV no es criptográfico, y no hace falta:
//! aquí no hay adversario; una colisión (2⁻⁶⁴) solo omitiría un aviso.

use serde::{Deserialize, Serialize};

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Fingerprint {
    pub len: u64,
    pub hash: u64,
}

impl Fingerprint {
    pub fn of(bytes: &[u8]) -> Self {
        let mut hash = FNV_OFFSET;
        for &b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(FNV_PRIME);
        }
        Fingerprint { len: bytes.len() as u64, hash }
    }
}

/// Forma textual que usa `migrated.json`: `fnv1a64:<hex de 16 cifras>`.
impl std::fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "fnv1a64:{:016x}", self.hash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Vectores de referencia publicados de FNV-1a de 64 bits.
    #[test]
    fn coincide_con_los_vectores_conocidos_de_fnv1a_64() {
        assert_eq!(Fingerprint::of(b"").hash, 0xcbf2_9ce4_8422_2325);
        assert_eq!(Fingerprint::of(b"a").hash, 0xaf63_dc4c_8601_ec8c);
        assert_eq!(Fingerprint::of(b"foobar").hash, 0x8594_4171_f739_67e8);
    }

    #[test]
    fn un_solo_byte_cambia_la_huella() {
        let base = b"proyecto de origami".to_vec();
        let a = Fingerprint::of(&base);
        for i in 0..base.len() {
            let mut otro = base.clone();
            otro[i] ^= 1;
            assert_ne!(Fingerprint::of(&otro), a, "byte {i}");
        }
        // Y la longitud cuenta aunque el hash coincidiera.
        assert_ne!(Fingerprint::of(&base[..base.len() - 1]), a);
    }

    #[test]
    fn mismos_bytes_misma_huella_y_formato_textual() {
        let a = Fingerprint::of(b"hola");
        assert_eq!(a, Fingerprint::of(b"hola"));
        assert_eq!(a.len, 4);
        assert_eq!(Fingerprint::of(b"a").to_string(), "fnv1a64:af63dc4c8601ec8c");
    }
}
