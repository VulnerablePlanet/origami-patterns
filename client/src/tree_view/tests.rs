use super::*;

/// La pestaña montada sin ventana: egui de verdad, con ratón y teclado fingidos.
struct Bench {
    ctx: egui::Context,
    sketch: TreeSketch,
    state: EditorTreeRes,
    tool: EditorTool,
    writable: bool,
    actions: Vec<UiAction>,
    modifiers: egui::Modifiers,
    time: f64,
}

const SCREEN: egui::Vec2 = egui::vec2(1200.0, 800.0);

impl Bench {
    fn new(sketch: TreeSketch) -> Bench {
        let mut bench = Bench {
            ctx: egui::Context::default(),
            sketch,
            state: EditorTreeRes::default(),
            tool: EditorTool::Draw,
            writable: true,
            actions: Vec::new(),
            modifiers: egui::Modifiers::default(),
            time: 0.0,
        };
        bench.ctx.set_fonts(crate::theme::fonts());
        bench.frame(vec![]);
        bench.frame(vec![]);
        bench
    }

    fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        self.time += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
            time: Some(self.time),
            modifiers: self.modifiers,
            events,
            ..Default::default()
        };
        let ctx = self.ctx.clone();
        ctx.run(input, |ctx| {
            self.state.sync_with(&self.sketch);
            let asked = show(ctx, &mut self.sketch, &mut self.state, &mut self.tool, self.writable);
            self.actions.extend(asked);
            self.state.seen = self.sketch.clone();
        })
    }

    /// Dónde cae en pantalla un punto del árbol: el lienzo es lo que deja libre el panel.
    fn at(&self, x: f64, y: f64) -> egui::Pos2 {
        let camera = self.state.camera.expect("ya se pintó una vez");
        camera.to_screen(self.ctx.available_rect(), Point2::new(x, y))
    }

    fn button(&self, pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: self.modifiers,
        }
    }

    fn click(&mut self, x: f64, y: f64) {
        self.click_at(self.at(x, y));
    }

    fn click_at(&mut self, p: egui::Pos2) {
        // Separado del clic anterior, para que no cuente como doble.
        self.time += 1.0;
        self.frame(vec![egui::Event::PointerMoved(p)]);
        self.frame(vec![self.button(p, true)]);
        self.frame(vec![self.button(p, false)]);
    }

    fn drag(&mut self, from: (f64, f64), to: (f64, f64)) {
        let (a, b) = (self.at(from.0, from.1), self.at(to.0, to.1));
        self.time += 1.0;
        self.frame(vec![egui::Event::PointerMoved(a)]);
        self.frame(vec![self.button(a, true)]);
        self.frame(vec![egui::Event::PointerMoved(a.lerp(b, 0.5))]);
        self.frame(vec![egui::Event::PointerMoved(b)]);
        self.frame(vec![self.button(b, false)]);
        self.frame(vec![]);
    }

    fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
        self.modifiers = modifiers;
        for pressed in [true, false] {
            self.frame(vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            }]);
        }
        self.modifiers = egui::Modifiers::default();
    }

    fn has(&self, x: f64, y: f64) -> bool {
        self.sketch.nearest_node(Point2::new(x, y), 1e-6).is_some()
    }
}

fn started() -> Bench {
    let mut sketch = TreeSketch::new();
    sketch.add_node(Point2::origin());
    Bench::new(sketch)
}

/// Todo el texto pintado en un fotograma.
fn texts(out: &egui::FullOutput) -> Vec<String> {
    fn collect(shape: &egui::Shape, into: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => into.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, into)),
            _ => {}
        }
    }
    let mut all = Vec::new();
    out.shapes.iter().for_each(|s| collect(&s.shape, &mut all));
    all
}

#[test]
fn an_empty_project_offers_figures_to_start_from() {
    let mut bench = Bench::new(TreeSketch::new());
    let seen = texts(&bench.frame(vec![]));
    for template in TreeTemplate::ALL {
        assert!(seen.contains(&template.label()), "falta {}", template.label());
    }
    assert!(seen.iter().any(|t| t.contains("Dibujar desde cero")));
}

#[test]
fn dragging_from_a_node_grows_a_bone_of_whole_length() {
    let mut bench = started();
    bench.drag((0.0, 0.0), (3.1, 0.1));
    assert_eq!(bench.sketch.nodes().len(), 2);
    assert!(bench.has(3.0, 0.0), "{:?}", bench.sketch.nodes());
    assert_eq!(bench.state.selected, vec![1], "la punta nueva queda elegida");
}

