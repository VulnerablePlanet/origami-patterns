//! Renombrado en línea: la MÁQUINA DE ESTADOS pura (sin egui ni Bevy).
//!
//! La usan la tarjeta de la lista de proyectos y el encabezado del editor. El
//! pintado le da las pulsaciones (Enter, Escape, perder el foco) y ejecuta lo que
//! ella decida; así «una sola llamada a `rename`» es una propiedad que se prueba
//! aquí y no un efecto de cómo egui reparte los eventos (PM-REN-1).
//!
//! - Enter o perder el foco CONFIRMAN; Escape CANCELA;
//! - el nombre se recorta a [`NAME_LIMIT`] caracteres (no bytes);
//! - vacío (o solo espacios) revierte al nombre anterior y lo dice;
//! - igual al anterior no llama a nadie;
//! - confirmar y cancelar dejan la máquina en reposo: un segundo evento (Enter y
//!   después la pérdida de foco que provoca) no repite nada.

use project_store::ProjectId;

/// El límite de `ProjectName` (caracteres).
pub const NAME_LIMIT: usize = 120;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RenameState {
    #[default]
    Idle,
    Editing {
        id: ProjectId,
        original: String,
        buffer: String,
    },
}

/// Lo que hay que hacer al confirmar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenameOutcome {
    /// No había nada en edición.
    Nothing,
    /// El nombre quedó igual: no se llama al almacén.
    Unchanged,
    /// Llamar UNA vez a `rename` con este nombre.
    Rename { id: ProjectId, name: String },
    /// Quedó vacío: se mantiene el anterior y se avisa.
    Reverted { notice: String },
}

impl RenameState {
    /// Empieza a editar el nombre de `id`. Si ya se edita ese mismo, no hace nada.
    pub fn begin(&mut self, id: ProjectId, current: &str) {
        if self.editing(id) {
            return;
        }
        *self =
            RenameState::Editing { id, original: current.to_string(), buffer: current.to_string() };
    }

    pub fn is_editing(&self) -> bool {
        matches!(self, RenameState::Editing { .. })
    }

    /// ¿Se está editando el nombre de este proyecto?
    pub fn editing(&self, id: ProjectId) -> bool {
        matches!(self, RenameState::Editing { id: current, .. } if *current == id)
    }

    pub fn buffer(&self) -> Option<&str> {
        match self {
            RenameState::Editing { buffer, .. } => Some(buffer),
            RenameState::Idle => None,
        }
    }

    /// El texto que el usuario lleva escrito, recortado al límite.
    pub fn set_buffer(&mut self, text: &str) {
        if let RenameState::Editing { buffer, .. } = self {
            *buffer = text.chars().take(NAME_LIMIT).collect();
        }
    }

    /// Enter o perder el foco.
    pub fn confirm(&mut self) -> RenameOutcome {
        let RenameState::Editing { id, original, buffer } = std::mem::take(self) else {
            return RenameOutcome::Nothing;
        };
        let name: String = buffer.trim().chars().take(NAME_LIMIT).collect();
        if name.is_empty() {
            return RenameOutcome::Reverted {
                notice: format!("El nombre no puede estar vacío. Se mantiene «{original}»."),
            };
        }
        if name == original.trim() {
            return RenameOutcome::Unchanged;
        }
        RenameOutcome::Rename { id, name }
    }

    /// Escape.
    pub fn cancel(&mut self) {
        *self = RenameState::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use project_store::{IdSource, RandomIdsForTests};

    fn ids() -> (ProjectId, ProjectId) {
        let src = RandomIdsForTests::new(9);
        (src.new_id(), src.new_id())
    }

    fn editing(text: &str) -> (RenameState, ProjectId) {
        let (id, _) = ids();
        let mut s = RenameState::default();
        s.begin(id, "Grulla");
        s.set_buffer(text);
        (s, id)
    }

    #[test]
    fn empieza_en_reposo_y_al_empezar_edita_con_el_nombre_actual() {
        let (id, _) = ids();
        let mut s = RenameState::default();
        assert!(!s.is_editing());
        assert_eq!(s.confirm(), RenameOutcome::Nothing);
        s.begin(id, "Grulla");
        assert!(s.is_editing() && s.editing(id));
        assert_eq!(s.buffer(), Some("Grulla"));
    }

    #[test]
    fn enter_confirma_con_el_nombre_recortado_y_llama_una_sola_vez() {
        let (mut s, id) = editing("  Garza real  ");
        assert_eq!(s.confirm(), RenameOutcome::Rename { id, name: "Garza real".into() });
        // Enter + la pérdida de foco que provoca: el segundo evento no repite nada.
        assert_eq!(s.confirm(), RenameOutcome::Nothing);
        assert!(!s.is_editing());
    }

    #[test]
    fn escape_cancela_y_no_llama_a_nadie() {
        let (mut s, _) = editing("Otra cosa");
        s.cancel();
        assert!(!s.is_editing());
        assert_eq!(s.confirm(), RenameOutcome::Nothing, "ni siquiera al perder el foco después");
    }

    #[test]
    fn el_mismo_nombre_no_llama_a_nadie() {
        let (mut s, _) = editing("Grulla");
        assert_eq!(s.confirm(), RenameOutcome::Unchanged);
        let (mut s, _) = editing("  Grulla ");
        assert_eq!(s.confirm(), RenameOutcome::Unchanged, "los espacios no cuentan");
        assert!(!s.is_editing());
    }

    #[test]
    fn vacio_revierte_con_aviso_y_no_llama_a_nadie() {
        for vacio in ["", "   ", "\t "] {
            let (mut s, _) = editing(vacio);
            let RenameOutcome::Reverted { notice } = s.confirm() else { panic!("{vacio:?}") };
            assert!(notice.contains("Grulla"), "dice qué nombre se mantiene: {notice}");
            assert!(notice.contains("vacío"), "{notice}");
            assert!(!s.is_editing());
        }
    }

    #[test]
    fn el_nombre_se_recorta_a_120_caracteres_no_bytes() {
        let (mut s, id) = editing(&"ñ".repeat(200));
        assert_eq!(s.buffer().unwrap().chars().count(), NAME_LIMIT);
        let RenameOutcome::Rename { id: got, name } = s.confirm() else { panic!() };
        assert_eq!((got, name.chars().count()), (id, 120));
        let (mut s, _) = editing(&"a".repeat(120));
        assert_eq!(s.buffer().unwrap().chars().count(), 120, "120 exactos caben");
        assert!(matches!(s.confirm(), RenameOutcome::Rename { .. }));
    }

    #[test]
    fn empezar_otra_vez_sobre_el_mismo_no_pierde_lo_escrito_y_sobre_otro_lo_sustituye() {
        let (a, b) = ids();
        let mut s = RenameState::default();
        s.begin(a, "A");
        s.set_buffer("A modificado");
        s.begin(a, "A");
        assert_eq!(s.buffer(), Some("A modificado"), "mismo proyecto: se conserva");
        s.begin(b, "B");
        assert!(s.editing(b) && !s.editing(a));
        assert_eq!(s.buffer(), Some("B"));
    }

    #[test]
    fn escribir_en_reposo_no_hace_nada() {
        let mut s = RenameState::default();
        s.set_buffer("x");
        assert!(!s.is_editing());
        assert_eq!(s.buffer(), None);
    }
}
