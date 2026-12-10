//! Durabilidad del almacén del navegador a la vista del usuario (T21.4, PM-DUR-1/2/3).
//!
//! El navegador puede borrar el origen entero si le falta espacio, salvo que haya
//! concedido `persist()`. Quien guarda su trabajo ahí tiene que SABERLO sin que se le
//! agobie: un aviso único con «Entendido» (queda en `prefs.json`: `durability_ack`),
//! un pie permanente y discreto en la lista con el estado, y «Exportar todo» para
//! sacar copias a archivos. Este módulo es la decisión pura (qué enseñar y cómo
//! escalonar las descargas); pintar y enviar son de `web_storage` y `projects_ui`.
//!
//! Analogía de obra: es el cartel de la caja fuerte. Si el edificio garantiza que no
//! se derriba (persistente), el cartel lo dice en pequeño; si no lo garantiza, se
//! avisa UNA vez en grande y se deja una nota fija junto al botón de «sacar copias».

use crate::project_store::web_logic::{StorageMode, WebStorageStatus};
use project_store::{Durability, ProjectId};
use std::collections::VecDeque;

/// El pie cuando el navegador NO garantiza la conservación.
pub const FOOTER_WARNING: &str = "Los proyectos pueden borrarse si el navegador necesita espacio: exporta tus proyectos importantes";
/// El pie cuando el navegador concedió `persist()`.
pub const FOOTER_PROTECTED: &str = "El navegador no borrará tus proyectos por falta de espacio. Aun así, exporta los importantes: una copia en un archivo es la única garantía total";
/// El pie en modo memoria (sin almacén): nada sobrevive a cerrar la pestaña.
pub const FOOTER_MEMORY: &str =
    "Tus proyectos solo existen en esta pestaña y se perderán al cerrarla: expórtalos ahora";
/// El aviso único.
pub const NOTICE_TEXT: &str = "Tu navegador no ha prometido conservar tus proyectos: si necesita espacio, puede borrarlos. Usa «Exportar todo» para guardar una copia en archivos.";

/// El pie permanente de la lista de proyectos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Footer {
    /// `None` cuando el aviso único ya dice lo mismo: el pie no lo repite.
    pub text: Option<&'static str>,
    /// Se pinta como advertencia (no es lo normal) y no como nota discreta.
    pub warning: bool,
    /// «Exportar todo» tiene algo que exportar.
    pub can_export_all: bool,
}

/// Qué enseñar sobre la durabilidad en este momento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DurabilityView {
    pub footer: Option<Footer>,
    /// El aviso único con «Entendido».
    pub notice: bool,
}

/// La decisión. `ack`: `durability_ack` de `prefs.json`, o `None` si aún no se leyó
/// (no se avisa a ciegas: podría ser un aviso ya aceptado). `project_count`: los
/// proyectos activos.
pub fn durability_view(
    status: &WebStorageStatus,
    ack: Option<bool>,
    project_count: usize,
) -> DurabilityView {
    let can_export_all = project_count > 0;
    let (footer, notice) = match (&status.mode, status.durability) {
        (StorageMode::Memory { .. }, _) => {
            (Some(Footer { text: Some(FOOTER_MEMORY), warning: true, can_export_all }), false)
        }
        (StorageMode::Opfs, Some(Durability::Persistent)) => {
            (Some(Footer { text: Some(FOOTER_PROTECTED), warning: false, can_export_all }), false)
        }
        (StorageMode::Opfs, Some(Durability::BestEffort)) => {
            let notice = ack == Some(false) && can_export_all && !status.persist_pending;
            let text = if notice { None } else { Some(FOOTER_WARNING) };
            (Some(Footer { text, warning: true, can_export_all }), notice)
        }
        // Comprobando el navegador, o aún sin respuesta de `persisted()`.
        _ => (None, false),
    };
    DurabilityView { footer, notice }
}

/// Pausa entre una descarga y la siguiente de «Exportar todo»: los navegadores
/// frenan las descargas automáticas en ráfaga (Chrome pide permiso para «varios
/// archivos» y bloquea las que llegan a la vez).
pub const EXPORT_STAGGER_MS: i64 = 700;

/// «Exportar todo» en marcha: una descarga por proyecto, escalonadas.
#[derive(Debug, Clone, Default)]
pub struct ExportAll {
    pending: VecDeque<ProjectId>,
    last_ms: Option<i64>,
}

impl ExportAll {
    pub fn new(ids: Vec<ProjectId>) -> Self {
        ExportAll { pending: ids.into(), last_ms: None }
    }

    /// El siguiente proyecto a exportar, si ya toca. La primera sale al instante;
    /// las demás, pasada la pausa. Un reloj que retrocede cuenta como «toca».
    pub fn next(&mut self, now_ms: i64) -> Option<ProjectId> {
        if self.pending.is_empty() {
            return None;
        }
        let due = match self.last_ms {
            None => true,
            Some(last) => now_ms < last || now_ms - last >= EXPORT_STAGGER_MS,
        };
        if !due {
            return None;
        }
        self.last_ms = Some(now_ms);
        self.pending.pop_front()
    }

