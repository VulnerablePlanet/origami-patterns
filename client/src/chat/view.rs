//! La conversación tal como se ve.

use std::collections::HashMap;

use agent_chat::{Attachment, Command, End, Event, Fix, KeyState, Problem, Provider, Usage};

use super::commands::{self, Slash};

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    /// Lo que pidió y los nombres de lo que adjuntó.
    User {
        text: String,
        files: Vec<String>,
    },
    Assistant(String),
    Tool {
        name: String,
        state: ToolState,
    },
    Notice(String),
    Problem {
        problem: Problem,
        retry: bool,
    },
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
    /// Por cuenta ([`Provider::account`]). La que falta aún no se ha leído del almacén.
    keys: HashMap<String, KeyState>,
    /// El correo con el que se ha entrado, por cuenta.
    people: HashMap<String, String>,
    /// La página para entrar, mientras se espera al navegador, y si ya se ha abierto.
    pub(super) page: Option<(String, bool)>,
    /// Acaba de entrar por primera vez: hay que contarle qué se gasta.
    pub(super) welcome: bool,
    /// El chat no puede funcionar, y por qué.
    pub(super) broken: Option<String>,
    entries: Vec<Entry>,
    busy: bool,
    spent: Usage,
    /// El modelo de lo último que se pidió, para avisar al cambiar.
    last_model: Option<String>,
    /// Se está repitiendo una petición, y por qué.
    pub(super) retrying: Option<String>,
    /// Lo que se está escribiendo.
    pub(super) draft: String,
    pub(super) files: Vec<Attachment>,
    /// Aún se está leyendo algo que se ha adjuntado.
    pub(super) reading: bool,
    /// Un aviso sobre lo que se está escribiendo.
    pub(super) hint: Option<String>,
    /// Llevar el cursor al campo de texto en el próximo fotograma.
    pub(super) focus: bool,
    /// Tenía el cursor en el fotograma anterior.
    pub(super) focused: bool,
    /// La fila marcada del menú de comandos.
    pub(super) slash_row: usize,
    /// Se cerró el menú con Escape: no vuelve hasta que se escriba otra cosa.
    pub(super) slash_closed: bool,
    /// Abrir el selector de modelos en el próximo fotograma.
    pub(super) open_picker: bool,
    pub(super) picker_filter: String,
}

impl ChatView {
    pub fn key(&self, provider: &Provider) -> Option<&KeyState> {
        self.keys.get(&provider.account())
    }

    pub fn email(&self, provider: &Provider) -> Option<&str> {
        self.people.get(&provider.account()).map(String::as_str)
    }

    pub fn has_key(&self, provider: &Provider) -> bool {
        matches!(self.key(provider), Some(KeyState::Ready { .. }))
    }

    /// ¿Se le puede preguntar? Uno del propio equipo no necesita clave.
    pub fn usable(&self, provider: &Provider) -> bool {
        self.has_key(provider)
            || (provider.is_local() && !matches!(self.key(provider), Some(KeyState::Rejected(_))))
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
        self.last_model = None;
        self.retrying = None;
        self.hint = None;
        self.focus = true;
    }

    /// ¿Se puede repetir lo último?
    pub fn can_retry(&self) -> bool {
        !self.busy && matches!(self.entries.last(), Some(Entry::Problem { retry: true, .. }))
    }

    /// ¿Hay un árbol dibujado esperando a que el usuario lo dé por bueno?
    pub fn tree_waits(&self) -> bool {
        let last = self.entries.iter().rev().find_map(|e| match e {
            Entry::Tool { name, state: ToolState::Done } => match name.as_str() {
                "sketch_figure" | "draw_tree" | "edit_tree" => Some(true),
                "design_from_tree" | "generate_pattern" => Some(false),
                _ => None,
            },
            _ => None,
        });
        let failed = matches!(self.entries.last(), Some(Entry::Problem { .. }));
        !self.busy && !failed && last == Some(true)
    }

