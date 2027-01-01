//! Capturas de la interfaz sin ventana ni GPU: monta el `ClientPlugin` real, deja que egui
//! pinte cada pantalla y rasteriza sus mallas a PNG.
//!
//! No comprueba nada por sí solo (hay que MIRAR las imágenes), así que va con `#[ignore]`:
//! `cargo test -p client --test screens -- --ignored`, y quedan en `target/screens/`.
//! Lo que pinta Bevy (el papel, los pliegues y la figura 3D) no sale: solo la interfaz.
#![cfg(not(target_arch = "wasm32"))]

use bevy::gizmos::AppGizmoBuilder;
use bevy::prelude::*;
use bevy_egui::{egui, EguiInput, EguiPostUpdateSet, EguiPreUpdateSet, EguiRenderOutput};
use client::app_screen::{AppScreen, AppScreenRes};
use client::editor_panels::{BarMenu, EditorMenusRes};
use client::fold_view::{FoldMenu, FoldToolsRes};
use client::settings::{PreferencesRes, Section, SettingsRes};
use client::theme::custom::{self, CustomTheme, ThemeChoice};
use client::theme::ThemeId;
use client::ui::UiActionMsg;
use client::ui_panel::UiAction;
use editor_core::tree_templates::TreeTemplate;
use engine::planar::SegmentAssignment;
use std::collections::HashMap;

const SIZE: egui::Vec2 = egui::vec2(1360.0, 820.0);

/// Lo que egui ha mandado a la GPU: texturas vivas y mallas del último fotograma.
#[derive(Resource, Default)]
struct Captured {
    textures: HashMap<egui::TextureId, ([usize; 2], Vec<egui::Color32>)>,
    jobs: Vec<egui::ClippedPrimitive>,
}

/// Dónde está el puntero simulado.
#[derive(Resource, Default)]
struct Pointer(Option<egui::Pos2>);

fn feed(
    mut inputs: Query<&mut EguiInput>,
    pointer: Res<Pointer>,
    mut frame: Local<f64>,
    mut last: Local<Option<egui::Pos2>>,
) {
    *frame += 1.0;
    for mut input in &mut inputs {
        input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE));
        // Sin prisa: que las animaciones y los avisos emergentes lleguen a su estado final.
        input.time = Some(*frame * 0.25);
        if let Some(p) = pointer.0.filter(|_| *last != pointer.0) {
            input.events.push(egui::Event::PointerMoved(p));
        }
    }
    *last = pointer.0;
}

fn capture(outputs: Query<&EguiRenderOutput>, mut out: ResMut<Captured>) {
    for output in &outputs {
        for (id, delta) in &output.textures_delta.set {
            let egui::ImageData::Color(image) = &delta.image;
            let [w, h] = image.size;
            match delta.pos {
                None => {
                    out.textures.insert(*id, (image.size, image.pixels.clone()));
                }
                Some([x, y]) => {
                    let (size, pixels) = out.textures.get_mut(id).expect("textura entera antes");
                    for row in 0..h {
                        let at = (y + row) * size[0] + x;
                        pixels[at..at + w].copy_from_slice(&image.pixels[row * w..(row + 1) * w]);
                    }
                }
            }
        }
        out.jobs = output.paint_jobs.clone();
    }
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        bevy::window::WindowPlugin::default(),
        bevy::input::InputPlugin,
    ));
    app.init_resource::<bevy::gizmos::config::GizmoConfigStore>();
    app.init_gizmo_group::<bevy::gizmos::config::DefaultGizmoConfigGroup>();
    app.init_asset::<Shader>()
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Image>()
        .init_asset::<bevy::gizmos::GizmoAsset>();
    app.add_plugins(client::app::ClientPlugin)
        .add_plugins(client::agents::AgentsPlugin::with_config_dir(None))
        .add_plugins(client::chat::ChatPlugin::offline())
        .init_resource::<Captured>()
        .init_resource::<Pointer>()
        .add_systems(
            PreUpdate,
            feed.after(EguiPreUpdateSet::ProcessInput).before(EguiPreUpdateSet::BeginPass),
        )
        .add_systems(
            PostUpdate,
            capture
                .after(EguiPostUpdateSet::ProcessOutput)
                .before(EguiPostUpdateSet::PostProcessOutput),
        );
    app.finish();
    app.cleanup();
    app
}

