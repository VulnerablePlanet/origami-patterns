//! T13.0 — los HORARIOS del cliente se construyen y corren sin pánico.
//!
//! L12 colgó casi todo el editor de `ScreenSet::Editor` (`configure_sets` con
//! `run_if` en `PreUpdate`, `Update` y `EguiPrimaryContextPass`). Si un conjunto
//! no existiera en su horario, o dos sistemas quedaran en conflicto de orden, Bevy
//! solo protesta al INICIALIZAR el horario, es decir, en el primer `update()`.
//! Este test monta el `ClientPlugin` REAL sin ventana ni GPU (solo con los
//! recursos que los plugins de render crearían) y comprueba dos cosas:
//!
//! 1. que todos los horarios se inicializan y corren varios frames en las dos
//!    pantallas sin pánico (conflictos de orden, parámetros inexistentes…);
//! 2. que los `run_if` de `ScreenSet` actúan de verdad en los TRES horarios:
//!    unas sondas colgadas de cada conjunto cuentan cuántas veces corren.

use bevy::asset::AssetPlugin;
use bevy::gizmos::AppGizmoBuilder;
use bevy::prelude::*;
use bevy_egui::EguiPrimaryContextPass;
use client::app::ClientPlugin;
use client::app_screen::{AppScreen, AppScreenRes, ScreenSet, Transition};
use project_store::{IdSource, RandomIdsForTests};

/// Cuántas veces corrió la sonda de cada (horario, conjunto).
#[derive(Resource, Default, Debug, PartialEq, Eq, Clone, Copy)]
struct Probes {
    pre_editor: u32,
    pre_projects: u32,
    update_editor: u32,
    update_projects: u32,
    egui_editor: u32,
    egui_projects: u32,
}

fn app() -> App {
    let mut app = App::new();
    // Ventana SIN sistema operativo (solo la entidad y sus mensajes) y entrada.
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        bevy::window::WindowPlugin::default(),
        bevy::input::InputPlugin,
    ));
    // Lo mínimo que piden `EguiPlugin` (Shader, Image), `setup` (malla y
    // material) y los gizmos de `draw_overlay`/`draw_editor`: en la app real los
    // crean los plugins de render, que aquí no existen.
    app.init_resource::<bevy::gizmos::config::GizmoConfigStore>();
    app.init_gizmo_group::<bevy::gizmos::config::DefaultGizmoConfigGroup>();
    app.init_asset::<Shader>()
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Image>()
        .init_asset::<bevy::gizmos::GizmoAsset>();
    app.add_plugins(ClientPlugin);
    // Se añade en `main` y no en `ClientPlugin`: aquí también, o un conflicto de orden solo se
    // vería al arrancar. Sin carpeta de ajustes: apagado, no abre ningún puerto.
    #[cfg(not(target_arch = "wasm32"))]
    app.add_plugins(client::agents::AgentsPlugin::with_config_dir(None));

    app.init_resource::<Probes>()
        .add_systems(
            PreUpdate,
            (|mut p: ResMut<Probes>| p.pre_editor += 1).in_set(ScreenSet::Editor),
        )
        .add_systems(
            PreUpdate,
            (|mut p: ResMut<Probes>| p.pre_projects += 1).in_set(ScreenSet::Projects),
        )
        .add_systems(
            Update,
            (|mut p: ResMut<Probes>| p.update_editor += 1).in_set(ScreenSet::Editor),
        )
        .add_systems(
            Update,
            (|mut p: ResMut<Probes>| p.update_projects += 1).in_set(ScreenSet::Projects),
        )
        .add_systems(
            EguiPrimaryContextPass,
            (|mut p: ResMut<Probes>| p.egui_editor += 1).in_set(ScreenSet::Editor),
        )
        .add_systems(
            EguiPrimaryContextPass,
            (|mut p: ResMut<Probes>| p.egui_projects += 1).in_set(ScreenSet::Projects),
        );
    app
}

fn probes(app: &App) -> Probes {
    *app.world().resource::<Probes>()
}

