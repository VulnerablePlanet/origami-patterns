//! Avisos NO modales con acciones («Se eliminó «X». Deshacer»). Lógica PURA: el
//! tiempo entra como `dt` (un reloj manual en los tests), el pintado vive en
//! `projects_ui`.
//!
//! Reglas (PM-DEL-1, PM-UX-2):
//!
//! - cada eliminación tiene SU aviso y su propia cuenta atrás; varias acumulan;
//! - «Deshacer» dura [`UNDO_SECS`] y NO corre mientras el cursor o el foco están
//!   encima (quien lee no debe perder el botón bajo el dedo);
//! - pulsar la acción CONSUME el aviso: una eliminación se restaura una sola vez;
//! - cuando caduca no pasa nada más: el proyecto ya estaba en la papelera.

use bevy::prelude::*;
use project_store::ProjectId;

/// Cuánto dura el «Deshacer» de una eliminación.
pub const UNDO_SECS: f32 = 8.0;
/// Cuánto dura un aviso informativo sin acción.
pub const INFO_SECS: f32 = 5.0;
/// Un aviso sin caducidad (el de versión nueva): su cuenta atrás nunca llega a 0, como los
/// errores de `projects_ui`, que se quedan hasta que el usuario los cierra.
pub const NO_EXPIRY: f32 = f32::INFINITY;

/// Lo que hace el botón de un aviso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastAction {
    /// Sacar el proyecto de la papelera.
    Undo(ProjectId),
    /// Hay una versión nueva: abrir su página o no avisar más de ella (etiqueta `v0.2.0`;
    /// `page` ya validada con `is_allowed_notice_url`, o `None` y entonces sin «Ver la versión»;
    /// `install` si se ofrece «Actualizar ahora»).
    Update { tag: String, page: Option<String>, install: bool },
}

