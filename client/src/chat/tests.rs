//! El panel con egui de verdad, sin ventana.

use super::*;
use agent_chat::{End, Event, ModelInfo, Provider};

struct Rig {
    ctx: egui::Context,
    view: ChatView,
    providers: Providers,
    route: Option<Route>,
}

fn claude() -> Route {
    Provider::anthropic().first().unwrap()
}

impl Rig {
    fn new(key: KeyState) -> Self {
        let mut view = ChatView::default();
        let account = Provider::anthropic().account();
        view.apply(Event::Key { account, state: key });
        let ctx = egui::Context::default();
        ctx.set_fonts(theme::fonts());
        let mut providers = Providers::default();
        providers.put(Provider::anthropic());
        // Como al abrirlo.
        view.focus = true;
        Rig { ctx, view, providers, route: Some(claude()) }
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> Vec<Ask> {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0));
        let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
        let mut asks = Vec::new();
        let _ = self.ctx.run(input, |ctx| {
            asks = show(ctx, &mut self.view, &self.providers, self.route.as_ref())
        });
        asks
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            assert_eq!(self.frame(vec![]), []);
        }
    }

    fn enter(&mut self, modifiers: egui::Modifiers) -> Vec<Ask> {
        self.press(egui::Key::Enter, modifiers)
    }

    /// Escribe y deja que la pantalla se entere.
    fn write(&mut self, text: &str) {
        self.frame(vec![egui::Event::Text(text.into())]);
        self.frame(vec![]);
    }

    fn press(&mut self, key: egui::Key, modifiers: egui::Modifiers) -> Vec<Ask> {
        self.frame(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }])
    }
}

fn send(text: &str) -> Command {
    Command::Send { text: text.into(), files: vec![], route: claude() }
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
    assert_eq!(asks, [Ask::Do(send("una grulla"))]);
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
    rig.view.sent(&send("a"));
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
    rig.view.sent(&send(&long));
    rig.view.apply(Event::Text(long.clone()));
    rig.view.apply(Event::ToolStarted { name: "validate".into() });
    rig.view.apply(Event::ToolFinished { ok: false });
    rig.view.apply(Event::ToolStarted { name: "simulate_3d".into() });
    rig.view.apply(Event::Relay { model: "otro".into() });
    rig.view.apply(Event::Retrying { why: long.clone(), attempt: 1, of: 3 });
    let file = |name: &str| Attachment::read(name, b"1 0 0 1 1");
    rig.view.attached(file(&format!("{}.cp", "x".repeat(200))));
    rig.view.attached(file("b.cp"));
    rig.view.hint = Some(long.clone());
    rig.settle();
    rig.view.apply(Event::Ended(End::Failed(Problem {
        text: long.clone(),
        detail: Some(long),
        fix: Fix::OtherModel,
    })));
    rig.settle();
    assert_eq!(width(&rig), before);
}

/// GARANTIZA que el chat se abre directamente, y que sin proveedor, sin modelo o sin clave no
/// se envía ni se pierde lo escrito, pero los comandos que no gastan siguen.
#[test]
fn sin_con_quien_hablar_se_escribe_pero_no_se_envia() {
    let none = egui::Modifiers::NONE;
    let mut no_model = ready();
    no_model.route = None;
    let mut no_provider = ready();
    (no_provider.providers, no_provider.route) = (Providers::default(), None);
    for mut rig in
        [no_provider, no_model, Rig::new(KeyState::Missing), Rig::new(KeyState::Checking)]
    {
        rig.settle();
        for text in ["una grulla", "/comprobar"] {
            rig.view.draft.clear();
            rig.write(text);
            assert_eq!(rig.enter(none), []);
            assert_eq!(rig.view.draft, text);
            rig.settle();
        }
        rig.view.draft.clear();
        rig.write("/ajustes");
        assert_eq!(rig.enter(none), [Ask::Settings]);
    }
}

