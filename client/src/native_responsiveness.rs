//! Mide el HILO PRINCIPAL del escritorio entre «Simular en 3D» y la figura: la `App` real
//! (`ClientPlugin`) sin ventana ni GPU, con el `TaskPoolPlugin` de verdad (hilos reales, como el
//! ejecutable nativo). Cada `app.update()` es un fotograma: lo que dura es lo que la ventana
//! estaría congelada (sin el coste de pintar, que aquí no hay).
//!
//! Opcional: `ORIGAMI_BENCH_ESC_AT=<s>` pulsa Esc a esos segundos (por mensajes de winit, con la
//! puerta de egui de por medio) y `ORIGAMI_BENCH_ORBIT_AT=<s>` arrastra con el botón izquierdo y
//! dice si la órbita cambió. Imprime una línea por cambio de estado y por fotograma > 50 ms.

use std::time::{Duration, Instant};

use bevy::asset::AssetPlugin;
use bevy::gizmos::AppGizmoBuilder;
use bevy::prelude::*;

use crate::app::ClientPlugin;
use crate::editor::BuildFeedback;
use crate::editor_ui::{EditorDocumentRes, EditorFeedbackRes, EditorModeRes};
use crate::file_io::{FilePickRes, OpenedFile};
use crate::final_figure::{FigureState, FinalFigureRes, TrackState};
use crate::ui::UiActionMsg;
use crate::ui_panel::UiAction;

pub(crate) fn app() -> App {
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
    app.add_plugins(ClientPlugin);
    app.finish();
    app.cleanup();
    app.update();
    app.update();
    app
}

/// Importa `bytes` por el mismo camino que el selector de archivos.
pub(crate) fn import(app: &mut App, name: &str, bytes: Vec<u8>) {
    app.world()
        .resource::<FilePickRes>()
        .deliver_for_tests(OpenedFile { name: name.into(), bytes });
    for _ in 0..5 {
        app.update();
    }
    assert!(
        !app.world().resource::<EditorDocumentRes>().0.elements().is_empty(),
        "el patrón no se importó"
    );
}

/// `Escape` por el camino de winit (mensaje `KeyboardInput`), no tocando `ButtonInput`: pasa por
/// la puerta de egui (`input_gate`) como en la ventana de verdad.
pub(crate) fn press_escape(app: &mut App, pressed: bool) {
    use bevy::input::keyboard::{Key, KeyboardInput};
    use bevy::input::ButtonState;
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
        .single(app.world())
        .expect("ventana primaria");
    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::Escape,
        logical_key: Key::Escape,
        state: if pressed { ButtonState::Pressed } else { ButtonState::Released },
        text: None,
        repeat: false,
        window,
    });
}

/// Un fotograma de arrastre con el botón izquierdo (o la suelta), por mensajes de entrada.
fn drag(app: &mut App, step: u32, pressed: bool) {
    use bevy::input::mouse::MouseButtonInput;
    use bevy::input::ButtonState;
    let window = app
        .world_mut()
        .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
        .single(app.world())
        .expect("ventana primaria");
    app.world_mut().write_message(MouseButtonInput {
        button: MouseButton::Left,
        state: if pressed { ButtonState::Pressed } else { ButtonState::Released },
        window,
    });
    if pressed {
        let position = Vec2::new(400.0 + 15.0 * step as f32, 300.0);
        app.world_mut().write_message(CursorMoved { window, position, delta: None });
    }
}