fn screen(app: &App) -> AppScreen {
    app.world().resource::<AppScreenRes>().screen()
}

#[test]
fn el_client_plugin_construye_y_corre_en_las_dos_pantallas() {
    let mut app = app();
    app.finish();
    app.cleanup();

    // Arranque: el editor de siempre. El primer `update()` inicializa TODOS los
    // horarios; si hubiera un conflicto de orden o un conjunto mal puesto, aquí.
    app.update();
    app.update();
    assert!(matches!(screen(&app), AppScreen::Editor(None)));
    // El 3D arranca con «Sombrear por capas» elegido (se pinta en cuanto hay pista completa).
    assert!(
        app.world().resource::<client::appearance::RenderAppearance>().layer_shading(),
        "la apariencia no arranca sombreando por capas"
    );
    let en_editor = probes(&app);
    assert!(en_editor.pre_editor >= 2, "PreUpdate no corrio en Editor: {en_editor:?}");
    assert!(en_editor.update_editor >= 2, "Update no corrio en Editor: {en_editor:?}");
    assert!(
        en_editor.egui_editor >= 1,
        "el pase de egui no corrio en Editor (sin contexto egui): {en_editor:?}"
    );
    assert_eq!(
        (en_editor.pre_projects, en_editor.update_projects, en_editor.egui_projects),
        (0, 0, 0),
        "las sondas de Projects corrieron en Editor: {en_editor:?}"
    );

    // Proyectos: se invierte; lo del editor se calla en los tres horarios.
    app.world_mut().resource_mut::<AppScreenRes>().request(Transition::BackToProjects);
    app.update();
    assert_eq!(screen(&app), AppScreen::Projects);
    let antes = probes(&app);
    app.update();
    app.update();
    let despues = probes(&app);
    assert_eq!(
        (despues.pre_editor, despues.update_editor, despues.egui_editor),
        (antes.pre_editor, antes.update_editor, antes.egui_editor),
        "el editor corrio en Projects: {despues:?}"
    );
    assert!(despues.pre_projects > antes.pre_projects, "PreUpdate mudo en Projects");
    assert!(despues.update_projects > antes.update_projects, "Update mudo en Projects");
    assert!(despues.egui_projects > antes.egui_projects, "egui mudo en Projects");

    // Y de vuelta al editor con un proyecto.
    let id = RandomIdsForTests::new(1).new_id();
    // El proyecto ya leído por la pantalla de proyectos (sin él, la transición no entra).
    app.world_mut().resource_mut::<client::projects_ui::PendingOpenRes>().0 =
        Some(client::projects_ui::PendingOpen {
            id,
            name: "P".into(),
            writable: true,
            fingerprint: project_store::Fingerprint { len: 0, hash: 0 },
            document: editor_core::document::EditorDocument::default(),
            view: None,
            message: None,
        });
    app.world_mut().resource_mut::<AppScreenRes>().request(Transition::OpenProject(id));
    app.update();
    assert_eq!(screen(&app), AppScreen::Editor(Some(id)));
    let antes = probes(&app);
    app.update();
    let despues = probes(&app);
    assert!(despues.update_editor > antes.update_editor);
    assert!(despues.egui_editor > antes.egui_editor);
    assert_eq!(despues.update_projects, antes.update_projects);
}

