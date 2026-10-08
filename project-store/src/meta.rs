//! Metadatos de un proyecto (`meta.json`) y su vista en el listado.
//!
//! `meta.json` es una CACHÉ reconstruible (INV-7): la fuente de verdad es
//! `project.origami`. Por eso leerlo es tolerante —cualquier cosa ilegible se
//! trata como «ausente»— y la reconstrucción vive en `store.rs`.

use crate::clock::UtcMillis;
use crate::error::StoreError;
use crate::id::ProjectId;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Versión del esquema de `meta.json`. Un `schema` mayor se lee como ilegible.
pub const META_SCHEMA: u32 = 1;

/// Máximo de caracteres de un nombre de proyecto (tras recortar espacios).
pub const MAX_NAME_CHARS: usize = 120;

/// Nombre humano de un proyecto: 1–120 caracteres tras recortar. NUNCA es un
/// nombre de archivo (la carpeta es el `ProjectId`), así que no se valida
/// contra caracteres del sistema operativo.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProjectName(String);

impl ProjectName {
    pub fn parse(text: &str) -> Result<Self, StoreError> {
        let trimmed = text.trim();
        let chars = trimmed.chars().count();
        if chars == 0 || chars > MAX_NAME_CHARS {
            return Err(StoreError::InvalidName);
        }
        Ok(ProjectName(trimmed.to_string()))
    }

