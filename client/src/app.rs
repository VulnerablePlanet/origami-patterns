//! Adaptadores Bevy: systems FINOS sobre los módulos puros.
//!
//! Regla de arquitectura: aquí no vive lógica de negocio. Los systems leen
//! input/ventana, llaman a `camera_controller`/`input_map`/`fold_model` y
//! vuelcan resultados en transforms, assets y gizmos. Todo lo testeable está
//! en esos módulos; este archivo solo enchufa el ECS.

use bevy::asset::RenderAssetUsages;
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::window::{CursorIcon, PrimaryWindow, SystemCursorIcon};
use bevy_egui::{EguiPlugin, EguiPrimaryContextPass};

use crate::app_screen::ScreenSet;
use crate::camera_controller::OrbitState;
use crate::candidates::{self, CandidateSet};
use crate::collision_feedback::{self, CollisionHighlight};
use crate::drag::{self, DragFeedback};
use crate::editor_panels;
use crate::editor_ui::{self, EditorModeRes};
use crate::file_io;
use crate::fold_animation::FoldAnimation;
use crate::fold_fraction;
use crate::fold_model::{self, FoldModel, FoldSnapshot, MeshBuffers};
use crate::fold_view::FoldToolsRes;
use crate::generators_ui;
use crate::gizmo_arc::{self, HingeArc};
use crate::history::{History, DEFAULT_CAPACITY};
use crate::input_map::{self, CameraDragAction, InputPreset, PointerState};
use crate::paper_grab::{write_paper, Grab, PaperShape};
use crate::physics_pacing;
use crate::picking::{self, PickRadii, PickRay, PickScene, PickTarget};
use crate::presets;
use crate::refinement_policy::{self, Decision, Gate};
use crate::selection::SelectionState;
use crate::ui::{self, UiActionMsg};
use crate::ui_panel::UiAction;
use crate::view_transition::{self, ViewTransition};
use engine::physics::{Material, PhysicsParams, PhysicsSession};
use engine::projection::ProjectionConfig;

// GUARDARRAÍL DE COMPILACIÓN del render de gizmos. Desde Bevy 0.18 el crate está
// PARTIDO: `bevy_gizmos` es la API (el `Gizmos` SystemParam) y
// `bevy_gizmos_render` es quien DIBUJA. `DefaultPlugins` añade
// `GizmoRenderPlugin` SOLO bajo `#[cfg(feature = "bevy_gizmos_render")]`, así que
// sin esa feature `gizmos.line(...)` compila, no avisa y NO PINTA NADA — el
// editor 2D entero (rejilla, contorno, trazos) y los overlays 3D salen
// invisibles. Ocurrió de verdad (Fase 8) y ningún test lo cazó porque todos son
// headless: la única señal era mirar la pantalla. Este `use` rompe el BUILD si
// alguien quita la feature, que es donde queremos la señal.
#[allow(unused_imports)]
use bevy::gizmos_render::GizmoRenderPlugin as _GizmoRenderIsLinked;

/// Velocidad del zoom exponencial por "línea" de rueda.
const ZOOM_SPEED: f32 = 0.15;
/// Píxeles de rueda que equivalen a una línea (trackpads reportan píxeles).
const PIXELS_PER_LINE: f32 = 60.0;
/// Cuánto avanza el plegado por FÍSICA con cada línea de rueda.
const PHYSICS_FOLD_PER_LINE: f64 = 0.06;

/// Radio de las esferas de los vértices en los gizmos.
const VERTEX_GIZMO_RADIUS: f32 = 0.03;
/// Radios de captura del picking en unidades de mundo (el Miura 3×3 mide
/// ~2.3 de lado: un vértice se "pesca" a 0.06 y una crease a 0.04).
const PICK_RADII: PickRadii = PickRadii { vertex: 0.06, crease: 0.04 };
/// Fov/aspect de reserva si la proyección no es perspectiva (no ocurre hoy).
const FALLBACK_FOV: f32 = std::f32::consts::FRAC_PI_4;
const FALLBACK_ASPECT: f32 = 16.0 / 9.0;
/// Radio del anillo del gizmo de rotación relativo a la longitud de la crease.
const ARC_RADIUS_FACTOR: f32 = 0.45;
/// Radio mínimo del anillo (creases muy cortas seguirían siendo agarrables).
const ARC_MIN_RADIUS: f32 = 0.15;
/// Segmentos de la polilínea del anillo (render y hit-test).
const ARC_SEGMENTS: usize = 64;
/// Distancia rayo-anillo (unidades de mundo) que cuenta como agarre del gizmo.
const ARC_PICK_TOLERANCE: f32 = 0.06;
/// Endpoint de desarrollo del ai-service (Fase 3.2/3.5): solo se usa con
/// `debug_assertions` (debug y `--profile ci`) y sin variable.
pub const DEV_INFERENCE_ENDPOINT: &str = "http://127.0.0.1:8080/infer";
/// Endpoint mismo-origen de la web (reverse proxy) cuando el build wasm no fija
/// la variable y no es de desarrollo.
pub const WEB_INFERENCE_ENDPOINT: &str = "/infer";

/// Resuelve el endpoint de inferencia (spec `inference-availability`). PURA:
/// recibe la variable `ORIGAMI_INFERENCE_ENDPOINT` ya leída, si el build tiene
/// `debug_assertions` y si es wasm, para poder probar todas las ramas desde un
/// test. Una variable vacía o solo espacios cuenta como no definida.
///
/// 1. variable definida -> esa (recortada), en cualquier perfil;
/// 2. `dev` -> el puerto de desarrollo;
/// 3. wasm -> `/infer` mismo-origen (la web no pierde la IA);
/// 4. si no -> `None`: release nativo sin servicio, la IA no está disponible.
pub fn inference_endpoint(var: Option<&str>, dev: bool, wasm: bool) -> Option<&str> {
    match var.map(str::trim).filter(|v| !v.is_empty()) {
        Some(url) => Some(url),
        None if dev => Some(DEV_INFERENCE_ENDPOINT),
        None if wasm => Some(WEB_INFERENCE_ENDPOINT),
        None => None,
    }
}

/// Endpoint de ESTE build: la variable se lee al COMPILAR (`option_env!`, no
/// `env!`, para no romper el build de desarrollo; así la fija el deploy web:
/// `ORIGAMI_INFERENCE_ENDPOINT=/infer trunk build --release`). El cliente solo
/// necesita que responda el contrato de `ai-service/src/http.rs`.
pub fn build_inference_endpoint() -> Option<&'static str> {
    inference_endpoint(
        option_env!("ORIGAMI_INFERENCE_ENDPOINT"),
        cfg!(debug_assertions),
        cfg!(target_arch = "wasm32"),
    )
}
/// Candidatos pedidos por petición de generación en vivo (tecla `G`): pequeño
/// y sensato para no saturar la UI de ciclado ni el `MAX_COUNT` del servicio.
const INFERENCE_COUNT: usize = 12;
/// Longitud (unidades de mundo) de la barra de feedback de `achieved_ratio`.
const RATIO_BAR_LENGTH: f32 = 0.3;
/// Movimiento mínimo del cursor (px) que dispara un paso de drag proyectado.
const DRAG_MIN_CURSOR_PX: f32 = 0.5;

/// Recursos: wrappers `Resource` sobre los tipos puros (los módulos puros no
/// derivan nada de Bevy ECS para seguir siendo testeables sin `App`).
#[derive(Resource)]
pub struct FoldModelRes(pub FoldModel);

#[derive(Resource)]
pub struct OrbitRes(pub OrbitState);

#[derive(Resource)]
pub struct PresetRes(pub InputPreset);

/// Recorrido ACUMULADO del puntero, en píxeles, desde que se pulsó el botón
/// izquierdo (5.8). Es lo que distingue un CLICK de un ARRASTRE.
///
/// Acumula la longitud de cada delta, NO la distancia entre pulsar y soltar: ir
/// y volver al punto de partida deja la distancia en ~0 pero es inequívocamente
/// un arrastre, porque la cámara ya giró por el camino. Ver
/// `input_map::click_selects`.
#[derive(Resource, Default)]
pub struct LeftDragRes {
    /// Píxeles recorridos desde la última pulsación.
    pub travel: f32,
    /// `true` si esta pulsación agarró un gesto de interacción (gizmo, slider).
    ///
    /// POR QUÉ hace falta, y no basta con mirar `GestureRes`: `interaction_input`
    /// corre ANTES que `update_picking` en la cadena y LIMPIA el gesto en el
    /// frame del `just_released`. Para cuando el picking mira, el gesto ya no
    /// está, así que un toque sobre el slider (recorrido bajo el umbral) se
    /// colaría como click y seleccionaría lo que hubiera detrás. Esta marca
    /// sobrevive a esa limpieza porque solo la reinicia la PULSACIÓN siguiente.
    pub claimed_by_gesture: bool,
}

/// Lo que ha avanzado el CURSOR en este fotograma, en píxeles de la ventana.
///
/// No es `AccumulatedMouseMotion`: ese trae las cuentas crudas del ratón, sin la velocidad ni la
/// escala de Windows, y con él el papel no iba al paso del cursor.
#[derive(Resource, Default)]
pub struct CursorStepRes {
    pub delta: Vec2,
    last: Option<Vec2>,
}

/// El papel que se tiene cogido con el ratón en la vista 3D.
#[derive(Resource, Default)]
pub struct PaperGrabRes {
    grab: Option<Grab>,
    /// La pulsación empezó sobre la interfaz: es suya hasta que se suelte.
    from_ui: bool,
}

/// Handle de la malla del papel, para reescribir sus atributos al cambiar de frame.
#[derive(Resource)]
pub struct PaperMesh(pub Handle<Mesh>);

/// Lo que se está plegando por física: la sesión y EL PATRÓN al que pertenece.
///
/// Van JUNTOS a propósito. El overlay 3D dibuja las líneas de pliegue desde un
/// crease pattern, y si toma el del `FoldModel` mientras la física mueve otra
/// malla, se ve un patrón fantasma: estático, detrás, y encima de otro documento.
pub struct PhysicsView {
    pub session: PhysicsSession,
    pub cp: engine::cp::CreasePattern,
    /// Las hojas de cada pliegue de `cp` en la malla de la sesión y el levantado de sus líneas
    /// (se construye una vez, en [`PhysicsView::new`]).
    pub pattern_lines: crate::pattern_lines::PatternLines,
    /// Sombreado liso dentro de cada cara (ver [`fold_model::smooth_groups`]): la malla del papel
    /// tiene aristas que no son pliegues, y con sombreado plano se veían como pliegues fantasma.
    pub smooth: fold_model::SmoothGroups,
    /// ¿Ya se miró si la figura llega a plegarse? La medida solo existe con el
    /// recorrido TERMINADO, que tarda unos frames, así que no se puede resolver
    /// al construir la sesión — se resuelve una vez, cuando está listo.
    pub distortion_checked: bool,
    /// Lo que se decidió sobre el afinado (ver `refinement_policy`): `None` = aún sin decidir (se
    /// espera a saber si la pista gobierna, o se soltó porque gobierna). El resto es DEFINITIVO
    /// para esta sesión: se decide UNA vez, porque el motor reconstruye el estado plegado cada vez
    /// que se le pregunta.
    pub refine_decision: Option<crate::refinement_policy::Decision>,
    /// Tiempo de TRABAJO (no de pared: no cuenta la pestaña en segundo plano) que costó calcular
    /// el recorrido. Es lo que el motor escala para estimar el afinado.
    pub build_work: std::time::Duration,
    /// Tiempo de trabajo del afinado en marcha, para la red de seguridad del tope.
    pub refine_work: std::time::Duration,
    /// Última pasada del afinado en la que se miró el tope.
    pub refine_pass_seen: u32,
    /// Huella del documento con el que nació la vista (la primera vez que se vio). Si cambia, el
    /// afinado ya no sirve a nadie y se libera.
    pub fingerprint: Option<u64>,
    /// Si el afinado estaba en marcha en el frame anterior. Sirve para detectar
    /// el instante en que TERMINA y rehacer el aviso.
    pub refining_last_frame: Option<bool>,
    /// El aviso elástico medido (`None` = aún no hay o no hacía falta).
    pub elastic: Option<crate::elastic_notice::ElasticNotice>,
    /// El último texto elástico entregado a la barra de estado, para reconocerlo como propio.
    pub elastic_shown: Option<String>,
    /// Lo que ya se sabe del solver rígido de `cp`: `SolveFailed` si ya falló (lo trae el
    /// resultado del «Construir 3D»). F5 lo reutiliza y NO repite una pregunta que cuesta segundos
    /// o minutos en el hilo principal. `Unknown` (la sesión no lo sabe) = F5 pregunta, como
    /// siempre: es el caso de una sesión que no salió de un «Construir 3D».
    pub rigid_hint: engine::physics::RigidHint,
    /// La sesión nació con el recorrido del solver rígido ya puesto (ver [`PhysicsView::new`]).
    pub rigid_adopted: bool,
}

impl PhysicsView {
    /// ¿Se descartó el afinado por caro? Es lo que la vista 3D avisa.
    pub fn refinement_skipped_for_cost(&self) -> bool {
        self.refine_decision == Some(crate::refinement_policy::Decision::SkipCost)
    }

    /// Una vista nueva de `session` sobre su patrón `cp`: calcula UNA vez de qué hojas de la
    /// malla de la sesión es cada pliegue (las líneas del patrón se levantan sobre ellas).
    pub fn new(session: PhysicsSession, cp: engine::cp::CreasePattern) -> Self {
        let pattern_lines = crate::pattern_lines::PatternLines::new(&session.mesh.triangles, &cp);
        // Una sesión que nace con el recorrido ya completo adoptó el del solver rígido (la de
        // física lo va calculando a trozos): F5 puede reutilizarlo en vez de preguntar otra vez.
        let rigid_adopted = session.trajectory_is_ready();
        let folds: Vec<(usize, usize)> = session
            .hinges
            .iter()
            .filter(|h| h.kind == engine::physics::HingeKind::Fold)
            .map(|h| (h.i, h.j))
            .collect();
        let smooth = fold_model::smooth_groups(&session.mesh.triangles, &folds);
        Self {
            rigid_adopted,
            smooth,
            session,
            cp,
            pattern_lines,
            distortion_checked: false,
            refine_decision: None,
            build_work: std::time::Duration::ZERO,
            refine_work: std::time::Duration::ZERO,
            refine_pass_seen: 0,
            fingerprint: None,
            refining_last_frame: None,
            elastic: None,
            elastic_shown: None,
            rigid_hint: engine::physics::RigidHint::Unknown,
        }
    }

    /// Anota lo que se sabe del solver rígido de este patrón (ver [`PhysicsView::rigid_hint`]).
    ///
    /// Una sesión que se está construyendo por FÍSICA nació después de preguntar al solver rígido
    /// y recibir un «no» (si no, habría adoptado su trayectoria), aunque quien la monta no lo
    /// supiera: se anota como `SolveFailed` para que F5 no repita esa pregunta en el hilo
    /// principal. Con los objetivos del patrón distintos de los del editor, `folded_from_pattern_with`
    /// ignora la pista, así que anotarla nunca da una respuesta equivocada.
    pub fn with_rigid_hint(mut self, hint: engine::physics::RigidHint) -> Self {
        self.rigid_hint = if hint == engine::physics::RigidHint::Unknown
            && self.session.is_building_trajectory()
        {
            engine::physics::RigidHint::SolveFailed
        } else {
            hint
        };
        self
    }
}

/// Sesión de simulación física activa (Fase 8.7). `None` = modo física apagado
/// (la malla la gobierna el modelo rígido vía `sync_paper_mesh`); `Some` = la
/// simulación elástica avanza cada frame y gobierna la malla y el overlay.
#[derive(Resource, Default)]
pub struct PhysicsSessionRes(pub Option<PhysicsView>);

/// Marcador de la ENTIDAD de la malla del papel plegable: el modo editor
/// (4.1) la oculta mientras dibuja (la escena del editor es el papel del
/// sketch, no el CP del documento) y la restaura al salir.
#[derive(Component)]
pub struct PaperSurface;

/// Superficie BLANCA del papel en el editor 2D (Fase 8, prueba web). El editor
/// dibujaba solo el CONTORNO con gizmos —que pintan líneas, no rellenan—, así
/// que el papel no se leía como una hoja. Esta malla es esa hoja: se genera del
/// `paper_outline()` del documento (cuadrado, rectángulo o polígono importado),
/// vive un pelo por DEBAJO del plano de los gizmos para que rejilla y pliegues
/// queden encima, y solo es visible en modo editor.
#[derive(Component)]
pub struct EditorPaperSurface;

/// Handle de la malla del papel del editor + huella del contorno con el que se
/// generó (para regenerarla solo cuando el papel cambia de forma o tamaño).
#[derive(Resource)]
pub struct EditorPaperMesh {
    pub mesh: Handle<Mesh>,
    pub outline: Vec<(f64, f64)>,
}

/// Selección/hover actual (estado puro en `selection`, wrapper para el ECS).
#[derive(Resource, Default)]
pub struct SelectionRes(pub SelectionState);

/// Gesto de interacción en curso (arrastre con LMB). Mientras hay un gesto
/// activo, los clicks NO cambian la selección y los arrastres NO orbitan.
#[derive(Debug, Clone, Copy, Default)]
pub enum ActiveGesture {
    #[default]
    None,
    /// Arrastre sobre el anillo del gizmo de rotación (2.3): acumula el ángulo
    /// diédrico OBJETIVO de la crease y lo materializa vía lookup inverso en
    /// la trayectoria 1-GDL. `last_hit` es el último impacto sobre el plano
    /// del anillo (el δángulo se mide entre impactos sucesivos).
    Arc { crease: usize, target_angle: f64, last_hit: Vec3 },
    /// Arrastre del slider de % de plegado (2.4).
    Slider,
    /// Drag proyectado de un vértice seleccionado (2.4): cada movimiento del
    /// cursor pasa por `project_to_valid_configuration`. `collided` recuerda
    /// si ya se advirtió el frenado por colisión en este gesto.
    VertexDrag { vertex: usize, last_cursor: Vec2, collided: bool },
}

#[derive(Resource, Default)]
pub struct GestureRes(pub ActiveGesture);

/// Último feedback del drag proyectado (achieved_ratio, colisión), para el
/// overlay de la barra de ratio.
#[derive(Resource, Default)]
pub struct DragFeedbackRes(pub Option<DragFeedback>);

/// Resaltado de las caras en colisión inminente (2.5): estado puro en
/// `collision_feedback`, alimentado con los `collision_warning` del gesto.
#[derive(Resource, Default)]
pub struct CollisionHighlightRes(pub CollisionHighlight);

/// Transición de vista 3D↔2D (2.6): máquina de estados pura en
/// `view_transition`. Tab conmuta; el blend mezcla SOLO posiciones de render
/// (el estado de verdad — FoldState, posición fraccional, selección,
/// historial — no participa). La interacción 3D (gestos, picking, cámara,
/// flechas) solo está activa ASENTADO en 3D; la vista 2D es de solo lectura.
/// Transición de vista. ARRANCA asentada en 2D: la aplicación abre en el
/// EDITOR (ver `EditorModeRes`), así que la cámara debe estar ya cenital en el
/// primer fotograma — no llegando desde un 3D que nadie pidió.
#[derive(Resource)]
pub struct ViewTransitionRes(pub ViewTransition);

impl Default for ViewTransitionRes {
    fn default() -> Self {
        ViewTransitionRes(ViewTransition::settled_2d(view_transition::DEFAULT_DURATION))
    }
}

/// Cámara 3D guardada al salir hacia la vista 2D, para restaurarla EXACTA
/// (bit a bit) al volver. `None` mientras se está asentado en 3D.
#[derive(Resource, Default)]
pub struct SavedOrbitRes(pub Option<OrbitState>);

/// Historial de undo/redo (2.7) sobre snapshots de `FoldState` + posición
/// fraccional + procedencia (NUNCA transforms de Bevy). Granularidad de
/// GESTO: una entrada por gesto completado — drag de vértice, arrastre del
/// gizmo, arrastre del slider o pulsación de flecha —, límite de
/// [`DEFAULT_CAPACITY`] entradas.
#[derive(Resource)]
pub struct HistoryRes(pub History<FoldSnapshot>);

/// Candidatos del ai-service (2.8): conjunto puro en `candidates`, validado
/// UNA vez en `setup` (nunca por frame). Solo contiene CPs que pasaron la
/// validación local del engine; PageUp/PageDown ciclan el activo.
#[derive(Resource)]
pub struct CandidatesRes(pub CandidateSet);

/// Animación de plegado (3.3): máquina de estados pura en `fold_animation`.
/// Las teclas `1`/`2` cargan un preset domo/puente (documento nuevo, camino
/// de 2.8); Space alterna play/pausa. Cada frame se conduce la fracción de
/// `FoldModel` con la posición de la animación (nunca al revés).
#[derive(Resource, Default)]
pub struct FoldAnimationRes(pub FoldAnimation);

/// Estado de la petición de inferencia EN VIVO al ai-service (Fase 3.5). Puro
/// (sin nada de Bevy dentro): `request_inference` lo pone en `Loading` justo
/// antes de disparar `ehttp::fetch` y `consume_inference_response` lo resuelve
/// a `Loaded`/`Error` cuando el canal entrega un resultado. `input_map::
/// generate_requested` usa `Loading` para no encolar una segunda petición
/// mientras la primera sigue en vuelo.
#[derive(Debug, Clone, Default)]
pub enum InferenceState {
    #[default]
    Idle,
    Loading,
    Loaded,
    Error(String),
}

#[derive(Resource, Default)]
pub struct InferenceStateRes(pub InferenceState);

/// Semilla de la PRÓXIMA petición de inferencia: incrementa en cada disparo
/// para que peticiones sucesivas muestreen decodificaciones distintas del
/// prior del VAE (Fase 3.5).
#[derive(Resource, Default)]
pub struct InferenceSeedRes(pub u64);

