use super::*;

fn press(
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    view: &mut View,
    values: &mut Preferences,
) -> (bool, egui::FullOutput) {
    let mut keep = true;
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0))),
        events,
        ..Default::default()
    };
    let out = ctx.run(input, |ctx| keep = window(ctx, view, values, |_, _, _, _| {}));
    (keep, out)
}

fn place(out: &egui::FullOutput, needle: &str) -> Option<egui::Pos2> {
    fn walk(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains(needle) => {
                Some(t.visual_bounding_rect().center())
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, needle)),
            _ => None,
        }
    }
    out.shapes.iter().find_map(|s| walk(&s.shape, needle))
}

fn click(ctx: &egui::Context, needle: &str, view: &mut View, values: &mut Preferences) {
    press(ctx, vec![], view, values);
    let (_, out) = press(ctx, vec![], view, values);
    let pos = place(&out, needle).unwrap_or_else(|| panic!("no se ve «{needle}»"));
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    press(ctx, vec![egui::Event::PointerMoved(pos)], view, values);
    press(ctx, vec![button(true)], view, values);
    press(ctx, vec![button(false)], view, values);
}

#[test]
fn what_is_saved_comes_back_and_a_broken_file_does_not_break_the_app() {
    let chosen = Preferences {
        theme: ThemeChoice::BuiltIn(ThemeId::Paper),
        custom: Vec::new(),
        size: UiSize::Large,
        tree_snap: false,
        tree_lengths: false,
        mouse: InputPreset::Cad,
        chat_model: Some("claude-haiku-5-5".to_string()),
        chat_providers: serde_json::json!([{ "id": "ollama" }]),
    };
    assert_eq!(Preferences::from_json(&chosen.to_json()), chosen);
    assert_eq!(Preferences::from_json("{ roto"), Preferences::default());
    let partial = Preferences::from_json(r#"{"theme":"del futuro","tree_snap":false}"#);
    assert_eq!(partial, Preferences { tree_snap: false, ..Default::default() });
}

#[test]
fn preferences_are_written_once_per_change() {
    let dir = std::env::temp_dir().join(format!("origami-prefs-{}", uuid::Uuid::new_v4()));
    let path = dir.join("preferences.json");
    let mut prefs = PreferencesRes::load(Store::File(path.clone()));
    prefs.save_if_changed();
    assert!(!path.exists(), "sin cambios no se escribe nada");
    prefs.values.theme = ThemeChoice::BuiltIn(ThemeId::Light);
    prefs.save_if_changed();
    assert_eq!(
        PreferencesRes::load(Store::File(path)).values.theme,
        ThemeChoice::BuiltIn(ThemeId::Light)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_click_on_a_theme_chooses_it_and_escape_closes() {
    let ctx = egui::Context::default();
    ctx.set_fonts(theme::fonts());
    let (mut view, mut values) = (View::default(), Preferences::default());
    click(&ctx, "Pizarra", &mut view, &mut values);
    assert_eq!(values.theme, ThemeChoice::BuiltIn(ThemeId::Slate));
    click(&ctx, "Grande", &mut view, &mut values);
    assert_eq!(values.size, UiSize::Large);
    click(&ctx, "Acerca de", &mut view, &mut values);
    assert_eq!(view.section, Section::About);
    let esc = egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::default(),
    };
    assert!(!press(&ctx, vec![esc], &mut view, &mut values).0);
}

fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::default(),
    }
}

/// Crear, cambiar un color escribiendo su código, volver y borrar, con clics de verdad.
#[test]
fn a_theme_can_be_created_edited_and_deleted() {
    let ctx = egui::Context::default();
    ctx.set_fonts(theme::fonts());
    let (mut view, mut values) = (View::default(), Preferences::default());
    click(&ctx, "Crear un tema a partir de este", &mut view, &mut values);
    assert!(view.editing);
    assert_eq!(values.custom.len(), 1);
    assert_eq!(values.palette(), *ThemeId::Graphite.palette(), "parte del que estaba en uso");

    // El código del acento, seleccionado entero y sustituido.
    click(&ctx, "#3F75B5", &mut view, &mut values);
    let all = egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    let input = egui::RawInput {
        modifiers: egui::Modifiers::COMMAND,
        events: vec![all],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        window(ctx, &mut view, &mut values, |_, _, _, _| {});
    });
    press(&ctx, vec![egui::Event::Text("#8A4FC0".into())], &mut view, &mut values);
    assert_eq!(values.palette().accent, egui::Color32::from_rgb(0x8A, 0x4F, 0xC0));

    // Es la misma ventana: una sola modal, y «Volver» lleva a la galería.
    click(&ctx, crate::icons::BACK, &mut view, &mut values);
    assert!(!view.editing);
    click(&ctx, "Editar", &mut view, &mut values);
    assert!(view.editing);

    // Un clic fuera tampoco cierra los ajustes de golpe: vuelve a la galería.
    let outside = egui::pos2(5.0, 5.0);
    let button = |pressed| egui::Event::PointerButton {
        pos: outside,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    press(&ctx, vec![egui::Event::PointerMoved(outside)], &mut view, &mut values);
    press(&ctx, vec![button(true)], &mut view, &mut values);
    assert!(press(&ctx, vec![button(false)], &mut view, &mut values).0);
    assert!(!view.editing);
    click(&ctx, "Editar", &mut view, &mut values);

    // Escape vuelve a la galería sin cerrar los ajustes.
    assert!(press(&ctx, vec![key(egui::Key::Escape)], &mut view, &mut values).0);
    assert!(!view.editing);

    click(&ctx, "Eliminar", &mut view, &mut values);
    assert_eq!(values.custom.len(), 1, "primero pregunta");
    click(&ctx, crate::icons::DELETE, &mut view, &mut values);
    assert!(values.custom.is_empty());
    assert_eq!(values.theme, ThemeChoice::BuiltIn(ThemeId::Graphite));
}

#[test]
fn own_themes_are_saved_and_a_lost_one_falls_back() {
    let mut values = Preferences::default();
    themes::create(&mut values);
    themes::create(&mut values);
    assert_eq!(values.custom[1].name, "Mi tema 2");
    values.custom[1].palette.accent = egui::Color32::RED;
    let back = Preferences::from_json(&values.to_json());
    assert_eq!(back, values);
    assert_eq!(back.palette().accent, egui::Color32::RED);

    let mut lost = values.clone();
    lost.custom.pop();
    assert_eq!(Preferences::from_json(&lost.to_json()).theme, ThemeChoice::default());
}

/// Los ajustes mandan al arrancar; después, F1-F3 también se recuerdan.
#[test]
fn the_mouse_preset_follows_whoever_changed_it_last() {
    let mut app = App::new();
    let mut prefs = PreferencesRes::default();
    prefs.values.mouse = InputPreset::Maya;
    app.insert_resource(prefs)
        .insert_resource(PresetRes(InputPreset::Blender))
        .add_systems(Update, sync_mouse);
    app.update();
    assert_eq!(app.world().resource::<PresetRes>().0, InputPreset::Maya);
    app.world_mut().resource_mut::<PresetRes>().0 = InputPreset::Cad;
    app.update();
    assert_eq!(app.world().resource::<PreferencesRes>().values.mouse, InputPreset::Cad);
    app.world_mut().resource_mut::<PreferencesRes>().values.mouse = InputPreset::Blender;
    app.update();
    assert_eq!(app.world().resource::<PresetRes>().0, InputPreset::Blender);
}
