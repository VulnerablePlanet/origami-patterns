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
    assert!(seen.iter().any(|t| t == "Dibujar desde cero"));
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
fn clicking_chains_bones_and_clicking_a_bone_adds_a_joint() {
    let mut bench = started();
    bench.click(0.0, 0.0);
    bench.click(2.0, 0.0);
    bench.click(2.0, 3.0);
    assert!(bench.has(2.0, 0.0) && bench.has(2.0, 3.0), "{:?}", bench.sketch.nodes());
    assert_eq!(bench.sketch.edges().len(), 2);
    bench.click(2.0, 1.1);
    assert!(bench.has(2.0, 1.0), "la articulación cae en medida exacta");
    assert_eq!(bench.sketch.edges().len(), 3);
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