    /// Como `parse`, pero RECORTA a 120 caracteres en vez de rechazar: para los
    /// nombres que vienen de un archivo ajeno (reconstrucción, importación).
    /// `None` si queda vacío.
    pub fn clamp(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        let cut: String = trimmed.chars().take(MAX_NAME_CHARS).collect();
        ProjectName::parse(&cut).ok()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ProjectName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for ProjectName {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for ProjectName {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        ProjectName::parse(&text).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectMeta {
    pub id: ProjectId,
    pub name: ProjectName,
    pub created_at: UtcMillis,
    /// Cambia con cada `save`; renombrar NO lo toca (decisión de la spec).
    pub modified_at: UtcMillis,
    /// `Some` = en la papelera. La carpeta no se mueve: la papelera es un estado.
    pub trashed_at: Option<UtcMillis>,
    pub format_version: u32,
    /// +1 por `save`. Informativo; gancho de una sincronización futura.
    pub revision: u64,
}

/// Forma en disco (`schema` incluido).
#[derive(Serialize, Deserialize)]
struct MetaFile {
    schema: u32,
    id: ProjectId,
    name: ProjectName,
    created_at: UtcMillis,
    modified_at: UtcMillis,
    trashed_at: Option<UtcMillis>,
    format_version: u32,
    revision: u64,
}

impl ProjectMeta {
    /// El texto de `meta.json`.
    pub fn to_json(&self) -> String {
        let file = MetaFile {
            schema: META_SCHEMA,
            id: self.id,
            name: self.name.clone(),
            created_at: self.created_at,
            modified_at: self.modified_at,
            trashed_at: self.trashed_at,
            format_version: self.format_version,
            revision: self.revision,
        };
        serde_json::to_string_pretty(&file).expect("estructura serializable por construcción")
    }

    /// Lee `meta.json`. `None` si es ilegible, si su `schema` es MAYOR que el
    /// soportado o si le faltan campos: en todos los casos el llamador
    /// reconstruye desde `project.origami`. Los campos desconocidos se ignoran.
    pub fn from_json(text: &str) -> Option<ProjectMeta> {
        let file: MetaFile = serde_json::from_str(text).ok()?;
        if file.schema > META_SCHEMA {
            return None;
        }
        Some(ProjectMeta {
            id: file.id,
            name: file.name,
            created_at: file.created_at,
            modified_at: file.modified_at,
            trashed_at: file.trashed_at,
            format_version: file.format_version,
            revision: file.revision,
        })
    }
}

/// Estado de salud de un proyecto en el listado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Health {
    Ok,
    /// `project.origami` no pasa `load_project`: no se borra, se puede exportar en bruto.
    Damaged(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedProject {
    pub meta: ProjectMeta,
    pub health: Health,
    /// Otra instancia lo tiene abierto. En F1 siempre `false` (los bloqueos llegan en F2).
    pub locked_elsewhere: bool,
    /// `meta.json` ausente o ilegible: `meta` se reconstruyó EN MEMORIA desde el
    /// `.origami` y NO se escribió (`list` solo lee). Quien quiera que la próxima
    /// lista no repita el trabajo llama a `DirStore::persist_rebuilt_meta`.
    pub cache_stale: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::{IdSource, RandomIdsForTests};

    #[test]
    fn nombre_vacio_o_solo_espacios_es_invalido() {
        for malo in ["", " ", "   \t\n ", "\u{a0}"] {
            assert_eq!(ProjectName::parse(malo), Err(StoreError::InvalidName), "`{malo}`");
        }
    }

    #[test]
    fn el_limite_es_120_caracteres_no_bytes() {
        assert!(ProjectName::parse(&"a".repeat(120)).is_ok());
        assert_eq!(ProjectName::parse(&"a".repeat(121)), Err(StoreError::InvalidName));
        // 120 caracteres de 2 bytes cada uno (240 bytes) siguen siendo válidos.
        assert!(ProjectName::parse(&"ñ".repeat(120)).is_ok());
        assert_eq!(ProjectName::parse(&"ñ".repeat(121)), Err(StoreError::InvalidName));
        // Los espacios de los extremos no cuentan.
        assert!(ProjectName::parse(&format!("  {}  ", "a".repeat(120))).is_ok());
    }

    #[test]
    fn recorta_los_espacios_de_los_extremos() {
        assert_eq!(ProjectName::parse("  Grulla  ").unwrap().as_str(), "Grulla");
        assert_eq!(ProjectName::parse("a  b").unwrap().as_str(), "a  b", "los del medio se quedan");
    }

    #[test]
    fn clamp_recorta_en_vez_de_rechazar() {
        assert_eq!(ProjectName::clamp(&"x".repeat(500)).unwrap().as_str().len(), 120);
        assert_eq!(ProjectName::clamp("   "), None);
    }

    fn sample() -> ProjectMeta {
        ProjectMeta {
            id: RandomIdsForTests::new(1).new_id(),
            name: ProjectName::parse("Grulla").unwrap(),
            created_at: UtcMillis(1_000),
            modified_at: UtcMillis(2_000),
            trashed_at: Some(UtcMillis(3_000)),
            format_version: 1,
            revision: 7,
        }
    }

    /// PS-META-1: el JSON lleva `schema` y `revision`, y vuelve igual.
    #[test]
    fn meta_json_lleva_schema_y_revision_y_hace_ida_y_vuelta() {
        let m = sample();
        let json = m.to_json();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["schema"], 1);
        assert_eq!(v["revision"], 7);
        assert_eq!(v["trashed_at"], 3000);
        assert_eq!(v["id"], m.id.as_dir_name());
        assert_eq!(ProjectMeta::from_json(&json), Some(m));
    }

    #[test]
    fn trashed_at_none_viaja_como_null() {
        let mut m = sample();
        m.trashed_at = None;
        let json = m.to_json();
        assert!(json.contains("\"trashed_at\": null"));
        assert_eq!(ProjectMeta::from_json(&json), Some(m));
    }

    /// Lo ilegible, incompleto o de un esquema FUTURO se lee como ausente.
    #[test]
    fn lo_ilegible_o_de_un_schema_mayor_no_se_lee() {
        let m = sample();
        assert_eq!(ProjectMeta::from_json(""), None);
        assert_eq!(ProjectMeta::from_json("no json"), None);
        assert_eq!(ProjectMeta::from_json("{}"), None);
        let futuro = m.to_json().replace("\"schema\": 1", "\"schema\": 2");
        assert_ne!(futuro, m.to_json());
        assert_eq!(ProjectMeta::from_json(&futuro), None);
        let sin_nombre = m.to_json().replace("\"Grulla\"", "\"\"");
        assert_eq!(ProjectMeta::from_json(&sin_nombre), None, "nombre inválido");
        let id_malo = m.to_json().replace(&m.id.as_dir_name(), "../x");
        assert_eq!(ProjectMeta::from_json(&id_malo), None, "id inválido");
    }

    #[test]
    fn campos_desconocidos_se_ignoran() {
        let json = sample().to_json().replacen('{', "{\"extra\": [1, 2],", 1);
        assert_eq!(ProjectMeta::from_json(&json), Some(sample()));
    }
}