/// Canal de entrega del cuerpo de la respuesta de `/infer` desde el callback
/// de `ehttp` hacia la ECS (Fase 3.5).
///
/// `ehttp::fetch` no bloquea: en nativo el callback corre en OTRO hilo (pool
/// interno de `ureq`), en wasm corre en la cola de microtareas del navegador
/// tras el `fetch` de JS — en ningún caso es el hilo/frame de Bevy. Escribir
/// un `ResMut` directamente desde ahí sería una condición de carrera (o, en
/// wasm, directamente imposible: no hay forma de "empujar" al scheduler de
/// Bevy desde fuera de un frame). El canal MPSC es la única frontera segura:
/// el callback SOLO envía por el `Sender` (clonado, `Send + Sync` de
/// fábrica), y `consume_inference_response` es el ÚNICO system que drena el
/// `Receiver` con `try_recv` (no bloqueante). El `Mutex` alrededor del
/// `Receiver` NO es para excluir hilos concurrentes entre sí (solo un system
/// lo toca) sino porque `Resource: Send + Sync + 'static` lo exige y
/// `mpsc::Receiver` es `Send` pero NO `Sync` — el `Mutex` cierra ese hueco
/// sin cambiar la semántica de un único consumidor.
#[derive(Resource)]
pub struct InferenceChannelRes {
    sender: std::sync::mpsc::Sender<Result<String, String>>,
    receiver: std::sync::Mutex<std::sync::mpsc::Receiver<Result<String, String>>>,
}

impl Default for InferenceChannelRes {
    fn default() -> Self {
        let (sender, receiver) = std::sync::mpsc::channel();
        Self { sender, receiver: std::sync::Mutex::new(receiver) }
    }
}

pub struct ClientPlugin;

impl Plugin for ClientPlugin {
    fn build(&self, app: &mut App) {
        // `chain()`: orden determinista input → gestos → cámara → picking →
        // malla → overlay, para que el hover y los gestos se calculen y se
        // dibujen en el mismo frame.
        // egui (Fase 6.0): el plugin monta el contexto y su schedule
        // `EguiPrimaryContextPass`, donde corre TODO el pintado de UI
        // (`ui::workspace_ui`). Los systems de `Update` solo consumen los
        // mensajes/recursos que ese pass publica.
        app.add_systems(
            Update,
            (
                // Primero sanea: los demás nunca ven un foco de otro patrón.
                crate::fold_diagnosis::sanitize_crease_focus,
                crate::fold_diagnosis::physics_crease_pick,
                crate::fold_diagnosis::editor_center_on_focus,
                crate::fold_diagnosis::draw_crease_focus_2d,
            )
                .chain()
                // Son del editor (incluido su visor 3D): en la lista de proyectos
                // no hay foco que sanear ni pliegue que pulsar.
                .in_set(ScreenSet::Editor),
        );
        // Las líneas del patrón en 3D: su propio grupo de gizmos, con el trazo fino
        // (`pattern_lines::PATTERN_LINE_WIDTH`) sin tocar el de los demás gizmos.
        bevy::gizmos::AppGizmoBuilder::insert_gizmo_config(
            app,
            crate::pattern_lines::PatternGizmos,
            crate::pattern_lines::pattern_gizmo_config(),
        );
        app.add_plugins(EguiPlugin::default())
            // Pantallas (proyectos / editor): el recurso, los conjuntos `ScreenSet` y la
            // recogida de respuestas del almacén. Ver `app_screen`.
            .add_plugins(crate::app_screen::AppScreenPlugin)
            // La sesión del proyecto abierto: autoguardado por proyecto, volver, cierre.
            .add_plugins(crate::project_session::ProjectSessionPlugin)
            // Preferencias, tema y ventana de ajustes, en las dos pantallas.
            .add_plugins(crate::settings::SettingsPlugin)
            .add_plugins(crate::report::window::ReportPlugin)
            // La pantalla de proyectos: lista, nuevo, abrir, reanudar.
            .add_plugins(crate::projects_ui::ProjectsPlugin)
            .init_resource::<SelectionRes>()
            .init_resource::<GestureRes>()
            .init_resource::<DragFeedbackRes>()
            .init_resource::<CollisionHighlightRes>()
            .init_resource::<ViewTransitionRes>()
            .init_resource::<SavedOrbitRes>()
            .init_resource::<FoldAnimationRes>()
            .init_resource::<InferenceStateRes>()
            .init_resource::<InferenceSeedRes>()
            .init_resource::<InferenceChannelRes>()
            .init_resource::<file_io::FilePickRes>()
            .init_resource::<crate::import_alert::ImportAlertRes>()
            .init_resource::<crate::reconstruct_ui::ReconstructRes>()
            .init_resource::<ui::HelpOverlayRes>()
            .init_resource::<ui::UiHoverRes>()
            .init_resource::<ui::ModalOpenRes>()
            .init_resource::<editor_panels::EditorMenusRes>()
            .init_resource::<FoldToolsRes>()
            .init_resource::<crate::two_sides::TwoSidesRes>()
            .init_resource::<ui::UiFreeAreaRes>()
            .init_resource::<LeftDragRes>()
            .init_resource::<CursorStepRes>()
            .init_resource::<PaperGrabRes>()
            .init_resource::<EditorModeRes>()
            .init_resource::<editor_ui::EditorDocumentRes>()
            .init_resource::<editor_ui::EditorToolRes>()
            .init_resource::<editor_ui::EditorAxiomToolRes>()
            .init_resource::<crate::round_ui::RoundToolsRes>()
            .init_resource::<crate::curve_ui::CurveToolRes>()
            .init_resource::<crate::shape_ui::ShapeToolRes>()
            .init_resource::<crate::tree_view::EditorTreeRes>()
            .init_resource::<crate::tree_design::TreeDesignRes>()
            .init_resource::<editor_ui::EditorStageRes>()
            .init_resource::<editor_ui::EditorConstraintStateRes>()
            .init_resource::<editor_ui::EditorGridViewRes>()
            .init_resource::<crate::final_figure_ui::MarksVisibleRes>()
            .init_resource::<generators_ui::EditorGeneratorRes>()
            .init_resource::<editor_ui::EditorSelectionRes>()
            .init_resource::<editor_ui::EditorClipboardRes>()
            .init_resource::<editor_ui::EditorSelectGestureRes>()
            .init_resource::<editor_ui::EditorContextMenuRes>()
            .init_resource::<editor_ui::EditorRejectionRes>()
            .init_resource::<editor_ui::EditorFocusRes>()
            .init_resource::<editor_ui::EditorViewRes>()
            .init_resource::<editor_ui::EditorGuideGestureRes>()
            .init_resource::<editor_ui::EditorPanGestureRes>()
            .init_resource::<editor_ui::EditorCursorRes>()
            .init_resource::<ui::CommandPaletteRes>()
            .init_resource::<file_io::FileActionRes>()
            .init_resource::<file_io::PasteImportRes>()
            .init_resource::<file_io::NewProjectConfirmRes>()
            .init_resource::<file_io::AutosaveRes>()
            .init_resource::<file_io::FileStatusRes>()
            .init_resource::<editor_ui::EditorHistoryRes>()
            .init_resource::<editor_ui::EditorGestureRes>()
            .init_resource::<editor_ui::EditorPenRes>()
            .init_resource::<editor_ui::EditorFeedbackRes>()
            .init_resource::<crate::fold_diagnosis::FoldDiagnosisRes>()
            .init_resource::<crate::build_task::EditorBuildTaskRes>()
            .init_resource::<crate::build_task::Built3dRes>()
            .init_resource::<editor_ui::EditorLiveValidationRes>()
            .init_resource::<PhysicsSessionRes>()
            .init_resource::<crate::final_figure::FinalFigureRes>()
            .init_resource::<crate::mv_assign_ui::MvAssignRes>()
            // Dónde se guarda la pista calculada: sin caché de disco salvo que el arranque
            // (`main`) la ponga; es de la APP, no de la sesión.
            .init_resource::<crate::final_figure::TrackDiskRes>()
            // La apariencia del 3D es de la APP, no de la sesión: ver `appearance`.
            // y arranca con «Sombrear por capas» elegido (`RenderAppearance::at_startup`).
            .insert_resource(crate::appearance::RenderAppearance::at_startup())
            .init_resource::<crate::appearance_render::AppearanceStatus>()
            .init_resource::<crate::track_systems::TrackCache>()
            .init_resource::<crate::layers_job::LayersJob>()
            .add_message::<UiActionMsg>()
            .add_systems(
                Startup,
                (
                    setup,
                    crate::track_systems::setup_track_view,
                    crate::appearance_render::setup_appearance_surfaces,
                ),
            )
            // La FASE manda; el booleano 2D/3D se DERIVA de ella. Va en
            // `PreUpdate` para que todos los gates del frame lean un valor ya
            // coherente, en vez de depender del orden dentro de `Update`.
            .add_systems(
                PreUpdate,
                editor_ui::sync_editor_mode_from_stage.in_set(ScreenSet::Editor),
            )
            // El teclado es de egui mientras un campo de texto lo quiere (H2). Después
            // de que Bevy lea las teclas y antes de cualquier sistema del editor.
            .add_systems(
                PreUpdate,
                crate::input_gate::gate_keyboard_for_egui
                    .after(bevy::input::InputSystems)
                    .in_set(ScreenSet::Editor),
            )
            .add_systems(
                EguiPrimaryContextPass,
                // El hover se publica al FINAL: egui solo conoce sus áreas
                // una vez declaradas por TODOS los systems de paneles/ventanas.
                (
                    ui::workspace_ui,
                    editor_panels::editor_panels,
                    crate::tree_view::tree_view_ui,
                    file_io::file_windows,
                    file_io::poll_picked_file,
                    // El diálogo de alerta va ANTES de publicar el hover: su fondo
                    // modal cubre la ventana y el lienzo no debe recibir el clic.
                    crate::import_alert::import_alert_ui,
                    crate::reconstruct_ui::reconstruct_window,
                    // Barra y ventanitas de la vista 3D: antes del hover, que va al final.
                    crate::fold_view::fold_view_ui,
                    ui::publish_hover,
                )
                    .chain()
                    // Las ventanas y paneles del editor solo existen en su pantalla.
                    .in_set(ScreenSet::Editor),
            )
            .add_systems(
                Update,
                // Grupos anidados (un tuple de systems admite 20 elementos
                // como máximo) con `chain()` en cada nivel: el orden TOTAL
                // sigue siendo determinista, exactamente el textual.
                (
                    (
                        // Los mensajes de botón llegan del pass de egui
                        // (`ui::workspace_ui`, ver su doc): los systems de
                        // este grupo los consumen tal cual — a lo sumo con un
                        // frame de diferencia, imperceptible para un click.
                        switch_preset,
                        // El recorrido del puntero (5.8) se acumula ANTES de
                        // los systems que lo consultan (`interaction_input`
                        // marca la pulsacion que agarra un gesto,
                        // `update_picking` decide si fue click). Si corriera
                        // despues, el reinicio de la pulsacion borraria la
                        // marca del gesto del mismo frame.
                        (track_cursor, accumulate_left_drag).chain(),
                        // El editor conmuta ANTES de `view_toggle` para que la
                        // transición de vista que fuerza arranque este frame.
                        editor_ui::editor_toggle,
                        editor_ui::editor_tool_switch,
                        // Antes de deshacer: con una curva a medias, Ctrl+Z es suyo.
                        (crate::curve_ui::curve_keys, crate::shape_ui::shape_keys)
                            .chain()
                            .run_if(crate::read_only::editor_writable),
                        ui::command_palette_toggle,
                        view_toggle,
                        // Sobreescribe la órbita de `view_toggle` mientras el
                        // editor está activo (encuadra el papel, no el CP).
                        editor_ui::editor_camera,
                        step_frame,
                        undo_redo,
                        editor_ui::editor_undo_redo.run_if(crate::read_only::editor_writable),
                        cycle_candidates.run_if(ai_enabled),
                        select_predefined_shape.run_if(ai_enabled),
                    )
                        .chain(),
                    (
                        request_inference.run_if(ai_enabled),
                        consume_inference_response.run_if(ai_enabled),
                        fold_animation_input,
                        // La rueda pliega (4.3) ANTES de `animate_fold`: si
                        // pausa la animación, el manual manda este mismo frame.
                        fold_scroll,
                        animate_fold,
                        interaction_input.run_if(crate::build_task::has_paper),
                        // La vista y las GUÍAS van antes que las herramientas:
                        // el gesto de guía reclama el LMB (6.4).
                        // Solo en la pestaña del patrón: en la del árbol el ratón
                        // y el teclado son de `tree_view`.
                        (
                            editor_ui::editor_view_input,
                            (
                                editor_ui::editor_guide_input,
                                editor_ui::editor_draw_input,
                                crate::curve_ui::curve_pointer,
                                crate::shape_ui::shape_pointer,
                                editor_ui::editor_select_input,
                                editor_ui::editor_axiom_input,
                            )
                                .chain()
                                .run_if(crate::read_only::editor_writable),
                        )
                            .chain()
                            .run_if(crate::tree_view::in_pattern_stage),
                        // FASE ÁRBOL agrupada: el tuple llegaba a 21 sistemas y
                        // Bevy admite 20. Agrupar por SIGNIFICADO —lo que es del
                        // árbol, junto— en vez de partir por donde cayó el corte.
                        (
                            editor_ui::editor_stage_input,
                            (
                                crate::tree_design::start_tree_design,
                                crate::tree_design::finish_tree_design,
                            )
                                .chain()
                                .run_if(crate::read_only::editor_writable),
                        )
                            .chain(),
                        // Lanzar y recoger la construcción 3D, en ese orden.
                        (
                            editor_ui::editor_cancel_build,
                            editor_ui::editor_build.run_if(crate::tree_view::in_pattern_stage),
                            editor_ui::editor_build_finish,
                        )
                            .chain(),
                        editor_ui::editor_fold_physics.run_if(crate::tree_view::in_pattern_stage),
                        editor_ui::edit_current_pattern.run_if(crate::read_only::editor_writable),
                        // Arranca/detiene la simulación física del modelo 3D (8.7).
                        physics_mode_toggle.run_if(crate::build_task::has_paper),
                        camera_input,
                        sync_camera_transform,
                        update_picking.run_if(crate::build_task::has_paper),
                    )
                        .chain(),
                    (
                        sync_paper_mesh,
                        // Si hay sesión física activa, avanza y gobierna la malla
                        // (después de sync_paper_mesh, que en modo física no toca
                        // nada porque el modelo rígido no cambia).
                        sync_physics_mesh,
                        // Pista de plegado: recoge el cálculo, lo (re)lanza si el patrón cambió, la barra
                        // la adopta y se vuelca en la malla del papel; marca el problema en el 2D. ANTES
                        // de `editor_visibility`, que esconde el papel cuando se enseña la figura de capas.
                        (
                            crate::final_figure::poll_final_figure,
                            crate::final_figure::drive_final_figure,
                            crate::track_systems::adopt_track_bar,
                            crate::track_systems::build_track_cache,
                            // Las capas son trabajo opcional bajo demanda: se lanzan DESPUÉS de que
                            // la barra ya pinte y se calculan en segundo plano.
                            crate::layers_job::compute_track_layers,
                            crate::track_systems::sync_track_view,
                            // Los pliegues sobre el papel de la pista (el overlay de siempre calla).
                            crate::track_systems::draw_track_creases,
                            // Los modos de apariencia leen la malla que ya escribieron el plegado de
                            // siempre, la física o la pista, por eso van DESPUÉS.
                            crate::appearance_render::sync_paper_appearance,
                            crate::appearance_render::sync_figure_appearance,
                            crate::appearance_render::apply_tonemapping,
                            crate::appearance_render::apply_paper_opacity,
                            crate::appearance_render::apply_paper_texture,
                            crate::final_figure_ui::draw_figure_failure_2d,
                            crate::mv_assign_ui::draw_mv_assign_marks_2d,
                            crate::mv_assign_ui::draw_mv_proposals_2d,
                            crate::mv_assign_ui::draw_roles_2d,
                            crate::final_figure_ui::figure_focus_on_enter,
                        )
                            .chain(),
                        editor_ui::editor_visibility,
                        editor_ui::editor_paper_surface,
                        draw_overlay.run_if(crate::build_task::has_paper),
                        // La validación en vivo (4.2) se recalcula DESPUÉS de
                        // toda mutación del sketch del frame (dibujo, borrado,
                        // undo/redo — grupos anteriores) y ANTES de pintarla.
                        editor_ui::editor_live_validation,
                        editor_ui::editor_selection_prune,
                        // I/O de archivos y autoguardado (6.5): consumen la
                        // acción de menú pendiente y persisten en background.
                        file_io::handle_file_actions,
                        file_io::export_dialog,
                        // Ejecuta la generación pendiente (6.8) y adopta el
                        // documento resultante (mismo camino que abrir).
                        generators_ui::handle_generator.run_if(crate::read_only::editor_writable),
                        // «Calcular montes y valles»: avanza a trozos y aplica (deshacible).
                        crate::mv_assign_ui::drive_mv_assign
                            .run_if(crate::read_only::editor_writable),
                        (
                            editor_ui::draw_editor,
                            crate::curve_ui::draw_curve_tool,
                            crate::shape_ui::draw_shape_tool,
                        )
                            .chain()
                            .run_if(crate::tree_view::in_pattern_stage),
                        ui::toggle_help,
                        // El cursor refleja el estado YA resuelto de este frame.
                        drag_cursor,
                        // Red de seguridad del solo lectura (R-8): lo último, tras todo mutador.
                        crate::read_only::enforce_read_only,
                    )
                        .chain(),
                )
                    .chain()
                    // TODO el editor (R-6): en la lista de proyectos ningún atajo
                    // suyo actúa sobre un documento que no se ve.
                    .in_set(ScreenSet::Editor),
            );

        // «Exportar» desde la lista entrega el `.origami` en las dos plataformas
        // («Guardar como…» en escritorio, descarga en el navegador).
        app.add_systems(Update, file_io::projects_export_dialog.in_set(ScreenSet::Projects));
        // El «documento cargado» de la barra de estado caduca solo.
        app.add_systems(Update, file_io::expire_loaded_status);
        #[cfg(not(target_arch = "wasm32"))]
        app.init_resource::<crate::tree_picture::PictureLoader>().add_systems(
            EguiPrimaryContextPass,
            crate::tree_picture::picture_tasks
                .after(crate::tree_view::tree_view_ui)
                .in_set(ScreenSet::Editor),
        );
        app.add_systems(
            Update,
            crate::fold_view::fold_tools_input.before(camera_input).in_set(ScreenSet::Editor),
        );
        // El diálogo de alerta de un import fallido, en las DOS pantallas: lo que la
        // lista (o un arrastre) no pudo importar pasa a él, y «Abrir igualmente como
        // .cp» lo adopta el editor.
        // «Reconstruir» una imagen: el cálculo corre en cualquier pantalla y lo recoge la que
        // esté a la vista.
        app.add_systems(Update, crate::reconstruct_ui::drive_reconstruct)
            .add_systems(Update, file_io::open_reconstruction.in_set(ScreenSet::Editor))
            .add_systems(Update, file_io::save_reconstruction)
            .add_systems(
                bevy_egui::EguiPrimaryContextPass,
                crate::reconstruct_ui::reconstruct_window
                    .in_set(ScreenSet::Projects)
                    .after(crate::projects_ui::projects_ui),
            );
        app.add_systems(Update, crate::import_alert::deliver_import_alerts)
            .add_systems(Update, file_io::apply_forced_cp.in_set(ScreenSet::Editor))
            .add_systems(
                bevy_egui::EguiPrimaryContextPass,
                crate::import_alert::import_alert_ui
                    .in_set(ScreenSet::Projects)
                    .after(crate::projects_ui::projects_ui),
            );
        // «Importar…» desde la lista: en escritorio un selector bloqueante (`rfd`); en la
        // web el selector del navegador, que `WebStartupPlugin` cablea con su canal.
        #[cfg(not(target_arch = "wasm32"))]
        app.add_systems(Update, file_io::projects_import_dialog.in_set(ScreenSet::Projects));
        // Soltar archivos sobre la ventana importa, en la lista y en el editor (PM-IMP-1).
        // Solo escritorio: el arrastre llega por winit, que en el navegador no lo da
        // (allí se importa con el selector).
        #[cfg(not(target_arch = "wasm32"))]
        app.add_plugins(crate::file_drop::FileDropPlugin);
        // Red de seguridad de la web SIN almacén (el navegador no ofrece OPFS y el
        // gestor trabaja en memoria): el autoguardado antiguo de `localStorage` y su
        // recuperación al arrancar son lo único que protege el trabajo. Con OPFS el
        // autoguardado es el del proyecto (`project_session`) y esto no corre.
        // Con OPFS, `web_startup::web_migrate_legacy` migra ese `localStorage` a «Recuperado» (PS-WEB-3).
        #[cfg(target_arch = "wasm32")]
        app.init_resource::<file_io::RecoveryRes>()
            .add_systems(
                Update,
                file_io::check_recovery_in_memory_mode.run_if(crate::web_storage::memory_mode),
            )
            .add_systems(
                Update,
                file_io::autosave_tick
                    .in_set(ScreenSet::Editor)
                    .run_if(crate::web_storage::memory_mode),
            );
    }
}

/// ¿Corren los sistemas de la IA (generar, ciclar candidatos, formas
/// predefinidas)? Ver [`crate::ui_panel::AI_ENABLED`].
pub fn ai_enabled() -> bool {
    crate::ui_panel::AI_ENABLED
}

/// Candidatos del arranque: el de fábrica (Miura 3×3) y, solo con la IA
/// habilitada, los 24 del VAE. Con la IA oculta no se validan: nadie los vería.
fn startup_candidates() -> CandidateSet {
    let vae = if ai_enabled() { candidates::CANDIDATES_JSONL } else { "" };
    CandidateSet::with_builtin(fold_model::MIURA_3X3_JSON, vae)
}