/// Pinta los triángulos con su textura y mezcla premultiplicada, como la GPU.
fn rasterize(captured: &Captured, back: egui::Color32) -> Vec<u8> {
    let (w, h) = (SIZE.x as usize, SIZE.y as usize);
    let mut pixels = vec![[back.r() as f32, back.g() as f32, back.b() as f32]; w * h];
    for job in &captured.jobs {
        let egui::epaint::Primitive::Mesh(mesh) = &job.primitive else { continue };
        let Some((size, texels)) = captured.textures.get(&mesh.texture_id) else { continue };
        let clip = job.clip_rect;
        for tri in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|k| mesh.vertices[tri[k] as usize]);
            let area =
                (b.pos - a.pos).x * (c.pos - a.pos).y - (b.pos - a.pos).y * (c.pos - a.pos).x;
            if area.abs() < 1e-6 {
                continue;
            }
            let low = a.pos.min(b.pos).min(c.pos).max(clip.min);
            let high = a.pos.max(b.pos).max(c.pos).min(clip.max);
            for y in low.y.max(0.0) as usize..(high.y.ceil().max(0.0) as usize).min(h) {
                for x in low.x.max(0.0) as usize..(high.x.ceil().max(0.0) as usize).min(w) {
                    let p = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
                    if !clip.contains(p) {
                        continue;
                    }
                    let edge = |u: egui::Pos2, v: egui::Pos2| {
                        ((v - u).x * (p - u).y - (v - u).y * (p - u).x) / area
                    };
                    let k = [edge(b.pos, c.pos), edge(c.pos, a.pos), edge(a.pos, b.pos)];
                    if k.iter().any(|&k| k < 0.0) {
                        continue;
                    }
                    let mix = |f: &dyn Fn(&egui::epaint::Vertex) -> f32| {
                        f(&a) * k[0] + f(&b) * k[1] + f(&c) * k[2]
                    };
                    let u = (mix(&|v| v.uv.x) * size[0] as f32) as usize;
                    let v = (mix(&|v| v.uv.y) * size[1] as f32) as usize;
                    let texel =
                        texels[v.min(size[1] - 1) * size[0] + u.min(size[0] - 1)].to_array();
                    let channel =
                        |i: usize| mix(&|v| v.color.to_array()[i] as f32) * texel[i] as f32 / 255.0;
                    let alpha = channel(3) / 255.0;
                    let pixel = &mut pixels[y * w + x];
                    for (i, value) in pixel.iter_mut().enumerate() {
                        *value = channel(i) + *value * (1.0 - alpha);
                    }
                }
            }
        }
    }
    pixels.iter().flatten().map(|v| v.round().clamp(0.0, 255.0) as u8).collect()
}