#[test]
fn every_line_starts_where_you_press() {
    let mut bench = started();
    bench.click(0.0, 0.0);
    bench.click(2.0, 0.0);
    // La siguiente no sigue desde (2, 0): empieza en otro sitio, en vacío.
    bench.click(4.0, 2.0);
    assert_eq!(bench.sketch.edges().len(), 1, "un clic solo pone el arranque");
    bench.click(4.0, -2.0);
    assert_eq!((bench.sketch.nodes().len(), bench.sketch.edges().len()), (4, 2));
    assert!(!bench.sketch.status().is_ready(), "son dos trozos");
    // Y también arrastrando, de un hueso a un nodo: pone la articulación y los une.
    bench.drag((4.0, 0.1), (2.0, 0.0));
    assert!(bench.has(4.0, 0.0), "{:?}", bench.sketch.nodes());
    assert!(bench.sketch.status().is_ready(), "{:?}", bench.sketch.status());
}

#[test]
fn two_clicks_on_a_bone_add_only_a_joint() {
    let mut bench = started();
    bench.drag((0.0, 0.0), (0.0, 3.0));
    bench.click(0.0, 1.1);
    bench.click(0.0, 1.1);
    assert!(bench.has(0.0, 1.0), "cae en medida exacta: {:?}", bench.sketch.nodes());
    assert_eq!(bench.sketch.edges().len(), 2);
}

#[test]
fn escape_or_another_tool_forgets_a_half_drawn_line() {
    for forget in
        [(|b: &mut Bench| b.key(egui::Key::Escape, Default::default())) as fn(&mut Bench), |b| {
            b.tool = EditorTool::Select;
            b.frame(vec![]);
            b.tool = EditorTool::Draw;
        }]
    {
        let mut bench = started();
        bench.click(2.0, 2.0);
        assert!(bench.state.line_from.is_some());
        forget(&mut bench);
        assert_eq!(bench.state.line_from, None);
        assert_eq!(bench.sketch.nodes().len(), 1);
    }
}

#[test]
fn starting_from_scratch_gives_an_empty_canvas_to_draw_anywhere() {
    let mut bench = Bench::new(TreeSketch::new());
    apply_command(TreeCommand::StartEmpty, &mut bench.sketch, &mut bench.state);
    bench.frame(vec![]);
    bench.drag((1.0, 1.0), (1.0, 4.0));
    assert!(bench.has(1.0, 1.0) && bench.has(1.0, 4.0), "{:?}", bench.sketch.nodes());
    apply_command(TreeCommand::Clear, &mut bench.sketch, &mut bench.state);
    let seen = texts(&bench.frame(vec![]));
    assert!(seen.iter().any(|t| t.contains("Dibujar desde cero")), "vuelven las figuras");
}

#[test]
fn the_floating_bar_changes_tool_without_touching_the_canvas() {
    let mut bench = started();
    let corner = bench.ctx.available_rect().left_top();
    // El primer botón de la barra: Seleccionar.
    bench.click_at(corner + egui::vec2(33.0, 33.0));
    assert_eq!(bench.tool, EditorTool::Select);
    assert_eq!(bench.state.line_from, None, "el clic no llega al lienzo");
}

#[test]
fn dropping_on_the_same_node_does_nothing() {
    let mut bench = started();
    bench.drag((0.0, 0.0), (0.1, 0.0));
    assert_eq!(bench.sketch.nodes().len(), 1);
}

#[test]
fn symmetry_draws_moves_and_deletes_both_sides() {
    let mut bench = started();
    bench.state.symmetry = true;
    bench.drag((0.0, 0.0), (3.0, 0.0));
    assert!(bench.has(3.0, 0.0) && bench.has(-3.0, 0.0));

    bench.tool = EditorTool::Select;
    // Al eje no: allí los dos lados caerían uno encima del otro.
    bench.drag((3.0, 0.0), (0.0, -3.0));
    assert!(bench.sketch.twin(1).is_some_and(|t| t != 1), "{:?}", bench.sketch.nodes());

    let mut bench = started();
    bench.state.symmetry = true;
    bench.drag((0.0, 0.0), (3.0, 0.0));
    bench.tool = EditorTool::Select;
    let up = 2.0 * std::f64::consts::FRAC_1_SQRT_2;
    bench.drag((3.0, 0.0), (up, up));
    assert!(bench.has(up, up) && bench.has(-up, up), "{:?}", bench.sketch.nodes());
    bench.key(egui::Key::Delete, egui::Modifiers::default());
    assert_eq!(bench.sketch.nodes().len(), 1, "borrar un lado borra el otro");
}