/// Carga y valida los candidatos (2.8), resuelve la trayectoria del activo y
/// monta escena + cámara + luces. La validación local OBLIGATORIA de cada
/// candidato ocurre aquí, UNA sola vez — nunca en el bucle de frames.
fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Miura 3×3 como candidato 0 "de fábrica" + los 24 del VAE. TODOS pasan
    // por `validate_crease_pattern`; lo descartado solo se loguea.
    let candidates = startup_candidates();
    info!(
        "candidatos: {} validados, {} descartados ({} malformados, {} inválidos)",
        candidates.len(),
        candidates.discarded_total(),
        candidates.discarded_malformed(),
        candidates.discarded_invalid(),
    );
    let cp = candidates
        .active_cp()
        .expect("al menos el candidato de fábrica (Miura 3×3) debe validar")
        .clone();
    let model = FoldModel::from_cp(cp).expect("un candidato validado debe resolver trayectoria");

    let positions = model.current_positions();
    let buffers = fold_model::build_mesh_buffers(&model.triangles, &positions);
    let mesh_handle = meshes.add(mesh_from_buffers(&buffers));

    // Papel: material doble cara (un CP plegado se ve por ambos lados).
    commands.spawn((
        PaperSurface,
        Mesh3d(mesh_handle.clone()),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.93, 0.91, 0.86),
            perceptual_roughness: 0.9,
            cull_mode: None,
            double_sided: true,
            ..default()
        })),
    ));

    // Superficie del papel en el editor 2D: OSCURA a propósito (no blanca). El
    // blanco deslumbraba sobre el tema oscuro y competía con las líneas de
    // pliegue; un tono apenas distinto del lienzo delimita la hoja sin robar
    // atención. `unlit`: es una hoja de dibujo, no una superficie iluminada.
    let editor_paper =
        meshes.add(Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()));
    commands.spawn((
        EditorPaperSurface,
        Mesh3d(editor_paper.clone()),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.11, 0.11, 0.13),
            unlit: true,
            cull_mode: None,
            double_sided: true,
            ..default()
        })),
        Visibility::Hidden,
    ));
    commands.insert_resource(EditorPaperMesh { mesh: editor_paper, outline: Vec::new() });

    // UNA luz direccional (clave) más luz AMBIENTE de relleno.
    //
    // Antes eran DOS direccionales. Funcionaba en el equipo de desarrollo y no
    // en el del usuario: con WebGL2 sobre una Intel HD 4600, Bevy avisa «The
    // amount of directional lights of 2 is exceeding the supported limit of 1»
    // y DESCARTA la segunda en silencio — la cara opuesta al sol se quedaba
    // plana y oscura, y el plegado se leía peor justo donde más falta hace.
    //
    // El relleno por ambiente no tiene ese límite: el mínimo de hardware que
    // soporta el proyecto lo pinta igual que una máquina de sobremesa.
    commands.spawn((
        DirectionalLight { illuminance: 9_000.0, shadows_enabled: false, ..default() },
        Transform::from_xyz(4.0, 8.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    // (la luz ambiente va como COMPONENTE de la cámara en Bevy 0.18)

    // Cámara orbital: el estado de verdad es OrbitState; el Transform se
    // sincroniza cada frame en `sync_camera_transform`.
    let mut orbit = OrbitState::looking(0.6, -0.5);
    orbit.frame_points(&positions, FALLBACK_FOV, FALLBACK_ASPECT, 0.5);
    commands.spawn((
        Camera3d::default(),
        Transform::default(),
        AmbientLight { color: Color::WHITE, brightness: 900.0, affects_lightmapped_meshes: false },
    ));

    commands.insert_resource(OrbitRes(orbit));
    // Historial sembrado con el estado inicial (siempre hay un "actual").
    commands.insert_resource(HistoryRes(History::new(model.snapshot(), DEFAULT_CAPACITY)));
    commands.insert_resource(FoldModelRes(model));
    commands.insert_resource(CandidatesRes(candidates));
    commands.insert_resource(PaperMesh(mesh_handle));
    commands.insert_resource(PresetRes(InputPreset::default()));
}

/// Construye el `Mesh` de Bevy desde los buffers puros.
fn mesh_from_buffers(buffers: &MeshBuffers) -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, buffers.positions.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, buffers.normals.clone())
        .with_inserted_indices(Indices::U32(buffers.indices.clone()))
}

/// Tab conmuta la vista 3D plegada ↔ 2D del patrón (2.6) con transición
/// interpolada. Este system es el ÚNICO que avanza la máquina de estados y
/// el único que mueve la cámara durante la transición: al salir de 3D guarda
/// la cámara orbital y anima hacia la vista cenital que encuadra el patrón;
/// al asentarse de vuelta en 3D la restaura EXACTA. El modelo, la selección y
/// el historial no se tocan (la mezcla ocurre solo en posiciones de render).
#[allow(clippy::too_many_arguments)]
fn view_toggle(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    camera: Single<&Projection, With<Camera3d>>,
    model: Res<FoldModelRes>,
    editor_mode: Res<EditorModeRes>,
    mut transition: ResMut<ViewTransitionRes>,
    mut orbit: ResMut<OrbitRes>,
    mut saved: ResMut<SavedOrbitRes>,
    mut gesture: ResMut<GestureRes>,
    mut highlight: ResMut<CollisionHighlightRes>,
    mut history: ResMut<HistoryRes>,
) {
    // Con el MODO EDITOR activo (4.1) Tab se ignora: la vista es del editor
    // (la conduce `editor_toggle`/`editor_camera`), no del documento plegable.
    // El avance de la transición y la cámara de la excursión siguen aquí.
    if keys.just_pressed(KeyCode::Tab) && !editor_mode.0 {
        // La cámara 3D se guarda UNA vez por excursión a 2D (conmutar a mitad
        // de transición no debe sobreescribirla con un estado mezclado).
        if saved.0.is_none() {
            saved.0 = Some(orbit.0);
        }
        transition.0.toggle();
        // Un gesto en curso muere con el cambio de vista (la 2D es de solo
        // lectura); su advertencia de colisión también, y lo avanzado cuenta
        // como gesto completado en el historial (2.7).
        if !matches!(gesture.0, ActiveGesture::None) {
            gesture.0 = ActiveGesture::None;
            highlight.0.clear();
            history.0.push_if_changed(model.0.snapshot());
        }
    }
    if transition.0.is_transitioning() {
        transition.0.advance(time.delta_secs_f64());
    }
    let Some(saved_orbit) = saved.0 else {
        return; // Reposo en 3D sin excursión pendiente: nada que animar.
    };
    if transition.0.is_settled_3d() {
        // Fin del ciclo: restauración EXACTA de la cámara 3D.
        orbit.0 = saved_orbit;
        saved.0 = None;
    } else {
        let (fov_y, aspect) = perspective_params(&camera);
        let layout = view_transition::flat_layout_positions(&model.0.cp);
        let top = view_transition::top_down_orbit(&layout, saved_orbit.yaw(), fov_y, aspect);
        orbit.0 = view_transition::blend_orbit(&saved_orbit, &top, transition.0.blend());
    }
}

/// F1/F2/F3 conmutan el preset de input (ver tabla en `input_map`).
fn switch_preset(keys: Res<ButtonInput<KeyCode>>, mut preset: ResMut<PresetRes>) {
    if keys.just_pressed(KeyCode::F1) {
        preset.0 = InputPreset::Blender;
    } else if keys.just_pressed(KeyCode::F2) {
        preset.0 = InputPreset::Maya;
    } else if keys.just_pressed(KeyCode::F3) {
        preset.0 = InputPreset::Cad;
    }
}

/// ←/→ retroceden/avanzan un frame de la trayectoria (desde una posición
/// fraccional del gizmo/slider re-alinean con la rejilla; ver `fold_fraction`).
/// Inactivo fuera de la vista 3D asentada (la 2D es de solo lectura). Cada
/// pulsación es un GESTO: registra una entrada de historial (2.7).
fn step_frame(
    keys: Res<ButtonInput<KeyCode>>,
    transition: Res<ViewTransitionRes>,
    mut model: ResMut<FoldModelRes>,
    mut history: ResMut<HistoryRes>,
) {
    if !transition.0.is_settled_3d() {
        return;
    }
    // Alt+← es «volver a la lista de proyectos» (atajo EXCLUSIVO): no es además un
    // frame atrás. Con Alt, ni ← ni → mueven la trayectoria.
    if keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight) {
        return;
    }
    let mut delta = 0isize;
    if keys.just_pressed(KeyCode::ArrowRight) {
        delta += 1;
    }
    if keys.just_pressed(KeyCode::ArrowLeft) {
        delta -= 1;
    }
    if delta == 0 {
        return;
    }
    model.0.step(delta);
    history.0.push_if_changed(model.0.snapshot());
}

/// Ctrl+Z deshace y Ctrl+Y (o Ctrl+Shift+Z) rehace (2.7), restaurando
/// snapshots EXACTOS de `FoldState` + posición fraccional — nunca transforms.
/// La granularidad de gesto la aportan quienes REGISTRAN (`step_frame`,
/// `interaction_input`); aquí solo se navega. Inactivo durante un gesto o
/// fuera de la vista 3D asentada.
fn undo_redo(
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: MessageReader<UiActionMsg>,
    gesture: Res<GestureRes>,
    transition: Res<ViewTransitionRes>,
    mut model: ResMut<FoldModelRes>,
    mut history: ResMut<HistoryRes>,
) {
    // Drenado del reader ANTES de los gates (convenio del repo).
    let (mut undo_button, mut redo_button) = (false, false);
    for msg in actions.read() {
        match msg.0 {
            UiAction::Undo => undo_button = true,
            UiAction::Redo => redo_button = true,
            _ => {}
        }
    }
    if !matches!(gesture.0, ActiveGesture::None) || !transition.0.is_settled_3d() {
        return;
    }
    let action = input_map::history_action(
        keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight),
        keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight),
        keys.just_pressed(KeyCode::KeyZ),
        keys.just_pressed(KeyCode::KeyY),
        undo_button,
        redo_button,
    );
    if action == input_map::HistoryAction::Undo {
        if let Some(snapshot) = history.0.undo() {
            model.0.restore(snapshot);
        }
    } else if action == input_map::HistoryAction::Redo {
        if let Some(snapshot) = history.0.redo() {
            model.0.restore(snapshot);
        }
    }
}

/// PageUp/PageDown ciclan (con wrap) entre los candidatos VALIDADOS (2.8).
/// Cambiar de candidato es un DOCUMENTO NUEVO: la trayectoria se recalcula
/// (`bar_hinge_solve` dentro de `FoldModel::from_cp`), el plegado arranca
/// plano, y selección, hover, feedback de colisión e historial se limpian.
/// Política ante estado transitorio: el cambio se BLOQUEA durante un gesto o
/// fuera de la vista 3D asentada (mismo gate que `step_frame`/`undo_redo`) —
/// la opción más simple y sin estados a medio morir.
#[allow(clippy::too_many_arguments)]
fn cycle_candidates(
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: MessageReader<UiActionMsg>,
    transition: Res<ViewTransitionRes>,
    gesture: Res<GestureRes>,
    camera: Single<&Projection, With<Camera3d>>,
    mut candidates: ResMut<CandidatesRes>,
    mut model: ResMut<FoldModelRes>,
    mut history: ResMut<HistoryRes>,
    mut selection: ResMut<SelectionRes>,
    mut feedback: ResMut<DragFeedbackRes>,
    mut highlight: ResMut<CollisionHighlightRes>,
    mut orbit: ResMut<OrbitRes>,
    mut built: ResMut<crate::build_task::Built3dRes>,
    mut physics: ResMut<PhysicsSessionRes>,
) {
    // Botón y tecla son la MISMA entrada (4.4): el reader se drena ANTES de
    // los gates para que un click durante un gesto se descarte igual que una
    // pulsación (el cursor avanza aunque este frame no se aplique nada).
    let mut button_prev = false;
    let mut button_next = false;
    for msg in actions.read() {
        match msg.0 {
            UiAction::CandidatePrev => button_prev = true,
            UiAction::CandidateNext => button_next = true,
            _ => {}
        }
    }
    if !matches!(gesture.0, ActiveGesture::None) || !transition.0.is_settled_3d() {
        return;
    }
    let delta = input_map::candidate_cycle_delta(
        keys.just_pressed(KeyCode::PageUp) || button_prev,
        keys.just_pressed(KeyCode::PageDown) || button_next,
    );
    if delta == 0 {
        return;
    }
    let cp = if delta > 0 { candidates.0.next() } else { candidates.0.prev() };
    let Some(cp) = cp else {
        return; // Conjunto vacío: no hay nada entre lo que ciclar.
    };
    // Ya validado en setup; solo puede fallar la resolución de trayectoria y
    // esa la garantizó la propia validación (defensivo, no debería ocurrir).
    match FoldModel::from_cp(cp.clone()) {
        Ok(new_model) => {
            info!("candidato {}/{} activo", candidates.0.active_index() + 1, candidates.0.len());
            // Documento nuevo: estado de interacción e historial desde cero.
            selection.0 = SelectionState::default();
            feedback.0 = None;
            highlight.0.clear();
            history.0 = History::new(new_model.snapshot(), DEFAULT_CAPACITY);
            // Reencuadre: el nuevo CP puede tener otro tamaño de grilla.
            let (fov_y, aspect) = perspective_params(&camera);
            orbit.0.frame_points(&new_model.current_positions(), fov_y, aspect, 0.5);
            model.0 = new_model;
            // El 3D ya no sale del documento del editor (ver `Built3dRes`).
            built.show_foreign(crate::build_task::ForeignModel::Candidate);
            // La sesión de física vieja pertenece al patrón anterior: si
            // sobrevive, slider y malla le obedecen a ELLA y no al modelo nuevo.
            physics.0 = None;
        }
        Err(err) => warn!("el candidato no resolvió trayectoria: {err}"),
    }
}

/// Teclas `1`/`2` cargan la forma predefinida domo/puente (3.3):
/// `presets::load_preset` → `FoldModel::from_cp` — el MISMO camino de
/// "documento nuevo" que `cycle_candidates` (2.8): trayectoria recalculada,
/// plegado arranca plano, selección/hover/feedback/historial limpios,
/// reencuadre de cámara y la animación de plegado se reinicia detenida en
/// el origen. Bloqueado durante un gesto o fuera de la vista 3D asentada,
/// igual que `cycle_candidates`.
///
/// Los presets son curados y están garantizados válidos por los tests de
/// `presets` (defensa en profundidad: si algún día dejaran de validar, aquí
/// se descarta sin panic, igual que un candidato del VAE inválido en 2.8).
#[allow(clippy::too_many_arguments)]
fn select_predefined_shape(
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: MessageReader<UiActionMsg>,
    transition: Res<ViewTransitionRes>,
    gesture: Res<GestureRes>,
    camera: Single<&Projection, With<Camera3d>>,
    mut model: ResMut<FoldModelRes>,
    mut history: ResMut<HistoryRes>,
    mut selection: ResMut<SelectionRes>,
    mut feedback: ResMut<DragFeedbackRes>,
    mut highlight: ResMut<CollisionHighlightRes>,
    mut orbit: ResMut<OrbitRes>,
    mut anim: ResMut<FoldAnimationRes>,
    mut built: ResMut<crate::build_task::Built3dRes>,
    mut physics: ResMut<PhysicsSessionRes>,
) {
    // Botón y tecla son la MISMA entrada (4.4); drenado antes de los gates,
    // igual que en `cycle_candidates`.
    let mut button_dome = false;
    let mut button_bridge = false;
    for msg in actions.read() {
        match msg.0 {
            UiAction::LoadDome => button_dome = true,
            UiAction::LoadBridge => button_bridge = true,
            _ => {}
        }
    }
    if !matches!(gesture.0, ActiveGesture::None) || !transition.0.is_settled_3d() {
        return;
    }
    let Some(shape) = input_map::predefined_shape_key(
        keys.just_pressed(KeyCode::Digit1) || button_dome,
        keys.just_pressed(KeyCode::Digit2) || button_bridge,
    ) else {
        return;
    };
    let document = presets::load_preset(shape);
    if !document.report.is_valid {
        // No debería ocurrir (los vectores curados están testeados), pero se
        // descarta defensivamente en vez de mostrar un CP no válido.
        warn!("el preset {} no validó: {:?}", shape.display_name(), document.report);
        return;
    }
    match FoldModel::from_cp(document.cp) {
        Ok(new_model) => {
            info!("forma predefinida activa: {}", shape.display_name());
            // Documento nuevo: estado de interacción, historial y animación
            // desde cero (mismo criterio que `cycle_candidates`).
            selection.0 = SelectionState::default();
            feedback.0 = None;
            highlight.0.clear();
            history.0 = History::new(new_model.snapshot(), DEFAULT_CAPACITY);
            anim.0 = FoldAnimation::default();
            let (fov_y, aspect) = perspective_params(&camera);
            orbit.0.frame_points(&new_model.current_positions(), fov_y, aspect, 0.5);
            model.0 = new_model;
            // El 3D ya no sale del documento del editor (ver `Built3dRes`).
            built.show_foreign(crate::build_task::ForeignModel::Preset);
            // La sesión de física vieja pertenece al patrón anterior: si
            // sobrevive, slider y malla le obedecen a ELLA y no al modelo nuevo.
            physics.0 = None;
        }
        Err(err) => warn!("el preset {} no resolvió trayectoria: {err}", shape.display_name()),
    }
}

/// Tecla `G` (Fase 3.5): dispara una petición EN VIVO de generación de
/// candidatos contra `POST /infer` del ai-service, si no hay ya una en
/// curso (`input_map::generate_requested`). Adaptador DELGADO: construye el
/// body, marca `Loading` y delega el transporte a `ehttp::fetch`, que NO
/// bloquea — el resultado viaja por `InferenceChannelRes` (ver su doc) hasta
/// `consume_inference_response`. Ningún panic posible aquí: los únicos
/// fallos (red, HTTP, parseo) se resuelven del lado del canal.
fn request_inference(
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: MessageReader<UiActionMsg>,
    mut state: ResMut<InferenceStateRes>,
    mut seed: ResMut<InferenceSeedRes>,
    channel: Res<InferenceChannelRes>,
) {
    // Botón "Generar" y tecla `G` son la MISMA entrada (4.4): ambas pasan por
    // `generate_requested`. El emisor del botón ya filtró con el mismo
    // predicado (botón deshabilitado en vuelo); esto es defensa doble, no
    // lógica duplicada — la definición vive solo en `input_map`.
    let button = actions.read().any(|msg| msg.0 == UiAction::Generate);
    let already_loading = matches!(state.0, InferenceState::Loading);
    if !input_map::generate_requested(keys.just_pressed(KeyCode::KeyG) || button, already_loading) {
        return;
    }
    // Sin endpoint (release nativo sin servicio) no hay petición posible: ni
    // la tecla `G` ni un `UiAction::Generate` perdido llegan a la red.
    let Some(endpoint) = build_inference_endpoint() else {
        return;
    };
    let request_seed = seed.0;
    seed.0 = seed.0.wrapping_add(1);

    let body = serde_json::json!({ "count": INFERENCE_COUNT, "seed": request_seed }).to_string();
    let request = ehttp::Request::new(
        ehttp::Method::POST,
        endpoint,
        &[("Accept", "application/json"), ("Content-Type", "application/json")],
    )
    .with_body(body.into_bytes());
    info!("inferencia: pidiendo {INFERENCE_COUNT} candidatos (seed {request_seed})");
    state.0 = InferenceState::Loading;

    let sender = channel.sender.clone();
    ehttp::fetch(request, move |result| {
        let outcome = match result {
            Ok(response) if response.ok => response
                .text()
                .map(str::to_owned)
                .ok_or_else(|| "cuerpo de /infer no es UTF-8 válido".to_string()),
            Ok(response) => Err(format!("HTTP {} {}", response.status, response.status_text)),
            Err(err) => Err(err),
        };
        // El receptor puede haberse liberado (app cerrada entre el disparo y
        // la respuesta); ignorar el error de envío es correcto aquí.
        let _ = sender.send(outcome);
    });
}

