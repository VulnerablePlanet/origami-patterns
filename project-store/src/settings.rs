//! Ajustes de la aplicación que viven FUERA de la carpeta de proyectos.
//!
//! Hoy hay uno: dónde está la carpeta de proyectos (`projects_dir`). Se guarda
//! en `config.json` dentro de la carpeta de configuración del sistema, no en la
//! de proyectos: si estuviera dentro, cambiar de carpeta sería un círculo.
//!
//! Lectura TOLERANTE: un `config.json` ausente es «todo por defecto»; uno
//! corrupto o de un esquema FUTURO también se lee como por defecto, pero con un
//! aviso, y NUNCA se sobrescribe por el mero hecho de leerlo (el usuario puede
//! querer arreglarlo a mano, o venir de una versión más nueva de la app).

use crate::error::StoreError;
use crate::vfs::Vfs;
use crate::vpath::VPath;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const SETTINGS_FILE: &str = "config.json";
pub const SETTINGS_SCHEMA: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub schema: u32,
    /// Carpeta de proyectos elegida por el usuario; `None` = la de por defecto.
    #[serde(default)]
    pub projects_dir: Option<PathBuf>,
    /// «Avisar de versiones nuevas» (solo escritorio). Un `config.json` anterior al aviso no
    /// tiene el campo y cuenta como ACTIVO.
    #[serde(default = "yes")]
    pub check_updates: bool,
    /// La etiqueta de la Release que el usuario pidio no volver a avisar (`v0.2.0`). Una mas
    /// nueva vuelve a avisar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dismissed_update: Option<String>,
}

fn yes() -> bool {
    true
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            schema: SETTINGS_SCHEMA,
            projects_dir: None,
            check_updates: true,
            dismissed_update: None,
        }
    }
}

/// Por qué un `config.json` no se pudo usar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsProblem {
    Unreadable(String),
    /// Lo escribió una versión más nueva de la aplicación.
    FutureSchema(u32),
}

impl std::fmt::Display for SettingsProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SettingsProblem::Unreadable(e) => {
                write!(f, "No se pudo leer la configuración ({e}); se usa la de por defecto.")
            }
            SettingsProblem::FutureSchema(v) => write!(
                f,
                "La configuración es de una versión más nueva ({v}); se usa la de por defecto \
                 y no se modifica."
            ),
        }
    }
}

impl AppSettings {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("estructura serializable por construcción")
    }

    pub fn from_json(text: &str) -> Result<AppSettings, SettingsProblem> {
        let unreadable = |e: &dyn std::fmt::Display| SettingsProblem::Unreadable(e.to_string());
        let value: serde_json::Value = serde_json::from_str(text).map_err(|e| unreadable(&e))?;
        // El esquema se mira ANTES de interpretar el resto: una versión futura
        // puede haber cambiado la forma de los demás campos.
        let schema = value
            .get("schema")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| unreadable(&"falta el campo schema"))?;
        if schema > u64::from(SETTINGS_SCHEMA) {
            return Err(SettingsProblem::FutureSchema(u32::try_from(schema).unwrap_or(u32::MAX)));
        }
        serde_json::from_value(value).map_err(|e| unreadable(&e))
    }
}

/// Resultado de leer los ajustes: siempre hay unos válidos que usar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedSettings {
    pub settings: AppSettings,
    /// Aviso no modal para el usuario (corrupto o de un esquema futuro).
    pub warning: Option<String>,
}

/// Lee `config.json` del `Vfs` de la carpeta de configuración. NUNCA escribe.
pub async fn load_settings<V: Vfs>(vfs: &V) -> LoadedSettings {
    let fallback = |problem: SettingsProblem| LoadedSettings {
        settings: AppSettings::default(),
        warning: Some(problem.to_string()),
    };
    let Ok(path) = VPath::root().join(SETTINGS_FILE) else {
        return fallback(SettingsProblem::Unreadable("ruta no válida".to_string()));
    };
    let bytes = match vfs.read(&path).await {
        Ok(Some(b)) => b,
        Ok(None) => return LoadedSettings { settings: AppSettings::default(), warning: None },
        Err(e) => return fallback(SettingsProblem::Unreadable(e.to_string())),
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return fallback(SettingsProblem::Unreadable("no es texto UTF-8".to_string()));
    };
    match AppSettings::from_json(text) {
        Ok(settings) => LoadedSettings { settings, warning: None },
        Err(problem) => fallback(problem),
    }
}

/// Guarda los ajustes (atómico). Solo se llama cuando el usuario cambia algo
/// de verdad, nunca como efecto de leer.
pub async fn save_settings<V: Vfs>(vfs: &V, settings: &AppSettings) -> Result<(), StoreError> {
    let path = VPath::root().join(SETTINGS_FILE)?;
    vfs.write_atomic(&path, settings.to_json().as_bytes()).await?;
    Ok(())
}