#[test]
fn the_keyboard_duplicates_mirrors_copies_and_pastes() {
    let mut bench = started();
    bench.drag((0.0, 0.0), (3.0, 0.0));
    bench.key(egui::Key::D, egui::Modifiers::COMMAND);
    assert_eq!(bench.sketch.degree(BODY), 2, "Ctrl+D duplica");
    bench.state.selected = vec![1];
    bench.key(egui::Key::M, egui::Modifiers::default());
    assert!(bench.has(-3.0, 0.0), "M refleja");
    bench.state.selected = vec![1];
    bench.key(egui::Key::C, egui::Modifiers::COMMAND);
    bench.key(egui::Key::V, egui::Modifiers::COMMAND);
    assert!(bench.has(6.0, 0.0), "se pega en el nodo elegido: {:?}", bench.sketch.nodes());
}

#[test]
fn the_band_selects_and_the_selection_moves_together() {
    let mut bench = Bench::new(TreeTemplate::Quadruped.build());
    bench.tool = EditorTool::Select;
    bench.drag((-4.0, 3.0), (4.0, -6.0));
    assert_eq!(bench.state.selected.len(), bench.sketch.nodes().len());
    let before = bench.sketch.nodes().to_vec();
    bench.drag((0.0, 0.0), (1.0, 1.0));
    for (a, b) in before.iter().zip(bench.sketch.nodes()) {
        assert!((b - a - Vector2::new(1.0, 1.0)).norm() < 1e-9);
    }
}

#[test]
fn read_only_projects_can_be_looked_at_but_not_changed() {
    let mut bench = Bench::new(TreeTemplate::Star(4).build());
    bench.writable = false;
    let before = bench.sketch.clone();
    bench.drag((0.0, 0.0), (2.0, 1.0));
    bench.click(0.0, 0.0);
    bench.key(egui::Key::Delete, egui::Modifiers::default());
    bench.tool = EditorTool::Select;
    bench.drag((0.0, 0.0), (2.0, 1.0));
    assert_eq!(bench.sketch, before);
}

#[test]
fn zooming_keeps_the_point_under_the_cursor() {
    let rect = egui::Rect::from_min_size(egui::pos2(200.0, 40.0), egui::vec2(800.0, 600.0));
    let camera = TreeCamera { center: Point2::new(1.0, -2.0), zoom: 50.0 };
    let at = egui::pos2(333.0, 444.0);
    let zoomed = camera.zoom_at(rect, at, 1.7);
    assert!((zoomed.to_tree(rect, at) - camera.to_tree(rect, at)).norm() < 1e-4);
    assert_eq!(camera.zoom_at(rect, at, 1e9).zoom, *ZOOM_RANGE.end());
}

#[test]
fn a_command_that_cannot_run_says_why_and_changes_nothing() {
    let mut sketch = TreeTemplate::Star(4).build();
    let before = sketch.clone();
    let mut state = EditorTreeRes { selected: vec![BODY], ..Default::default() };
    apply_command(TreeCommand::Duplicate, &mut sketch, &mut state);
    assert!(state.last_error.is_some());
    assert_eq!(sketch, before);
    state.selected.clear();
    apply_command(TreeCommand::SetBody, &mut sketch, &mut state);
    assert_eq!(state.last_error.as_deref(), Some("elige un solo nodo"));
}

#[test]
fn undoing_from_outside_drops_a_selection_that_no_longer_exists() {
    let mut state = EditorTreeRes { selected: vec![4], ..Default::default() };
    state.seen = TreeTemplate::Star(4).build();
    state.sync_with(&TreeSketch::new());
    assert!(state.selected.is_empty());
}

