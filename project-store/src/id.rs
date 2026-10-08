//! `ProjectId`: UUID v4 que es el nombre de la carpeta de cada proyecto.
//!
//! No se deriva del nombre, la fecha ni el orden (PS-DOM-1). Es también el
//! enganche futuro de la sincronización con servidor: el mismo id en los dos
//! lados.
//!
//! Este crate NO tiene generador de azar: los ids los da un [`IdSource`]
//! inyectado. En producción `client` implementa el trait con `uuid` + `v4`
//! (en wasm32 usa `crypto.getRandomValues`); aquí solo hay una fuente
//! determinista para tests, hecha con `Builder::from_random_bytes`.

use crate::error::StoreError;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::cell::Cell;
use uuid::Uuid;

/// Longitud del texto canónico de un UUID: 8-4-4-4-12 con guiones.
const CANONICAL_LEN: usize = 36;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectId(Uuid);

impl ProjectId {
    /// Valida y construye un id desde texto: 36 caracteres en `[0-9a-f-]` (en
    /// minúsculas, forma canónica) y versión 4. Es la PRIMERA barrera contra el
    /// path traversal (`../x`): un id jamás llega a una ruta sin pasar por aquí.
    pub fn parse(text: &str) -> Result<Self, StoreError> {
        if text.len() != CANONICAL_LEN
            || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-'))
        {
            return Err(StoreError::InvalidId);
        }
        let uuid = Uuid::parse_str(text).map_err(|_| StoreError::InvalidId)?;
        if uuid.get_version_num() != 4 {
            return Err(StoreError::InvalidId);
        }
        Ok(ProjectId(uuid))
    }

    /// Envuelve un UUID v4 ya construido por un [`IdSource`]. Rechaza otras
    /// versiones: el contrato es «solo v4».
    pub fn from_uuid(uuid: Uuid) -> Result<Self, StoreError> {
        if uuid.get_version_num() != 4 {
            return Err(StoreError::InvalidId);
        }
        Ok(ProjectId(uuid))
    }

    /// Nombre de la carpeta del proyecto: el texto canónico en minúsculas.
    pub fn as_dir_name(&self) -> String {
        self.0.hyphenated().to_string()
    }
}

impl std::fmt::Display for ProjectId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.hyphenated())
    }
}

impl Serialize for ProjectId {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.as_dir_name())
    }
}

impl<'de> Deserialize<'de> for ProjectId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        ProjectId::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// De dónde salen los ids nuevos.
pub trait IdSource {
    fn new_id(&self) -> ProjectId;
}

/// Fuente de ids PARA TESTS: determinista (LCG con semilla), pero con los 122
/// bits «aleatorios» que exige la v4. No usar en producción.
pub struct RandomIdsForTests {
    state: Cell<u64>,
}

impl RandomIdsForTests {
    pub fn new(seed: u64) -> Self {
        RandomIdsForTests { state: Cell::new(seed) }
    }

    fn next_u64(&self) -> u64 {
        let s =
            self.state.get().wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.state.set(s);
        s ^ (s >> 29)
    }
}

impl IdSource for RandomIdsForTests {
    fn new_id(&self) -> ProjectId {
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&self.next_u64().to_le_bytes());
        bytes[8..].copy_from_slice(&self.next_u64().to_le_bytes());
        // `from_random_bytes` fija los bits de versión (4) y variante.
        ProjectId(uuid::Builder::from_random_bytes(bytes).into_uuid())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PS-DOM-1: dos `new_id` son distintos y ambos v4.
    #[test]
    fn dos_ids_distintos_y_ambos_v4() {
        let ids = RandomIdsForTests::new(1);
        let (a, b) = (ids.new_id(), ids.new_id());
        assert_ne!(a, b);
        for id in [a, b] {
            assert_eq!(id.0.get_version_num(), 4);
            assert_eq!(id.as_dir_name().len(), 36);
            assert_eq!(ProjectId::parse(&id.as_dir_name()), Ok(id), "ida y vuelta");
        }
    }

    #[test]
    fn la_misma_semilla_da_la_misma_secuencia() {
        let (a, b) = (RandomIdsForTests::new(7), RandomIdsForTests::new(7));
        assert_eq!(a.new_id(), b.new_id());
        assert_eq!(a.new_id(), b.new_id());
    }

    /// PS-DOM-1: lo que NO es un id v4 canónico se rechaza sin tocar nada.
    #[test]
    fn rechaza_lo_que_no_es_un_uuid_v4_canonico() {
        let bueno = RandomIdsForTests::new(3).new_id().as_dir_name();
        assert!(ProjectId::parse(&bueno).is_ok());
        let malos = [
            "../x".to_string(),
            "..\\..\\windows".to_string(),
            String::new(),
            bueno[..35].to_string(),        // 35 caracteres
            format!("{bueno}0"),            // 37 caracteres
            bueno.to_uppercase(),           // mayúsculas
            bueno.replace('-', "_"),        // separador distinto
            bueno.replace('-', ""),         // forma «simple» de 32 cifras, que `Uuid` aceptaría
            format!("{}/..", &bueno[..33]), // 36 caracteres con un separador de ruta
            // v7: 36 caracteres canónicos pero de otra versión
            "018f3b6e-7c3a-7a3b-8c3d-0123456789ab".to_string(),
            // v1
            "6ba7b810-9dad-11d1-80b4-00c04fd430c8".to_string(),
            // llaves y urn que `Uuid::parse_str` aceptaría
            "{6ba7b810-9dad-41d1-80b4-00c04fd430c8}".to_string(),
        ];
        for m in malos {
            assert_eq!(ProjectId::parse(&m), Err(StoreError::InvalidId), "`{m}`");
        }
    }

    #[test]
    fn serde_valida_al_leer() {
        let id = RandomIdsForTests::new(5).new_id();
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, format!("\"{}\"", id.as_dir_name()));
        assert_eq!(serde_json::from_str::<ProjectId>(&json).unwrap(), id);
        assert!(serde_json::from_str::<ProjectId>("\"../x\"").is_err());
    }

    #[test]
    fn from_uuid_solo_admite_v4() {
        assert!(ProjectId::from_uuid(Uuid::nil()).is_err());
        assert!(ProjectId::from_uuid(RandomIdsForTests::new(2).new_id().0).is_ok());
    }
}
