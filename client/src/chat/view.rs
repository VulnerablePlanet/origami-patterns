//! La conversación tal como se ve.

use agent_chat::{Command, End, Event, KeyState, Usage};

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    User(String),
    Assistant(String),
    Tool { name: String, state: ToolState },
    Notice(String),
    Problem { text: String, retry: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolState {
    Running,
    Done,
    /// El modelo recibe el error y suele corregirse solo.
    Failed,
    Stopped,
}

#[derive(Default)]
pub struct ChatView {
    /// `None` mientras se lee del almacén de credenciales.
    key: Option<KeyState>,
    entries: Vec<Entry>,
    busy: bool,
    spent: Usage,
    /// Lo que se está escribiendo.
    pub(super) draft: String,
    pub(super) key_draft: String,
    /// Se está cambiando una clave que ya funciona.
    pub(super) changing_key: bool,
    /// Llevar el cursor al campo de texto en el próximo fotograma.
    pub(super) focus: bool,
}

impl ChatView {
    pub fn key(&self) -> Option<&KeyState> {
        self.key.as_ref()
    }

    pub fn has_key(&self) -> bool {
        matches!(self.key, Some(KeyState::Ready { .. }))
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn spent(&self) -> Usage {
        self.spent
    }

    /// Conversación nueva. Lo que se estaba escribiendo se queda.
    pub fn reset(&mut self) {
        self.entries.clear();
        self.busy = false;
        self.spent = Usage::default();
    }

    pub fn broken(&mut self, why: String) {
        self.key = Some(KeyState::Rejected(why));
    }

    /// Lo que se acaba de pedir, antes de que conteste nadie.
    pub fn sent(&mut self, command: &Command) {
        match command {
            Command::Send { text, .. } => {
                self.entries.push(Entry::User(text.clone()));
                self.busy = true;
            }
            Command::Retry { .. } => {
                self.entries.retain(|e| !matches!(e, Entry::Problem { .. }));
                self.busy = true;
            }
            Command::SaveKey(_) => self.key_draft.clear(),
            Command::ForgetKey | Command::Stop => {}
        }
    }

    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Key(state) => {
                if matches!(state, KeyState::Ready { .. } | KeyState::Missing) {
                    // Otra clave puede ser otra cuenta: la conversación no se puede seguir.
                    self.reset();
                    self.changing_key = false;
                    self.focus = true;
                }
                self.key = Some(state);
            }
            Event::Text(more) => match self.entries.last_mut() {
                Some(Entry::Assistant(text)) => text.push_str(&more),
                _ => self.entries.push(Entry::Assistant(more)),
            },
            Event::ToolStarted { name } => {
                self.entries.push(Entry::Tool { name, state: ToolState::Running });
            }
            Event::ToolFinished { ok } => {
                self.close_tools(if ok { ToolState::Done } else { ToolState::Failed });
            }
            Event::Relay { model } => self.entries.push(Entry::Notice(format!(
                "Un filtro de seguridad ha parado al modelo elegido y contesta {model}."
            ))),
            Event::Spent(more) => self.spent += more,
            Event::Ended(end) => self.ended(end),
        }
    }

    fn close_tools(&mut self, to: ToolState) {
        for entry in self.entries.iter_mut().rev() {
            if let Entry::Tool { state: state @ ToolState::Running, .. } = entry {
                *state = to;
            }
        }
    }

    fn ended(&mut self, end: End) {
        self.busy = false;
        self.close_tools(ToolState::Stopped);
        match end {
            End::Done => {}
            End::Stopped => self.entries.push(Entry::Notice("Detenido.".to_string())),
            End::Refused => {
                // Lo dicho a medias no vale; lo que ya hicieron las herramientas sigue hecho.
                let turn = self.entries.iter().rposition(|e| matches!(e, Entry::User(_)));
                let mut at = 0;
                self.entries.retain(|e| {
                    at += 1;
                    !matches!(e, Entry::Assistant(_)) || turn.is_some_and(|turn| at - 1 < turn)
                });
                self.entries.push(Entry::Problem {
                    text: "Claude no ha querido responder a esto. Pídelo de otra forma.".into(),
                    retry: false,
                });
            }
            End::Failed(text) => {
                // La respuesta cortada no está en la conversación: al reintentar saldría dos veces.
                if matches!(self.entries.last(), Some(Entry::Assistant(_))) {
                    self.entries.pop();
                }
                self.entries.push(Entry::Problem { text, retry: self.has_key() });
            }
        }
    }
}