/// Drena el canal de `ehttp` y, si llegó un body, construye el `CandidateSet`
/// con el parser PURO (`CandidateSet::from_infer_response`, frontera de
/// confianza) y hace el cambio de documento REUTILIZANDO exactamente el
/// camino de `cycle_candidates`/`select_predefined_shape`. Bloqueado durante
/// un gesto o fuera de la vista 3D asentada (mismo gate): el mensaje NO se
/// pierde si se aplaza, queda en el canal hasta que sea seguro aplicarlo.
#[allow(clippy::too_many_arguments)]
fn consume_inference_response(
    transition: Res<ViewTransitionRes>,
    gesture: Res<GestureRes>,
    channel: Res<InferenceChannelRes>,
    camera: Single<&Projection, With<Camera3d>>,
    mut state: ResMut<InferenceStateRes>,
    mut candidates: ResMut<CandidatesRes>,
    mut model: ResMut<FoldModelRes>,
    mut history: ResMut<HistoryRes>,
    mut selection: ResMut<SelectionRes>,
    mut feedback: ResMut<DragFeedbackRes>,
    mut highlight: ResMut<CollisionHighlightRes>,
    mut orbit: ResMut<OrbitRes>,
    mut built: ResMut<crate::build_task::Built3dRes>,
    mut physics: ResMut<PhysicsSessionRes>,
) {
    if !matches!(gesture.0, ActiveGesture::None) || !transition.0.is_settled_3d() {
        return;
    }
    let outcome = {
        // `lock()` nunca contiende de verdad (único system consumidor, ver
        // la doc de `InferenceChannelRes`); el `Mutex` existe solo para
        // satisfacer `Resource: Sync`, no como mecanismo de exclusión real.
        let receiver = channel.receiver.lock().expect("el Mutex del canal nunca se envenena");
        receiver.try_recv()
    };
    let Ok(outcome) = outcome else {
        return; // Nada nuevo este frame (o el canal se cerró: no-op).
    };
    let body = match outcome {
        Ok(body) => body,
        Err(err) => {
            warn!("inferencia: fallo de red/HTTP al llamar a /infer: {err}");
            state.0 = InferenceState::Error(err);
            return;
        }
    };
    let new_candidates = CandidateSet::from_infer_response(&body);
    info!(
        "inferencia: {} candidatos validados, {} descartados ({} malformados, {} inválidos)",
        new_candidates.len(),
        new_candidates.discarded_total(),
        new_candidates.discarded_malformed(),
        new_candidates.discarded_invalid(),
    );
    let Some(cp) = new_candidates.active_cp() else {
        warn!("inferencia: ningún candidato del VAE validó localmente");
        state.0 = InferenceState::Error("ningún candidato validó localmente".to_string());
        return;
    };
    match FoldModel::from_cp(cp.clone()) {
        Ok(new_model) => {
            // Documento nuevo: mismo criterio que cycle_candidates/select_predefined_shape.
            selection.0 = SelectionState::default();
            feedback.0 = None;
            highlight.0.clear();
            history.0 = History::new(new_model.snapshot(), DEFAULT_CAPACITY);
            let (fov_y, aspect) = perspective_params(&camera);
            orbit.0.frame_points(&new_model.current_positions(), fov_y, aspect, 0.5);
            model.0 = new_model;
            // El 3D ya no sale del documento del editor (ver `Built3dRes`).
            built.show_foreign(crate::build_task::ForeignModel::Generated);
            // La sesión de física vieja pertenece al patrón anterior: si
            // sobrevive, slider y malla le obedecen a ELLA y no al modelo nuevo.
            physics.0 = None;
            candidates.0 = new_candidates;
            state.0 = InferenceState::Loaded;
        }
        Err(err) => {
            warn!("inferencia: el candidato activo no resolvió trayectoria: {err}");
            state.0 = InferenceState::Error(err);
        }
    }
}

/// Space alterna play/pausa de la animación de plegado (3.3). Bloqueado
/// durante un gesto de interacción o fuera de la vista 3D asentada (mismo
/// gate que el resto de la entrada de teclado de plegado). Una pausa MANUAL
/// (el usuario detiene una reproducción en curso) cuenta como gesto
/// completado a efectos de historial, igual que soltar el slider o el gizmo.
// Sistema de Bevy: cada argumento es un recurso inyectado por el planificador.
#[allow(clippy::too_many_arguments)]
fn fold_animation_input(
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: MessageReader<UiActionMsg>,
    transition: Res<ViewTransitionRes>,
    gesture: Res<GestureRes>,
    mut physics: ResMut<PhysicsSessionRes>,
    mut anim: ResMut<FoldAnimationRes>,
    model: Res<FoldModelRes>,
    mut history: ResMut<HistoryRes>,
    figure: Res<crate::final_figure::FinalFigureRes>,
) {
    // Botón "Plegar/Pausar" y Espacio son la MISMA entrada (4.4); drenado
    // antes de los gates, igual que en `cycle_candidates`.
    let button = actions.read().any(|msg| msg.0 == UiAction::ToggleFoldPlayback);
    if !matches!(gesture.0, ActiveGesture::None) || !transition.0.is_settled_3d() {
        return;
    }
    // Con la PISTA al mando, «Plegar/Pausar» reproduce la barra desde donde esté (también si la
    // movieron a mano).
    if figure.drives {
        if keys.just_pressed(KeyCode::Space) || button {
            let bar = figure.bar;
            anim.0.seek(bar);
            anim.0.toggle();
        }
        return;
    }
    // Con una sesión de FÍSICA, «Plegar/Pausar» arranca o detiene SU animación.
    // Es la misma acción de siempre sobre el mismo concepto —plegar solo o a
    // mano—, aplicada al motor que gobierna la escena.
    if let Some(view) = physics.0.as_mut() {
        if keys.just_pressed(KeyCode::Space) || button {
            let animating = view.session.is_animating();
            view.session.set_animating(!animating);
        }
        return;
    }
    if !(keys.just_pressed(KeyCode::Space) || button) {
        return;
    }
    let was_playing = anim.0.is_playing();
    anim.0.toggle();
    if was_playing && !anim.0.is_playing() {
        history.0.push_if_changed(model.0.snapshot());
    }
}

/// Mide lo que avanza el cursor. Con un botón pulsado sigue contando fuera de la ventana.
fn track_cursor(mut moved: MessageReader<CursorMoved>, mut step: ResMut<CursorStepRes>) {
    let mut delta = Vec2::ZERO;
    for event in moved.read() {
        delta += step.last.map_or(Vec2::ZERO, |last| event.position - last);
        step.last = Some(event.position);
    }
    if step.delta != delta {
        step.delta = delta;
    }
}

/// Acumula el recorrido del puntero mientras el botón izquierdo está pulsado
/// (5.8): es lo que decide si el gesto fue un CLICK (selecciona) o un ARRASTRE
/// (giró la cámara).
///
/// Corre SIEMPRE, sin gate de vista: es contabilidad del puntero, no una acción
/// sobre el modelo. Si se bloqueara fuera de la vista 3D, un arrastre que empieza
/// durante una transición llegaría al final con recorrido 0 y se colaría como
/// click.
///
/// Se reinicia al PULSAR y no al soltar: así el valor sobrevive intacto al frame
/// del `just_released`, que es justo cuando `update_picking` lo lee para decidir
/// si aquello fue un click.
/// Usa el MISMO paso del cursor que `camera_input`: así el recorrido que decide si fue un click
/// es exactamente el que movió la cámara.
fn accumulate_left_drag(
    buttons: Res<ButtonInput<MouseButton>>,
    step: Res<CursorStepRes>,
    mut drag: ResMut<LeftDragRes>,
) {
    if buttons.just_pressed(MouseButton::Left) {
        drag.travel = 0.0;
        drag.claimed_by_gesture = false;
    }
    if buttons.pressed(MouseButton::Left) {
        drag.travel += step.delta.length();
    }
}

/// Cursor de la ventana (5.8): manita CERRADA mientras el arrastre está de
/// verdad girando o paneando la escena; flecha el resto del tiempo.
///
/// Qué cambió respecto de 5.0, y por qué importa: antes el cursor reflejaba un
/// MODO ("la mano está armada"), y por eso mostraba la manita abierta sin que
/// pasara nada. Ahora refleja un HECHO ("estás moviendo la escena AHORA MISMO"),
/// que es lo único que el cursor puede prometer sin mentir. No se muestra la
/// manita abierta en reposo a propósito: en reposo el click SELECCIONA, y
/// anunciar una mano sobre un gesto que va a seleccionar sería exactamente la
/// clase de promesa falsa que este proyecto no admite.
///
/// La condición es la MISMA que la de `camera_input` (vista 3D asentada, sin
/// gesto de interacción activo, arrastre que la cámara acepta) más el umbral: por
/// debajo de él el gesto todavía puede acabar siendo un click, así que aún no se
/// promete nada.
#[allow(clippy::too_many_arguments)]
fn drag_cursor(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    preset: Res<PresetRes>,
    drag: Res<LeftDragRes>,
    gesture: Res<GestureRes>,
    transition: Res<ViewTransitionRes>,
    window: Single<(Entity, Option<&CursorIcon>), With<PrimaryWindow>>,
    editor_mode: Res<crate::editor_ui::EditorModeRes>,
    editor_tool: Res<crate::editor_ui::EditorToolRes>,
    editor_pan: Res<crate::editor_ui::EditorPanGestureRes>,
    ui_hover: Res<ui::UiHoverRes>,
    (tools, held): (Res<FoldToolsRes>, Res<PaperGrabRes>),
    mut commands: Commands,
) {
    let (entity, current) = *window;
    let pointer = pointer_state(&buttons, &keys);
    let moving_camera = transition.0.is_settled_3d()
        && matches!(gesture.0, ActiveGesture::None)
        && !matches!(input_map::viewer_drag(preset.0, pointer, tools.hand), CameraDragAction::None)
        && !held.from_ui
        && (!pointer.left || drag.travel > input_map::CLICK_TRAVEL_THRESHOLD_PX);
    // LA MANO DEL EDITOR 2D: con la herramienta Mano o con Espacio, el puntero
    // anuncia que el botón izquierdo mueve el papel. Abierta al pasar, cerrada
    // al arrastrar. Sobre la INTERFAZ, nunca: ver `input_map::canvas_cursor`.
    let icon = if moving_camera {
        SystemCursorIcon::Grabbing
    } else if editor_mode.0 && transition.0.is_settled_2d() {
        let ours = matches!(
            current,
            Some(CursorIcon::System(SystemCursorIcon::Grab | SystemCursorIcon::Grabbing))
        );
        let hand = input_map::editor_hand_active(
            editor_tool.0 == crate::editor_ui::EditorTool::Hand,
            keys.pressed(KeyCode::Space),
        );
        match input_map::canvas_cursor(editor_pan.0.is_some(), ui_hover.0, hand, ours) {
            None => return, // el cursor es de egui: no se toca
            Some(input_map::CanvasCursor::Default) => SystemCursorIcon::Default,
            Some(input_map::CanvasCursor::Grab) => SystemCursorIcon::Grab,
            Some(input_map::CanvasCursor::Grabbing) => SystemCursorIcon::Grabbing,
        }
    } else if tools.hand && transition.0.is_settled_3d() && !ui_hover.0 {
        SystemCursorIcon::Grab
    } else {
        SystemCursorIcon::Default
    };
    let wanted = CursorIcon::System(icon);
    // Solo se escribe si CAMBIA: `CursorIcon` se consume por `Changed`, y
    // reinsertarlo cada frame dispararía una llamada al backend de ventana en
    // cada frame (misma regla de la casa que con transforms/resources).
    if current != Some(&wanted) {
        commands.entity(entity).insert(wanted);
    }
}

/// La RUEDA del ratón pliega/despliega (4.3): la interacción primaria de la
/// vista 3D. Cada línea de rueda avanza/retrocede UN frame de la trayectoria
/// 1-GDL por el MISMO camino que las flechas ←/→ (`FoldModel::step`: mismo
/// clamp a los extremos y misma re-alineación con la rejilla); las fracciones
/// de línea de los trackpads se acumulan en un `Local` hasta completar líneas
/// enteras (`input_map::fold_scroll_steps`). La decisión rueda→acción tiene
/// UNA definición (`input_map::scroll_action`), compartida con el zoom de
/// Ctrl+rueda en `camera_input`. Gates: solo asentado en 3D y sin gesto
/// activo (mismo criterio que `cycle_candidates`); al bloquearse, el residuo
/// acumulado muere con el contexto. Si la animación (Espacio) está
/// reproduciéndose, un tick de rueda la PAUSA y el control manual manda
/// (`FoldAnimation::interrupt_for_manual_control`); esa pausa cuenta como
/// gesto de historial, igual que una pausa manual. Cada lote de pasos
/// aplicado en un frame registra UNA entrada de historial (misma granularidad
/// que una pulsación de flecha).
#[allow(clippy::too_many_arguments)]
fn fold_scroll(
    preset: Res<PresetRes>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    scroll: Res<AccumulatedMouseScroll>,
    transition: Res<ViewTransitionRes>,
    gesture: Res<GestureRes>,
    ui_hover: Res<ui::UiHoverRes>,
    mut residual: Local<f32>,
    mut anim: ResMut<FoldAnimationRes>,
    mut model: ResMut<FoldModelRes>,
    mut history: ResMut<HistoryRes>,
    mut physics: ResMut<PhysicsSessionRes>,
    mut figure: ResMut<crate::final_figure::FinalFigureRes>,
) {
    // La rueda sobre la interfaz desplaza la interfaz, no pliega el papel de detrás.
    if ui_hover.0 {
        *residual = 0.0;
        return;
    }
    // Con la PISTA al mando la rueda mueve la barra de forma continua (sin los saltos de frame
    // del modelo rígido) y, como siempre, pausa la reproducción. Ctrl+rueda sigue siendo zoom.
    if figure.drives {
        *residual = 0.0;
        if transition.0.is_settled_3d() && matches!(gesture.0, ActiveGesture::None) {
            let pointer = pointer_state(&buttons, &keys);
            if let input_map::ScrollAction::Fold(lines) =
                input_map::scroll_action(preset.0, pointer, scroll_lines(&scroll))
            {
                anim.0.interrupt_for_manual_control();
                figure.bar = crate::track_view::scrolled(figure.bar, f64::from(lines));
            }
        }
        return;
    }
    // Con una sesión de FÍSICA activa la rueda pliega ESA: `fold_progress` es la
    // fracción de plegado, el mismo papel que la posición fraccional sobre la
    // trayectoria rígida. Fijarla a mano detiene el avance automático — el
    // manual manda, igual que un tick de rueda pausa la animación (4.3).
    if let Some(view) = physics.0.as_mut() {
        if transition.0.is_settled_3d() && scroll.delta.y != 0.0 {
            let lines = match scroll.unit {
                bevy::input::mouse::MouseScrollUnit::Line => f64::from(scroll.delta.y),
                bevy::input::mouse::MouseScrollUnit::Pixel => {
                    f64::from(scroll.delta.y) / crate::editor_view::PIXELS_PER_LINE
                }
            };
            let next = view.session.fold_progress + lines * PHYSICS_FOLD_PER_LINE;
            view.session.set_fold_progress(next);
        }
        return;
    }
    if !transition.0.is_settled_3d() || !matches!(gesture.0, ActiveGesture::None) {
        *residual = 0.0;
        return;
    }
    let pointer = pointer_state(&buttons, &keys);
    let action = input_map::scroll_action(preset.0, pointer, scroll_lines(&scroll));
    let input_map::ScrollAction::Fold(lines) = action else {
        return; // Zoom (Ctrl+rueda) lo atiende `camera_input`; quieta, nadie.
    };
    // Política 4.3: el scroll manual pausa una reproducción en curso.
    let was_playing = anim.0.interrupt_for_manual_control();
    let (steps, rest) = input_map::fold_scroll_steps(*residual + lines);
    *residual = rest;
    if steps != 0 {
        model.0.step(steps);
    }
    if steps != 0 || was_playing {
        history.0.push_if_changed(model.0.snapshot());
    }
}

/// Conduce la fracción de `FoldModel` con la posición de la animación de
/// plegado (3.3): SOLO mientras se reproduce, y nunca compite con un gesto de
/// interacción manual (arco, slider, drag de vértice) ni con la vista 2D o
/// una transición en curso. Al llegar a un extremo la animación se autopausa
/// (`FoldAnimation::tick`) y ESE frame cuenta como gesto de historial
/// completado (igual que una pausa manual).
fn animate_fold(
    time: Res<Time>,
    transition: Res<ViewTransitionRes>,
    gesture: Res<GestureRes>,
    mut anim: ResMut<FoldAnimationRes>,
    mut model: ResMut<FoldModelRes>,
    mut history: ResMut<HistoryRes>,
    mut figure: ResMut<crate::final_figure::FinalFigureRes>,
) {
    if !transition.0.is_settled_3d() || !matches!(gesture.0, ActiveGesture::None) {
        return;
    }
    if !anim.0.is_playing() {
        return;
    }
    // Con la PISTA al mando la reproducción mueve la barra, no el modelo rígido.
    if figure.drives {
        figure.bar = anim.0.tick(time.delta_secs_f64());
        return;
    }
    let position = anim.0.tick(time.delta_secs_f64());
    model.0.set_fraction(position);
    if !anim.0.is_playing() {
        history.0.push_if_changed(model.0.snapshot());
    }
}

/// Posiciones de RENDER de este frame: las del estado de plegado, mezcladas
/// con el layout 2D del patrón según el blend de la transición de vista (2.6).
/// El estado de verdad no participa: es solo salida visual.
fn display_positions(model: &FoldModel, transition: &ViewTransition) -> Vec<Vec3> {
    let three_d = model.current_positions();
    let blend = transition.blend();
    if blend <= 0.0 {
        return three_d;
    }
    view_transition::blend_positions(
        &three_d,
        &view_transition::flat_layout_positions(&model.cp),
        blend,
    )
}

/// Reescribe la malla del papel cuando el modelo cambió (flechas, gizmo de
/// arco, slider, drag proyectado o CAMBIO de candidato) o la transición de
/// vista avanzó: ÚNICO punto que vuelca `FoldModel` en el asset de render.
/// Los índices también se reescriben: un candidato nuevo (2.8) puede tener
/// otra topología (número de vértices y triángulos distinto).
fn sync_paper_mesh(
    model: Res<FoldModelRes>,
    transition: Res<ViewTransitionRes>,
    physics: Res<PhysicsSessionRes>,
    paper: Res<PaperMesh>,
    mut meshes: ResMut<Assets<Mesh>>,
    figure: Res<crate::final_figure::FinalFigureRes>,
) {
    // Con la PISTA al mando la malla es suya (`track_systems::sync_track_view`).
    if figure.drives {
        return;
    }
    // Mientras hay sesión de FÍSICA, la malla es SUYA. Los dos systems escriben
    // el mismo asset, así que sin esta guarda el modelo rígido —que sigue siendo
    // el patrón anterior— la sobrescribe en cuanto la física deja de emitir, y
    // se ven los dos mezclados: el papel plegado y el patrón viejo peleando.
    if physics.0.is_some() {
        return;
    }
    if !model.is_changed() && !transition.is_changed() {
        return;
    }
    let positions = display_positions(&model.0, &transition.0);
    let buffers = fold_model::build_mesh_buffers(&model.0.triangles, &positions);
    if let Some(mesh) = meshes.get_mut(&paper.0) {
        write_paper(mesh, buffers.positions, buffers.normals, buffers.indices);
    }
}

/// Arranca o detiene la simulación física (tecla `F5` o botón «Fisica papel»,
/// 8.7). Al arrancar construye una `PhysicsSession` desde el CP del modelo 3D
/// actual, inicializada con la forma PLEGADA actual pero con reposos planos: el
/// papel relaja elásticamente hacia el plano, con colisión continua. Al detener,
/// devuelve el gobierno de la malla al modelo rígido (`model.set_changed()`).
fn physics_mode_toggle(
    mut actions: MessageReader<UiActionMsg>,
    keys: Res<ButtonInput<KeyCode>>,
    model: Res<FoldModelRes>,
    mut session: ResMut<PhysicsSessionRes>,
    mut built: ResMut<crate::build_task::Built3dRes>,
) {
    let button = actions.read().any(|m| m.0 == UiAction::SimulatePhysics);
    if !(button || keys.just_pressed(KeyCode::F5)) {
        return;
    }
    // (RE)INICIA la física del patrón que se está viendo. Antes ALTERNABA, y ahí
    // estaba el fallo: al apagarla dejaba al descubierto el modelo RÍGIDO, que
    // sigue siendo el de arranque —el camino de física nunca lo actualiza, porque
    // un patrón sin trayectoria 1-GDL no puede construir uno—. El usuario pedía
    // «la física de MI patrón» y recibía el patrón por defecto.
    //
    // Con una sesión viva se reinicia sobre SU MISMO patrón; sin ella, sobre el
    // del modelo rígido. Así F5 nunca puede mostrar algo que no sea lo que hay
    // en pantalla.
    //
    // Y sobre el MISMO patrón vale lo que la sesión ya sabe del solver rígido: si falló, no se
    // repite (en un patrón grande eso eran decenas de segundos con la ventana congelada).
    //
    // Sin sesión, el modelo rígido que se ve YA TIENE resuelto el solver (es su trayectoria): se
    // le pasa a la sesión en vez de preguntarlo otra vez. Con un Miura de 16×16 repetir esa
    // llamada en este hilo congelaba la página 95,7 s. La sesión reutiliza la trayectoria solo si
    // responde a la misma pregunta (`folded_from_pattern_with_solved`).
    let (cp, hint) = match session.0.as_ref() {
        Some(view) => (view.cp.clone(), view.rigid_hint),
        None => (model.0.cp.clone(), engine::physics::RigidHint::Unknown),
    };
    let (params, material) = (PhysicsParams::default(), Material::default());
    let built_session = match session.0.as_ref() {
        // La sesión ya adoptó la trayectoria rígida: se reutiliza (y no hay pista de fallo).
        Some(view) if view.rigid_adopted && hint != engine::physics::RigidHint::SolveFailed => {
            PhysicsSession::folded_from_pattern_with_frames(
                &cp,
                &params,
                material,
                view.session.trajectory.as_ref().expect("adoptada: hay recorrido"),
            )
        }
        Some(_) => PhysicsSession::folded_from_pattern_with(&cp, &params, material, hint),
        None => PhysicsSession::folded_from_pattern_with_solved(
            &cp,
            &params,
            material,
            &model.0.trajectory,
        ),
    };
    match built_session {
        Ok(s) => {
            // Una sesión nueva descarta el plegado y el afinado anteriores: lo
            // anotado ya no describe lo que hay en memoria (ver `Built3dRes`).
            built.invalidate();
            session.0 = Some(PhysicsView::new(s, cp).with_rigid_hint(hint))
        }
        Err(err) => warn!("simular física: no se pudo construir la sesión: {err}"),
    }
}

/// Pasos de física por frame MIENTRAS SE RELAJA (no animando: ver
/// `sync_physics_mesh`). Con el presupuesto del engine
/// (`RELAX_STEPS_AFTER_CHANGE = 90`), ocho pasos lo agotan en unos 11 frames —
/// menos de dos décimas—, que es el umbral por debajo del cual un mando se
/// siente inmediato. Subirlo más no mejora la sensación y sí el coste por frame
/// en patrones grandes, donde cada paso lleva XPBD y detección continua.
pub const PHYSICS_STEPS_PER_FRAME: usize = 8;