fn shoot(app: &mut App, name: &str) {
    for _ in 0..12 {
        app.update();
    }
    let back = app.world().resource::<PreferencesRes>().values.palette().canvas;
    let captured = app.world().resource::<Captured>();
    assert!(!captured.jobs.is_empty(), "{name}: egui no pintó nada");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/screens");
    std::fs::create_dir_all(&dir).unwrap();
    let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(file, SIZE.x as u32, SIZE.y as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header().unwrap().write_image_data(&rasterize(captured, back)).unwrap();
}

fn act(app: &mut App, action: UiAction) {
    app.world_mut().write_message(UiActionMsg(action));
    for _ in 0..3 {
        app.update();
    }
}

fn tree(app: &mut App) {
    act(app, UiAction::StageTree);
    let sketch = TreeTemplate::ALL.last().unwrap().build();
    app.world_mut().resource_mut::<client::editor_ui::EditorDocumentRes>().0.set_tree(sketch);
}

/// Una imagen de referencia: un degradado con una cruz oscura.
fn picture(app: &mut App) {
    use client::tree_picture::{Picture, Pixels};
    let (width, height) = (240_usize, 240_usize);
    let rgb = (0..width * height)
        .flat_map(|i| {
            let (x, y) = (i % width, i / width);
            let dark = x.abs_diff(120) < 14 || y.abs_diff(120) < 14;
            if dark {
                [70, 50, 40]
            } else {
                [230, 200, (y / 2 + 90) as u8]
            }
        })
        .collect();
    let world = app.world_mut();
    let mut contexts = world.query::<&mut bevy_egui::EguiContext>();
    let ctx = contexts.iter_mut(world).next().unwrap().get_mut().clone();
    let pixels = Pixels { width, height, rgb };
    let sketch = editor_core::tree_sketch::TreeSketch::new();
    let made = Picture::new(&ctx, "zorro.jpg".into(), pixels, &sketch).unwrap();
    world.resource_mut::<client::tree_view::EditorTreeRes>().picture = Some(made);
}

fn theme(app: &mut App, id: ThemeId) {
    app.world_mut().resource_mut::<PreferencesRes>().values.theme = ThemeChoice::BuiltIn(id);
}

#[test]
#[ignore = "saca capturas para mirarlas, no comprueba nada"]
fn tree_screens() {
    let mut app = app();
    act(&mut app, UiAction::StageTree);
    shoot(&mut app, "arbol-inicio");
    picture(&mut app);
    shoot(&mut app, "arbol-imagen");
    let skeleton = serde_json::from_value(serde_json::json!({"joints": [
        {"name": "body", "x": 500, "y": 600},
        {"name": "head", "from": "body", "x": 505, "y": 200},
        {"name": "arm", "from": "body", "x": 200, "y": 350},
        {"name": "arm 2", "mirror_of": "arm"}
    ]}))
    .unwrap();
    let doc = &mut app.world_mut().resource_mut::<client::editor_ui::EditorDocumentRes>().0;
    *doc = agent_tools::tree::draw_tree(doc, &skeleton, None).unwrap().0;
    shoot(&mut app, "arbol-imagen-esqueleto");
    app.world_mut().resource_mut::<client::tree_view::EditorTreeRes>().picture = None;
    tree(&mut app);
    shoot(&mut app, "arbol");
    app.world_mut().resource_mut::<Pointer>().0 = Some(egui::pos2(33.0, 118.0));
    shoot(&mut app, "arbol-tooltip");
    theme(&mut app, ThemeId::Paper);
    shoot(&mut app, "arbol-papel");
}

/// Un plegado completo con dos de sus nueve etapas aproximadas, para el patrón que se ve.
fn approximate_fold(app: &mut App) {
    use client::final_figure::{
        Approximation, FailureItem, FigureState, FinalFigureRes, TrackState,
    };
    use engine::fold_track::{ApproxSegment, FoldTrack, StageFailKind, TrackLimit, TrackMetrics};
    let stage = |stage: u32, frame: u32| ApproxSegment {
        stage,
        stages: 9,
        frame_first: frame,
        frame_last: frame + 1,
        op: None,
        creases: vec![],
        faces: vec![],
        kind: StageFailKind::Blocked,
        limit: TrackLimit::BudgetExhausted { t_reached: 0.5 },
        strain_p99: 0.1,
        disp_max: 0.005,
        by_face: true,
        physical_units: 0,
    };
    let flat = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    let track = FoldTrack {
        status: engine::fold_track::TrackStatus::Complete,
        metrics: TrackMetrics {
            stages: 9,
            frames: 5,
            approximate: vec![stage(2, 1), stage(5, 3)],
            ..Default::default()
        },
        diagonal: 1.0,
        paper: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        triangles: vec![[0, 1, 2]],
        tri_face: vec![0],
        frames: flat.repeat(5),
        fold_t: vec![0.0, 0.25, 0.5, 0.75, 1.0],
        arc: vec![0.0, 0.25, 0.5, 0.75, 1.0],
        pen_offsets: vec![],
        pen_tris: vec![],
    };
    let mesh = figure_protocol::FigureMesh {
        thickness: 0.01,
        points: vec![],
        nodes: vec![],
        triangles: vec![],
        face_flipped: vec![],
        notes: vec![],
        stats: Default::default(),
        bar_strain: None,
    };
    let item = FailureItem {
        text: "pliegue".into(),
        detail: String::new(),
        geom: figure_protocol::CulpritGeom::Segment([[0.0, 0.0], [1.0, 1.0]]),
    };
    let mut figure = app.world_mut().resource_mut::<FinalFigureRes>();
    let hash = figure.current_hash.expect("la vista 3D ya miró el patrón");
    figure.state = FigureState::Ready { hash, mesh: mesh.into() };
    figure.track = TrackState::Complete {
        hash,
        pose: client::track_view::TrackPose::of(&track).unwrap(),
        track: track.into(),
        approx: Some(Approximation { summary: "s".into(), items: vec![item; 160] }),
    };
}

/// La figura de un patrón de verdad por sus dos caras. `ORIGAMI_PATRON` = otro archivo `.fold`.
#[test]
#[ignore = "saca capturas para mirarlas, no comprueba nada"]
fn both_sides_screen() {
    use client::final_figure::{FigureState, FinalFigureRes};
    use figure_protocol::{run_job, FigureRequest, FigureVerdict, PROTOCOL};
    let doc = match std::env::var("ORIGAMI_PATRON") {
        Ok(path) => {
            use editor_core::import::{document_from_crease_pattern_with, ImportOptions};
            let text = std::fs::read_to_string(path).expect("archivo legible");
            let cp = formats::fold::from_fold(&text).expect("patrón").cp;
            let options = ImportOptions {
                grid_divisions: 1,
                paper_fallback: editor_core::import::PaperFallback::BoundingBox,
                roles: None,
            };
            document_from_crease_pattern_with(&cp, &options).expect("documento").document
        }
        Err(_) => editor_core::generators::miura(4, 3, 1.0, 1.0, 0.5).unwrap(),
    };
    let cp = doc.to_crease_pattern().expect("patrón plegable");
    let req = FigureRequest { protocol: PROTOCOL, job: 1, cp, work_cap: None, thickness: None };
    let FigureVerdict::Figure(mesh) = run_job(&req, |_, _| {}, || true).unwrap().verdict else {
        panic!("el patrón no pliega plano");
    };
    let mut app = app();
    act(&mut app, UiAction::StagePattern);
    app.world_mut().resource_mut::<client::editor_ui::EditorDocumentRes>().0 = doc;
    act(&mut app, UiAction::ToggleEditor);
    let mut figure = app.world_mut().resource_mut::<FinalFigureRes>();
    let hash = figure.current_hash.expect("la vista 3D ya miró el patrón");
    figure.state = FigureState::Ready { hash, mesh: mesh.into() };
    app.world_mut().resource_mut::<FoldToolsRes>().open = Some(FoldMenu::Sides);
    shoot(&mut app, "dos-caras");
}

#[test]
#[ignore = "saca capturas para mirarlas, no comprueba nada"]
fn pattern_and_fold_screens() {
    let mut app = app();
    act(&mut app, UiAction::StagePattern);
    shoot(&mut app, "patron");
    theme(&mut app, ThemeId::Light);
    shoot(&mut app, "patron-claro");
    theme(&mut app, ThemeId::Graphite);
    let trace = |app: &mut App| {
        let mut doc = app.world_mut().resource_mut::<client::editor_ui::EditorDocumentRes>();
        let (w, h) = doc.0.paper_extent();
        doc.0.add_crease((0.0, 0.0), (w, h), SegmentAssignment::Mountain).unwrap();
    };
    trace(&mut app);
    for (menu, name) in [
        (BarMenu::Folds, "barra-montes"),
        (BarMenu::Paper, "barra-papel"),
        (BarMenu::Grid, "barra-rejilla"),
        (BarMenu::Round, "barra-simetria"),
        (BarMenu::Marks, "barra-marcas"),
    ] {
        app.world_mut().resource_mut::<EditorMenusRes>().open = Some(menu);
        shoot(&mut app, name);
    }
    app.insert_resource(EditorMenusRes { open: None, asking_clear: true });
    shoot(&mut app, "empezar-de-cero");
    app.insert_resource(EditorMenusRes::default());
    act(&mut app, UiAction::ToggleEditor);
    shoot(&mut app, "plegado");
    for (menu, name) in [
        (FoldMenu::Status, "plegado-estado"),
        (FoldMenu::Paper, "plegado-papel"),
        (FoldMenu::Layers, "plegado-capas"),
        (FoldMenu::Sides, "plegado-dos-caras"),
    ] {
        app.world_mut().resource_mut::<FoldToolsRes>().open = Some(menu);
        shoot(&mut app, name);
    }
    app.world_mut().resource_mut::<FoldToolsRes>().open = None;
    approximate_fold(&mut app);
    shoot(&mut app, "plegado-aproximado");
    app.world_mut().resource_mut::<FoldToolsRes>().open = Some(FoldMenu::Status);
    shoot(&mut app, "plegado-aproximado-detalle");
    app.world_mut().resource_mut::<FoldToolsRes>().open = None;
    // Un trazo que no llega a ningún sitio: error del dibujo, que abre el detalle solo.
    let mut doc = app.world_mut().resource_mut::<client::editor_ui::EditorDocumentRes>();
    doc.0.add_crease((0.6, 0.2), (1.3, 0.4), SegmentAssignment::Valley).unwrap();
    for _ in 0..80 {
        app.update();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    shoot(&mut app, "plegado-error");
}

/// La herramienta Curva: sin nada elegido, con una curva que se repite y con una suelta.
#[test]
#[ignore = "saca capturas para mirarlas, no comprueba nada"]
fn curve_screens() {
    use editor_core::curve::{Curve, CurveShape};
    let mut app = app();
    act(&mut app, UiAction::StagePattern);
    act(&mut app, UiAction::ToolCurve);
    shoot(&mut app, "curva");
    let flower = Curve::rosette((1.0, 1.0), 0.8, 3, SegmentAssignment::Valley);
    let points = vec![(0.0, 0.6), (1.0, 1.0), (2.0, 0.6)];
    let loose = Curve::new(points, CurveShape::Open, SegmentAssignment::Mountain);
    for (curve, name) in [(flower, "curva-repetida"), (loose, "curva-suelta")] {
        let mut doc = app.world_mut().resource_mut::<client::editor_ui::EditorDocumentRes>();
        let id = doc.0.put_curve(curve).unwrap();
        app.world_mut().resource_mut::<client::curve_ui::CurveToolRes>().select(Some(id));
        shoot(&mut app, name);
    }
}

/// La herramienta Formas: antes de dibujar y con un cuadrado y un círculo elegidos.
#[test]
#[ignore = "saca capturas para mirarlas, no comprueba nada"]
fn shape_screens() {
    use editor_core::curve::Curve;
    let mut app = app();
    act(&mut app, UiAction::StagePattern);
    act(&mut app, UiAction::ToolShape);
    shoot(&mut app, "formas");
    let square = Curve::polygon((1.0, 1.0), (1.5, 1.5), 4, SegmentAssignment::Mountain);
    let circle = Curve::circle((1.0, 1.0), (1.5, 1.0), 8, SegmentAssignment::Valley);
    for (shape, name) in [(square, "formas-cuadrado"), (circle, "formas-circulo")] {
        let mut doc = app.world_mut().resource_mut::<client::editor_ui::EditorDocumentRes>();
        let id = doc.0.put_curve(shape).unwrap();
        let doc = doc.0.clone();
        let mut tool = app.world_mut().resource_mut::<client::shape_ui::ShapeToolRes>();
        tool.select(&doc, Some(id));
        shoot(&mut app, name);
    }
}

#[test]
#[ignore = "saca capturas para mirarlas, no comprueba nada"]
fn settings_screens() {
    let mut app = app();
    for (section, name) in [
        (Section::Appearance, "ajustes-apariencia"),
        (Section::Editor, "ajustes-editor"),
        (Section::Agents, "ajustes-agentes"),
        (Section::Shortcuts, "ajustes-atajos"),
        (Section::About, "ajustes-acerca-de"),
    ] {
        app.world_mut().resource_mut::<SettingsRes>().open_at(section);
        shoot(&mut app, name);
    }
}

/// Reportar un problema, y la pregunta tras un cierre inesperado.
#[test]
#[ignore = "saca capturas para mirarlas, no comprueba nada"]
fn report_screens() {
    let mut app = app();
    tree(&mut app);
    act(&mut app, UiAction::ReportProblem);
    shoot(&mut app, "reporte");
    let crash = "PÁNICO: índice fuera de rango\nubicación: engine/src/planar.rs:10:5";
    app.insert_resource(client::report::window::ReportRes::after(Some(crash.into())));
    shoot(&mut app, "reporte-tras-un-fallo");
}

/// El chat: sin clave, recién abierto, con el menú de comandos y adjuntos, a mitad de una
/// respuesta y con un fallo. Y el apartado «Modelos».
#[test]
#[ignore = "saca capturas para mirarlas, no comprueba nada"]
fn chat_screens() {
    use agent_chat::{
        Command, End, Event, Fix, KeyState, ModelInfo, Problem, Protocol, Provider, Providers,
        Usage,
    };
    use client::chat::ChatRes;
    let mut app = app();
    tree(&mut app);
    app.world_mut().resource_mut::<client::ui::ChatStatusRes>().open = true;
    let say = |app: &mut App, events: Vec<Event>, name: &str| {
        let mut chat = app.world_mut().resource_mut::<ChatRes>();
        events.into_iter().for_each(|e| chat.view.apply(e));
        shoot(app, name);
    };
    let key = |p: &Provider, state| Event::Key { account: p.account(), state };
    let claude = Provider::anthropic();
    let set = |app: &mut App, all: &Providers, model: Option<&str>| {
        let mut prefs = app.world_mut().resource_mut::<client::settings::PreferencesRes>();
        prefs.values.chat_providers = all.to_json();
        prefs.values.chat_model = model.map(str::to_string);
    };
    shoot(&mut app, "chat-sin-proveedor");
    app.world_mut().resource_mut::<SettingsRes>().open_at(Section::Models);
    shoot(&mut app, "ajustes-sin-proveedor");
    app.world_mut().resource_mut::<ChatRes>().add_custom();
    shoot(&mut app, "proveedor-propio");
    app.world_mut().resource_mut::<ChatRes>().add_provider();
    shoot(&mut app, "proveedor-nuevo");
    let mut one = Providers::default();
    one.put(claude.clone());
    set(&mut app, &one, Some("anthropic:claude-opus-5-6"));
    app.update();
    app.world_mut().resource_mut::<ChatRes>().edit("anthropic");
    shoot(&mut app, "proveedor-editar");
    app.insert_resource(SettingsRes::default());
    let bad = KeyState::Rejected("Anthropic no reconoce esta clave. Cópiala otra vez.".into());
    say(&mut app, vec![key(&claude, bad)], "chat-sin-clave");

    let named = |id: &str, name: &str| ModelInfo { name: name.into(), ..ModelInfo::new(id) };
    let service = |id: &str, name: &str, url: &str, models| Provider {
        id: id.into(),
        name: name.into(),
        protocol: Protocol::OpenAi,
        url: url.into(),
        models,
    };
    let gemini = service(
        "googlegemini",
        "Google Gemini",
        "https://generativelanguage.googleapis.com/v1beta/openai",
        vec![named("gemini-a", "Gemini Pro"), named("gemini-b", "Gemini Flash")],
    );
    let ollama = service(
        "casa",
        "Servidor de casa",
        "http://nas:11434/v1",
        vec![ModelInfo::new("qwen3:8b"), ModelInfo::new("gemma3:12b")],
    );
    let deepseek = service(
        "deepseek",
        "DeepSeek",
        "https://api.deepseek.com",
        vec![ModelInfo::new("deepseek-chat")],
    );
    let mut all = Providers::default();
    [&claude, &gemini, &ollama, &deepseek].into_iter().for_each(|p| all.put(p.clone()));
    set(&mut app, &all, Some("anthropic:claude-opus-5-6"));
    let ready = || KeyState::Ready { unsaved: None };
    let keys = vec![
        key(&claude, ready()),
        key(&gemini, ready()),
        key(&ollama, KeyState::Missing),
        key(&deepseek, KeyState::Missing),
    ];
    say(&mut app, keys, "chat-vacio");
    let files = |app: &mut App| {
        let drawing = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chat = app.world_mut().resource_mut::<ChatRes>();
        chat.attach_dropped(vec![
            ("zorro-a-lapiz.png".into(), Ok(drawing)),
            ("base-del-pajaro.cp".into(), Ok(b"1 0 0 1 1".to_vec())),
            ("plano.pdf".into(), Ok(b"%PDF".to_vec())),
        ]);
        std::thread::sleep(std::time::Duration::from_millis(200));
    };
    files(&mut app);
    app.world_mut().resource_mut::<ChatRes>().write("/");
    shoot(&mut app, "chat-comandos");
    app.world_mut().resource_mut::<ChatRes>().write("");
    app.world_mut().resource_mut::<ChatRes>().send(Command::Send {
        text: "Diseña un zorro con la cola larga y las orejas en punta".into(),
        files: vec![agent_chat::Attachment::read("zorro.cp", b"1 0 0 1 1").unwrap()],
        route: claude.first().unwrap(),
    });
    let tool = |name: &str| Event::ToolStarted { name: name.into() };
    say(
        &mut app,
        vec![
            tool("get_document"),
            Event::ToolFinished { ok: true },
            tool("design_from_tree"),
            Event::ToolFinished { ok: false },
            Event::Text("Con once puntas no cabe. Lo intento con ocho.".into()),
            tool("design_from_tree"),
            Event::ToolFinished { ok: true },
            Event::Spent(Usage { tokens: 18_400, dollars: 0.043, unpriced: 0 }),
            Event::Retrying {
                why: "Anthropic está saturado o tiene un problema.".into(),
                attempt: 1,
                of: 3,
            },
        ],
        "chat-trabajando",
    );
    act(&mut app, UiAction::StagePattern);
    say(
        &mut app,
        vec![
            Event::Text("Ya tienes la base del zorro: ocho puntas, con la cola al doble.".into()),
            tool("validate"),
            Event::ToolFinished { ok: true },
            Event::Ended(End::Failed(Problem {
                text: "Tu cuenta de Anthropic no tiene saldo. Añádelo en su página.".into(),
                detail: Some("Your credit balance is too low to access the Anthropic API.".into()),
                fix: Fix::OtherModel,
            })),
        ],
        "chat-fallo",
    );
    app.insert_resource(ChatRes::default());
    app.world_mut().resource_mut::<SettingsRes>().open_at(Section::Models);
    let bad = KeyState::Rejected("DeepSeek no reconoce esta clave. Cópiala otra vez.".into());
    let keys = vec![key(&claude, ready()), key(&gemini, ready()), key(&deepseek, bad)];
    say(&mut app, keys, "ajustes-modelos");
}

/// El editor de temas sobre el árbol, con un tema propio claro y otro que no se lee.
#[test]
#[ignore = "saca capturas para mirarlas, no comprueba nada"]
fn theme_editor_screens() {
    let mut app = app();
    tree(&mut app);
    for (panel, text, name) in
        [("#E9F0EC", "#1D2B26", "tema-propio"), ("#6F7F78", "#7F8F88", "tema-ilegible")]
    {
        let id = uuid::Uuid::new_v4().to_string();
        let mut theme = CustomTheme::from_json(&serde_json::json!({
            "id": id,
            "name": "Bosque",
            "colors": { "panel": panel, "text": text, "accent": "#2F7D5B", "canvas": "#D5E0DA" },
        }))
        .unwrap();
        custom::derive(&mut theme.palette);
        {
            let mut prefs = app.world_mut().resource_mut::<PreferencesRes>();
            prefs.values.theme = ThemeChoice::Custom(theme.id);
            prefs.values.custom = vec![theme];
        }
        app.world_mut().resource_mut::<SettingsRes>().open_at(Section::Appearance);
        shoot(&mut app, &format!("{name}-galeria"));
        app.world_mut().resource_mut::<SettingsRes>().edit_theme();
        shoot(&mut app, name);
    }
}

#[test]
#[ignore = "saca capturas para mirarlas, no comprueba nada"]
fn project_list_screen() {
    let mut app = app();
    app.insert_resource(AppScreenRes::starting_at(AppScreen::Projects));
    shoot(&mut app, "proyectos");
}