/// GARANTIZA el menú de «/» con el teclado: se elige, se completa y Escape lo cierra sin perder
/// ni lo escrito ni el cursor.
#[test]
fn los_comandos_se_manejan_con_el_teclado() {
    let none = egui::Modifiers::NONE;
    let mut rig = ready();
    rig.settle();
    rig.write("/");
    rig.press(egui::Key::ArrowDown, none);
    let asks = rig.enter(none);
    let [Ask::Do(Command::Send { text, .. })] = &asks[..] else { panic!("{asks:?}") };
    assert!(text.starts_with("Comprueba si el patrón"), "{text}");
    assert_eq!(rig.view.draft, "");

    rig.settle();
    rig.write("/dis");
    rig.press(egui::Key::Tab, none);
    assert_eq!(rig.view.draft, "/diseñar ");
    rig.settle();
    rig.write("un zorro");
    let asks = rig.enter(none);
    let [Ask::Do(Command::Send { text, .. })] = &asks[..] else { panic!("{asks:?}") };
    assert!(text.starts_with("Diseña esta figura: un zorro."), "{text}");

    rig.settle();
    rig.write("/nu");
    rig.press(egui::Key::Escape, none);
    assert!(rig.view.slash_menu().is_empty());
    rig.settle();
    rig.write("eva");
    assert_eq!(rig.view.draft, "/nueva");
    assert_eq!(rig.enter(none), [Ask::New]);
}

/// GARANTIZA que un comando mal escrito y una imagen para un modelo que no las ve se avisan en
/// vez de gastar.
#[test]
fn lo_que_no_serviria_no_se_envia() {
    let mut rig = ready();
    rig.settle();
    rig.write("/zzz a");
    assert_eq!(rig.enter(egui::Modifiers::NONE), []);
    assert!(rig.view.hint.as_deref().unwrap().contains("/zzz"));
    assert_eq!(rig.view.draft, "/zzz a");

    rig.view.draft = "mira".into();
    rig.view.attached(Attachment::read("a.png", b"\x89PNG\r\n\x1a\n"));
    rig.route.as_mut().unwrap().model.images = false;
    rig.settle();
    assert_eq!(rig.enter(egui::Modifiers::NONE), []);
    assert_eq!(rig.view.files.len(), 1);
    rig.route.as_mut().unwrap().model.images = true;
    let asks = rig.enter(egui::Modifiers::NONE);
    assert!(matches!(&asks[..], [Ask::Do(Command::Send { files, .. })] if files.len() == 1));
    assert!(rig.view.files.is_empty());
}

/// GARANTIZA que con el árbol recién dibujado se puede seguir o ir a verlo con un clic, sin perder
/// lo que se estaba escribiendo, y que no se ofrece cuando no toca.
#[test]
fn con_el_arbol_dibujado_se_ofrece_seguir() {
    let mut rig = ready();
    rig.settle();
    let tool = |rig: &mut Rig, name: &str, ok| {
        rig.view.apply(Event::ToolStarted { name: name.into() });
        rig.view.apply(Event::ToolFinished { ok });
    };
    rig.view.sent(&send("un pangolín"));
    tool(&mut rig, "sketch_figure", true);
    assert!(!rig.view.tree_waits(), "aún está contestando");
    rig.view.apply(Event::Text("¿Te parece bien?".into()));
    rig.view.apply(Event::Ended(End::Done));
    assert!(rig.view.tree_waits());
    rig.view.draft = "las patas más".into();
    rig.settle();

    let mut asks = Vec::new();
    go_on(&mut rig.view, commands::GO_ON, &rig.providers, rig.route.as_ref(), &mut asks);
    assert_eq!(asks, [Ask::Do(send(commands::GO_ON))]);
    assert_eq!(rig.view.draft, "las patas más");

    rig.view.sent(&send(commands::GO_ON));
    tool(&mut rig, "design_from_tree", false);
    rig.view.apply(Event::Ended(End::Done));
    assert!(rig.view.tree_waits(), "si el patrón no salió, se puede repetir");
    rig.view.sent(&send(commands::GO_ON));
    tool(&mut rig, "design_from_tree", true);
    rig.view.apply(Event::Ended(End::Done));
    assert!(!rig.view.tree_waits());

    rig.view.sent(&send("la cola más larga"));
    tool(&mut rig, "edit_tree", true);
    rig.view.apply(Event::Ended(End::Done));
    assert!(rig.view.tree_waits(), "un árbol retocado también espera el visto bueno");
}