fn state(app: &App) -> String {
    let fb = &app.world().resource::<EditorFeedbackRes>().0;
    let fb = match fb {
        BuildFeedback::Computing => "Calculando".to_string(),
        other => format!("{other:?}").chars().take(30).collect(),
    };
    let mode = if app.world().resource::<EditorModeRes>().0 { "2D" } else { "3D" };
    let phys = app
        .world()
        .resource::<crate::app::PhysicsSessionRes>()
        .0
        .as_ref()
        .map(|v| {
            format!("fisica(rec {})", if v.session.trajectory_is_ready() { "ok" } else { "..." })
        })
        .unwrap_or_else(|| "-".into());
    let fig = app.world().resource::<FinalFigureRes>();
    let f = match &fig.state {
        FigureState::Idle => "fig idle".to_string(),
        FigureState::Computing { .. } => "fig calc".to_string(),
        FigureState::Ready { .. } => "fig lista".to_string(),
        FigureState::Curved { .. } => "fig curva".to_string(),
        FigureState::Failed { .. } => "fig fallo".to_string(),
    };
    let t = match &fig.track {
        TrackState::Pending => "pista -".to_string(),
        TrackState::Computing { .. } => "pista calc".to_string(),
        TrackState::Refining { .. } => "pista afinando".to_string(),
        TrackState::Complete { .. } => "pista ok".to_string(),
        _ => "pista ?".to_string(),
    };
    let wants = app
        .world()
        .get_resource::<bevy_egui::input::EguiWantsInput>()
        .map(|w| if w.wants_any_keyboard_input() { " egui-teclado" } else { "" })
        .unwrap_or("");
    let task = if app.world().resource::<crate::build_task::EditorBuildTaskRes>().is_computing() {
        " [tarea]"
    } else {
        ""
    };
    format!("{fb} {mode} {phys} {f} {t}{wants}{task}")
}

/// `ORIGAMI_BENCH_FILE=<ruta.fold> cargo test -p client --profile ci --lib
/// native_responsiveness -- --ignored --nocapture`
#[test]
#[ignore = "medición: necesita ORIGAMI_BENCH_FILE"]
fn mide_el_hilo_principal_de_simular_en_3d() {
    let path = std::env::var("ORIGAMI_BENCH_FILE").expect("ORIGAMI_BENCH_FILE");
    let secs: u64 =
        std::env::var("ORIGAMI_BENCH_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(120);
    let bytes = std::fs::read(&path).unwrap();
    let mut app = app();
    import(&mut app, "patron.fold", bytes);
    println!("importado: {}", state(&app));
    app.world_mut().write_message(UiActionMsg(UiAction::BuildFromSketch));
    let t0 = Instant::now();
    let mut last = String::new();
    let mut worst = Duration::ZERO;
    let mut frames = 0u32;
    let esc_at: Option<f64> =
        std::env::var("ORIGAMI_BENCH_ESC_AT").ok().and_then(|s| s.parse().ok());
    let mut esc_sent: Option<Instant> = None;
    let orbit_at: Option<f64> =
        std::env::var("ORIGAMI_BENCH_ORBIT_AT").ok().and_then(|s| s.parse().ok());
    let mut orbit_frames = 0u32;
    let mut yaw0 = 0.0f32;
    while t0.elapsed() < Duration::from_secs(secs) {
        if let Some(at) = esc_at {
            if esc_sent.is_none() && t0.elapsed().as_secs_f64() >= at {
                press_escape(&mut app, true);
                esc_sent = Some(Instant::now());
                println!("ESC pulsado a los {:.3}s: {}", t0.elapsed().as_secs_f64(), state(&app));
            } else if esc_sent.is_some_and(|t| t.elapsed() > Duration::from_millis(30)) {
                press_escape(&mut app, false);
            }
        }
        if let Some(at) = orbit_at {
            if t0.elapsed().as_secs_f64() >= at && orbit_frames < 12 {
                if orbit_frames == 0 {
                    yaw0 = app.world().resource::<crate::app::OrbitRes>().0.yaw();
                }
                drag(&mut app, orbit_frames, orbit_frames < 11);
                orbit_frames += 1;
                if orbit_frames == 12 {
                    println!(
                        "ORBITA a los {:.3}s: yaw {yaw0:.3} -> {:.3}, hover {} ({})",
                        t0.elapsed().as_secs_f64(),
                        app.world().resource::<crate::app::OrbitRes>().0.yaw(),
                        app.world().resource::<crate::ui::UiHoverRes>().0,
                        state(&app)
                    );
                }
            }
        }
        let t = Instant::now();
        app.update();
        let dt = t.elapsed();
        frames += 1;
        worst = worst.max(dt);
        let s = state(&app);
        if s != last || dt > Duration::from_millis(50) {
            println!(
                "{:>9.3}s f{frames:>6} {:>8.1} ms  {s}",
                t0.elapsed().as_secs_f64(),
                dt.as_secs_f64() * 1e3
            );
            last = s;
        }
    }
    println!("fotogramas {frames}, peor {:.1} ms", worst.as_secs_f64() * 1e3);
}