/// Los sistemas de la vista 3D (pista, apariencia, pliegues sobre la pista, panel) están
/// REGISTRADOS en el `ClientPlugin` real. En un lote anterior los de apariencia se escribieron y
/// probaron sueltos, pero nadie los añadió al `App`: ningún test unitario puede verlo, este sí.
#[test]
fn los_sistemas_de_la_vista_3d_estan_registrados_en_la_app_real() {
    use bevy::ecs::schedule::Schedules;
    let mut app = app();
    app.finish();
    app.cleanup();
    app.update();
    app.update();
    let nombres =
        |app: &App,
         schedule: bevy::ecs::intern::Interned<dyn bevy::ecs::schedule::ScheduleLabel>| {
            let schedules = app.world().resource::<Schedules>();
            let schedule = schedules.get(schedule).expect("el horario existe");
            schedule
                .systems()
                .expect("el horario ya corrio")
                .map(|(_, s)| s.name().to_string())
                .collect::<Vec<_>>()
        };
    use bevy::ecs::schedule::ScheduleLabel;
    let update = nombres(&app, Update.intern());
    let egui = nombres(&app, EguiPrimaryContextPass.intern());
    let startup = nombres(&app, Startup.intern());
    let debe = |lista: &[String], nombre: &str, donde: &str| {
        assert!(
            lista.iter().any(|n| n.ends_with(nombre)),
            "el sistema `{nombre}` no esta registrado en {donde}: {lista:#?}"
        );
    };
    for nombre in [
        "poll_final_figure",
        "drive_final_figure",
        "adopt_track_bar",
        "build_track_cache",
        "compute_track_layers",
        "sync_track_view",
        "draw_track_creases",
        "sync_paper_appearance",
        "sync_figure_appearance",
        "apply_tonemapping",
        "apply_paper_opacity",
        "apply_paper_texture",
        "drive_mv_assign",
        "fold_tools_input",
        "draw_mv_assign_marks_2d",
    ] {
        debe(&update, nombre, "Update");
    }
    debe(&egui, "fold_view_ui", "EguiPrimaryContextPass");
    debe(&startup, "setup_track_view", "Startup");
    debe(&startup, "setup_appearance_surfaces", "Startup");
}

/// T14.2: el arranque REAL con proyectos. El cliente completo, con el almacen en
/// su hilo sobre una carpeta temporal: la app empieza en la lista, «Nuevo
/// proyecto» abre el editor con un proyecto en DISCO, y «‹ Proyectos» lo guarda y
/// vuelve. Lo unico que no cubre es la GPU y una ventana de verdad.
#[test]
fn el_arranque_con_proyectos_crea_abre_y_vuelve_sobre_el_disco() {
    use client::project_session::{HeaderAction, ProjectSessionRes};
    use client::projects_startup::ProjectsStartupPlugin;
    use client::projects_ui::{Intent, ProjectsScreenRes};
    use project_store::root::PlatformDirs;
    use std::time::{Duration, Instant};

    let raiz = std::env::temp_dir().join(format!("origami-arranque-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&raiz);
    let dirs = PlatformDirs {
        data_dir: Some(raiz.join("datos")),
        config_dir: Some(raiz.join("config")),
        document_dir: None,
    };
    let proyectos = raiz.join("datos").join("Origami Patterns").join("proyectos");

    let mut app = app();
    let root = client::project_store::startup::resolve_startup_root(&dirs);
    app.add_plugins(ProjectsStartupPlugin::new(root, dirs));
    app.finish();
    app.cleanup();

    let hasta = |app: &mut App, ok: &dyn Fn(&App) -> bool, que: &str| {
        let limite = Instant::now() + Duration::from_secs(30);
        while !ok(app) {
            assert!(Instant::now() < limite, "no llego: {que}");
            app.update();
            std::thread::sleep(Duration::from_millis(5));
        }
    };

    hasta(&mut app, &|a| screen(a) == AppScreen::Projects, "la lista");
    // La lista llega del hilo (vacia: primer arranque).
    hasta(&mut app, &|a| a.world().resource::<ProjectsScreenRes>().is_loaded(), "la lista cargada");
    app.world_mut().resource_mut::<ProjectsScreenRes>().request(Intent::New);
    hasta(&mut app, &|a| matches!(screen(a), AppScreen::Editor(Some(_))), "el editor");

    let AppScreen::Editor(Some(id)) = screen(&app) else { unreachable!() };
    assert!(proyectos.join(id.as_dir_name()).join("project.origami").is_file());
    assert_eq!(app.world().resource::<ProjectSessionRes>().id(), Some(id));

    // «‹ Proyectos»: guarda, libera y vuelve a la lista.
    app.world_mut().resource_mut::<ProjectSessionRes>().apply(HeaderAction::Back);
    hasta(&mut app, &|a| screen(a) == AppScreen::Projects, "volver a la lista");
    assert!(!app.world().resource::<ProjectSessionRes>().is_active());

    let _ = std::fs::remove_dir_all(&raiz);
}

/// T14.4: ya no queda ninguna escritura relativa al directorio de trabajo. El
/// editor antiguo (sin proyecto) escribia `origami-autosave.origami` junto al cwd
/// cada 20 s; ahora el autoguardado va SIEMPRE al proyecto de la sesion, y sin
/// sesion no se escribe nada. Un documento con trazos, 3 periodos de autoguardado
/// y el cwd sigue limpio.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn sin_proyecto_el_editor_no_escribe_nada_junto_al_directorio_de_trabajo() {
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    let legado = std::path::Path::new("origami-autosave.origami");
    let _ = std::fs::remove_file(legado);

    let mut app = app();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs(21)));
    // El reloj virtual recorta cada paso a 250 ms: sin esto 21 s serian 0,25 s.
    app.world_mut().resource_mut::<Time<Virtual>>().set_max_delta(Duration::from_secs(60));
    app.finish();
    app.cleanup();
    {
        let mut doc = app.world_mut().resource_mut::<client::editor_ui::EditorDocumentRes>();
        doc.0
            .add_crease((0.1, 0.1), (0.9, 0.9), engine::planar::SegmentAssignment::Mountain)
            .unwrap()
            .unwrap();
    }
    for _ in 0..4 {
        app.update();
    }
    let escrito = legado.exists();
    let _ = std::fs::remove_file(legado);
    assert!(!escrito, "el editor volvio a escribir el autoguardado global junto al cwd");
}