/// Con los ajustes abiertos, Supr no llega al árbol; al cerrarlos, sí.
#[test]
fn a_modal_window_keeps_the_keyboard_to_itself() {
    let mut bench = started();
    bench.drag((0.0, 0.0), (0.0, 3.0));
    let node = bench.sketch.node_at(Point2::new(0.0, 3.0));
    bench.state.selected = vec![node];
    let with_modal = |bench: &mut Bench, events: Vec<egui::Event>| {
        let ctx = bench.ctx.clone();
        bench.time += 0.5;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
            events,
            time: Some(bench.time),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            show(ctx, &mut bench.sketch, &mut bench.state, &mut bench.tool, true);
            egui::Modal::new(egui::Id::new("m")).show(ctx, |ui| ui.label("ajustes"));
        });
    };
    let delete = egui::Event::Key {
        key: egui::Key::Delete,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::default(),
    };
    with_modal(&mut bench, vec![]);
    with_modal(&mut bench, vec![delete.clone()]);
    assert_eq!(bench.sketch.nodes().len(), 2);
    // La rueda tampoco: es de la lista de la ventana.
    let wheel = || {
        let pos = egui::pos2(SCREEN.x * 0.4, SCREEN.y * 0.6);
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 60.0),
                modifiers: egui::Modifiers::default(),
            },
        ]
    };
    let before = bench.state.camera.map(|c| c.zoom);
    with_modal(&mut bench, wheel());
    with_modal(&mut bench, vec![]);
    assert_eq!(bench.state.camera.map(|c| c.zoom), before);
    bench.frame(vec![]);
    bench.frame(vec![]);
    bench.frame(wheel());
    bench.frame(vec![]);
    assert_ne!(bench.state.camera.map(|c| c.zoom), before, "sin la ventana, la rueda acerca");
    bench.frame(vec![delete]);
    assert_eq!(bench.sketch.nodes().len(), 1);
}

/// La sesión que usan los sistemas: recursos de verdad, sin ventana.
fn world_with_tree(sketch: TreeSketch) -> World {
    use crate::editor_ui::*;
    let mut world = World::new();
    let mut document = EditorDocumentRes::default();
    document.0.set_tree(sketch);
    world.insert_resource(EditorHistoryRes(crate::history::History::new(
        document.0.clone(),
        crate::history::DEFAULT_CAPACITY,
    )));
    world.insert_resource(document);
    world.init_resource::<EditorModeRes>();
    world.init_resource::<EditorStageRes>();
    world.init_resource::<EditorSelectionRes>();
    world.init_resource::<EditorViewRes>();
    world.init_resource::<EditorFeedbackRes>();
    world.init_resource::<EditorGestureRes>();
    world.init_resource::<crate::tree_design::TreeDesignRes>();
    world.init_resource::<EditorTreeRes>();
    world.init_resource::<PreferencesRes>();
    world.init_resource::<EditorSelectGestureRes>();
    world.init_resource::<ButtonInput<KeyCode>>();
    world.init_resource::<crate::app::GestureRes>();
    world.insert_resource(crate::app::OrbitRes(crate::camera_controller::OrbitState::default()));
    world.init_resource::<crate::app::SavedOrbitRes>();
    world.init_resource::<crate::app::ViewTransitionRes>();
    world.init_resource::<Messages<UiActionMsg>>();
    world
}

/// Pide el patrón y deja correr los sistemas hasta que llega.
fn generate(world: &mut World) {
    use crate::tree_design::*;
    use bevy::ecs::system::RunSystemOnce;
    bevy::tasks::AsyncComputeTaskPool::get_or_init(bevy::tasks::TaskPool::new);
    world.write_message(UiActionMsg(UiAction::DesignFromTree));
    world.run_system_once(start_tree_design).unwrap();
    world.resource_mut::<Messages<UiActionMsg>>().clear();
    assert!(world.resource::<TreeDesignRes>().is_running(), "se calcula aparte");
}

fn wait(world: &mut World) {
    use crate::tree_design::*;
    use bevy::ecs::system::RunSystemOnce;
    while world.resource::<TreeDesignRes>().is_running() {
        world.run_system_once(finish_tree_design).unwrap();
        std::thread::yield_now();
    }
}

#[test]
fn generating_keeps_the_tree_and_can_be_undone() {
    let tree = TreeTemplate::Insect.build();
    let mut world = world_with_tree(tree.clone());
    world.resource_mut::<EditorStageRes>().0.go(DesignStage::Tree);
    generate(&mut world);
    wait(&mut world);
    let doc = &world.resource::<EditorDocumentRes>().0;
    assert!(!doc.is_empty(), "hay pliegues");
    assert_eq!(*doc.tree(), tree, "y el árbol sigue ahí para retocarlo");
    assert_eq!(world.resource::<EditorStageRes>().0.current(), DesignStage::Pattern);
    let mut history = world.resource_mut::<EditorHistoryRes>();
    let before = history.0.undo().expect("se puede deshacer");
    assert!(before.is_empty());
    assert_eq!(*before.tree(), tree);
}

/// Si se toca el árbol mientras se calcula, el patrón que llega ya no es el suyo.
#[test]
fn a_pattern_for_an_older_tree_is_not_adopted() {
    let mut world = world_with_tree(TreeTemplate::Bird.build());
    generate(&mut world);
    world.resource_mut::<EditorDocumentRes>().0.set_tree(TreeTemplate::Star(3).build());
    wait(&mut world);
    assert!(world.resource::<EditorDocumentRes>().0.is_empty());
    assert!(world.resource::<EditorTreeRes>().last_error.is_some());
}