/// Si hay sesión física activa, avanza un frame y vuelca sus posiciones en la
/// malla del papel. Reusa la triangulación de la malla de colisión de la sesión
/// y el mismo `build_mesh_buffers` del render rígido — Bevy solo adapta.
fn sync_physics_mesh(
    mut session: ResMut<PhysicsSessionRes>,
    paper: Res<PaperMesh>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut feedback: ResMut<crate::editor_ui::EditorFeedbackRes>,
    figure: Res<crate::final_figure::FinalFigureRes>,
    mode: Res<EditorModeRes>,
    built: Res<crate::build_task::Built3dRes>,
) {
    // Con la PISTA al mando la física calla: ni integra ni escribe la malla, y con ella el
    // recorrido que estaba construyendo deja de gastar CPU. Si la pista se suelta, sigue.
    if figure.drives {
        // El aviso elástico se retira: la barra recorre el plegado certificado.
        if let Some(view) = session.0.as_mut() {
            refresh_elastic_warning(view, &figure, &mut feedback.0);
        }
        return;
    }
    let Some(view) = session.0.as_mut() else {
        return;
    };
    let shows_document = built.shows_document();
    // La huella del documento con el que nació la vista. Si cambia, lo que se afinaba ya no
    // describe nada que se vea: se libera y no se vuelve a decidir. Solo cuenta cuando se ve el
    // documento; con un modelo ajeno la sesión no es de él.
    if shows_document {
        match (view.fingerprint, figure.current_hash) {
            (None, hash) => view.fingerprint = hash,
            (Some(nacio), Some(ahora)) if nacio != ahora => {
                view.session.release_refinement();
                view.refine_decision = Some(Decision::SkipSilently);
                view.fingerprint = Some(ahora);
            }
            _ => {}
        }
    }
    // En el 2D se edita: el trabajo aplazable (recorrido y afinado) se PAUSA y se reanuda al
    // volver. La malla no se escribe: el papel del 3D está oculto.
    if mode.0 {
        refresh_elastic_warning(view, &figure, &mut feedback.0);
        return;
    }
    let sess = &mut view.session;
    // ASENTADO = no hay nada que INTEGRAR (seguir simulando dejaría el modelo
    // temblando y quemando CPU). Pero la malla se escribe IGUAL: es el único
    // system que la gobierna mientras la sesión existe, y saltárselo dejaba el
    // asset a merced del modelo rígido.
    //
    // VARIOS pasos por frame, no uno, y en los DOS casos:
    //
    // - RELAJANDO (el usuario acaba de mover el mando): mover el mando repone un
    //   presupuesto de `RELAX_STEPS_AFTER_CHANGE` (90) pasos; a un paso por frame
    //   eso son 90 frames —segundo y medio— hasta que el papel adopta la forma
    //   nueva, y arrastrando el mando el presupuesto se repone antes de agotarse,
    //   así que la forma no llegaba NUNCA. El mando parecía muerto.
    //
    // - ANIMANDO: los mismos ocho, porque el ritmo NO lo fija este bucle. El
    //   engine avanza el objetivo una vez cada `RELAX_PER_ADVANCE` (8) pasos y
    //   relaja en los demás, así que ocho pasos por frame dejan el objetivo
    //   avanzando una vez por frame: exactamente el ritmo que promete
    //   `FOLD_RATE_PER_SECOND`, con siete pasos de relajación de propina. Esos
    //   siete son los que quitan la TURBULENCIA — un intento anterior de
    //   arreglarlo bajando esto a un paso conservaba el ritmo y conservaba
    //   también la turbulencia, porque atacaba el síntoma equivocado.
    //
    // Y con PRESUPUESTO para el trabajo APLAZABLE —construir y afinar el
    // recorrido—, donde un paso es una muestra entera: medido, 60 ms con un
    // patrón de 886 creases, así que ocho eran medio segundo por fotograma y la
    // vista parecía colgada. Ver `physics_pacing`.
    let construyendo = sess.is_building_trajectory();
    let afinando = sess.is_refining();
    let deferrable = construyendo || afinando;
    let inicio = bevy::platform::time::Instant::now();
    let mut dados = 0;
    while physics_pacing::keep_stepping(dados, inicio.elapsed(), deferrable) {
        if sess.is_settled() {
            break;
        }
        sess.step();
        dados += 1;
    }
    // El TRABAJO de lo aplazable, que es lo que el motor escala para estimar el afinado y lo que
    // acota su coste real. No es tiempo de pared: no cuenta lo que la pestaña estuvo dormida.
    if construyendo {
        view.build_work += inicio.elapsed();
    } else if afinando {
        view.refine_work += inicio.elapsed();
    }
    // Con el recorrido ya calculado se puede medir cuánto se aleja de isométrico
    // la forma que se va a enseñar. El texto habla del SIMULADOR y no del
    // dibujo, y la diferencia importa: un Miura 4×2 que `bar_hinge_solve` pliega
    // con 0.00 % de deformación sale de aquí con un 4.95 %. Decir «tu figura no
    // cierra» sería culpar al usuario de un límite nuestro.
    // AFINADO EN SEGUNDO PLANO. Solo si aporta y cuesta poco: ver `refinement_policy`. La puerta
    // se mira en cada fotograma (es barata), de modo que si la pista llega mientras se afina, se
    // suelta. Lo caro —preguntar al motor— solo se paga con la puerta abierta y UNA vez.
    let gate = refinement_policy::gate(&figure, shows_document);
    if gate == Gate::Never && view.session.is_refining() {
        view.session.release_refinement();
    }
    if view.session.trajectory_is_ready() {
        match gate {
            // Gobierna la pista: lo decidido (arrancar o no) deja de valer.
            Gate::Never => view.refine_decision = None,
            _ if view.refine_decision.is_none() => {
                let (sess, cp, trabajo) = (&view.session, &view.cp, view.build_work);
                let decision = refinement_policy::decide(
                    gate,
                    || sess.can_refine(cp),
                    || sess.refinement_estimate(trabajo),
                );
                match decision {
                    Decision::Start => {
                        let cp = view.cp.clone();
                        if view.session.begin_refinement(&cp) {
                            view.refine_decision = Some(Decision::Start);
                        } else {
                            view.refine_decision = Some(Decision::SkipSilently);
                        }
                    }
                    Decision::SkipSilently | Decision::SkipCost => {
                        view.refine_decision = Some(decision)
                    }
                    Decision::Wait | Decision::Release => {}
                }
            }
            _ => {}
        }
    }
    // RED DE SEGURIDAD: la estimación es una cota, no una promesa. Al cerrar cada pasada, si el
    // trabajo REAL ya pasó el tope, se para: se adopta la mejor candidata limpia si la hay.
    if let Some(estado) = view.session.refinement_status() {
        if estado.pass != view.refine_pass_seen {
            view.refine_pass_seen = estado.pass;
            if view.refine_work > refinement_policy::COST_CAP {
                view.session.stop_refinement();
            }
        }
    }
    // Al terminar de afinar, el aviso hay que rehacerlo: la figura que se enseña
    // ya no es la que se midió.
    if view.distortion_checked && view.refine_decision.is_some() && !view.session.is_refining() {
        if let Some(p) = view.refining_last_frame.take() {
            if p {
                view.distortion_checked = false;
            }
        }
    }
    view.refining_last_frame = Some(view.session.is_refining());

    if !view.distortion_checked && !view.session.is_refining() {
        if let Some(d) = view.session.fold_distortion() {
            view.distortion_checked = true;
            if d > engine::physics::DISTORTION_WARNING {
                // Aquí solo se MIDE. El texto lo decide `elastic_notice`, y se rehace
                // cada frame (`refresh_elastic_warning`): el veredicto de la figura
                // plana llega de un trabajo en segundo plano y puede cambiarlo.
                {
                    // DOS diagnosticos distintos, y confundirlos es desinformar.
                    //
                    // Cuando el patron tiene un CRUCE DE RECTAS —cuatro creases
                    // formando dos rectas que se cortan en un vertice interior—
                    // no hay forma rigida que encontrar: ahi lo unico que sale
                    // del plano es doblar por una de las dos rectas y dejar la
                    // otra quieta (medido en `bar_hinge::straight_cross_vertices`).
                    // El papel de verdad pliega eso CURVANDOSE, y decir «el
                    // simulador no ha encontrado la forma» seria echarnos la
                    // culpa de una propiedad del dibujo que ademas es correcta.
                    let cruces = engine::bar_hinge::straight_cross_vertices(&view.cp);
                    let kind = if cruces.is_empty() {
                        crate::elastic_notice::ElasticKind::NoExactForm
                    } else {
                        // Y ahora se puede decir CUANTO, no solo que no. La cota
                        // sale de contar cruces en el dibujo plano, sin simular
                        // nada: ver `bar_hinge::intermediate_fold_ceiling`.
                        let tope = engine::bar_hinge::intermediate_fold_ceiling(&view.cp);
                        let total =
                            view.cp.creases.iter().filter(|c| c.assignment.is_fold()).count();
                        crate::elastic_notice::ElasticKind::Crossings {
                            cruces: cruces.len(),
                            tope,
                            total,
                        }
                    };
                    // Y si el afinado calculo algo y no lo adopto, se DICE. Es
                    // la diferencia entre «no hacia falta» y «se calculo una
                    // mejora y se tiro»: ver `nota_del_afinado`.
                    view.elastic = Some(crate::elastic_notice::ElasticNotice {
                        kind,
                        distortion: d,
                        refinement_note: nota_del_afinado(view.session.last_refinement()),
                    });
                }
            }
        }
    }
    refresh_elastic_warning(view, &figure, &mut feedback.0);
    let triangles = &view.session.mesh.triangles;
    let positions: Vec<Vec3> =
        view.session.positions().iter().map(fold_model::engine_to_render).collect();
    let (mut corners, mut normals) = (Vec::new(), Vec::new());
    fold_model::fill_smooth_shaded(
        triangles,
        &positions,
        &view.smooth,
        &mut Vec::new(),
        &mut corners,
        &mut normals,
    );
    if let Some(mesh) = meshes.get_mut(&paper.0) {
        let indices = (0..corners.len() as u32).collect();
        write_paper(mesh, corners, normals, indices);
    }
}

/// Pone en la barra de estado el aviso elástico que corresponde AHORA al veredicto de la figura
/// plana (ver `elastic_notice`), sin pisar un rechazo ni un aviso ajeno.
fn refresh_elastic_warning(
    view: &mut PhysicsView,
    figure: &crate::final_figure::FinalFigureRes,
    feedback: &mut crate::editor::BuildFeedback,
) {
    use crate::editor::BuildFeedback;
    let Some(notice) = &view.elastic else {
        return;
    };
    let flat = crate::elastic_notice::flat_verdict(&figure.state, figure.current_hash);
    let texto = crate::elastic_notice::elastic_text(notice, flat, figure.drives);
    if texto == view.elastic_shown {
        return;
    }
    let ours =
        matches!(&*feedback, BuildFeedback::Warning(w) if Some(w) == view.elastic_shown.as_ref());
    let free = ours
        || (view.elastic_shown.is_none()
            && !matches!(
                &*feedback,
                BuildFeedback::Rejected(_)
                    | BuildFeedback::EditNote(_)
                    | BuildFeedback::NeedsAssignment
            ));
    if free {
        match &texto {
            Some(t) => *feedback = BuildFeedback::Warning(t.clone()),
            None => *feedback = BuildFeedback::Idle,
        }
    }
    view.elastic_shown = texto;
}

/// Anillo del gizmo de rotación de la crease seleccionada (si la selección es
/// exactamente una crease plegable y su geometría actual no es degenerada).
fn selected_hinge_arc(
    model: &FoldModel,
    selection: &SelectionState,
    positions: &[Vec3],
) -> Option<(usize, HingeArc)> {
    let crease = selection.single_selected_crease()?;
    let c = &model.cp.creases[crease];
    if !c.assignment.is_fold() {
        return None;
    }
    let (p0, p1) = (positions[c.v0], positions[c.v1]);
    let radius = ((p1 - p0).length() * ARC_RADIUS_FACTOR).max(ARC_MIN_RADIUS);
    gizmo_arc::hinge_arc(p0, p1, radius).map(|arc| (crease, arc))
}

/// Elemento pickable bajo un rayo (misma escena que usa la selección).
fn pick_under_cursor(ray: &PickRay, model: &FoldModel) -> Option<PickTarget> {
    let positions = model.current_positions();
    let creases = model.foldable_creases();
    let scene = PickScene { positions: &positions, creases: &creases, triangles: &model.triangles };
    picking::pick(ray, &scene, PICK_RADII)
}

/// Gestos de interacción con LMB. Prioridad de captura en el press:
/// slider → anillo del gizmo → vértice seleccionado. Semántica:
/// - Slider (2.4): la x del cursor fija la fracción de plegado (posición en
///   la trayectoria validada, interpolando entre frames).
/// - Arco (2.3): cada impacto sobre el plano del anillo aporta un δángulo
///   firmado que acumula el ángulo diédrico OBJETIVO de la crease, acotado al
///   rango de la trayectoria y materializado vía lookup inverso (NUNCA
///   rotaciones libres sobre transforms).
/// - Vértice (2.4): el delta del cursor se convierte a delta 3D en el plano
///   de vista y pasa por `project_to_valid_configuration`; el estado devuelto
///   (garantizado válido, con frenado por colisión ya aplicado) se adopta.
#[allow(clippy::too_many_arguments)]
fn interaction_input(
    preset: Res<PresetRes>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    ui_hover: Res<ui::UiHoverRes>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut model: ResMut<FoldModelRes>,
    selection: Res<SelectionRes>,
    mut gesture: ResMut<GestureRes>,
    mut feedback: ResMut<DragFeedbackRes>,
    mut highlight: ResMut<CollisionHighlightRes>,
    transition: Res<ViewTransitionRes>,
    mut history: ResMut<HistoryRes>,
    mut drag: ResMut<LeftDragRes>,
    figure: Res<crate::final_figure::FinalFigureRes>,
    tools: Res<FoldToolsRes>,
) {
    // Vista 2D o transición en curso: sin gestos (solo lectura del patrón).
    // Con la pista al mando el modelo rígido está oculto: nada que agarrar.
    if !transition.0.is_settled_3d() || figure.drives {
        return;
    }
    if buttons.just_released(MouseButton::Left) {
        if !matches!(gesture.0, ActiveGesture::None) {
            gesture.0 = ActiveGesture::None;
            // Fin del gesto: la advertencia de colisión muere con él (2.5) y
            // el gesto COMPLETADO registra UNA entrada de historial (2.7).
            highlight.0.clear();
            history.0.push_if_changed(model.0.snapshot());
        }
        return;
    }
    let (camera, camera_transform) = *camera;
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let Some(ray) = pick_ray_at(camera, camera_transform, cursor) else {
        return;
    };
    let pointer = pointer_state(&buttons, &keys);

    // Inicio de gesto: mismo gate que la selección (LMB sin Alt ni MMB) para
    // no competir con los gestos de cámara de ningún preset. Un click sobre
    // la UI (panel/menú/ventana egui) es de la UI: no inicia gestos en la
    // escena que queda detrás (ver `ui::UiHoverRes`).
    if buttons.just_pressed(MouseButton::Left)
        && !tools.hand
        && input_map::gesture_start_allowed(preset.0, pointer)
        && !ui_hover.0
    {
        // (El slider de plegado ya no vive en la escena: es `ui::fold_bar`.)
        // 2. Anillo del gizmo de rotación de la crease seleccionada.
        let positions = model.0.current_positions();
        if let Some((crease, arc)) = selected_hinge_arc(&model.0, &selection.0, &positions) {
            if gizmo_arc::ring_pick_distance(&ray, &arc, ARC_SEGMENTS) <= ARC_PICK_TOLERANCE {
                if let Some(hit) = gizmo_arc::ray_plane_hit(&ray, arc.center, arc.axis) {
                    gesture.0 = ActiveGesture::Arc {
                        crease,
                        target_angle: model.0.current_fold_state().fold_angles[crease],
                        last_hit: hit,
                    };
                    drag.claimed_by_gesture = true;
                    feedback.0 = None;
                    return;
                }
            }
        }
        // 3. Vértice YA seleccionado bajo el cursor: drag proyectado. El
        //    estado de partida debe estar sobre la variedad: snap del
        //    scrubbing interpolado al frame exacto más cercano.
        if let Some(PickTarget::Vertex(v)) = pick_under_cursor(&ray, &model.0) {
            if selection.0.is_selected(PickTarget::Vertex(v)) {
                model.0.ensure_exact_drag_start();
                gesture.0 =
                    ActiveGesture::VertexDrag { vertex: v, last_cursor: cursor, collided: false };
                drag.claimed_by_gesture = true;
                feedback.0 = None;
            }
        }
        return;
    }

    // Continuación del gesto activo.
    if !buttons.pressed(MouseButton::Left) {
        return;
    }
    match gesture.0 {
        ActiveGesture::None => {}
        ActiveGesture::Slider => {
            let track = fold_fraction::slider_track(window.width(), window.height());
            let fraction = fold_fraction::slider_drag_fraction(&track, cursor.x);
            if (fraction - model.0.fraction()).abs() > 1e-9 {
                model.0.set_fraction(fraction);
            }
        }
        ActiveGesture::Arc { crease, target_angle, last_hit } => {
            let positions = model.0.current_positions();
            let c = &model.0.cp.creases[crease];
            let (p0, p1) = (positions[c.v0], positions[c.v1]);
            let radius = ((p1 - p0).length() * ARC_RADIUS_FACTOR).max(ARC_MIN_RADIUS);
            let Some(arc) = gizmo_arc::hinge_arc(p0, p1, radius) else {
                return;
            };
            let Some(hit) = gizmo_arc::ray_plane_hit(&ray, arc.center, arc.axis) else {
                return;
            };
            let delta = gizmo_arc::drag_delta_angle(arc.axis, arc.center, last_hit, hit) as f64;
            let (new_target, new_position) = {
                let frames = &model.0.trajectory.frames;
                let dir = gizmo_arc::fold_direction_sign(frames, crease);
                let (lo, hi) = gizmo_arc::crease_angle_range(frames, crease);
                let target = (target_angle + dir * delta).clamp(lo, hi);
                (target, gizmo_arc::position_for_crease_angle(frames, crease, target))
            };
            if (new_position - model.0.position()).abs() > 1e-12 {
                model.0.set_position(new_position);
            }
            gesture.0 = ActiveGesture::Arc { crease, target_angle: new_target, last_hit: hit };
        }
        ActiveGesture::VertexDrag { vertex, last_cursor, collided } => {
            if cursor.distance(last_cursor) < DRAG_MIN_CURSOR_PX {
                return;
            }
            let Some(prev_ray) = pick_ray_at(camera, camera_transform, last_cursor) else {
                return;
            };
            let forward = *camera_transform.forward();
            let anchor = model.0.current_positions()[vertex];
            let Some(delta) = drag::view_plane_delta(&prev_ray, &ray, anchor, forward) else {
                gesture.0 = ActiveGesture::VertexDrag { vertex, last_cursor: cursor, collided };
                return;
            };
            match drag::apply_vertex_drag(&mut model.0, vertex, delta, &ProjectionConfig::default())
            {
                Ok(outcome) => {
                    let mut collided_now = collided;
                    if let Some(fb) = outcome {
                        debug!(
                            "drag proyectado: achieved_ratio {:.3}, residuo {:.2e}",
                            fb.achieved_ratio, fb.loop_residual
                        );
                        // 2.5: alimenta el resaltado de caras con la
                        // advertencia (o su ausencia) de ESTE paso.
                        highlight.0.observe(fb.collision);
                        if let Some((a, b)) = fb.collision {
                            // El frenado ya viene aplicado del engine; aquí
                            // solo se avisa (una vez por gesto), sin empujar
                            // más allá.
                            if !collided_now {
                                warn!("frenado por colisión inminente entre las caras {a} y {b}");
                            }
                            collided_now = true;
                        }
                        feedback.0 = Some(fb);
                    }
                    gesture.0 = ActiveGesture::VertexDrag {
                        vertex,
                        last_cursor: cursor,
                        collided: collided_now,
                    };
                }
                Err(err) => {
                    warn!("proyección rechazada: {err}");
                    // El gesto termina abortado: lo avanzado hasta aquí es un
                    // gesto completado a efectos de historial.
                    gesture.0 = ActiveGesture::None;
                    highlight.0.clear();
                    history.0.push_if_changed(model.0.snapshot());
                }
            }
        }
    }
}

/// Normaliza el delta vertical de la rueda a "líneas" (los trackpads
/// reportan píxeles; ver [`PIXELS_PER_LINE`]). Única conversión, compartida
/// por el plegado por rueda (4.3) y el zoom de Ctrl+rueda.
fn scroll_lines(scroll: &AccumulatedMouseScroll) -> f32 {
    match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / PIXELS_PER_LINE,
    }
}

/// Lee el estado real de botones/modificadores para `input_map`.
fn pointer_state(buttons: &ButtonInput<MouseButton>, keys: &ButtonInput<KeyCode>) -> PointerState {
    PointerState {
        left: buttons.pressed(MouseButton::Left),
        middle: buttons.pressed(MouseButton::Middle),
        right: buttons.pressed(MouseButton::Right),
        shift: keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight),
        alt: keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight),
        ctrl: keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight),
    }
}

/// (fov_y, aspecto) de la proyección de la cámara. `pub(crate)`: lo reutiliza
/// el adaptador del editor (4.1) para encuadrar su cámara cenital.
pub(crate) fn perspective_params(projection: &Projection) -> (f32, f32) {
    match projection {
        Projection::Perspective(p) => (p.fov, p.aspect_ratio),
        _ => (FALLBACK_FOV, FALLBACK_ASPECT),
    }
}