/// H2 (L19c): con un campo de texto de egui con el foco, los atajos del editor NO
/// actúan (escribir «Sin título» no cambia de herramienta ni borra la selección).
/// Sin foco, siguen funcionando. Va por el `ClientPlugin` REAL: lo que se prueba es
/// el cableado, no una función suelta.
mod teclado_y_campos_de_texto {
    use super::*;
    use bevy::input::keyboard::{Key, KeyboardInput};
    use bevy::input::ButtonState;
    use bevy_egui::{egui, EguiContext};
    use client::editor_ui::{EditorTool, EditorToolRes};

    fn pulsar(app: &mut App, tecla: KeyCode) {
        app.world_mut().write_message(KeyboardInput {
            key_code: tecla,
            logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }

    /// Un campo de texto de egui con el foco, repintado cada fotograma (si no se pinta,
    /// egui le quita el foco). Va tras el cierre del pase de `bevy_egui` y antes de que
    /// este publique `EguiWantsInput`.
    fn campo_enfocado(mut contextos: Query<&mut EguiContext>, mut texto: Local<String>) {
        for mut ctx in &mut contextos {
            let _ = ctx.get_mut().run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.add(egui::TextEdit::singleline(&mut *texto).id(egui::Id::new("campo")))
                        .request_focus();
                });
            });
        }
    }

    /// Un contexto de egui con un campo de texto que TIENE el foco.
    fn con_campo_enfocado(app: &mut App) {
        app.world_mut().spawn(EguiContext::default());
        app.add_systems(
            PostUpdate,
            campo_enfocado
                .after(bevy_egui::EguiPostUpdateSet::EndPass)
                .before(bevy_egui::EguiPostUpdateSet::ProcessOutput),
        );
        // Dos fotogramas: el campo pide el foco y egui lo concede al siguiente pase.
        app.update();
        app.update();
        assert!(app
            .world()
            .resource::<bevy_egui::input::EguiWantsInput>()
            .wants_any_keyboard_input());
    }

    fn editor_listo() -> App {
        let mut app = super::app();
        app.finish();
        app.cleanup();
        app.update();
        assert!(matches!(screen(&app), AppScreen::Editor(None)));
        assert_eq!(app.world().resource::<EditorToolRes>().0, EditorTool::Draw);
        app
    }

    #[test]
    fn sin_foco_en_un_campo_la_tecla_s_cambia_a_seleccionar() {
        let mut app = editor_listo();
        pulsar(&mut app, KeyCode::KeyS);
        app.update();
        assert_eq!(app.world().resource::<EditorToolRes>().0, EditorTool::Select);
    }

    #[test]
    fn con_foco_en_un_campo_de_texto_las_teclas_no_son_atajos() {
        let mut app = editor_listo();
        con_campo_enfocado(&mut app);
        app.update(); // egui publica que quiere el teclado (al final del fotograma)
        pulsar(&mut app, KeyCode::KeyS);
        app.update();
        assert_eq!(
            app.world().resource::<EditorToolRes>().0,
            EditorTool::Draw,
            "escribir una «s» en un campo no cambia de herramienta"
        );
    }

    /// E/S/D/A/M/V/X/F/Retroceso/Supr/espacio: ninguna cambia herramienta, pluma ni
    /// documento con el foco en un campo; y SIN foco, M cambia la pluma (control).
    #[test]
    fn con_foco_en_un_campo_ninguna_tecla_del_editor_cambia_nada() {
        use client::editor_ui::{EditorDocumentRes, EditorPenRes};
        use engine::planar::SegmentAssignment;
        let teclas = [
            KeyCode::KeyE,
            KeyCode::KeyS,
            KeyCode::KeyD,
            KeyCode::KeyA,
            KeyCode::KeyM,
            KeyCode::KeyV,
            KeyCode::KeyX,
            KeyCode::KeyF,
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::Space,
        ];
        // Control: sin foco, la «V» pasa a valle.
        let mut libre = editor_listo();
        pulsar(&mut libre, KeyCode::KeyV);
        libre.update();
        assert_eq!(libre.world().resource::<EditorPenRes>().0, SegmentAssignment::Valley);

        let mut app = editor_listo();
        con_campo_enfocado(&mut app);
        let documento = app.world().resource::<EditorDocumentRes>().0.clone();
        for tecla in teclas {
            pulsar(&mut app, tecla);
            app.update();
            assert_eq!(app.world().resource::<EditorToolRes>().0, EditorTool::Draw, "{tecla:?}");
            assert_eq!(
                app.world().resource::<EditorPenRes>().0,
                SegmentAssignment::Mountain,
                "{tecla:?}"
            );
            assert!(app.world().resource::<EditorDocumentRes>().0 == documento, "{tecla:?}");
        }
    }
}