/// `<Documentos>/Origami Patterns`: la carpeta que se RECOMIENDA al usuario
/// porque suele entrar en la copia de seguridad (OneDrive, etc.). `None` si el
/// sistema no sabe dónde están los documentos.
pub fn recommended_documents_dir(document_dir: Option<&Path>) -> Option<PathBuf> {
    document_dir.map(|d| d.join("Origami Patterns"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block_on::block_on;
    use crate::mem_vfs::MemVfs;

    fn run<T>(f: impl std::future::Future<Output = T>) -> T {
        block_on(f).expect("MemVfs resuelve al instante")
    }

    fn cfg_path() -> VPath {
        VPath::root().join(SETTINGS_FILE).unwrap()
    }

    #[test]
    fn ausente_es_por_defecto_sin_aviso() {
        let l = run(load_settings(&MemVfs::new()));
        assert_eq!(l.settings, AppSettings::default());
        assert_eq!(l.warning, None);
        assert_eq!(l.settings.projects_dir, None);
    }

    #[test]
    fn null_o_sin_el_campo_es_por_defecto_sin_aviso() {
        for texto in [
            r#"{"schema":1,"projects_dir":null}"#,
            r#"{"schema":1}"#,
            r#"{"schema":1,"campo_futuro":[1,2]}"#,
        ] {
            let v = MemVfs::new();
            v.put(&cfg_path(), texto.as_bytes());
            let l = run(load_settings(&v));
            assert_eq!(l.settings, AppSettings::default(), "{texto}");
            assert_eq!(l.warning, None, "{texto}");
        }
    }

    #[test]
    fn ida_y_vuelta_de_una_ruta() {
        let v = MemVfs::new();
        let s = AppSettings {
            schema: SETTINGS_SCHEMA,
            projects_dir: Some(PathBuf::from("D:\\Mis documentos\\Origami Patterns")),
            ..Default::default()
        };
        run(save_settings(&v, &s)).unwrap();
        let l = run(load_settings(&v));
        assert_eq!(l.settings, s);
        assert_eq!(l.warning, None);
        let json: serde_json::Value =
            serde_json::from_slice(&v.peek(&cfg_path()).unwrap()).unwrap();
        assert_eq!(json["schema"], 1);
    }

    /// Corrupto o de un esquema MAYOR: por defecto + aviso, y el archivo queda
    /// EXACTAMENTE como estaba (leer no lo arregla ni lo pisa).
    #[test]
    fn corrupto_o_de_un_esquema_futuro_da_defecto_y_aviso_sin_tocar_el_archivo() {
        let casos: [(&[u8], &str); 5] = [
            (b"esto no es json", "leer"),
            (b"", "leer"),
            (b"\xff\xfe\x00", "leer"),
            (br#"{"schema":2,"projects_dir":"E:\\x"}"#, "más nueva"),
            (br#"{"schema":"uno"}"#, "leer"),
        ];
        for (bytes, esperado) in casos {
            let v = MemVfs::new();
            v.put(&cfg_path(), bytes);
            let l = run(load_settings(&v));
            assert_eq!(l.settings, AppSettings::default(), "{bytes:?}");
            let aviso = l.warning.unwrap_or_else(|| panic!("debía avisar: {bytes:?}"));
            assert!(aviso.contains(esperado), "{aviso}");
            assert_eq!(v.peek(&cfg_path()).as_deref(), Some(bytes), "no se sobrescribe");
        }
    }

    #[test]
    fn un_esquema_menor_o_igual_se_acepta() {
        let v = MemVfs::new();
        v.put(&cfg_path(), br#"{"schema":0,"projects_dir":"C:\\x"}"#);
        let l = run(load_settings(&v));
        assert_eq!(l.settings.projects_dir, Some(PathBuf::from("C:\\x")));
        assert_eq!(l.warning, None);
    }

    /// Un `config.json` escrito ANTES del aviso de actualizacion no tiene los campos nuevos: carga
    /// sin aviso y el ajuste vale activo (spec update-notice, «config antigua»).
    #[test]
    fn config_antiguo_sin_check_updates_vale_activo() {
        let v = MemVfs::new();
        v.put(&cfg_path(), br#"{"schema":1,"projects_dir":"C:\\x"}"#);
        let l = run(load_settings(&v));
        assert_eq!(l.warning, None);
        assert!(l.settings.check_updates, "por defecto el aviso esta activo");
        assert_eq!(l.settings.dismissed_update, None);
        assert_eq!(l.settings.projects_dir, Some(PathBuf::from("C:\\x")));
    }

    #[test]
    fn el_ajuste_de_avisos_y_la_version_descartada_hacen_ida_y_vuelta() {
        let v = MemVfs::new();
        let s = AppSettings {
            check_updates: false,
            dismissed_update: Some("v0.2.0".to_string()),
            ..Default::default()
        };
        run(save_settings(&v, &s)).unwrap();
        assert_eq!(run(load_settings(&v)).settings, s);
    }

    #[test]
    fn sin_version_descartada_el_campo_no_se_escribe() {
        let json: serde_json::Value =
            serde_json::from_str(&AppSettings::default().to_json()).unwrap();
        assert_eq!(json["check_updates"], true);
        assert!(json.get("dismissed_update").is_none(), "{json}");
    }

    /// Los campos nuevos no suben el esquema: un binario viejo lee el archivo nuevo (serde ignora
    /// lo que no conoce) y uno nuevo lee el viejo.
    #[test]
    fn el_esquema_sigue_en_1() {
        assert_eq!(SETTINGS_SCHEMA, 1);
        assert_eq!(AppSettings::default().schema, 1);
    }

    #[test]
    fn la_recomendacion_cuelga_de_documentos() {
        for docs in ["C:\\Users\\ana\\Documents", "/home/ana/Documentos", "/home/ana/Documents"] {
            let rec = recommended_documents_dir(Some(Path::new(docs))).unwrap();
            assert_eq!(rec, Path::new(docs).join("Origami Patterns"));
        }
        assert_eq!(recommended_documents_dir(None), None);
    }
}