/// Traduce ratón/teclado a operaciones del controlador de cámara puro.
#[allow(clippy::too_many_arguments)]
fn camera_input(
    preset: Res<PresetRes>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    step: Res<CursorStepRes>,
    scroll: Res<AccumulatedMouseScroll>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform, &Projection)>,
    mut orbit: ResMut<OrbitRes>,
    model: Res<FoldModelRes>,
    selection: Res<SelectionRes>,
    gesture: Res<GestureRes>,
    transition: Res<ViewTransitionRes>,
    ui_hover: Res<ui::UiHoverRes>,
    (paper, meshes): (Res<PaperMesh>, Res<Assets<Mesh>>),
    mut held: ResMut<PaperGrabRes>,
    mut tools: ResMut<FoldToolsRes>,
) {
    // De quién es la pulsación se decide al pulsar y vale hasta soltar: un arrastre que empieza en
    // el papel no se corta al pasar sobre un panel, ni uno que empieza en un panel gira el papel.
    const BUTTONS: [MouseButton; 3] = [MouseButton::Left, MouseButton::Middle, MouseButton::Right];
    if buttons.any_just_pressed(BUTTONS) {
        *held = PaperGrabRes { grab: None, from_ui: ui_hover.0 };
    } else if !buttons.any_pressed(BUTTONS) && (held.grab.is_some() || held.from_ui) {
        *held = PaperGrabRes::default();
    }
    // Fuera de la vista 3D asentada la cámara la conduce `view_toggle`
    // (cenital fija en 2D, interpolada durante la transición).
    if !transition.0.is_settled_3d() {
        return;
    }
    let (camera, camera_transform, projection) = *camera;
    let (fov_y, aspect) = perspective_params(projection);
    let pointer = pointer_state(&buttons, &keys);
    // El papel que SE VE, sea quien sea quien lo mueva: modelo rígido, física o pista.
    let shape = || meshes.get(&paper.0).map(PaperShape::of_mesh).unwrap_or_default();
    let ray = || cursor_pick_ray(camera, camera_transform, &window);

    // Arrastres según el preset activo (suspendidos durante un gesto de
    // interacción: mover la cámara bajo un arrastre del gizmo lo rompería).
    let action = input_map::viewer_drag(preset.0, pointer, tools.hand);
    if action != CameraDragAction::None
        && !held.from_ui
        && step.delta != Vec2::ZERO
        && matches!(gesture.0, ActiveGesture::None)
    {
        let center = orbit.0.target;
        let grab = *held.grab.get_or_insert_with(|| {
            Grab::new(&shape(), ray().as_ref()).unwrap_or(Grab {
                center,
                radius: 1.0,
                point: center,
            })
        });
        match action {
            CameraDragAction::Orbit => {
                let px = orbit.0.world_per_px(grab.center, window.height(), fov_y);
                orbit.0.turn(step.delta, grab.center, grab.radians_per_px(px));
            }
            CameraDragAction::Pan => {
                orbit.0.pan(step.delta, grab.point, window.height(), fov_y);
            }
            CameraDragAction::ZoomDrag => {
                // Zoom por arrastre vertical (Maya): ancla en el centro del papel.
                orbit.0.zoom_about(grab.center, -step.delta.y * 0.02, ZOOM_SPEED);
            }
            CameraDragAction::None => {}
        }
    }
    // La rueda y las teclas, con el ratón sobre la interfaz, son de la interfaz; el botón de
    // encuadrar de la barra se pulsa justo ahí.
    let fit = tools.fit;
    if fit {
        tools.fit = false;
    }
    if ui_hover.0 && !fit {
        return;
    }

    // Rueda: desde 4.3 la rueda "a secas" pliega (`fold_scroll`); aquí solo
    // se atiende la variante Zoom (Ctrl+rueda), con el zoom-to-cursor intacto
    // por dentro: el anchor es el impacto del rayo del cursor contra la malla
    // (Möller–Trumbore) y, si no hay impacto, el punto bajo el cursor sobre
    // el plano perpendicular a la vista que pasa por el target. La decisión
    // rueda→acción tiene UNA definición (`input_map::scroll_action`).
    if let input_map::ScrollAction::Zoom(lines) =
        input_map::scroll_action(preset.0, pointer, if fit { 0.0 } else { scroll_lines(&scroll) })
    {
        let anchor = ray()
            .and_then(|ray| shape().hit(&ray))
            .unwrap_or_else(|| plane_anchor(&orbit.0, camera, camera_transform, &window));
        orbit.0.zoom_about(anchor, lines, ZOOM_SPEED);
    }

    // F: encuadra la selección si existe; si no, el modelo completo.
    if fit || keys.just_pressed(KeyCode::KeyF) {
        let positions = model.0.current_positions();
        let selected: Vec<Vec3> = selection_points(&selection.0, &model.0.cp, &positions);
        // Sin selección se encuadra el papel entero, y de paso se endereza la vista.
        let points = if selected.is_empty() {
            orbit.0.level();
            let visible = shape().points();
            if visible.is_empty() {
                positions
            } else {
                visible
            }
        } else {
            selected
        };
        orbit.0.frame_points(&points, fov_y, aspect, 0.5);
    }
}

/// Rayo de picking que pasa por una posición de ventana, en espacio mundo.
/// `pub(crate)`: lo reutiliza el editor (4.1) para proyectar el cursor sobre
/// el plano del papel.
pub(crate) fn pick_ray_at(
    camera: &Camera,
    camera_transform: &GlobalTransform,
    position: Vec2,
) -> Option<PickRay> {
    let ray = camera.viewport_to_world(camera_transform, position).ok()?;
    Some(PickRay { origin: ray.origin, dir: *ray.direction })
}

/// Rayo de picking bajo el cursor, en espacio mundo.
fn cursor_pick_ray(
    camera: &Camera,
    camera_transform: &GlobalTransform,
    window: &Window,
) -> Option<PickRay> {
    pick_ray_at(camera, camera_transform, window.cursor_position()?)
}

/// Puntos de mundo de la selección actual (vértices + extremos de creases).
fn selection_points(
    selection: &SelectionState,
    cp: &engine::cp::CreasePattern,
    positions: &[Vec3],
) -> Vec<Vec3> {
    let mut points = Vec::new();
    for target in selection.iter() {
        match target {
            PickTarget::Vertex(v) => points.push(positions[v]),
            PickTarget::Crease(c) => {
                let crease = &cp.creases[c];
                points.push(positions[crease.v0]);
                points.push(positions[crease.v1]);
            }
        }
    }
    points
}

/// Punto de mundo bajo el cursor a la profundidad del target (fallback del
/// zoom-to-cursor cuando el rayo no impacta la malla).
fn plane_anchor(
    orbit: &OrbitState,
    camera: &Camera,
    camera_transform: &GlobalTransform,
    window: &Window,
) -> Vec3 {
    let Some(ray) = cursor_pick_ray(camera, camera_transform, window) else {
        return orbit.target;
    };
    let forward = camera_transform.forward();
    let denom = ray.dir.dot(*forward);
    if denom.abs() < 1e-6 {
        return orbit.target;
    }
    let t = (orbit.target - ray.origin).dot(*forward) / denom;
    if t.is_finite() && t > 0.0 {
        ray.origin + ray.dir * t
    } else {
        orbit.target
    }
}

/// Único punto que escribe el `Transform` de la cámara (desde el estado puro).
fn sync_camera_transform(orbit: Res<OrbitRes>, mut cameras: Query<&mut Transform, With<Camera3d>>) {
    for mut transform in &mut cameras {
        *transform = Transform::from_translation(orbit.0.eye()).with_rotation(orbit.0.rotation());
    }
}

/// Actualiza el hover con el rayo del cursor y aplica los clicks de selección
/// (Shift = multiselección; click en vacío deselecciona). Toda la semántica
/// vive en `picking`/`selection`; aquí solo se traduce el input.
#[allow(clippy::too_many_arguments)]
fn update_picking(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    preset: Res<PresetRes>,
    ui_hover: Res<ui::UiHoverRes>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    model: Res<FoldModelRes>,
    mut selection: ResMut<SelectionRes>,
    gesture: Res<GestureRes>,
    transition: Res<ViewTransitionRes>,
    drag: Res<LeftDragRes>,
    figure: Res<crate::final_figure::FinalFigureRes>,
) {
    // Durante un gesto de interacción el cursor está "ocupado": ni hover ni
    // clicks de selección (evita deseleccionar la crease al agarrar su gizmo).
    // En vista 2D o transición tampoco hay picking (solo lectura), pero la
    // SELECCIÓN existente se conserva intacta. Con el cursor sobre la UI de
    // egui tampoco: ese click y ese hover son de la UI, no de la escena que
    // queda detrás.
    if !matches!(gesture.0, ActiveGesture::None)
        || !transition.0.is_settled_3d()
        || ui_hover.0
        || figure.drives
    {
        if selection.0.hovered().is_some() {
            selection.0.set_hover(None);
        }
        return;
    }
    let (camera, camera_transform) = *camera;
    let target = cursor_pick_ray(camera, camera_transform, &window)
        .and_then(|ray| pick_under_cursor(&ray, &model.0));
    selection.0.set_hover(target);

    // La selección ocurre al SOLTAR, no al pulsar (5.8): hasta que el botón no
    // se suelta no se sabe si el gesto fue un click o un arrastre, y un arrastre
    // ya giró la cámara y no puede además seleccionar. El precio es unos
    // milisegundos de latencia —imperceptibles— y a cambio el botón izquierdo
    // sirve para las dos cosas sin ningún modo que armar.
    let pointer = pointer_state(&buttons, &keys);
    if buttons.just_released(MouseButton::Left)
        && !drag.claimed_by_gesture
        && input_map::click_selects(preset.0, pointer, drag.travel)
    {
        // Multiselección con Ctrl, no con Shift: Shift+arrastre panea desde 5.8.
        selection.0.click(target, pointer.ctrl);
    }
}

/// Color de una crease según su estado de interacción.
/// Longitud del trazo y del hueco (unidades de mundo) del valle discontinuo.
const VALLEY_DASH: f32 = 0.06;
const VALLEY_GAP: f32 = 0.04;

/// Dibuja un pliegue. El VALLE va discontinuo y la montaña continua: el patrón de trazo distingue
/// los dos sin depender del rojo y el azul (accesibilidad, guía §3.4). Los demás, continuos.
pub(crate) fn crease_line<Config: bevy::gizmos::config::GizmoConfigGroup>(
    gizmos: &mut Gizmos<Config>,
    assignment: engine::cp::CreaseAssignment,
    a: Vec3,
    b: Vec3,
    color: Color,
) {
    if assignment == engine::cp::CreaseAssignment::Valley {
        for (p, q) in crate::appearance::dash_segments(a, b, VALLEY_DASH, VALLEY_GAP) {
            gizmos.line(p, q, color);
        }
    } else {
        gizmos.line(a, b, color);
    }
}

fn crease_color(base: [f32; 3], hovered: bool, selected: bool) -> Color {
    if hovered {
        Color::srgb(1.0, 0.9, 0.2)
    } else if selected {
        Color::srgb(1.0, 0.55, 0.1)
    } else {
        Color::srgb(base[0], base[1], base[2])
    }
}

/// Dibuja creases (montaña/valle/borde con colores distintos) y vértices,
/// con highlight de hover (amarillo) y selección (naranja), más el anillo del
/// gizmo de rotación de la crease seleccionada (2.3), el slider de % de
/// plegado, la barra de feedback de `achieved_ratio` del drag (2.4) y el
/// resaltado rojo de las caras en colisión inminente (2.5). Con la vista 2D
/// activa (2.6) dibuja el patrón plano con la MISMA convención de colores
/// montaña/valle y oculta los controles de plegado (gizmo, slider, barra).
#[allow(clippy::too_many_arguments)]
fn draw_overlay(
    model: Res<FoldModelRes>,
    physics: Res<PhysicsSessionRes>,
    selection: Res<SelectionRes>,
    gesture: Res<GestureRes>,
    feedback: Res<DragFeedbackRes>,
    highlight: Res<CollisionHighlightRes>,
    transition: Res<ViewTransitionRes>,
    editor_mode: Res<EditorModeRes>,
    diag: Res<crate::fold_diagnosis::FoldDiagnosisRes>,
    editor_doc: Res<crate::editor_ui::EditorDocumentRes>,
    editor_selection: Res<crate::editor_ui::EditorSelectionRes>,
    figure: Res<crate::final_figure::FinalFigureRes>,
    mut gizmos: Gizmos,
    mut pattern: Gizmos<crate::pattern_lines::PatternGizmos>,
) {
    // Con la FIGURA FINAL a la vista, las líneas de pliegue del modelo animado (que sigue
    // oculto debajo) serían un patrón fantasma encima de otra forma.
    if figure.displayed || figure.drives {
        return;
    }
    // Las líneas de pliegue van SOLO en el anverso, levantadas una fracción del grosor sobre
    // sus hojas y con prueba de profundidad real (`PatternLines`): ya no se adelantan hacia el
    // ojo, que las sacaba por delante de las capas que las cubren y desde los dos lados.
    // Con el MODO EDITOR activo (4.1) el overlay del documento plegable se
    // suprime entero (creases, vértices, slider): la escena es la del editor
    // (`editor_ui::draw_editor` — papel del sketch, rejilla y trazos).
    if editor_mode.0 {
        return;
    }
    // Con la física activa manda ELLA: se dibujan las líneas de pliegue de SU
    // patrón, en SUS posiciones, para que el patrón viaje con el papel. Si se
    // tomara el `FoldModel` se vería un patrón fantasma —estático, detrás y de
    // otro documento— porque el modelo rígido no se entera de que la física está
    // moviendo la malla.
    if let Some(view) = physics.0.as_ref() {
        let positions: Vec<Vec3> =
            view.session.positions().iter().map(fold_model::engine_to_render).collect();
        // DIAGNÓSTICO (2a): con él activo, cada pliegue se pinta por lo que HACE
        // frente a lo que pide el mando. Ver `crate::fold_diagnosis`.
        let estado: std::collections::HashMap<usize, engine::diagnostics::FoldStatus> =
            if diag.enabled {
                crate::fold_diagnosis::current_diagnoses(&physics)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|d| (d.crease, d.status))
                    .collect()
            } else {
                std::collections::HashMap::new()
            };
        // ENLACE desde el patrón (2c): los trazos seleccionados en el editor.
        let trazos: Vec<crate::crease_link::PaperSegment> = editor_selection
            .0
            .selected()
            .iter()
            .filter_map(|&id| match editor_doc.0.element(id)?.kind {
                editor_core::document::ElementKind::Crease { p1, p2, .. } => Some((p1, p2)),
                _ => None,
            })
            .collect();
        let lado = editor_doc.0.paper_size();
        for (k, crease) in view.cp.creases.iter().enumerate() {
            let Some(base) = fold_model::crease_base_color(crease.assignment) else {
                continue;
            };
            let (pa, pb) =
                (view.cp.vertices[crease.v0].position, view.cp.vertices[crease.v1].position);
            let (a, b) = ((pa.x, pa.y), (pb.x, pb.y));
            let con_foco = diag.focus.is_some_and(|f| f.diagnosis.crease == k);
            let color = if con_foco {
                Color::WHITE
            } else if !trazos.is_empty()
                && crate::fold_diagnosis::on_selected_stroke(a, b, &trazos, lado)
            {
                Color::srgb(0.2, 0.85, 1.0)
            } else if let Some(&s) = estado.get(&k) {
                let c = crate::fold_diagnosis::status_color(s, base);
                Color::srgb(c[0], c[1], c[2])
            } else {
                crease_color(base, false, false)
            };
            let (a, b) = view.pattern_lines.segment(k, crease.v0, crease.v1, &positions);
            crease_line(&mut pattern, crease.assignment, a, b, color);
        }
        return;
    }
    // Posiciones de RENDER: mezcladas con el layout 2D durante la transición.
    let positions = display_positions(&model.0, &transition.0);
    // Los controles de plegado solo existen asentado en 3D (la vista 2D es de
    // solo lectura y durante la transición no hay interacción que reflejar).
    let controls_visible = transition.0.is_settled_3d();
    for (i, crease) in model.0.cp.creases.iter().enumerate() {
        let Some(base) = fold_model::crease_base_color(crease.assignment) else {
            continue;
        };
        let target = PickTarget::Crease(i);
        let hovered = selection.0.hovered() == Some(target);
        let selected = selection.0.is_selected(target);
        let color = crease_color(base, hovered, selected);
        let (a, b) = model.0.pattern_lines.segment(i, crease.v0, crease.v1, &positions);
        crease_line(&mut pattern, crease.assignment, a, b, color);
    }
    for (i, p) in positions.iter().enumerate() {
        let target = PickTarget::Vertex(i);
        let hovered = selection.0.hovered() == Some(target);
        let selected = selection.0.is_selected(target);
        let (radius, color) = if hovered {
            (VERTEX_GIZMO_RADIUS * 1.8, Color::srgb(1.0, 0.9, 0.2))
        } else if selected {
            (VERTEX_GIZMO_RADIUS * 1.5, Color::srgb(1.0, 0.55, 0.1))
        } else {
            (VERTEX_GIZMO_RADIUS, Color::srgb(0.15, 0.15, 0.15))
        };
        gizmos.sphere(*p, radius, color);
    }

    // Gizmo de rotación restringido al eje de la bisagra: anillo perpendicular
    // a la crease seleccionada, resaltado mientras se arrastra.
    if !controls_visible {
        return;
    }
    if let Some((crease, arc)) = selected_hinge_arc(&model.0, &selection.0, &positions) {
        let active = matches!(gesture.0, ActiveGesture::Arc { crease: c, .. } if c == crease);
        let color = if active { Color::srgb(1.0, 0.85, 0.15) } else { Color::srgb(0.25, 0.8, 0.8) };
        gizmos.linestrip(gizmo_arc::ring_points(&arc, ARC_SEGMENTS), color);
    }

    // NOTA (no reponerlo aquí): el slider de plegado vivía en COORDENADAS DE
    // MUNDO y por tanto giraba y se alejaba con el papel — un mando de interfaz
    // que viaja con el modelo es justo lo que nadie espera. Ahora es una barra
    // fija de egui (`ui::fold_bar`), que además sirve a los dos motores (rígido
    // y física) con el mismo gesto.

    // Feedback del drag proyectado: barra vertical sobre el vértice arrastrado
    // cuya longitud es el achieved_ratio (verde = delta factible, rojo =
    // infactible).
    if let (ActiveGesture::VertexDrag { vertex, .. }, Some(fb)) = (gesture.0, feedback.0) {
        let p = positions[vertex];
        let ratio = fb.achieved_ratio as f32;
        let base = p + Vec3::Y * (VERTEX_GIZMO_RADIUS * 3.0);
        gizmos.line(base, base + Vec3::Y * RATIO_BAR_LENGTH, Color::srgb(0.3, 0.3, 0.3));
        gizmos.line(
            base,
            base + Vec3::Y * (RATIO_BAR_LENGTH * ratio),
            Color::srgb(1.0 - ratio, ratio, 0.15),
        );
    }

    // 2.5: resaltado en rojo de las DOS caras en colisión inminente mientras
    // el engine mantenga la advertencia (el frenado ya viene aplicado del
    // engine; esto solo lo visualiza). Contorno + diagonales al centroide,
    // distinguible desde cualquier ángulo.
    // Es rojo de colisión: por defecto NO se pinta (decisión: ningún rojo de traspaso o contacto
    // salvo la marca de diagnóstico «Resaltar los cruces», desactivada de serie).
    let highlighted = highlight.0.highlighted().filter(|_| figure.mark_penetration);
    if let Some((face_a, face_b)) = highlighted {
        let red = Color::srgb(1.0, 0.1, 0.1);
        for face in [face_a, face_b] {
            let Some(f) = model.0.cp.faces.get(face) else {
                continue;
            };
            let outline = collision_feedback::face_outline(&f.vertices, &positions);
            if outline.len() < 2 {
                continue;
            }
            let centroid =
                outline[..outline.len() - 1].iter().sum::<Vec3>() / (outline.len() - 1) as f32;
            for p in &outline[..outline.len() - 1] {
                gizmos.line(*p, centroid, red);
            }
            gizmos.linestrip(outline, red);
        }
    }
}

/// Lo que hay que AÑADIR al aviso cuando el afinado en segundo plano no llegó a
/// adoptar su resultado.
///
/// `None` cuando no hay nada que contar: o no se afinó, o se afinó y entró —y en
/// ese caso el porcentaje que ya se enseña ES el bueno—.
///
/// Existe porque el afinado corre en segundo plano y puede tirar su propio
/// trabajo. El caso que lo motivó —el waterbomb 5×5 y el 6×6, descartados por un
/// margen relativo pese a mejorar de verdad— ya no ocurre: esa puerta se cambió
/// por `engine::physics::band_is_worth_adopting`. Pero quedan dos formas de
/// terminar sin adoptar —reparar las imágenes sucias puede dejar la banda peor
/// que el recorrido que había, y puede no quedar ninguna limpia—, y en las dos
/// el usuario paga el cómputo, ve el número de partida, y sin esto no tendría
/// forma de saber que se intentó.
fn nota_del_afinado(desenlace: Option<engine::physics::RefinementOutcome>) -> Option<String> {
    use engine::physics::RefinementOutcome as R;
    match desenlace? {
        R::Adopted { .. } => None,
        R::NotWorthIt { mejor, .. } => Some(format!(
            " Se intento afinar el recorrido en segundo plano y se llego a un {:.0} % de estirado, pero la mejora no basto para sustituir al recorrido que ya habia, asi que se descarto.",
            mejor * 100.0
        )),
        R::NoCleanBand { .. } => Some(
            " Se intento afinar el recorrido en segundo plano y no se pudo usar nada: las formas intermedias que salian atravesaban el papel."
                .to_string(),
        ),
    }
}