    /// ¿Hay un patrón nuevo o retocado que el usuario no ha pedido aún plegar en 3D?
    pub fn pattern_waits(&self) -> bool {
        let last = self.entries.iter().rev().find_map(|e| match e {
            Entry::Tool { name, state: ToolState::Done } => match name.as_str() {
                "design_from_tree" | "generate_pattern" | "fold_figure" | "edit_document"
                | "assign_folds" | "accept_fixes" => Some(true),
                "simulate_3d" | "sketch_figure" | "draw_tree" | "edit_tree" => Some(false),
                _ => None,
            },
            _ => None,
        });
        let failed = matches!(self.entries.last(), Some(Entry::Problem { .. }));
        !self.busy && !failed && last == Some(true)
    }

    /// Los comandos que casan con lo escrito. Vacío = no hay menú.
    pub fn slash_menu(&self) -> Vec<&'static Slash> {
        match commands::typing(&self.draft) {
            Some(name) if !self.slash_closed => commands::matching(name),
            _ => Vec::new(),
        }
    }

    /// Algo que se quería adjuntar ya está leído, o no se ha podido.
    pub fn attached(&mut self, file: Result<Attachment, String>) {
        match file {
            Ok(_) if self.files.len() >= agent_chat::MAX_FILES => {
                let max = agent_chat::MAX_FILES;
                self.hint = Some(format!("Caben {max} archivos por mensaje."));
            }
            Ok(file) => self.files.push(file),
            Err(why) => self.hint = Some(why),
        }
        self.focus = true;
    }

    /// Lo que se acaba de pedir, antes de que conteste nadie.
    pub fn sent(&mut self, command: &Command) {
        match command {
            Command::Send { text, files, route } => {
                let model = route.model.label();
                if self.last_model.as_deref().is_some_and(|last| last != model) {
                    self.entries.push(Entry::Notice(format!("Ahora contesta {model}.")));
                }
                self.last_model = Some(model.to_string());
                let files = files.iter().map(|f| f.name.clone()).collect();
                self.entries.push(Entry::User { text: text.clone(), files });
                self.busy = true;
                self.hint = None;
            }
            Command::Retry { route } => {
                self.entries.retain(|e| !matches!(e, Entry::Problem { .. }));
                self.last_model = Some(route.model.label().to_string());
                self.busy = true;
            }
            _ => {}
        }
    }

    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Key { account, state } => {
                self.focus |= matches!(state, KeyState::Ready { .. });
                self.page = None;
                self.keys.insert(account, state);
            }
            Event::SignInPage { url, .. } => self.page = Some((url, false)),
            Event::Signed { account, email, first } => {
                self.welcome |= first;
                match email {
                    Some(email) => self.people.insert(account, email),
                    None => self.people.remove(&account),
                };
            }
            // Es del formulario de los ajustes.
            Event::Models { .. } => {}
            Event::Text(more) => {
                self.retrying = None;
                match self.entries.last_mut() {
                    Some(Entry::Assistant(text)) => text.push_str(&more),
                    _ => self.entries.push(Entry::Assistant(more)),
                }
            }
            Event::Retrying { why, attempt, of } => {
                self.drop_partial();
                self.retrying = Some(format!("{why} Reintento {attempt} de {of}."));
            }
            Event::ToolStarted { name } => {
                self.retrying = None;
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

    /// La respuesta cortada no está en la conversación: al repetirla saldría dos veces.
    fn drop_partial(&mut self) {
        if matches!(self.entries.last(), Some(Entry::Assistant(_))) {
            self.entries.pop();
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
        self.retrying = None;
        self.close_tools(ToolState::Stopped);
        match end {
            End::Done => {}
            End::Stopped => self.entries.push(Entry::Notice("Detenido.".to_string())),
            End::Refused => {
                // Lo dicho a medias no vale; lo que ya hicieron las herramientas sigue hecho.
                let turn = self.entries.iter().rposition(|e| matches!(e, Entry::User { .. }));
                let mut at = 0;
                self.entries.retain(|e| {
                    at += 1;
                    !matches!(e, Entry::Assistant(_)) || turn.is_some_and(|turn| at - 1 < turn)
                });
                let text = "El modelo no ha querido responder a esto. Pídelo de otra forma.";
                let problem =
                    Problem { text: text.to_string(), detail: None, fix: Fix::OtherModel };
                self.entries.push(Entry::Problem { problem, retry: false });
            }
            End::Failed(problem) => {
                self.drop_partial();
                let retry = problem.fix != Fix::NewChat;
                self.entries.push(Entry::Problem { problem, retry });
            }
        }
    }
}

/// Qué está haciendo, dicho para quien no conoce las herramientas.
pub fn tool_label(name: &str) -> &str {
    match name {
        "get_document" => "Leer el patrón",
        "view_picture" => "Mirar el dibujo",
        "edit_document" => "Editar las líneas",
        "generate_pattern" => "Generar un patrón",
        "design_from_tree" => "Diseñar la figura",
        "sketch_figure" => "Dibujar el árbol",
        "draw_tree" => "Dibujar el esqueleto",
        "edit_tree" => "Retocar el árbol",
        "assign_folds" => "Calcular montes y valles",
        "read_figure" => "Leer la figura plegada",
        "fold_figure" => "Doblar la figura",
        "validate" => "Comprobar los pliegues",
        "suggest_fixes" => "Buscar qué falta",
        "accept_fixes" => "Arreglar el patrón",
        "history" => "Deshacer, rehacer o volver atrás",
        "simulate_3d" => "Plegar en 3D",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agent_chat::Route;

    fn claude() -> Route {
        Provider::anthropic().first().unwrap()
    }

    fn ready() -> ChatView {
        ChatView::default()
    }

    fn user(text: &str) -> Entry {
        Entry::User { text: text.into(), files: vec![] }
    }

    fn problem(text: &str) -> Problem {
        Problem { text: text.into(), detail: None, fix: Fix::Retry }
    }

    fn ask(view: &mut ChatView, text: &str) {
        view.sent(&Command::Send { text: text.into(), files: vec![], route: claude() });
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
                user("hola"),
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
        view.apply(Event::Ended(End::Failed(problem("Sin red."))));
        let shown = Entry::Problem { problem: problem("Sin red."), retry: true };
        assert_eq!(view.entries(), [user("a"), shown]);
        assert!(view.can_retry());
        view.sent(&Command::Retry { route: claude() });
        assert_eq!(view.entries(), [user("a")]);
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
                user("a"),
                Entry::Assistant("Uno.".into()),
                user("b"),
                Entry::Tool { name: "history".into(), state: ToolState::Stopped },
            ]
        );
        assert!(matches!(view.entries()[4], Entry::Problem { retry: false, .. }));
    }

    /// GARANTIZA que cambiar de modelo o de clave NO borra la conversación, y que el cambio se ve.
    #[test]
    fn se_cambia_de_modelo_sin_perder_la_conversacion() {
        let mut view = ready();
        ask(&mut view, "a");
        view.apply(Event::Ended(End::Done));
        let mut route = claude();
        let state = KeyState::Ready { unsaved: None };
        view.apply(Event::Key { account: route.provider.account(), state });
        assert!(view.usable(&route.provider));
        route.model.name = "Otro".into();
        view.sent(&Command::Send { text: "b".into(), files: vec![], route });
        let notice = Entry::Notice("Ahora contesta Otro.".into());
        assert_eq!(view.entries(), [user("a"), notice, user("b")]);
    }

    /// GARANTIZA que al repetirse una petición lo cortado se quita y se dice qué pasa.
    #[test]
    fn un_reintento_quita_lo_cortado() {
        let mut view = ready();
        ask(&mut view, "a");
        view.apply(Event::Text("Med".into()));
        view.apply(Event::Retrying { why: "Saturado.".into(), attempt: 1, of: 3 });
        assert_eq!(view.entries(), [user("a")]);
        assert_eq!(view.retrying.as_deref(), Some("Saturado. Reintento 1 de 3."));
        view.apply(Event::Text("Entera".into()));
        assert_eq!(view.retrying, None);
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