#[test]
fn the_tabs_bring_you_back_from_the_3d_view() {
    use crate::editor_ui::{editor_stage_input, EditorModeRes};
    use crate::view_transition::ViewMode;
    use bevy::ecs::system::RunSystemOnce;
    for (action, stage) in
        [(UiAction::StageTree, DesignStage::Tree), (UiAction::StagePattern, DesignStage::Pattern)]
    {
        let mut world = world_with_tree(TreeSketch::new());
        world.resource_mut::<EditorStageRes>().0.to_viewer();
        world.insert_resource(EditorModeRes(false));
        world.write_message(UiActionMsg(action));
        world.run_system_once(editor_stage_input).unwrap();
        assert_eq!(world.resource::<EditorStageRes>().0.current(), stage);
        let transition = world.resource::<crate::app::ViewTransitionRes>();
        assert_eq!(transition.0.target(), ViewMode::TwoD);
    }
}

#[test]
fn inserting_a_pattern_keeps_the_tree() {
    use crate::generators_ui::{handle_generator, EditorGeneratorRes, GeneratorKind};
    use bevy::ecs::system::RunSystemOnce;
    let tree = TreeTemplate::Bird.build();
    let mut world = world_with_tree(tree.clone());
    world.insert_resource(EditorGeneratorRes {
        open: Some(GeneratorKind::Waterbomb),
        request: true,
        ..Default::default()
    });
    world.run_system_once(handle_generator).unwrap();
    let doc = &world.resource::<EditorDocumentRes>().0;
    assert!(!doc.is_empty());
    assert_eq!(*doc.tree(), tree);
}

/// GARANTIZA que el ancho del cuerpo se pone y se quita en el panel, y que se ve en el lienzo.
#[test]
fn the_body_width_is_set_from_the_panel() {
    let mut bench = Bench::new(TreeTemplate::Quadruped.build());
    let out = bench.frame(vec![]);
    let plain = out.shapes.len();
    let toggle = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == "Cuerpo ancho" => {
            Some(t.visual_bounding_rect().center())
        }
        _ => None,
    });
    let toggle = toggle.expect("la casilla está a la vista");
    bench.click_at(toggle);
    assert_eq!(bench.sketch.body_width(), Some(3.0));
    assert!(bench.frame(vec![]).shapes.len() > plain, "la banda del tronco");
    bench.click_at(toggle);
    assert_eq!(bench.sketch.body_width(), None);
}

/// GARANTIZA que las crestas se añaden y se quitan en el hueso elegido, solo en el tronco de un cuerpo
/// ancho, y que se ven en el lienzo.
#[test]
fn ridges_are_edited_on_the_picked_bone() {
    fn text(out: &egui::FullOutput, wanted: &str) -> Option<egui::Pos2> {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == wanted => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
    }
    let mut bench = Bench::new(TreeTemplate::Quadruped.build());
    let trunk = (1..bench.sketch.nodes().len())
        .find(|&i| bench.sketch.on_axis(i) && bench.sketch.parent(i) == Some(BODY))
        .unwrap();
    bench.state.selected = vec![trunk];
    assert!(text(&bench.frame(vec![]), "Añadir cresta").is_none(), "estrecho no las admite");
    assert!(bench.sketch.set_body_width(Some(3.0)));
    let plain = bench.frame(vec![]);
    bench.click_at(text(&plain, "Añadir cresta").expect("a la vista"));
    assert_eq!(bench.sketch.ridges().len(), 1);
    let r = bench.sketch.ridges()[0];
    assert_eq!((r.bone, r.at, r.height), ([BODY, trunk], 0.5, 1.0));
    let out = bench.frame(vec![]);
    assert!(text(&out, "Cresta a").is_some() && out.shapes.len() > plain.shapes.len());

    let leg = (1..bench.sketch.nodes().len()).find(|&i| !bench.sketch.on_axis(i)).unwrap();
    bench.state.selected = vec![leg];
    assert!(text(&bench.frame(vec![]), "Añadir cresta").is_none(), "una pata no es el tronco");

    let mut state = std::mem::take(&mut bench.state);
    apply_command(TreeCommand::SetRidge(0, None), &mut bench.sketch, &mut state);
    assert!(bench.sketch.ridges().is_empty() && state.last_error.is_none());
}