#[cfg(test)]
mod afinado_tests {
    use super::nota_del_afinado;
    use engine::physics::RefinementOutcome;

    /// GARANTIZA que un afinado que calcula una mejora y la descarta NO lo hace
    /// en silencio, y que dice a cuánto llegó.
    ///
    /// Sin esta línea el usuario paga el segundo plano —catorce segundos en el
    /// waterbomb 5×5, veintiuno en el 6×6—, ve el número de partida, y no tiene
    /// forma de saber que se intentó siquiera.
    #[test]
    fn una_mejora_descartada_se_cuenta_y_dice_a_cuanto_llego() {
        let nota =
            nota_del_afinado(Some(RefinementOutcome::NotWorthIt { antes: 0.1295, mejor: 0.1144 }))
                .expect("una mejora descartada tiene algo que contar");
        assert!(
            nota.contains("11 %"),
            "la nota debe decir a cuánto llegó el afinado; dice: {nota}"
        );
    }

    /// GARANTIZA que no se cuenta lo que no hace falta contar: si la banda entró,
    /// el número que ya se enseña ES el bueno, y añadir explicaciones sobre el
    /// que había sería ruido.
    #[test]
    fn un_afinado_que_entra_no_anade_coletilla() {
        assert!(nota_del_afinado(Some(RefinementOutcome::Adopted {
            antes: 0.1155,
            despues: 0.0238,
        }))
        .is_none());
        assert!(nota_del_afinado(None).is_none());
    }

    /// GARANTIZA que el otro fracaso también se cuenta, y que se distingue: una
    /// banda que no se pudo usar porque el papel se atravesaba no es lo mismo
    /// que una que mejoró poco.
    #[test]
    fn una_banda_que_se_atraviesa_se_cuenta_aparte() {
        let nota = nota_del_afinado(Some(RefinementOutcome::NoCleanBand { antes: 0.1181 }))
            .expect("no poder usar nada también hay que decirlo");
        assert!(!nota.contains("no basto"), "no es el mismo motivo: {nota}");
    }
}

/// La copia que dice «el 3D en memoria sale de ESTE documento» (`Built3dRes`)
/// tiene que morir en CADA camino que sustituye el modelo o la sesión de física
/// sin tocar el documento del editor. Si no, «Simular en 3D» enseñaría el
/// preset en vez del patrón del usuario.
///
/// Cada test corre el SISTEMA REAL con un `World` mínimo, no una réplica: lo que
/// se prueba es que el sistema invalida, no que un helper lo haga.
#[cfg(test)]
mod built_invalidation_tests {
    use super::*;
    use crate::build_task::{BuildRequest, Built3dRes, ForeignModel};
    use crate::editor::BuildFeedback;
    use crate::fold_model::MIURA_3X3_JSON;
    use crate::presets::PredefinedShape;
    use bevy::ecs::system::RunSystemOnce;
    use editor_core::document::EditorDocument;

    fn miura_model() -> FoldModel {
        FoldModel::from_json(MIURA_3X3_JSON).expect("el fixture debe resolver")
    }

    /// Mundo mínimo para los sistemas que sustituyen el modelo 3D: vista 3D
    /// asentada, sin gesto, un candidato, y el 3D anotado como «construido».
    fn world() -> World {
        let mut world = World::new();
        let model = miura_model();
        world.insert_resource(HistoryRes(History::new(model.snapshot(), DEFAULT_CAPACITY)));
        world.insert_resource(FoldModelRes(model));
        world.insert_resource(ButtonInput::<KeyCode>::default());
        world.init_resource::<Messages<UiActionMsg>>();
        world.insert_resource(ViewTransitionRes(ViewTransition::new(0.3)));
        world.init_resource::<GestureRes>();
        world.insert_resource(PresetRes(InputPreset::default()));
        world.init_resource::<SelectionRes>();
        world.init_resource::<DragFeedbackRes>();
        world.init_resource::<CollisionHighlightRes>();
        world.init_resource::<FoldAnimationRes>();
        world.init_resource::<PhysicsSessionRes>();
        world.init_resource::<InferenceStateRes>();
        world.init_resource::<InferenceChannelRes>();
        world.insert_resource(OrbitRes(OrbitState::default()));
        let json = serde_json::json!({
            "candidates": [
                { "params": PredefinedShape::Dome.params().to_vec() },
                { "params": PredefinedShape::Bridge.params().to_vec() },
            ]
        })
        .to_string();
        world.insert_resource(CandidatesRes(CandidateSet::from_infer_response(&json)));
        world.spawn((Camera3d::default(), Projection::default()));
        let mut built = Built3dRes::default();
        built.record(EditorDocument::default(), BuildRequest::Rigid, BuildFeedback::Built);
        world.insert_resource(built);
        world
    }

    fn press(world: &mut World, key: KeyCode) {
        world.resource_mut::<ButtonInput<KeyCode>>().press(key);
    }

    /// L19c: Alt+← es «volver a la lista de proyectos» y NO además «un frame atrás» en
    /// el visor 3D (un atajo, una acción).
    #[test]
    fn alt_flecha_izquierda_no_avanza_la_trayectoria_en_el_visor_3d() {
        let mut world = world();
        // Un paso adelante para tener hacia dónde retroceder.
        press(&mut world, KeyCode::ArrowRight);
        world.run_system_once(step_frame).unwrap();
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
        world.resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::ArrowRight);
        let antes = world.resource::<FoldModelRes>().0.snapshot();
        press(&mut world, KeyCode::AltLeft);
        press(&mut world, KeyCode::ArrowLeft);
        world.run_system_once(step_frame).unwrap();
        assert!(
            world.resource::<FoldModelRes>().0.snapshot() == antes,
            "Alt+← no debe retroceder un frame"
        );
        // Control: ← a secas sí retrocede.
        let mut world = world_with_one_step();
        let antes = world.resource::<FoldModelRes>().0.snapshot();
        press(&mut world, KeyCode::ArrowLeft);
        world.run_system_once(step_frame).unwrap();
        assert!(world.resource::<FoldModelRes>().0.snapshot() != antes, "← a secas retrocede");
    }

    fn world_with_one_step() -> World {
        let mut world = world();
        press(&mut world, KeyCode::ArrowRight);
        world.run_system_once(step_frame).unwrap();
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::ArrowRight);
        keys.clear();
        world
    }

    fn still_reusable(world: &World) -> bool {
        world
            .resource::<Built3dRes>()
            .reusable(&EditorDocument::default(), BuildRequest::Rigid)
            .is_some()
    }

    /// CONTROL: un frame sin ninguna tecla no invalida. Sin esto los demás tests
    /// pasarían aunque `still_reusable` estuviera roto.
    #[test]
    fn a_quiet_frame_keeps_the_copy() {
        let mut world = world();
        assert!(still_reusable(&world));
        world.run_system_once(select_predefined_shape).unwrap();
        world.run_system_once(cycle_candidates).unwrap();
        world.run_system_once(physics_mode_toggle).unwrap();
        assert!(still_reusable(&world), "sin entrada no cambia el 3D");
    }

    /// GARANTIZA: con la IA oculta, el arranque solo valida el candidato de
    /// fábrica (Miura 3×3) y no los 24 del VAE.
    #[test]
    fn al_arrancar_sin_ia_solo_se_valida_el_candidato_de_fabrica() {
        assert_eq!(startup_candidates().len(), 1);
        assert_eq!(startup_candidates().discarded_total(), 0);
        assert!(!ai_enabled(), "los sistemas de la IA no corren");
    }

    /// GARANTIZA: las teclas 1/2 (presets) invalidan la copia.
    #[test]
    fn loading_a_preset_invalidates_the_copy() {
        let mut world = world();
        press(&mut world, KeyCode::Digit1);
        world.run_system_once(select_predefined_shape).unwrap();
        assert!(!still_reusable(&world));
        assert_eq!(world.resource::<Built3dRes>().foreign(), Some(ForeignModel::Preset));
    }

    /// GARANTIZA: cambiar de candidato (PageUp/PageDown) invalida la copia.
    #[test]
    fn cycling_candidates_invalidates_the_copy() {
        let mut world = world();
        press(&mut world, KeyCode::PageDown);
        world.run_system_once(cycle_candidates).unwrap();
        assert!(!still_reusable(&world));
        assert_eq!(world.resource::<Built3dRes>().foreign(), Some(ForeignModel::Candidate));
    }

    /// GARANTIZA: un candidato de IA que llega de `/infer` (tecla G) invalida la
    /// copia.
    #[test]
    fn an_inference_response_invalidates_the_copy() {
        let mut world = world();
        let body = serde_json::json!({
            "candidates": [{ "params": PredefinedShape::Dome.params().to_vec() }]
        })
        .to_string();
        world.resource::<InferenceChannelRes>().sender.send(Ok(body)).unwrap();
        world.run_system_once(consume_inference_response).unwrap();
        assert!(!still_reusable(&world));
        assert_eq!(world.resource::<Built3dRes>().foreign(), Some(ForeignModel::Generated));
    }

    /// GARANTIZA: reiniciar la física (F5) invalida la copia: la sesión nueva
    /// descarta el plegado y el afinado de la anterior.
    #[test]
    fn restarting_the_physics_invalidates_the_copy() {
        let mut world = world();
        press(&mut world, KeyCode::F5);
        world.run_system_once(physics_mode_toggle).unwrap();
        assert!(world.resource::<PhysicsSessionRes>().0.is_some(), "la sesión se montó");
        assert!(!still_reusable(&world));
    }

    /// Sesión VIVA sobre un Miura del generador (sus objetivos son los ±0,99·π del editor, así que
    /// la pista del solver SE APLICA: con los del fixture, `rigid_targets_match` la ignoraría) con
    /// `hint` anotado en la vista.
    fn with_live_planar_miura(world: &mut World, hint: engine::physics::RigidHint) {
        let cp = editor_core::generators::miura(4, 4, 0.9, 0.6, 0.5)
            .unwrap()
            .to_crease_pattern()
            .unwrap();
        let session = PhysicsSession::folded_from_pattern_with(
            &cp,
            &PhysicsParams::default(),
            Material::default(),
            engine::physics::RigidHint::Unknown,
        )
        .unwrap();
        assert!(session.trajectory_is_ready(), "el Miura del generador pliega rígido");
        world.resource_mut::<PhysicsSessionRes>().0 =
            Some(PhysicsView::new(session, cp).with_rigid_hint(hint));
    }

    /// GARANTIZA (3.6): F5 sobre una sesión que YA sabe que el solver rígido falló no lo repite.
    /// El Miura SÍ tiene trayectoria rígida: si F5 preguntara otra vez, la sesión nueva la
    /// adoptaría (`trajectory_is_ready`); con la pista guardada se monta por física.
    #[test]
    fn f5_con_sesion_viva_usa_solve_failed() {
        let mut world = world();
        with_live_planar_miura(&mut world, engine::physics::RigidHint::SolveFailed);
        press(&mut world, KeyCode::F5);
        world.run_system_once(physics_mode_toggle).unwrap();
        let view = world.resource::<PhysicsSessionRes>().0.as_ref().unwrap();
        assert!(!view.session.trajectory_is_ready(), "no se volvió a preguntar al solver rígido");
        assert!(view.session.is_building_trajectory(), "se construye por física");
        assert_eq!(view.rigid_hint, engine::physics::RigidHint::SolveFailed, "y la pista sigue");
    }

    /// CONTROL de la anterior: sin pista guardada (la sesión no sabe qué dijo el solver) F5
    /// pregunta, como siempre, y adopta la rígida si la hay. Es el caso en que F5 no se ahorra nada.
    #[test]
    fn f5_con_sesion_que_no_sabe_pregunta_al_solver() {
        let mut world = world();
        with_live_planar_miura(&mut world, engine::physics::RigidHint::Unknown);
        press(&mut world, KeyCode::F5);
        world.run_system_once(physics_mode_toggle).unwrap();
        let view = world.resource::<PhysicsSessionRes>().0.as_ref().unwrap();
        assert!(view.session.trajectory_is_ready(), "el Miura tiene rígida y se adopta");
    }

    /// Pone en el mundo el modelo RÍGIDO de un Miura del generador (objetivos ±0,99·π del
    /// editor, como el de un documento real) y SIN sesión de física: el estado de «Simular en 3D»
    /// recién hecho, antes de pulsar F5.
    fn with_planar_miura_model(world: &mut World) {
        let cp = editor_core::generators::miura(4, 4, 0.9, 0.6, 0.5)
            .unwrap()
            .to_crease_pattern()
            .unwrap();
        world.resource_mut::<FoldModelRes>().0 = FoldModel::from_cp(cp).unwrap();
    }

    /// Posiciones de la sesión recién montada al `progress` dado.
    fn positions_at(world: &mut World, progress: f64) -> Vec<nalgebra::Point3<f64>> {
        let view = world.resource_mut::<PhysicsSessionRes>();
        let session = &mut view.into_inner().0.as_mut().unwrap().session;
        assert!(session.trajectory_is_ready(), "el Miura tiene trayectoria rígida");
        session.set_fold_progress(progress);
        session.positions().to_vec()
    }

    /// GARANTIZA (5.A): F5 sin sesión viva sobre el modelo rígido monta la MISMA sesión que antes
    /// (la que pregunta al solver), pero con la trayectoria que el modelo ya tiene.
    #[test]
    fn f5_sin_sesion_monta_la_misma_sesion_que_preguntando_al_solver() {
        let mut world = world();
        with_planar_miura_model(&mut world);
        let cp = world.resource::<FoldModelRes>().0.cp.clone();
        let mut antes = PhysicsSession::folded_from_pattern(
            &cp,
            &PhysicsParams::default(),
            Material::default(),
        )
        .unwrap();
        press(&mut world, KeyCode::F5);
        world.run_system_once(physics_mode_toggle).unwrap();
        for progress in [0.0, 0.37, 1.0] {
            antes.set_fold_progress(progress);
            let ahora = positions_at(&mut world, progress);
            assert_eq!(ahora.as_slice(), antes.positions(), "fotograma al {progress}");
        }
    }

    /// GARANTIZA (5.A): F5 sin sesión viva NO vuelve a resolver el solver rígido: usa la
    /// trayectoria del modelo. Se prueba con una trayectoria ADULTERADA (el doble de grande): si
    /// F5 resolviera, la sesión saldría a tamaño normal.
    #[test]
    fn f5_sin_sesion_usa_la_trayectoria_del_modelo_rigido() {
        let mut w = world();
        with_planar_miura_model(&mut w);
        press(&mut w, KeyCode::F5);
        w.run_system_once(physics_mode_toggle).unwrap();
        let normal = positions_at(&mut w, 0.0);
        let extent = |v: &[nalgebra::Point3<f64>]| v.iter().map(|p| p.x.abs()).fold(0.0, f64::max);

        let mut w = world();
        with_planar_miura_model(&mut w);
        for f in w.resource_mut::<FoldModelRes>().0.trajectory.frames.iter_mut() {
            for p in f.positions.iter_mut() {
                p.coords *= 2.0;
            }
        }
        press(&mut w, KeyCode::F5);
        w.run_system_once(physics_mode_toggle).unwrap();
        let doble = positions_at(&mut w, 0.0);
        assert!(extent(&doble) > 1.9 * extent(&normal), "se usó la trayectoria del modelo");
    }

    /// GARANTIZA (5.A): F5 sobre una sesión viva que ADOPTÓ la trayectoria rígida (la pista no
    /// dice que falló: «Plegar por física» de un patrón que sí pliega rígido) la reutiliza en vez
    /// de preguntar otra vez al solver en el hilo principal. Trayectoria ADULTERADA (doble de
    /// grande): si F5 resolviera, la sesión nueva saldría a tamaño normal.
    #[test]
    fn f5_con_sesion_rigida_viva_reutiliza_su_trayectoria() {
        let extent = |v: &[nalgebra::Point3<f64>]| v.iter().map(|p| p.x.abs()).fold(0.0, f64::max);
        let mut w = world();
        with_live_planar_miura(&mut w, engine::physics::RigidHint::Unknown);
        let normal = positions_at(&mut w, 0.0);
        let mut w = world();
        with_live_planar_miura(&mut w, engine::physics::RigidHint::Unknown);
        let view = w.resource_mut::<PhysicsSessionRes>().into_inner().0.as_mut().unwrap();
        // `frames` es privado: se adultera por su forma serializada (cada punto es [x, y, z]).
        let mut json = serde_json::to_value(view.session.trajectory.as_ref().unwrap()).unwrap();
        for frame in json["frames"].as_array_mut().unwrap() {
            for point in frame.as_array_mut().unwrap() {
                for c in point.as_array_mut().unwrap() {
                    *c = serde_json::json!(c.as_f64().unwrap() * 2.0);
                }
            }
        }
        view.session.trajectory = Some(serde_json::from_value(json).unwrap());
        press(&mut w, KeyCode::F5);
        w.run_system_once(physics_mode_toggle).unwrap();
        let doble = positions_at(&mut w, 0.0);
        assert!(extent(&doble) > 1.9 * extent(&normal), "se reutilizó la trayectoria de la sesión");
    }

    /// GARANTIZA (5.A): una sesión que nace por FÍSICA (recorrido a trozos) nació después de
    /// preguntar al solver rígido y recibir un «no»; la vista lo anota aunque quien la monta no lo
    /// supiera (`Unknown`), y la F5 siguiente no vuelve a preguntar. Con una adoptada, no.
    #[test]
    fn una_sesion_de_fisica_anota_que_el_solver_rigido_ya_dijo_que_no() {
        let cp = engine::cp::CreasePattern::from_json_str(include_str!(
            "../../engine/tests/fixtures/non_rigid.json"
        ))
        .unwrap();
        let fisica = PhysicsSession::folded_from_pattern(
            &cp,
            &PhysicsParams::default(),
            Material::default(),
        )
        .unwrap();
        assert!(fisica.is_building_trajectory(), "no es rígido: se construye por física");
        let view =
            PhysicsView::new(fisica, cp).with_rigid_hint(engine::physics::RigidHint::Unknown);
        assert_eq!(view.rigid_hint, engine::physics::RigidHint::SolveFailed);

        let mut w = world();
        with_live_planar_miura(&mut w, engine::physics::RigidHint::Unknown);
        let rigida = w.resource::<PhysicsSessionRes>().0.as_ref().unwrap();
        assert_eq!(rigida.rigid_hint, engine::physics::RigidHint::Unknown, "adoptada: no se sabe");
    }

    /// Monta una sesión de física VIVA (la de un plegado por física anterior).
    fn with_live_physics(world: &mut World) {
        let cp = world.resource::<FoldModelRes>().0.cp.clone();
        let session = PhysicsSession::folded_from_pattern(
            &cp,
            &PhysicsParams::default(),
            Material::default(),
        )
        .expect("el Miura monta sesión");
        world.resource_mut::<PhysicsSessionRes>().0 = Some(PhysicsView::new(session, cp));
    }

    fn physics_is_off(world: &World) -> bool {
        world.resource::<PhysicsSessionRes>().0.is_none()
    }

    /// Un modelo 3D NUEVO debe gobernar la escena: si la sesión de física vieja
    /// sobrevive, el slider y la malla obedecen a ELLA (`physics.0` manda sobre
    /// el modelo) y el patrón nuevo no se mueve. Esa era la causa de patrones
    /// que «no pliegan» tras haber plegado otro por física.
    #[test]
    fn loading_a_preset_drops_the_old_physics_session() {
        let mut world = world();
        with_live_physics(&mut world);
        press(&mut world, KeyCode::Digit1);
        world.run_system_once(select_predefined_shape).unwrap();
        assert!(physics_is_off(&world));
    }

    #[test]
    fn cycling_candidates_drops_the_old_physics_session() {
        let mut world = world();
        with_live_physics(&mut world);
        press(&mut world, KeyCode::PageDown);
        world.run_system_once(cycle_candidates).unwrap();
        assert!(physics_is_off(&world));
    }

    #[test]
    fn an_inference_response_drops_the_old_physics_session() {
        let mut world = world();
        with_live_physics(&mut world);
        let body = serde_json::json!({
            "candidates": [{ "params": PredefinedShape::Dome.params().to_vec() }]
        })
        .to_string();
        world.resource::<InferenceChannelRes>().sender.send(Ok(body)).unwrap();
        world.run_system_once(consume_inference_response).unwrap();
        assert!(physics_is_off(&world));
    }

    /// CONTROL: sin sustituir el modelo, la sesión viva se conserva.
    #[test]
    fn a_quiet_frame_keeps_the_physics_session() {
        let mut world = world();
        with_live_physics(&mut world);
        world.run_system_once(select_predefined_shape).unwrap();
        world.run_system_once(cycle_candidates).unwrap();
        assert!(!physics_is_off(&world));
    }
}