/// Integracion del diagnostico de pliegues con las pantallas: sus systems son del
/// EDITOR. En la lista de proyectos no pueden tocar el foco (ni pulsar pliegues en un
/// visor que no se ve): se probo con el foco de un pliegue que NO existe en la sesion
/// fisica, que `sanitize_crease_focus` borraria si corriera.
#[test]
fn el_diagnostico_de_pliegues_solo_corre_en_el_editor() {
    use client::fold_diagnosis::{CreaseFocus, FoldDiagnosisRes};
    use engine::diagnostics::{CreaseDiagnosis, FoldStatus};

    let mut app = app();
    app.finish();
    app.cleanup();
    app.update();
    app.world_mut().resource_mut::<AppScreenRes>().request(Transition::BackToProjects);
    app.update();
    assert_eq!(screen(&app), AppScreen::Projects);

    app.world_mut().resource_mut::<FoldDiagnosisRes>().focus = Some(CreaseFocus {
        a: (0.0, 0.0),
        b: (1.0, 1.0),
        diagnosis: CreaseDiagnosis {
            crease: 0,
            asked: 1.0,
            actual: 1.0,
            status: FoldStatus::Reached,
        },
    });
    app.update();
    app.update();
    assert!(
        app.world().resource::<FoldDiagnosisRes>().focus.is_some(),
        "el diagnostico corrio en la pantalla de proyectos"
    );
}