/// GARANTIZA que con el patrón recién hecho o retocado se ofrece plegarlo en 3D, y no antes ni después.
#[test]
fn con_el_patron_hecho_se_ofrece_el_3d() {
    let mut rig = ready();
    let turn = |rig: &mut Rig, name: &str| {
        rig.view.sent(&send("x"));
        rig.view.apply(Event::ToolStarted { name: name.into() });
        rig.view.apply(Event::ToolFinished { ok: true });
        assert!(!rig.view.pattern_waits(), "aún está contestando");
        rig.view.apply(Event::Ended(End::Done));
        (rig.view.tree_waits(), rig.view.pattern_waits())
    };
    assert_eq!(turn(&mut rig, "sketch_figure"), (true, false));
    assert_eq!(turn(&mut rig, "design_from_tree"), (false, true));
    assert_eq!(turn(&mut rig, "fold_figure"), (false, true));
    assert_eq!(turn(&mut rig, "view_picture"), (false, true), "mirar no cambia nada");
    let mut asks = Vec::new();
    go_on(&mut rig.view, commands::FOLD_IT, &rig.providers, rig.route.as_ref(), &mut asks);
    assert_eq!(asks, [Ask::Do(send(commands::FOLD_IT))]);
    assert_eq!(turn(&mut rig, "simulate_3d"), (false, false));
    assert_eq!(turn(&mut rig, "edit_document"), (false, true));
}

/// GARANTIZA que se cambia de modelo por su nombre a medias, y solo a uno que se pueda usar.
#[test]
fn se_elige_modelo_por_su_nombre() {
    let mut rig = ready();
    let mut other = Provider {
        id: "x".into(),
        name: "X".into(),
        url: "https://x.com".into(),
        models: vec![ModelInfo::new("haiku-falso"), ModelInfo::new("qwen3:8b")],
        ..Provider::anthropic()
    };
    rig.providers.put(other.clone());
    rig.settle();
    rig.write("/modelo haiku");
    let asks = rig.enter(egui::Modifiers::NONE);
    assert_eq!(asks, [Ask::Pick(ModelRef::parse("claude-haiku-5-5"))]);
    rig.settle();
    rig.write("/modelo qwen");
    assert_eq!(rig.enter(egui::Modifiers::NONE), [], "a X le falta la clave");
    other.url = "http://localhost:1".into();
    rig.providers.put(other);
    assert_eq!(rig.enter(egui::Modifiers::NONE), [Ask::Pick(ModelRef::parse("x:qwen3:8b"))]);
    // Sin nombre se abre la lista.
    rig.settle();
    rig.write("/modelo");
    rig.enter(egui::Modifiers::NONE);
    rig.settle();
    assert!(egui::Popup::is_any_open(&rig.ctx));
}

/// GARANTIZA que Ctrl+V sin texto intenta pegar una imagen, y con texto no.
#[test]
fn ctrl_v_pega_imagenes() {
    let mut rig = ready();
    rig.settle();
    let press = |modifiers| egui::Event::Key {
        key: egui::Key::V,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    assert_eq!(rig.frame(vec![press(egui::Modifiers::COMMAND)]), [Ask::Paste]);
    let both = vec![press(egui::Modifiers::COMMAND), egui::Event::Paste("a".into())];
    assert_eq!(rig.frame(both), []);
    assert_eq!(rig.view.draft, "a");
}

#[test]
fn el_gasto_se_lee() {
    let text = |tokens, dollars, unpriced| spent_text(Usage { tokens, dollars, unpriced });
    assert_eq!(text(500, 0.001, 0), "Gastado: menos de 0,01 $ (menos de mil tokens)");
    assert_eq!(text(32_400, 0.254, 0), "Gastado: unos 0,25 $ (32 mil tokens)");
    assert_eq!(text(5_000, 0.0, 5_000), "Usados: 5 mil tokens");
    let mixed = "Gastado: unos 0,25 $ (30 mil tokens), más 2 mil tokens de precio desconocido";
    assert_eq!(text(32_000, 0.254, 2_000), mixed);
}