/// La barra con la PISTA al mando: la reproducción, la rueda y el teclado mueven la barra de la
/// pista y no el modelo rígido, y el plegado de siempre no escribe la malla del papel.
#[cfg(test)]
mod track_routing_tests {
    use super::*;
    use crate::final_figure::FinalFigureRes;
    use crate::fold_model::MIURA_3X3_JSON;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};

    fn world(drives: bool, bar: f64) -> World {
        let mut world = World::new();
        let model = FoldModel::from_json(MIURA_3X3_JSON).expect("el fixture debe resolver");
        world.insert_resource(HistoryRes(History::new(model.snapshot(), DEFAULT_CAPACITY)));
        world.insert_resource(FoldModelRes(model));
        world.insert_resource(ButtonInput::<KeyCode>::default());
        world.insert_resource(ButtonInput::<MouseButton>::default());
        world.init_resource::<Messages<UiActionMsg>>();
        world.insert_resource(ViewTransitionRes(ViewTransition::new(0.3)));
        world.init_resource::<GestureRes>();
        world.insert_resource(PresetRes(InputPreset::default()));
        world.init_resource::<FoldAnimationRes>();
        world.init_resource::<PhysicsSessionRes>();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(AccumulatedMouseScroll::default());
        world.init_resource::<ui::UiHoverRes>();
        let mut figure = FinalFigureRes::default();
        figure.drives = drives;
        figure.bar = bar;
        world.insert_resource(figure);
        world
    }

    fn bar(world: &World) -> f64 {
        world.resource::<FinalFigureRes>().bar
    }

    fn rigid_fraction(world: &World) -> f64 {
        world.resource::<FoldModelRes>().0.fraction()
    }

    /// GARANTIZA: reproduciendo, la animación mueve la BARRA (y deja el modelo rígido quieto)
    /// cuando la pista manda; sin pista mueve el modelo de siempre.
    #[test]
    fn playback_moves_the_bar_when_the_track_drives_and_the_model_otherwise() {
        for drives in [true, false] {
            let mut w = world(drives, 0.2);
            {
                let mut anim = w.resource_mut::<FoldAnimationRes>();
                anim.0.seek(0.2);
                anim.0.play();
            }
            w.resource_mut::<Time<()>>().advance_by(std::time::Duration::from_millis(500));
            w.run_system_once(animate_fold).unwrap();
            if drives {
                assert!((bar(&w) - 0.4).abs() < 1e-9, "la barra avanza: {}", bar(&w));
                assert_eq!(rigid_fraction(&w), 0.0, "el rigido no se toca");
            } else {
                assert!(rigid_fraction(&w) > 0.0, "el rigido avanza");
                assert_eq!(bar(&w), 0.2, "la barra no se toca");
            }
        }
    }

    /// GARANTIZA: Espacio reproduce la barra DESDE DONDE ESTÉ (aunque la movieran a mano).
    #[test]
    fn space_plays_the_bar_from_where_it_is() {
        let mut w = world(true, 0.6);
        w.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Space);
        w.run_system_once(fold_animation_input).unwrap();
        let anim = &w.resource::<FoldAnimationRes>().0;
        assert!(anim.is_playing());
        assert_eq!(anim.position(), 0.6);
    }

    /// GARANTIZA: la rueda mueve la barra de forma continua, pausa la reproducción y no toca el
    /// modelo rígido; Ctrl+rueda no la mueve (es zoom).
    #[test]
    fn the_wheel_moves_the_bar_continuously_and_pauses_playback() {
        let mut w = world(true, 0.2);
        w.resource_mut::<FoldAnimationRes>().0.play();
        w.insert_resource(AccumulatedMouseScroll {
            unit: MouseScrollUnit::Line,
            delta: Vec2::new(0.0, 2.0),
        });
        w.run_system_once(fold_scroll).unwrap();
        let expected = 0.2 + 2.0 * crate::track_view::SCROLL_PER_LINE;
        assert!((bar(&w) - expected).abs() < 1e-9, "{}", bar(&w));
        assert!(!w.resource::<FoldAnimationRes>().0.is_playing(), "el control manual pausa");
        assert_eq!(rigid_fraction(&w), 0.0);
        w.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ControlLeft);
        let before = bar(&w);
        w.run_system_once(fold_scroll).unwrap();
        assert_eq!(bar(&w), before, "Ctrl+rueda es zoom");
    }

    /// GARANTIZA: con el ratón sobre la interfaz (los ajustes, un panel) la rueda no pliega el
    /// papel de detrás, ni con la pista ni con el modelo rígido.
    #[test]
    fn the_wheel_over_the_interface_does_not_fold_the_paper() {
        for drives in [true, false] {
            let mut w = world(drives, 0.2);
            w.resource_mut::<ui::UiHoverRes>().0 = true;
            w.insert_resource(AccumulatedMouseScroll {
                unit: MouseScrollUnit::Line,
                delta: Vec2::new(0.0, 5.0),
            });
            w.run_system_once(fold_scroll).unwrap();
            assert_eq!((bar(&w), rigid_fraction(&w)), (0.2, 0.0), "drives = {drives}");
        }
    }

    /// GARANTIZA: con la pista al mando el plegado rígido NO escribe la malla del papel (la
    /// pisaría); en cuanto la suelta, vuelve a escribirla.
    #[test]
    fn the_rigid_fold_does_not_write_the_paper_mesh_while_the_track_drives() {
        for drives in [true, false] {
            let mut w = world(drives, 0.0);
            let mut meshes = Assets::<Mesh>::default();
            let handle = meshes.add(Mesh::new(
                bevy::mesh::PrimitiveTopology::TriangleList,
                bevy::asset::RenderAssetUsages::default(),
            ));
            w.insert_resource(meshes);
            w.insert_resource(PaperMesh(handle.clone()));
            w.run_system_once(sync_paper_mesh).unwrap();
            let written = w.resource::<Assets<Mesh>>().get(&handle).unwrap().count_vertices() > 0;
            assert_eq!(written, !drives, "drives = {drives}");
        }
    }
}

#[cfg(test)]
mod tests_inference_endpoint {
    use super::{inference_endpoint, DEV_INFERENCE_ENDPOINT, WEB_INFERENCE_ENDPOINT};

    /// Spec «variable definida»: gana en cualquier perfil y plataforma.
    #[test]
    fn variable_definida_gana_en_cualquier_perfil() {
        for dev in [false, true] {
            for wasm in [false, true] {
                assert_eq!(
                    inference_endpoint(Some("https://ia.example/infer"), dev, wasm),
                    Some("https://ia.example/infer")
                );
            }
        }
    }

    /// Spec «debug sin variable»: se conserva el valor de desarrollo.
    #[test]
    fn debug_sin_variable_conserva_el_valor_de_desarrollo() {
        assert_eq!(inference_endpoint(None, true, false), Some(DEV_INFERENCE_ENDPOINT));
        assert_eq!(DEV_INFERENCE_ENDPOINT, "http://127.0.0.1:8080/infer");
    }

    /// Spec «release sin variable»: la IA no está disponible.
    #[test]
    fn release_nativo_sin_variable_no_tiene_ia() {
        assert_eq!(inference_endpoint(None, false, false), None);
    }

    /// Una variable vacía o solo espacios cuenta como no definida.
    #[test]
    fn variable_vacia_o_con_espacios_cuenta_como_no_definida() {
        for vacia in [
            "", "   ", "	
",
        ] {
            assert_eq!(inference_endpoint(Some(vacia), false, false), None, "{vacia:?}");
            assert_eq!(
                inference_endpoint(Some(vacia), true, false),
                Some(DEV_INFERENCE_ENDPOINT),
                "{vacia:?}"
            );
        }
        assert_eq!(
            inference_endpoint(
                Some(
                    "  /infer 
"
                ),
                false,
                false
            ),
            Some("/infer"),
            "se recortan los espacios"
        );
    }

    /// Spec «la web no cambia»: en wasm, sin variable y sin debug, es `/infer`
    /// mismo-origen (nunca `None`: la web no se queda sin IA).
    #[test]
    fn la_web_sin_variable_usa_infer_mismo_origen() {
        assert_eq!(WEB_INFERENCE_ENDPOINT, "/infer");
        assert_eq!(inference_endpoint(None, false, true), Some(WEB_INFERENCE_ENDPOINT));
    }
}

/// El afinado en el sistema que mueve la física: cuándo arranca, cuándo se suelta y qué pasa en
/// el 2D. La política pura está en `refinement_policy`; aquí se prueba que el sistema la obedece.
#[cfg(test)]
mod refinement_gate_tests {
    use super::*;
    use crate::final_figure::{Approximation, FinalFigureRes, TrackState};
    use crate::refinement_policy::Decision;
    use crate::track_view::TrackPose;
    use bevy::ecs::system::RunSystemOnce;
    use editor_core::generators;
    use engine::fold_track::{FoldTrack, TrackStatus};
    use std::sync::Arc;
    use std::time::Duration;

    const HASH: u64 = 7;

    /// Mundo mínimo de `sync_physics_mesh`: una vista de waterbomb 2×2 (que SÍ se afina: 3,80 %
    /// de extremo y ancla válida) sobre el documento de huella `HASH`.
    fn world() -> World {
        let cp = generators::waterbomb(2, 0.3).unwrap().to_crease_pattern().unwrap();
        let session = PhysicsSession::folded_from_pattern(
            &cp,
            &PhysicsParams::default(),
            Material::default(),
        )
        .unwrap();
        let mut w = World::new();
        w.insert_resource(PhysicsSessionRes(Some(PhysicsView::new(session, cp))));
        w.insert_resource(PaperMesh(Handle::default()));
        w.insert_resource(Assets::<Mesh>::default());
        w.init_resource::<crate::editor_ui::EditorFeedbackRes>();
        w.insert_resource(EditorModeRes(false));
        w.init_resource::<crate::build_task::Built3dRes>();
        let mut figure = FinalFigureRes::default();
        figure.current_hash = Some(HASH);
        w.insert_resource(figure);
        w
    }

    fn view(w: &World) -> &PhysicsView {
        w.resource::<PhysicsSessionRes>().0.as_ref().unwrap()
    }

    /// Da fotogramas hasta que el recorrido está entero.
    fn until_trajectory(w: &mut World) {
        for _ in 0..100_000 {
            w.run_system_once(sync_physics_mesh).unwrap();
            if view(w).session.trajectory_is_ready() {
                return;
            }
        }
        panic!("el recorrido no termina");
    }

    /// GARANTIZA: en la vista previa de la física, los dos triángulos de una arista que NO es
    /// pliegue comparten normal en sus nodos (no se ve un pliegue fantasma), y en un pliegue de
    /// verdad la arista sigue dura.
    #[test]
    fn the_physics_preview_only_shows_real_folds() {
        use engine::physics::HingeKind;
        let mut w = world();
        until_trajectory(&mut w);
        let paper = w
            .resource_mut::<Assets<Mesh>>()
            .add(Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default()));
        w.insert_resource(PaperMesh(paper.clone()));
        w.resource_mut::<PhysicsSessionRes>().0.as_mut().unwrap().session.set_fold_progress(0.5);
        w.run_system_once(sync_physics_mesh).unwrap();
        let mesh = w.resource::<Assets<Mesh>>().get(&paper).unwrap();
        let normals = mesh.attribute(Mesh::ATTRIBUTE_NORMAL).unwrap().as_float3().unwrap();
        let session = &view(&w).session;
        let corner = |t: usize, node: usize| {
            let k = session.mesh.triangles[t].iter().position(|v| *v == node).unwrap();
            Vec3::from(normals[3 * t + k])
        };
        let widest = |kind: HingeKind| {
            let mut widest = 0.0_f32;
            for h in session.hinges.iter().filter(|h| h.kind == kind) {
                let sides: Vec<usize> = (0..session.mesh.triangles.len())
                    .filter(|t| [h.i, h.j].iter().all(|v| session.mesh.triangles[*t].contains(v)))
                    .collect();
                let apart = corner(sides[0], h.i).angle_between(corner(sides[1], h.i));
                widest = widest.max(apart.to_degrees());
            }
            widest
        };
        assert!(widest(HingeKind::Bending) < 0.1, "{}", widest(HingeKind::Bending));
        assert!(widest(HingeKind::Fold) > 10.0, "{}", widest(HingeKind::Fold));
    }

    fn complete_track() -> TrackState {
        let t = FoldTrack {
            status: TrackStatus::Complete,
            metrics: Default::default(),
            diagonal: 1.0,
            paper: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            triangles: vec![[0, 1, 2]],
            tri_face: vec![0],
            frames: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            fold_t: vec![1.0],
            arc: vec![1.0],
            pen_offsets: vec![],
            pen_tris: vec![],
        };
        TrackState::Complete {
            hash: HASH,
            pose: TrackPose::of(&t).unwrap(),
            track: Arc::new(t),
            approx: None,
        }
    }

    fn approximate_track() -> TrackState {
        TrackState::Approximate {
            hash: HASH,
            why: Approximation { summary: String::new(), items: Vec::new() },
        }
    }

    /// GARANTIZA que con la pista CALCULANDO no se afina, ni siquiera con el recorrido entero y
    /// el patrón afinable; al llegar la pista completa, tampoco; y el recorrido SÍ se construyó
    /// (esperar no es parar).
    #[test]
    fn sync_physics_mesh_pista_computing_no_afina() {
        let mut w = world();
        w.resource_mut::<FinalFigureRes>().track =
            TrackState::Computing { job: 1, hash: HASH, fold_t: 0.5, stage: None };
        until_trajectory(&mut w);
        for _ in 0..3 {
            w.run_system_once(sync_physics_mesh).unwrap();
        }
        assert!(!view(&w).session.is_refining(), "calculando la pista: se espera, no se afina");
        assert_eq!(view(&w).refine_decision, None, "y no se decide nada");

        w.resource_mut::<FinalFigureRes>().track = complete_track();
        w.run_system_once(sync_physics_mesh).unwrap();
        assert!(!view(&w).session.is_refining(), "con la pista completa no se afina");
    }

    /// GARANTIZA que si la pista llega MIENTRAS se afina, el afinado se suelta.
    #[test]
    fn con_pista_completa_se_suelta_lo_que_se_afinaba() {
        let mut w = world();
        w.resource_mut::<FinalFigureRes>().track = approximate_track();
        until_trajectory(&mut w);
        w.run_system_once(sync_physics_mesh).unwrap();
        assert!(view(&w).session.is_refining(), "control: sin pista, el waterbomb se afina");
        assert_eq!(view(&w).refine_decision, Some(Decision::Start));
        w.resource_mut::<FinalFigureRes>().track = complete_track();
        w.run_system_once(sync_physics_mesh).unwrap();
        assert!(!view(&w).session.is_refining(), "llegó la pista: se suelta");
        assert_eq!(view(&w).refine_decision, None, "y puede decidirse de nuevo");
    }

    /// GARANTIZA que un recorrido CARO de calcular no se afina: con las magnitudes de Hu Tao
    /// (12,7 s de trabajo) se descarta por coste y el panel puede avisarlo; con el patrón
    /// pequeño de antes, no.
    #[test]
    fn un_recorrido_caro_no_se_afina_y_lo_avisa() {
        let mut w = world();
        w.resource_mut::<FinalFigureRes>().track = approximate_track();
        // El trabajo medido de Hu Tao, antes de que el recorrido acabe (la decisión se toma al
        // terminar y es definitiva).
        w.resource_mut::<PhysicsSessionRes>().0.as_mut().unwrap().build_work =
            Duration::from_millis(12_736);
        until_trajectory(&mut w);
        w.run_system_once(sync_physics_mesh).unwrap();
        assert!(!view(&w).session.is_refining(), "Hu Tao no arranca el afinado");
        assert_eq!(view(&w).refine_decision, Some(Decision::SkipCost));
        assert!(view(&w).refinement_skipped_for_cost());
    }

    /// GARANTIZA que en el 2D el trabajo aplazable se PAUSA (el recorrido no avanza) y que al
    /// volver sigue donde iba.
    #[test]
    fn el_2d_pausa_el_recorrido() {
        let mut w = world();
        w.run_system_once(sync_physics_mesh).unwrap();
        w.run_system_once(sync_physics_mesh).unwrap();
        let hecho = |w: &World| view(w).session.trajectory.as_ref().unwrap().completeness();
        let antes = hecho(&w);
        assert!(view(&w).session.is_building_trajectory(), "debe seguir construyéndose");
        w.insert_resource(EditorModeRes(true));
        for _ in 0..5 {
            w.run_system_once(sync_physics_mesh).unwrap();
        }
        assert_eq!(hecho(&w), antes, "en el 2D no avanza");
        w.insert_resource(EditorModeRes(false));
        w.run_system_once(sync_physics_mesh).unwrap();
        assert!(hecho(&w) > antes, "al volver reanuda");
    }

    /// GARANTIZA que si la huella del documento cambia, el afinado se libera y no se vuelve a
    /// decidir sobre una figura que ya no existe.
    #[test]
    fn la_huella_cambiada_libera_el_afinado() {
        let mut w = world();
        w.resource_mut::<FinalFigureRes>().track = approximate_track();
        until_trajectory(&mut w);
        w.run_system_once(sync_physics_mesh).unwrap();
        assert!(view(&w).session.is_refining(), "control: está afinando");
        w.resource_mut::<FinalFigureRes>().current_hash = Some(HASH + 1);
        w.run_system_once(sync_physics_mesh).unwrap();
        assert!(!view(&w).session.is_refining(), "otro documento: se libera");
        w.run_system_once(sync_physics_mesh).unwrap();
        assert!(!view(&w).session.is_refining(), "y no se reanuda");
    }
}

#[cfg(test)]
mod paper_drag_tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::ecs::system::RunSystemOnce;

    /// Un papel plegado lejos de donde mira la cámara, y el botón izquierdo recién pulsado.
    fn world(over_ui: bool) -> World {
        let mut w = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let corners = [[2.0, 0.0, 2.0], [3.0, 0.0, 2.0], [2.0, 1.0, 3.0]];
        let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, corners.to_vec());
        w.insert_resource(PaperMesh(meshes.add(mesh)));
        w.insert_resource(meshes);
        let model = FoldModel::from_json(crate::fold_model::MIURA_3X3_JSON).unwrap();
        w.insert_resource(FoldModelRes(model));
        w.insert_resource(PresetRes(InputPreset::Blender));
        w.insert_resource(OrbitRes(OrbitState::default()));
        w.insert_resource(ui::UiHoverRes(over_ui));
        w.init_resource::<ButtonInput<KeyCode>>();
        w.init_resource::<AccumulatedMouseScroll>();
        w.init_resource::<SelectionRes>();
        w.init_resource::<GestureRes>();
        w.insert_resource(ViewTransitionRes(ViewTransition::new(0.3)));
        w.init_resource::<CursorStepRes>();
        w.init_resource::<PaperGrabRes>();
        w.init_resource::<FoldToolsRes>();
        let mut buttons = ButtonInput::<MouseButton>::default();
        buttons.press(MouseButton::Left);
        w.insert_resource(buttons);
        w.spawn((Window::default(), PrimaryWindow));
        w.spawn((Camera::default(), GlobalTransform::default(), Projection::default()));
        w
    }

    fn drag(w: &mut World, delta: Vec2) -> OrbitState {
        w.resource_mut::<CursorStepRes>().delta = delta;
        w.run_system_once(camera_input).unwrap();
        w.resource_mut::<ButtonInput<MouseButton>>().clear();
        w.resource::<OrbitRes>().0
    }

    /// GARANTIZA: al arrastrar gira el papel que SE VE, sobre su propio centro, y no el punto al
    /// que miraba la cámara (el centro de la caja del papel al cargarlo).
    #[test]
    fn dragging_turns_the_visible_paper_on_itself() {
        let mut w = world(false);
        let center = Vec3::new(7.0, 1.0, 7.0) / 3.0;
        let in_view = |o: OrbitState| o.view_matrix().transform_point3(center);
        let before = w.resource::<OrbitRes>().0;
        let after = drag(&mut w, Vec2::new(90.0, 40.0));
        assert!(after.rotation().angle_between(before.rotation()) > 0.05, "gira");
        assert!(in_view(after).distance(in_view(before)) < 1e-3, "sin moverse del sitio");
    }

    /// GARANTIZA: con la mano el papel se mueve con el ratón, sin girar; y «Encuadrar», que se
    /// pulsa con el ratón sobre la barra, lo trae de vuelta.
    #[test]
    fn the_hand_moves_the_paper_and_fit_brings_it_back() {
        let mut w = world(false);
        w.resource_mut::<FoldToolsRes>().hand = true;
        let before = w.resource::<OrbitRes>().0;
        let after = drag(&mut w, Vec2::new(90.0, 40.0));
        assert!(after.rotation().angle_between(before.rotation()) < 1e-6, "no gira");
        assert!(after.target.distance(before.target) > 0.01, "se mueve");

        w.insert_resource(ui::UiHoverRes(true));
        w.resource_mut::<FoldToolsRes>().fit = true;
        let framed = drag(&mut w, Vec2::ZERO);
        assert!(framed.target.distance(Vec3::new(2.5, 0.5, 2.5)) < 1e-3, "{:?}", framed.target);
        assert!(!w.resource::<FoldToolsRes>().fit, "se atiende una vez");
    }

    /// GARANTIZA: un arrastre es de quien lo empezó. El del papel sigue al pasar sobre un panel, y
    /// el que empieza en un panel no gira el papel aunque salga de él.
    #[test]
    fn a_drag_belongs_to_whoever_started_it() {
        let mut w = world(false);
        let first = drag(&mut w, Vec2::new(10.0, 0.0));
        w.resource_mut::<ui::UiHoverRes>().0 = true;
        assert_ne!(drag(&mut w, Vec2::new(10.0, 0.0)), first, "sigue girando sobre el panel");

        let mut w = world(true);
        let first = drag(&mut w, Vec2::new(10.0, 0.0));
        w.resource_mut::<ui::UiHoverRes>().0 = false;
        assert_eq!(drag(&mut w, Vec2::new(10.0, 0.0)), first, "es del panel hasta soltar");
    }

    /// GARANTIZA: se cuentan los píxeles que recorre el cursor, y el primer aviso no da un salto.
    #[test]
    fn the_step_is_what_the_cursor_moved() {
        let mut app = App::new();
        app.add_message::<CursorMoved>().init_resource::<CursorStepRes>();
        app.add_systems(Update, track_cursor);
        let window = app.world_mut().spawn_empty().id();
        let mut go = |points: &[(f32, f32)]| {
            for &(x, y) in points {
                let position = Vec2::new(x, y);
                app.world_mut().write_message(CursorMoved { window, position, delta: None });
            }
            app.update();
            app.world().resource::<CursorStepRes>().delta
        };
        assert_eq!(go(&[(500.0, 300.0)]), Vec2::ZERO);
        assert_eq!(go(&[(505.0, 300.0), (512.0, 296.0)]), Vec2::new(12.0, -4.0));
        assert_eq!(go(&[]), Vec2::ZERO, "quieto no arrastra lo anterior");
    }
}