/// Lo que un botón del aviso de versión nueva pide a quien toca el sistema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateRequest {
    /// Abrir en el navegador la página de la Release (enlace `https://`).
    OpenRelease(String),
    /// Guardar la etiqueta como «no avisar de esta» en `config.json`.
    Dismiss(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Toast {
    pub id: u64,
    pub text: String,
    pub action: Option<ToastAction>,
    /// Segundos que le quedan.
    pub remaining: f32,
}

#[derive(Resource, Debug, Default)]
pub struct ToastsRes {
    items: Vec<Toast>,
    next_id: u64,
}

impl ToastsRes {
    fn push(&mut self, text: String, action: Option<ToastAction>, secs: f32) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.items.push(Toast { id, text, action, remaining: secs });
        id
    }

    /// Aviso de «eliminado» con su «Deshacer». Devuelve el id del aviso.
    pub fn push_undo(&mut self, text: impl Into<String>, project: ProjectId) -> u64 {
        self.push(text.into(), Some(ToastAction::Undo(project)), UNDO_SECS)
    }

    /// Aviso de versión nueva con sus dos acciones. NO caduca: el reloj corre en cualquier
    /// pantalla pero el aviso solo se pinta en la lista de proyectos, así que espera ahí a que
    /// el usuario lo vea y decida (o lo cierre). Si ya hay uno de la misma etiqueta no se
    /// repite (devuelve el id del que ya está).
    pub fn push_update(
        &mut self,
        text: impl Into<String>,
        tag: impl Into<String>,
        page: Option<String>,
        install: bool,
    ) -> u64 {
        let tag = tag.into();
        let same = |t: &Toast| matches!(&t.action, Some(ToastAction::Update { tag: other, .. }) if *other == tag);
        if let Some(existing) = self.items.iter().find(|t| same(t)) {
            return existing.id;
        }
        self.push(text.into(), Some(ToastAction::Update { tag, page, install }), NO_EXPIRY)
    }

    /// Retira los avisos de versión nueva (el usuario apagó los avisos). Los demás no se tocan.
    pub fn remove_updates(&mut self) {
        self.items.retain(|t| !matches!(t.action, Some(ToastAction::Update { .. })));
    }

    /// Aviso informativo, sin acción.
    pub fn push_info(&mut self, text: impl Into<String>) -> u64 {
        self.push(text.into(), None, INFO_SECS)
    }

    pub fn items(&self) -> &[Toast] {
        &self.items
    }

    /// Avanza `dt` segundos. Los avisos de `held` (cursor o foco encima) no
    /// avanzan. Los que llegan a 0 desaparecen.
    pub fn tick(&mut self, dt: f32, held: &[u64]) {
        for toast in &mut self.items {
            if !held.contains(&toast.id) {
                toast.remaining -= dt;
            }
        }
        self.items.retain(|t| t.remaining > 0.0);
    }

    /// Se pulsó el botón del aviso: devuelve su acción UNA vez y lo retira.
    pub fn press_action(&mut self, id: u64) -> Option<ToastAction> {
        let index = self.items.iter().position(|t| t.id == id)?;
        self.items.remove(index).action
    }

    /// Cierra el aviso sin hacer nada.
    pub fn dismiss(&mut self, id: u64) {
        self.items.retain(|t| t.id != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_store::{IdSource, RandomIdsForTests};

    fn ids() -> (ProjectId, ProjectId) {
        let src = RandomIdsForTests::new(3);
        (src.new_id(), src.new_id())
    }

    #[test]
    fn un_aviso_de_eliminado_ofrece_deshacer_durante_8_segundos() {
        let (a, _) = ids();
        let mut t = ToastsRes::default();
        let id = t.push_undo("Se eliminó «A»", a);
        assert_eq!(t.items().len(), 1);
        assert_eq!(t.items()[0].action, Some(ToastAction::Undo(a)));
        t.tick(7.9, &[]);
        assert_eq!(t.items().len(), 1, "a los 7,9 s sigue");
        assert_eq!(t.items()[0].id, id);
        t.tick(0.1, &[]);
        assert!(t.items().is_empty(), "a los 8 s caduca");
    }

    #[test]
    fn con_el_cursor_o_el_foco_encima_no_caduca() {
        let (a, _) = ids();
        let mut t = ToastsRes::default();
        let id = t.push_undo("x", a);
        t.tick(100.0, &[id]);
        assert_eq!(t.items().len(), 1, "retenido");
        assert!((t.items()[0].remaining - UNDO_SECS).abs() < 1e-6, "y sin gastar tiempo");
        t.tick(UNDO_SECS, &[]);
        assert!(t.items().is_empty(), "al soltarlo corre la cuenta entera");
    }

    #[test]
    fn solo_se_retiene_el_aviso_senalado() {
        let (a, b) = ids();
        let mut t = ToastsRes::default();
        let ta = t.push_undo("a", a);
        t.push_undo("b", b);
        t.tick(UNDO_SECS, &[ta]);
        assert_eq!(t.items().len(), 1);
        assert_eq!(t.items()[0].action, Some(ToastAction::Undo(a)));
    }

    #[test]
    fn varias_eliminaciones_acumulan_cada_una_con_su_cuenta() {
        let (a, b) = ids();
        let mut t = ToastsRes::default();
        t.push_undo("a", a);
        t.tick(5.0, &[]);
        t.push_undo("b", b);
        assert_eq!(t.items().len(), 2);
        t.tick(3.0, &[]); // A llega a 8 s; B lleva 3
        assert_eq!(t.items().len(), 1);
        assert_eq!(t.items()[0].action, Some(ToastAction::Undo(b)));
    }

    #[test]
    fn deshacer_se_entrega_una_sola_vez_por_eliminacion() {
        let (a, _) = ids();
        let mut t = ToastsRes::default();
        let id = t.push_undo("a", a);
        assert_eq!(t.press_action(id), Some(ToastAction::Undo(a)));
        assert_eq!(t.press_action(id), None, "un segundo clic no restaura otra vez");
        assert!(t.items().is_empty());
    }

    #[test]
    fn un_aviso_caducado_ya_no_ofrece_deshacer() {
        let (a, _) = ids();
        let mut t = ToastsRes::default();
        let id = t.push_undo("a", a);
        t.tick(UNDO_SECS + 1.0, &[]);
        assert_eq!(t.press_action(id), None);
    }

    #[test]
    fn un_aviso_informativo_no_tiene_accion_y_caduca() {
        let mut t = ToastsRes::default();
        let id = t.push_info("Listo");
        assert_eq!(t.items()[0].action, None);
        assert_eq!(t.press_action(id), None);
        let id = t.push_info("Otro");
        t.tick(INFO_SECS - 0.1, &[]);
        assert_eq!(t.items().len(), 1);
        t.dismiss(id);
        assert!(t.items().is_empty());
    }

    #[test]
    fn el_aviso_de_version_nueva_lleva_etiqueta_y_enlace_y_no_caduca_por_tiempo() {
        let mut t = ToastsRes::default();
        let id = t.push_update(
            "Hay una versión nueva: v0.2.0.",
            "v0.2.0",
            Some("https://x.test/r/v0.2.0".to_string()),
            false,
        );
        assert_eq!(
            t.items()[0].action,
            Some(ToastAction::Update {
                tag: "v0.2.0".to_string(),
                page: Some("https://x.test/r/v0.2.0".to_string()),
                install: false
            })
        );
        t.tick(INFO_SECS + 1.0, &[]);
        assert_eq!(t.items().len(), 1, "da tiempo a leerlo y decidir");
        assert_eq!(t.items()[0].id, id);
        t.tick(20.0, &[]);
        t.tick(3600.0, &[]);
        assert_eq!(
            t.items().len(),
            1,
            "ni a los 20 s ni a la hora: solo se va si el usuario decide"
        );
        assert_eq!(t.items()[0].id, id);
        t.dismiss(id);
        assert!(t.items().is_empty(), "cerrarlo sí lo quita");
    }

    #[test]
    fn retirar_los_avisos_de_version_no_toca_los_demas() {
        let (a, _) = ids();
        let mut t = ToastsRes::default();
        t.push_undo("a", a);
        t.push_update("x", "v0.2.0", Some("https://x.test/r".to_string()), false);
        t.push_info("Listo");
        t.remove_updates();
        assert_eq!(t.items().len(), 2);
        assert!(t.items().iter().all(|i| !matches!(i.action, Some(ToastAction::Update { .. }))));
    }

    #[test]
    fn el_aviso_de_version_nueva_se_entrega_una_sola_vez() {
        let mut t = ToastsRes::default();
        let id = t.push_update("x", "v0.2.0", Some("https://x.test/r".to_string()), false);
        assert!(matches!(t.press_action(id), Some(ToastAction::Update { .. })));
        assert_eq!(t.press_action(id), None);
    }

    #[test]
    fn dos_avisos_de_la_misma_version_no_se_acumulan() {
        let mut t = ToastsRes::default();
        t.push_update("x", "v0.2.0", Some("https://x.test/r".to_string()), false);
        t.push_update("x", "v0.2.0", Some("https://x.test/r".to_string()), false);
        assert_eq!(t.items().len(), 1);
    }

    #[test]
    fn los_ids_no_se_repiten() {
        let (a, b) = ids();
        let mut t = ToastsRes::default();
        let x = t.push_undo("a", a);
        let y = t.push_undo("b", b);
        t.dismiss(x);
        let z = t.push_info("c");
        assert!(x != y && y != z && x != z);
    }
}