    pub fn is_running(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Cuántos faltan por pedir.
    pub fn remaining(&self) -> usize {
        self.pending.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_store::{IdSource, RandomIdsForTests};

    fn status(mode: StorageMode, durability: Option<Durability>) -> WebStorageStatus {
        WebStorageStatus { mode, durability, ..WebStorageStatus::default() }
    }

    fn opfs(durability: Option<Durability>) -> WebStorageStatus {
        status(StorageMode::Opfs, durability)
    }

    #[test]
    fn comprobando_o_sin_respuesta_no_se_ensena_nada() {
        let v = durability_view(&status(StorageMode::Probing, None), Some(false), 3);
        assert_eq!(v, DurabilityView { footer: None, notice: false });
        let v = durability_view(&opfs(None), Some(false), 3);
        assert_eq!(v, DurabilityView { footer: None, notice: false });
    }

    #[test]
    fn sin_garantia_hay_aviso_unico_y_pie_de_advertencia() {
        let v = durability_view(&opfs(Some(Durability::BestEffort)), Some(false), 2);
        assert!(v.notice);
        assert_eq!(
            v.footer,
            Some(Footer { text: None, warning: true, can_export_all: true })
        );
    }

    /// Con el aviso unico en pantalla, el pie NO repite el mismo mensaje (#17): sin texto, pero
    /// con «Exportar todo».
    #[test]
    fn best_effort_with_notice_hides_footer_text() {
        let v = durability_view(&opfs(Some(Durability::BestEffort)), Some(false), 2);
        assert!(v.notice);
        assert_eq!(v.footer.expect("pie").text, None);
    }

    #[test]
    fn el_texto_del_pie_es_el_de_la_spec() {
        assert_eq!(
            FOOTER_WARNING,
            "Los proyectos pueden borrarse si el navegador necesita espacio: exporta tus proyectos importantes"
        );
    }

    #[test]
    fn tras_el_entendido_el_aviso_no_vuelve_pero_el_pie_si_esta() {
        let v = durability_view(&opfs(Some(Durability::BestEffort)), Some(true), 2);
        assert!(!v.notice);
        assert_eq!(v.footer.and_then(|f| f.text), Some(FOOTER_WARNING));
    }

    #[test]
    fn sin_haber_leido_las_preferencias_no_se_avisa_a_ciegas() {
        let v = durability_view(&opfs(Some(Durability::BestEffort)), None, 2);
        assert!(!v.notice);
        assert!(v.footer.is_some());
    }

    #[test]
    fn sin_proyectos_no_hay_aviso_ni_exportar() {
        let v = durability_view(&opfs(Some(Durability::BestEffort)), Some(false), 0);
        assert!(!v.notice, "nada que proteger todavía");
        assert_eq!(v.footer.map(|f| f.can_export_all), Some(false));
    }

    #[test]
    fn mientras_el_navegador_pregunta_no_se_avisa() {
        let mut s = opfs(Some(Durability::BestEffort));
        s.persist_pending = true;
        let v = durability_view(&s, Some(false), 2);
        assert!(!v.notice, "el usuario aún está contestando al navegador");
        assert!(v.footer.is_some());
    }

    #[test]
    fn con_persist_concedido_el_pie_es_discreto_y_no_hay_aviso() {
        let v = durability_view(&opfs(Some(Durability::Persistent)), Some(false), 2);
        assert!(!v.notice);
        assert_eq!(
            v.footer,
            Some(Footer { text: Some(FOOTER_PROTECTED), warning: false, can_export_all: true })
        );
    }

    #[test]
    fn en_modo_memoria_el_pie_avisa_y_deja_exportar_pero_sin_aviso_unico() {
        let s = status(StorageMode::Memory { reason: "x".into() }, None);
        let v = durability_view(&s, Some(false), 1);
        assert!(!v.notice, "el aviso rojo permanente ya cubre este caso");
        assert_eq!(
            v.footer,
            Some(Footer { text: Some(FOOTER_MEMORY), warning: true, can_export_all: true })
        );
    }

    fn ids(n: usize) -> Vec<ProjectId> {
        let s = RandomIdsForTests::new(5);
        (0..n).map(|_| s.new_id()).collect()
    }

    #[test]
    fn exportar_todo_escalona_las_descargas() {
        let v = ids(3);
        let mut e = ExportAll::new(v.clone());
        assert!(e.is_running() && e.remaining() == 3);
        assert_eq!(e.next(10_000), Some(v[0]), "la primera, al instante");
        assert_eq!(e.next(10_000 + EXPORT_STAGGER_MS - 1), None);
        assert_eq!(e.next(10_000 + EXPORT_STAGGER_MS), Some(v[1]));
        assert_eq!(e.next(10_000 + EXPORT_STAGGER_MS + 5), None);
        assert_eq!(e.next(10_000 + 2 * EXPORT_STAGGER_MS), Some(v[2]));
        assert_eq!(e.next(99_999), None);
        assert!(!e.is_running() && e.remaining() == 0);
    }

    #[test]
    fn la_pausa_es_de_700_ms_exactos() {
        let v = ids(2);
        let mut e = ExportAll::new(v.clone());
        assert_eq!(e.next(5_000), Some(v[0]));
        assert_eq!(e.next(5_699), None);
        assert_eq!(e.next(5_700), Some(v[1]));
    }

    #[test]
    fn en_el_mismo_milisegundo_no_toca_otra_descarga() {
        let v = ids(2);
        let mut e = ExportAll::new(v.clone());
        assert_eq!(e.next(5_000), Some(v[0]));
        assert_eq!(e.next(5_000), None, "el reloj no retrocedió, solo no avanzó");
    }

    #[test]
    fn exportar_todo_sin_proyectos_no_corre() {
        let mut e = ExportAll::new(vec![]);
        assert!(!e.is_running());
        assert_eq!(e.next(0), None);
        assert!(!ExportAll::default().is_running());
    }

    #[test]
    fn un_reloj_que_retrocede_no_atasca_las_descargas() {
        let v = ids(2);
        let mut e = ExportAll::new(v.clone());
        assert_eq!(e.next(50_000), Some(v[0]));
        assert_eq!(e.next(10_000), Some(v[1]));
    }
}
