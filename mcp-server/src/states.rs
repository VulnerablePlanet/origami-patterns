//! Los últimos estados que dejaron los agentes, para volver a uno sin deshacer paso a paso.

use std::collections::VecDeque;

use agent_tools::view::revision;
use agent_tools::{ErrorCode, ToolError};
use editor_core::document::EditorDocument;

/// Cuántos se recuerdan. Cada uno es un documento entero.
const KEPT: usize = 30;

struct State {
    revision: String,
    document: EditorDocument,
    /// Lo que había aquí no lo dejó un agente: el usuario ha tocado el dibujo, o es otro proyecto.
    by_user: bool,
}

#[derive(Default)]
pub(crate) struct States(VecDeque<State>);

impl States {
    /// Un agente ha cambiado `base` por `next`.
    pub(crate) fn changed(&mut self, base: &EditorDocument, next: &EditorDocument) {
        let from = revision(base);
        if self.0.back().is_none_or(|last| last.revision != from) {
            self.push(from, base, true);
        }
        self.push(revision(next), next, false);
    }

    fn push(&mut self, revision: String, document: &EditorDocument, by_user: bool) {
        self.0.push_back(State { revision, document: document.clone(), by_user });
        if self.0.len() > KEPT {
            self.0.pop_front();
        }
    }

    /// El estado `wanted`, si volver a él desde `now` solo quita cambios de agentes.
    pub(crate) fn back_to(
        &self,
        wanted: &str,
        now: &EditorDocument,
    ) -> Result<EditorDocument, ToolError> {
        let at = self.0.iter().rposition(|s| s.revision == wanted).ok_or_else(|| {
            ToolError::new(
                ErrorCode::NotFound,
                format!(
                    "no se recuerda ese estado: solo los {KEPT} últimos que dejaron los agentes"
                ),
            )
        })?;
        let current = revision(now);
        let last = self.0.back().is_some_and(|s| s.revision == current);
        if !last || self.0.iter().skip(at + 1).any(|s| s.by_user) {
            return Err(ToolError::new(
                ErrorCode::Conflict,
                "el usuario ha cambiado el dibujo después de ese estado, y volver borraría lo suyo. \
                 Pregúntale antes; él puede deshacer con Ctrl+Z",
            ));
        }
        Ok(self.0[at].document.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(side: f64) -> EditorDocument {
        EditorDocument::new(side, 8).unwrap()
    }

    /// GARANTIZA que se vuelve a cualquier estado de los agentes, y nunca por encima de lo del usuario.
    #[test]
    fn it_never_goes_back_over_the_user() {
        let [a, b, c, users, d] = [1.0, 2.0, 3.0, 4.0, 5.0].map(sheet);
        let mut states = States::default();
        states.changed(&a, &b);
        states.changed(&b, &c);
        assert_eq!(states.back_to(&revision(&a), &c).unwrap(), a);
        assert_eq!(states.back_to(&revision(&b), &c).unwrap(), b);
        let code = |r: Result<_, ToolError>| r.unwrap_err().code;
        assert_eq!(code(states.back_to("otra", &c)), ErrorCode::NotFound);
        // El usuario dibuja, y luego sigue el agente.
        assert_eq!(code(states.back_to(&revision(&b), &users)), ErrorCode::Conflict);
        states.changed(&users, &d);
        assert_eq!(code(states.back_to(&revision(&b), &d)), ErrorCode::Conflict);
        assert_eq!(states.back_to(&revision(&users), &d).unwrap(), users);
    }

    #[test]
    fn it_forgets_the_oldest() {
        let mut states = States::default();
        for i in 1..=KEPT + 5 {
            states.changed(&sheet(i as f64), &sheet(i as f64 + 1.0));
        }
        assert_eq!(states.0.len(), KEPT);
    }
}
