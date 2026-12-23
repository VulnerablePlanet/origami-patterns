//! El panel con egui de verdad, sin ventana.

use super::*;
use agent_chat::{End, Event};

struct Rig {
    ctx: egui::Context,
    view: ChatView,
    model: Model,
}

impl Rig {
    fn new(key: KeyState) -> Self {
        let mut view = ChatView::default();
        view.apply(Event::Key(key));
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        Rig { ctx, view, model: Model::Opus }
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Vec<Ask> {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
        let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
        let mut asks = Vec::new();
        let _ = self.ctx.run(input, |ctx| asks = show(ctx, &mut self.view, &mut self.model));
        asks
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            assert_eq!(self.frame(vec![]), []);
        }
    }

    fn enter(&mut self, modifiers: egui::Modifiers) -> Vec<Ask> {
        let key = egui::Key::Enter;
        self.frame(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }])
    }
}

fn ready() -> Rig {
    Rig::new(KeyState::Ready { unsaved: None })
}

/// GARANTIZA que al abrirlo se puede escribir sin tocar nada, que Intro envía y que Mayús+Intro
/// no: enviar cuesta dinero.
#[test]
fn intro_envia_y_mayus_intro_no() {
    let mut rig = ready();
    rig.settle();
    rig.frame(vec![egui::Event::Text("una grulla".into())]);
    assert_eq!(rig.view.draft, "una grulla");
    assert_eq!(rig.enter(egui::Modifiers::SHIFT), []);
    assert_eq!(rig.view.draft, "una grulla\n");
    let asks = rig.enter(egui::Modifiers::NONE);
    let text = "una grulla".to_string();
    assert_eq!(asks, [Ask::Do(Command::Send { text, model: Model::Opus })]);
    assert_eq!(rig.view.draft, "");
    rig.frame(vec![]);
    rig.frame(vec![egui::Event::Text("otra".into())]);
    assert_eq!(rig.view.draft, "otra", "el cursor sigue en el campo");
}

/// GARANTIZA que con una respuesta en marcha, o sin nada escrito, Intro no envía.
#[test]
fn no_se_envia_en_blanco_ni_a_mitad_de_una_respuesta() {
    let mut rig = ready();
    rig.settle();
    assert_eq!(rig.enter(egui::Modifiers::NONE), []);
    rig.view.sent(&Command::Send { text: "a".into(), model: Model::Opus });
    rig.view.draft = "b".into();
    rig.frame(vec![]);
    assert_eq!(rig.enter(egui::Modifiers::NONE), []);
    assert_eq!(rig.view.draft, "b", "lo escrito se conserva");
}

/// GARANTIZA que todos los estados se pintan sin que el panel crezca con un texto largo.
#[test]
fn el_panel_no_crece_con_el_contenido() {
    let mut rig = ready();
    rig.settle();
    let width = |rig: &Rig| {
        let id = egui::Id::new("chat_panel");
        egui::containers::panel::PanelState::load(&rig.ctx, id).unwrap().rect.width()
    };
    let before = width(&rig);
    let long = "palabra ".repeat(80) + &"x".repeat(400);
    rig.view.sent(&Command::Send { text: long.clone(), model: Model::Opus });
    rig.view.apply(Event::Text(long.clone()));
    rig.view.apply(Event::ToolStarted { name: "validate".into() });
    rig.view.apply(Event::ToolFinished { ok: false });
    rig.view.apply(Event::ToolStarted { name: "simulate_3d".into() });
    rig.view.apply(Event::Relay { model: "otro".into() });
    rig.settle();
    rig.view.apply(Event::Ended(End::Failed(long)));
    rig.settle();
    assert_eq!(width(&rig), before);
}

/// GARANTIZA que sin clave se pide, y que no queda en el campo tras guardarla.
#[test]
fn la_clave_no_se_queda_en_pantalla() {
    let mut rig = Rig::new(KeyState::Missing);
    rig.view.key_draft = "sk-prueba".into();
    rig.settle();
    let key = ApiKey::new("sk-prueba").unwrap();
    rig.view.sent(&Command::SaveKey(key));
    assert_eq!(rig.view.key_draft, "");
}

#[test]
fn el_gasto_se_lee() {
    assert_eq!(spent_text(0.001, 500), "Gastado: menos de 0,01 $ (menos de mil tokens)");
    assert_eq!(spent_text(0.254, 32_400), "Gastado: unos 0,25 $ (32 mil tokens)");
}
