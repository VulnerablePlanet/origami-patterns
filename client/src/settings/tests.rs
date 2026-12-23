use super::*;

fn press(
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    section: &mut Section,
    values: &mut Preferences,
) -> (bool, egui::FullOutput) {
    let mut keep = true;
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 800.0))),
        events,
        ..Default::default()
    };
    let out = ctx.run(input, |ctx| keep = window(ctx, section, values, |_, _| {}));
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

fn click(ctx: &egui::Context, needle: &str, section: &mut Section, values: &mut Preferences) {
    press(ctx, vec![], section, values);
    let (_, out) = press(ctx, vec![], section, values);
    let pos = place(&out, needle).unwrap_or_else(|| panic!("no se ve «{needle}»"));
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    press(ctx, vec![egui::Event::PointerMoved(pos)], section, values);
    press(ctx, vec![button(true)], section, values);
    press(ctx, vec![button(false)], section, values);
}

#[test]
fn what_is_saved_comes_back_and_a_broken_file_does_not_break_the_app() {
    let chosen = Preferences {
        theme: ThemeId::Paper,
        size: UiSize::Large,
        tree_snap: false,
        tree_lengths: false,
        mouse: InputPreset::Cad,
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
    prefs.values.theme = ThemeId::Light;
    prefs.save_if_changed();
    assert_eq!(PreferencesRes::load(Store::File(path)).values.theme, ThemeId::Light);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_click_on_a_theme_chooses_it_and_escape_closes() {
    let ctx = egui::Context::default();
    ctx.set_fonts(theme::fonts());
    let (mut section, mut values) = (Section::Appearance, Preferences::default());
    click(&ctx, "Pizarra", &mut section, &mut values);
    assert_eq!(values.theme, ThemeId::Slate);
    click(&ctx, "Grande", &mut section, &mut values);
    assert_eq!(values.size, UiSize::Large);
    click(&ctx, "Acerca de", &mut section, &mut values);
    assert_eq!(section, Section::About);
    let esc = egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::default(),
    };
    assert!(!press(&ctx, vec![esc], &mut section, &mut values).0);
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