/// Qué está haciendo, dicho para quien no conoce las herramientas.
pub fn tool_label(name: &str) -> &str {
    match name {
        "get_document" => "Leer el patrón",
        "edit_document" => "Editar las líneas",
        "generate_pattern" => "Generar un patrón",
        "design_from_tree" => "Diseñar la figura",
        "assign_folds" => "Calcular montes y valles",
        "validate" => "Comprobar los pliegues",
        "history" => "Deshacer o rehacer",
        "simulate_3d" => "Plegar en 3D",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_chat::Model;

    fn ready() -> ChatView {
        let mut view = ChatView::default();
        view.apply(Event::Key(KeyState::Ready { unsaved: None }));
        view
    }

    fn ask(view: &mut ChatView, text: &str) {
        view.sent(&Command::Send { text: text.into(), model: Model::Opus });
    }

    fn started(name: &str) -> Event {
        Event::ToolStarted { name: name.into() }
    }

    /// GARANTIZA que el texto que llega a trozos se junta, y que tras una herramienta empieza otro.
    #[test]
    fn el_texto_se_junta_y_las_herramientas_lo_separan() {
        let mut view = ready();
        ask(&mut view, "hola");
        assert!(view.busy());
        for event in [
            Event::Text("Voy ".into()),
            Event::Text("ya.".into()),
            started("validate"),
            Event::ToolFinished { ok: true },
            Event::Text("Hecho.".into()),
            Event::Ended(End::Done),
        ] {
            view.apply(event);
        }
        assert!(!view.busy());
        assert_eq!(
            view.entries(),
            [
                Entry::User("hola".into()),
                Entry::Assistant("Voy ya.".into()),
                Entry::Tool { name: "validate".into(), state: ToolState::Done },
                Entry::Assistant("Hecho.".into()),
            ]
        );
    }

    /// GARANTIZA que al fallar se quita la respuesta cortada y al reintentar, el aviso.
    #[test]
    fn un_fallo_no_deja_la_respuesta_a_medias() {
        let mut view = ready();
        ask(&mut view, "a");
        view.apply(Event::Text("Med".into()));
        view.apply(Event::Ended(End::Failed("Sin red.".into())));
        let problem = Entry::Problem { text: "Sin red.".into(), retry: true };
        assert_eq!(view.entries(), [Entry::User("a".into()), problem]);
        view.sent(&Command::Retry { model: Model::Opus });
        assert_eq!(view.entries(), [Entry::User("a".into())]);
        assert!(view.busy());
    }

    /// GARANTIZA que un rechazo borra lo dicho en ESE turno y nada más.
    #[test]
    fn un_rechazo_borra_solo_su_respuesta() {
        let mut view = ready();
        ask(&mut view, "a");
        view.apply(Event::Text("Uno.".into()));
        view.apply(Event::Ended(End::Done));
        ask(&mut view, "b");
        view.apply(Event::Text("Do".into()));
        view.apply(started("history"));
        view.apply(Event::Ended(End::Refused));
        let kept = &view.entries()[..4];
        assert_eq!(
            kept,
            [
                Entry::User("a".into()),
                Entry::Assistant("Uno.".into()),
                Entry::User("b".into()),
                Entry::Tool { name: "history".into(), state: ToolState::Stopped },
            ]
        );
        assert!(matches!(view.entries()[4], Entry::Problem { retry: false, .. }));
    }

    /// GARANTIZA que cambiar la clave empieza de cero (puede ser otra cuenta) y que una clave
    /// rechazada no borra nada.
    #[test]
    fn otra_clave_es_otra_conversacion() {
        let mut view = ready();
        ask(&mut view, "a");
        view.apply(Event::Ended(End::Done));
        view.apply(Event::Key(KeyState::Rejected("no".into())));
        assert!(!view.is_empty());
        view.apply(Event::Key(KeyState::Ready { unsaved: None }));
        assert!(view.is_empty() && view.has_key());
    }

    /// GARANTIZA que ninguna herramienta sale con su nombre interno.
    #[test]
    fn todas_las_herramientas_tienen_nombre() {
        let second = std::time::Duration::from_secs(1);
        let (tools, _jobs) = mcp_server::LocalTools::new(|| {}, second, second);
        for tool in tools.list() {
            assert_ne!(tool_label(&tool.name), tool.name);
        }
    }
}
