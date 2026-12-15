//! Adaptador Bevy del modo editor 2D (Fase 4.1; desde 6.1 sobre el
//! `EditorDocument` del crate puro `editor-core`).
//!
//! Misma regla que `app`/`ui`: aquí NO vive lógica. El documento del editor
//! (`editor_core::document`), el snapping de herramienta
//! (`editor_core::snapping` — desde 6.1 el snap es de la HERRAMIENTA, no del
//! documento: ver la decisión nº1 documentada allí), el borrado por
//! proximidad, la conversión a `CreasePattern` y el feedback de construcción
//! son puros; estos systems solo traducen input (teclas, rayo del cursor
//! contra el plano del papel) a operaciones del documento y vuelcan el
//! resultado en gizmos y cámara.
//!
//! Mapa de teclas del MODO EDITOR (elegidas por no colisionar con el mapa
//! existente — G, H, F, Tab, Space, 1, 2, F1-F3, RePág/AvPág, flechas,
//! Ctrl+Z/Y — ver la tabla de `input_map`):
//! - `E` alterna el modo editor: fuerza la vista 2D existente (misma máquina
//!   de `view_transition` que Tab) con la cámara cenital encuadrando el
//!   PAPEL del sketch en vez del layout del CP. Salir con `E` vuelve SIEMPRE
//!   a 3D (simplificación documentada). `Tab` se ignora mientras el editor
//!   está activo (la vista es del editor, no del documento plegable).
//! - Arrastre con botón izquierdo sobre el papel: nuevo trazo con la pluma
//!   activa (preview YA SNAPEADA durante el arrastre — enseña exactamente lo
//!   que se guardará; al soltar se añade). Desde 6.1 el snap es el motor
//!   completo de `editor_core::snapping`: rejilla + extremos + puntos medios +
//!   intersecciones + guías + ángulos de 22.5°, con indicador visual en el
//!   punto capturado cuando NO es rejilla.
//! - `M` / `V` eligen la PLUMA activa (montaña roja / valle azul). Decisión
//!   de UX: la pluma es más simple de explicar que "la tecla cambia el trazo
//!   bajo el cursor" como acción primaria — se elige el color ANTES de
//!   dibujar, como con rotuladores reales.
//! - `C` cambia (montaña↔valle) el trazo más cercano al cursor: la corrección
//!   puntual de un trazo ya dibujado no obliga a borrar y redibujar.
//! - Botón derecho: borra el trazo más cercano al cursor (dentro del radio
//!   `DELETE_RADIUS_RATIO` · lado, de `editor_core::document`). Sin
//!   conflicto: los gestos de cámara con RMB (Maya) solo existen asentado
//!   en 3D.
//! - `Ctrl+Z` / `Ctrl+Y`: undo/redo del SKETCH sobre su historial separado
//!   (ver la decisión documentada en `editor`); el de plegado 3D queda
//!   inactivo en 2D por su propio gate, así que no compiten.
//! - `Enter` (o el botón "Construir 3D"): `to_crease_pattern` → validación
//!   local OBLIGATORIA (`validate_crease_pattern`, principio nº 1) → mismo
//!   camino de documento-nuevo que candidatos/presets. Si algo falla, el
//!   sketch queda INTACTO y el motivo queda consultable en
//!   [`EditorFeedbackRes`] (log + color del botón en 4.1; feedback fino en
//!   4.2).
//!
//! Validación EN VIVO (4.2): overlay por vértice SIEMPRE activo en modo
//! editor, sin tecla propia (no hay acción nueva que mapear, así que el
//! contrato de 4.4 no cambia). El estado puro vive en `editor_validation`;
//! aquí solo se recalcula al cambiar el sketch ([`editor_live_validation`],
//! caché por comparación exacta) y se pinta en [`draw_editor`]. El límite
//! honesto (checks locales OK ≠ patrón construible: el detector 1-GDL solo
//! certifica tiras) está documentado en `editor_validation` y en la ayuda.

use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::app::{
    perspective_params, pick_ray_at, CollisionHighlightRes, DragFeedbackRes, FoldAnimationRes,
    FoldModelRes, HistoryRes, OrbitRes, PaperSurface, SavedOrbitRes, SelectionRes,
    ViewTransitionRes,
};
use crate::build_task::{
    BuildComputation, BuildPoll, BuildRequest, Built3dRes, EditorBuildTaskRes, PhysicsReason,
};
use crate::editor::{self, BuildFeedback};
use crate::editor_validation::{self, LiveValidation};
use crate::fold_animation::FoldAnimation;
use crate::gizmo_arc;
use crate::history::{History, DEFAULT_CAPACITY};
use crate::input_map;
use crate::selection::SelectionState;
use crate::ui::{self, UiActionMsg};
use crate::ui_panel::UiAction;
use crate::view_transition::{self, ViewMode};
use editor_core::axiom_tool::{self, AxiomTool, Construction};
use editor_core::axioms;
use editor_core::constraints::{self, ConstraintStatus, PointRef, SolverConfig};
use editor_core::document::{
    Clipboard, EditorDocument, ElementId, ElementKind, EndpointRef, DELETE_RADIUS_RATIO,
};
use editor_core::selection::Selection2D;
use editor_core::snapping::{self, SnapConfig, SnapKind};
use editor_core::stage::{DesignStage, StageFlow};
use editor_core::tree_sketch;
use engine::planar::{PlanarError, SegmentAssignment};
use engine::validate::{StageStatus, ValidationReport};

/// Colores del modo editor. Los trazos usan LOS MISMOS tonos montaña/valle
/// que `fold_model::crease_base_color` (coherencia visual con la vista 2D del
/// CP); el preview aclara el tono de la pluma para distinguir "en curso" de
/// "guardado" y la rejilla es deliberadamente tenue.
/// Borde del papel (7.2): alto contraste (el equivalente sobre lienzo oscuro
/// del "borde negro sobre blanco" de ORIPA).
/// Cuánto se hunde la hoja bajo el plano de los gizmos (y=0), como FRACCIÓN del
/// lado del papel — nunca una distancia absoluta.
///
/// Era 0.002 fijo, y ahí estaba el fallo: el papel va de 0.1 a 64 y la cámara se
/// aleja en proporción, así que en una hoja grande (o al alejarse) ese margen
/// quedaba por debajo de la precisión del buffer de profundidad y los trazos
/// PARPADEABAN o desaparecían — el z-fighting clásico. Al escalar con el papel,
/// el margen relativo es el mismo a cualquier tamaño y zoom.
const PAPER_SURFACE_DROP_RATIO: f32 = 0.004;
/// Cuánto se hunde la REJILLA bajo los pliegues, como fracción del lado. Es la
/// mitad del hundimiento de la hoja, de modo que el orden queda
/// `hoja < rejilla < pliegues` con separación suficiente a cualquier tamaño.
const GRID_DEPTH_RATIO: f32 = 0.002;

/// Tolerancia (fracción del lado) para considerar que un trazo yace SOBRE el
/// borde del papel y por tanto no es un pliegue.
const BORDER_OVERLAP_RATIO: f64 = 1e-6;
/// Pitch con el que se entra al 3D tras plegar: una vista en escorzo, que
/// enseña el relieve del plegado de un vistazo. Desde que la órbita da la vuelta
/// entera ya no hay ningún tope del que alejarse; se conserva porque una vista
/// en escorzo sigue siendo la que mejor lee un papel doblado.
const DEFAULT_FOLDED_PITCH: f32 = -0.6;

const PAPER_OUTLINE_COLOR: Color = Color::srgb(0.88, 0.88, 0.90);
const GRID_COLOR: Color = Color::srgb(0.22, 0.22, 0.25);
/// Diagonales 45° de la rejilla (7.1): aún más tenues que la rejilla H/V para
/// no competir con los pliegues.
const GRID_DIAGONAL_COLOR: Color = Color::srgb(0.17, 0.17, 0.20);
/// Convención de colores de ORIPA (7.2): montaña ROJO, valle AZUL, auxiliar
/// GRIS, selección VERDE, corte en PÚRPURA (como la "cross-line" de ORIPA). El
/// rojo/azul se conservan (ya coincidían con el 3D, `fold_model`).
const MOUNTAIN_COLOR: Color = Color::srgb(0.85, 0.25, 0.20);
const VALLEY_COLOR: Color = Color::srgb(0.20, 0.45, 0.90);
const MOUNTAIN_PREVIEW_COLOR: Color = Color::srgb(1.0, 0.55, 0.50);
const VALLEY_PREVIEW_COLOR: Color = Color::srgb(0.55, 0.72, 1.0);
/// Líneas de REFERENCIA/auxiliares (6.1): geometría de construcción, nunca
/// pliegue — GRIS neutro (convención ORIPA), distinguible de montaña/valle.
const REFERENCE_COLOR: Color = Color::srgb(0.55, 0.55, 0.58);
/// CORTES kirigami (6.2): PÚRPURA (7.2, como la cross-line de ORIPA), con
/// preview aclarado como las plumas.
const CUT_COLOR: Color = Color::srgb(0.62, 0.35, 0.85);
const CUT_PREVIEW_COLOR: Color = Color::srgb(0.80, 0.58, 0.98);
/// Selección (6.3 → 7.2): VERDE para el elemento seleccionado (convención
/// ORIPA), más claro para el hover; handles de extremo en el mismo verde.
const SELECTED_COLOR: Color = Color::srgb(0.25, 0.85, 0.40);
const HOVER_COLOR: Color = Color::srgb(0.55, 0.85, 0.60);
const HANDLE_RADIUS_RENDER: f32 = 0.025;
/// Rectángulo elástico del rubber-band.
const RUBBER_BAND_COLOR: Color = Color::srgb(0.55, 0.75, 0.95);
/// Crosshair del foco del diálogo de violaciones: CIAN (el rosa de antes se perdía entre los
/// marcadores rojos y ámbar; el cian no es de ninguna marca ni de ningún pliegue).
const FOCUS_COLOR: Color = Color::srgb(0.10, 0.95, 1.0);
/// Radio de la cruz como fracción de la mitad del lado visible: así mide LO MISMO EN PANTALLA con
/// cualquier zoom (los marcadores, en unidades de papel, se encogen al alejar y la cruz no).
const FOCUS_VIEW_RATIO: f64 = 0.08;

/// El radio de la cruz del foco para una vista de `half_extent` (en unidades de papel).
pub fn focus_radius(half_extent: f64) -> f32 {
    (half_extent * FOCUS_VIEW_RATIO) as f32
}
/// Guías (6.4): cian translúcido tenue (referencia, no geometría).
const GUIDE_COLOR: Color = Color::srgba(0.30, 0.80, 0.90, 0.7);
/// Indicador del snap de objeto/ángulo capturado por el preview (6.1):
/// pequeño y cian, visible sobre cualquier color de pluma.
const SNAP_INDICATOR_COLOR: Color = Color::srgb(0.30, 0.90, 0.95);
const SNAP_INDICATOR_RADIUS: f32 = 0.03;
/// Herramienta de AXIOMAS (6.6): los picks en curso (puntos y rectas elegidos)
/// en magenta cálido, distinguible de pliegues, guías y snap; el marcador de
/// punto es una esfera algo mayor que el indicador de snap.
const AXIOM_PICK_COLOR: Color = Color::srgb(0.95, 0.45, 0.85);
const AXIOM_PICK_RADIUS: f32 = 0.04;

/// Colores del overlay de validación en vivo (4.2). Rojo = viola Kawasaki
/// (fallo DURO también en el veredicto completo); naranja = viola solo
/// Maekawa (AVISO según ADR-0001: condición de plegado plano, no invalida en
/// el pipeline por defecto); verde discreto = ambos checks locales pasan.
/// Si un vértice viola ambos, manda el rojo (la severidad mayor).
const VERTEX_KAWASAKI_COLOR: Color = Color::srgb(0.95, 0.15, 0.10);
/// Ámbar: el vértice pasa Kawasaki pero su asignación M/V NO pliega plano —
/// por Maekawa o por Big-Little-Big/crimp (5.1). Es AVISO, no fallo duro
/// (ADR-0001: los CPs de este proyecto son rígidamente plegables, no
/// necesariamente plano-plegados), y por eso no comparte el rojo de Kawasaki.
const VERTEX_NOT_FLAT_COLOR: Color = Color::srgb(1.0, 0.60, 0.10);
const VERTEX_LOCAL_OK_COLOR: Color = Color::srgb(0.25, 0.72, 0.35);
/// Contorno del papel cuando el sketch NO planariza (colgantes, islas…):
/// indicador simple y no intrusivo de "trazado incompleto" — un dibujo a
/// medias está colgante casi siempre, así que es ámbar informativo, nunca un
/// bloqueo (decisión de UX documentada; el motivo textual llega por
/// `BuildFeedback` al intentar construir).
const PAPER_OUTLINE_NOT_PLANAR_COLOR: Color = Color::srgb(0.85, 0.62, 0.22);

/// Radios de los marcadores por vértice, en unidades de mundo (misma escala
/// que `VERTEX_GIZMO_RADIUS` del overlay 3D). La violación es mayor que el
/// OK: lo que hay que corregir debe dominar visualmente.
const MARKER_VIOLATION_RADIUS: f32 = 0.045;
const MARKER_OK_RADIUS: f32 = 0.02;

/// `true` mientras el LIENZO 2D está a la vista. DERIVADO de
/// [`EditorStageRes`] por [`sync_editor_mode_from_stage`]; ya NO se escribe
/// desde ningún otro sitio.
///
/// Sigue existiendo como recurso propio porque lo consultan una treintena de
/// gates. Reescribirlos todos para preguntar por la fase no mejoraría nada y sí
/// multiplicaría la superficie de error; lo que importa del refactor es que haya
/// UNA fuente de verdad, y ahora la hay: la fase.
#[derive(Resource)]
pub struct EditorModeRes(pub bool);

impl Default for EditorModeRes {
    fn default() -> Self {
        EditorModeRes(DesignStage::default().is_editor())
    }
}

/// La FASE del diseño (8.10): árbol → patrón → 3D.
///
/// Fuente de verdad de «dónde estoy». Sustituye al booleano 2D/3D, que no podía
/// expresar la secuencia real del trabajo — y por eso el árbol acabó siendo una
/// herramienta hermana de la pluma, que es lo que se sentía mal al usarlo.
/// La máquina de estados es PURA (`editor_core::stage`).
#[derive(Resource, Default)]
pub struct EditorStageRes(pub StageFlow);

/// Deriva el booleano 2D/3D de la fase. Corre en `PreUpdate` para que todos los
/// gates del frame lean un valor ya coherente con ella.
pub fn sync_editor_mode_from_stage(stage: Res<EditorStageRes>, mut mode: ResMut<EditorModeRes>) {
    let is_editor = stage.0.current().is_editor();
    if mode.0 != is_editor {
        mode.0 = is_editor;
    }
}

/// Documento del editor (puro en `editor_core::document`, wrapper ECS).
#[derive(Resource, Default)]
pub struct EditorDocumentRes(pub EditorDocument);

/// Historial de undo/redo del documento: SEPARADO del historial de plegado
/// 3D (decisión documentada en `editor`), misma granularidad de gesto vía
/// `push_if_changed` y misma capacidad.
#[derive(Resource)]
pub struct EditorHistoryRes(pub History<EditorDocument>);

impl Default for EditorHistoryRes {
    fn default() -> Self {
        Self(History::new(EditorDocument::default(), DEFAULT_CAPACITY))
    }
}

/// Gesto de dibujo en curso: extremos CRUDOS del arrastre (el snap es de la
/// HERRAMIENTA — se aplica en el preview y al añadir, nunca se guarda aquí).
#[derive(Debug, Clone, Copy)]
pub struct DrawGesture {
    pub start: (f64, f64),
    pub current: (f64, f64),
}

#[derive(Resource, Default)]
pub struct EditorGestureRes(pub Option<DrawGesture>);

/// Pluma activa con la que se dibuja (`M`/`V`). Nace en montaña: el rojo es
/// el primer color de cualquier diagrama de origami.
#[derive(Resource)]
pub struct EditorPenRes(pub SegmentAssignment);

impl Default for EditorPenRes {
    fn default() -> Self {
        Self(SegmentAssignment::Mountain)
    }
}

/// Veredicto del último "Simular en 3D", consultable (puro en `editor`).
#[derive(Resource, Default)]
pub struct EditorFeedbackRes(pub BuildFeedback);

/// Herramienta activa del editor (6.3). `Draw` es el comportamiento clásico
/// de 4.1; `Select` habilita selección, movimiento y el menú contextual;
/// `Axiom` (6.6) construye pliegues por los axiomas de Huzita-Justin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditorTool {
    #[default]
    Draw,
    Select,
    Axiom,
    /// MANO: el botón izquierdo mueve el papel. Ver `input_map::editor_hand_active`.
    Hand,
}

#[derive(Resource, Default)]
pub struct EditorToolRes(pub EditorTool);

/// ¿Pasar a `new` vacía la selección? Lista EXPLÍCITA de las herramientas que
/// crean geometría. No es «cualquier cambio»: las de navegación (la Mano) y
/// Seleccionar la conservan.
fn tool_clears_selection(new: EditorTool) -> bool {
    matches!(new, EditorTool::Draw | EditorTool::Axiom)
}

/// Radio de PICK de un nodo del árbol, en fracción del lado del papel: el mismo
/// criterio proporcional que el resto del editor, para que el agarre no cambie
/// de tamaño aparente al cambiar el tamaño de la hoja.
const TREE_NODE_PICK_RATIO: f64 = 0.03;
/// Radio con que se PINTA un nodo, algo menor que el de agarre.
const TREE_NODE_DRAW_RATIO: f32 = 0.018;
/// Puntas (grado 1): son las que se convierten en solapas del modelo.
const TREE_LEAF_COLOR: Color = Color::srgb(0.35, 0.85, 0.45);
/// Nodos interiores: uniones, no puntas.
const TREE_INNER_COLOR: Color = Color::srgb(0.95, 0.75, 0.25);
/// Hueso del muñeco.
const TREE_BONE_COLOR: Color = Color::srgb(0.55, 0.75, 0.95);
/// Nodo seleccionado (del que crecerá la siguiente punta).
const TREE_SELECTED_COLOR: Color = Color::srgb(1.0, 1.0, 1.0);

/// Estado de la herramienta de ÁRBOL en la ECS. El boceto y todas sus reglas
/// son PUROS ([`editor_core::tree_sketch`]); aquí solo vive lo que es de la
/// interacción: qué nodo está seleccionado, cuál se está arrastrando y el
/// último motivo de rechazo para enseñarlo.
#[derive(Resource, Default)]
pub struct EditorTreeRes {
    pub sketch: tree_sketch::TreeSketch,
    pub selected: Option<usize>,
    pub dragging: Option<usize>,
    pub last_error: Option<String>,
}

/// Estado de la herramienta de AXIOMAS (6.6): el `AxiomTool` puro en curso
/// (`None` = ninguno elegido aún) y el estado del último intento, para el
/// panel. La geometría y la máquina de estados son puras
/// ([`editor_core::axiom_tool`]); esto solo la aloja en la ECS.
/// Cómo materializa la herramienta de axiomas su resultado (7.4): como línea de
/// REFERENCIA (construcción, como ORIPA por defecto) o como CREASE montaña/valle
/// directamente (los modos de entrada de línea de ORIPA producen pliegues).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AxiomOutput {
    #[default]
    Reference,
    Mountain,
    Valley,
}

#[derive(Resource, Default)]
pub struct EditorAxiomToolRes {
    pub tool: Option<AxiomTool>,
    pub status: String,
    /// Cómo se insertan las soluciones (7.4).
    pub output: AxiomOutput,
}

/// Estado del solver de restricciones (6.7) para el panel: estado por
/// restricción (mismo orden que `document.constraints()`), residuo del último
/// solve, y el ángulo del campo «Ángulo» del panel. El solver es PURO
/// ([`editor_core::constraints`]); esto solo aloja su salida y una entrada UI.
#[derive(Resource)]
pub struct EditorConstraintStateRes {
    pub statuses: Vec<ConstraintStatus>,
    pub residual: f64,
    pub angle_input: f64,
}

impl Default for EditorConstraintStateRes {
    fn default() -> Self {
        EditorConstraintStateRes { statuses: Vec::new(), residual: 0.0, angle_input: 45.0 }
    }
}

/// Estado de VISTA de la rejilla (7.1): mostrar/ocultar. Las FAMILIAS activas
/// (qué vértices virtuales existen) viven en el documento; esto es solo si se
/// pintan. Nace visible.
#[derive(Resource)]
pub struct EditorGridViewRes {
    pub show: bool,
}

impl Default for EditorGridViewRes {
    fn default() -> Self {
        EditorGridViewRes { show: true }
    }
}

/// Selección 2D del editor (pura en `editor_core::selection`).
#[derive(Resource, Default)]
pub struct EditorSelectionRes(pub Selection2D);

/// Portapapeles del editor (puro en `editor_core::document`).
#[derive(Resource, Default)]
pub struct EditorClipboardRes(pub Clipboard);

/// Gesto de la herramienta Seleccionar en curso.
#[derive(Debug, Clone, Copy)]
pub enum SelectGesture {
    /// Rectángulo elástico desde vacío (al soltar: selección por ventana; un
    /// rectángulo minúsculo degrada a click).
    RubberBand { start: (f64, f64), current: (f64, f64), multi: bool },
    /// Mover la selección arrastrando desde un elemento: el punto de agarre
    /// se re-snapea cada frame y se aplica el delta INCREMENTAL restante.
    MoveElements { grab: (f64, f64), orig_ref: (f64, f64), applied: (f64, f64) },
    /// Mover un extremo concreto (handle).
    MoveEndpoint { id: ElementId, end: EndpointRef },
}

#[derive(Resource, Default)]
pub struct EditorSelectGestureRes(pub Option<SelectGesture>);

/// Menú contextual pendiente (posición de pantalla en puntos egui).
#[derive(Resource, Default)]
pub struct EditorContextMenuRes(pub Option<(f32, f32)>);

/// Detalle estructurado del último rechazo de "Simular en 3D" (6.3): la
/// lista de violaciones por etapa, con posición de papel cuando la violación
/// es por vértice (click en el diálogo → foco en el lienzo).
#[derive(Debug, Clone)]
pub struct RejectionInfo {
    /// `true` si es el detalle de un AVISO (el plegado salió adelante) y no de
    /// un rechazo: solo cambia el título del diálogo.
    pub warning: bool,
    pub summary: String,
    /// (descripción, posición de papel si aplica).
    pub items: Vec<(String, Option<(f64, f64)>)>,
}

#[derive(Resource, Default)]
pub struct EditorRejectionRes(pub Option<RejectionInfo>);

/// Punto del papel enfocado desde el diálogo de violaciones (crosshair).
#[derive(Resource, Default)]
pub struct EditorFocusRes(pub Option<(f64, f64)>);

/// Vista 2D del editor (pura en `editor_view`): `None` hasta la primera
/// entrada al modo editor (se inicializa con el reset del papel actual).
#[derive(Resource, Default)]
pub struct EditorViewRes(pub Option<crate::editor_view::EditorView>);

/// Gesto de guía en curso (6.4): arrastre de una guía existente o recién
/// creada desde la banda de regla. Mientras existe, las herramientas NO
/// procesan el LMB (el gesto de guía reclama el puntero).
#[derive(Debug, Clone, Copy)]
pub struct GuideDrag {
    pub id: editor_core::document::GuideId,
}

#[derive(Resource, Default)]
pub struct EditorGuideGestureRes(pub Option<GuideDrag>);

/// Salida del intento de construir: qué contar al usuario y si hay que delegar
/// en la física. Agrupados en un `SystemParam` porque `editor_build` tocaba el
/// TOPE DE 16 parámetros de Bevy (misma solución que `SelectToolState` en 6.4).
#[derive(bevy::ecs::system::SystemParam)]
pub struct BuildOutcome<'w> {
    pub feedback: ResMut<'w, EditorFeedbackRes>,
    pub rejection: ResMut<'w, EditorRejectionRes>,
    pub stage: ResMut<'w, EditorStageRes>,
    /// Origen del 3D en memoria (ver [`Built3dRes`]).
    pub built: ResMut<'w, Built3dRes>,
    pub transition: ResMut<'w, ViewTransitionRes>,
    pub draw_gesture: ResMut<'w, EditorGestureRes>,
}

/// Sale del editor hacia el visor 3D: el MISMO camino para una construcción
/// recién terminada y para un 3D reutilizado (mismo escenario, mismo gesto).
fn leave_editor_for_viewer(
    stage: &mut EditorStageRes,
    draw_gesture: &mut EditorGestureRes,
    transition: &mut ViewTransitionRes,
) {
    stage.0.to_viewer();
    draw_gesture.0 = None;
    if transition.0.target() == ViewMode::TwoD {
        transition.0.toggle();
    }
}

/// Lleva al editor 2D (fase Patrón) desde donde se esté: el MISMO camino para
/// «Editar patrón actual» y para todo lo que TRAE un patrón nuevo al editor
/// (importar, abrir proyecto). Si se estaba en el visor 3D, lanza la transición
/// hacia 2D; si ya se estaba en 2D, la deja quieta (no hay viaje que hacer).
pub(crate) fn enter_pattern_editor(stage: &mut EditorStageRes, transition: &mut ViewTransitionRes) {
    stage.0.go(DesignStage::Pattern);
    if transition.0.target() == ViewMode::ThreeD {
        transition.0.toggle();
    }
}

/// Si el 3D en memoria es EXACTAMENTE lo que produciría construir `document`
/// con `request`, sale al visor sin recalcular y devuelve `true`.
///
/// Conserva el plegado, el recorrido precalculado y el afinado que ya costaron
/// segundos (ver [`Built3dRes`]). El encuadre de cámara no se toca: al entrar al
/// editor `view_toggle` guardó la órbita del 3D y al volver la restaura.
fn reuse_built(out: &mut BuildOutcome, document: &EditorDocument, request: BuildRequest) -> bool {
    reuse_built_parts(
        &out.built,
        document,
        request,
        &mut out.feedback,
        &mut out.rejection,
        &mut out.stage,
        &mut out.draw_gesture,
        &mut out.transition,
    )
}

/// El núcleo de [`reuse_built`] sobre recursos sueltos (así se prueba sin Bevy).
#[allow(clippy::too_many_arguments)]
fn reuse_built_parts(
    built: &Built3dRes,
    document: &EditorDocument,
    request: BuildRequest,
    feedback: &mut EditorFeedbackRes,
    rejection: &mut EditorRejectionRes,
    stage: &mut EditorStageRes,
    draw_gesture: &mut EditorGestureRes,
    transition: &mut ViewTransitionRes,
) -> bool {
    let Some(shown) = built.reusable(document, request) else {
        return false;
    };
    feedback.0 = shown.clone();
    rejection.0 = None;
    leave_editor_for_viewer(stage, draw_gesture, transition);
    true
}

/// Estado de las herramientas CON PANEL PROPIO (axiomas, árbol) más las
/// preferencias de vista de la rejilla y las constraints. Agrupados en un
/// `SystemParam` por la misma razón que [`BuildOutcome`]: `editor_panels` tocaba
/// el TOPE DE 16 parámetros de Bevy al añadirle el árbol.
#[derive(bevy::ecs::system::SystemParam)]
pub struct EditorToolPanels<'w> {
    pub axiom: ResMut<'w, EditorAxiomToolRes>,
    pub tree: ResMut<'w, EditorTreeRes>,
    pub constraints: ResMut<'w, EditorConstraintStateRes>,
    pub grid_view: ResMut<'w, EditorGridViewRes>,
    /// «Ver marcas».
    pub marks: ResMut<'w, crate::final_figure_ui::MarksVisibleRes>,
    pub view: ResMut<'w, EditorViewRes>,
    /// «Calcular montes y valles».
    pub mv: ResMut<'w, crate::mv_assign_ui::MvAssignRes>,
}

/// Paneo en curso: posición del cursor EN PANTALLA del fotograma anterior.
///
/// En píxeles y no en papel a propósito. Antes guardaba el punto de papel
/// AGARRADO y cada fotograma se movía la vista para volver a ponerlo bajo el
/// cursor. Eso es un LAZO DE REALIMENTACIÓN —el punto bajo el cursor se calcula
/// con la cámara, y la cámara va por detrás de la vista— y con el retraso que
/// tiene el editor, TIEMBLA. Ver el test
/// `panning_does_not_oscillate_even_with_a_lagging_camera`.
///
/// Guardando la posición de PANTALLA, el desplazamiento sale de dos muestras
/// convertidas con la MISMA cámara: el retraso se cancela en la resta y el lazo
/// desaparece. El papel sigue pegado al cursor igual, porque cada fotograma se
/// mueve exactamente lo que se movió el ratón.
#[derive(Resource, Default)]
pub struct EditorPanGestureRes(pub Option<Vec2>);

/// Posición del cursor sobre el papel este frame (lectura en vivo de la
/// barra de estado — la "regla" más útil es saber dónde estás).
#[derive(Resource, Default)]
pub struct EditorCursorRes(pub Option<(f64, f64)>);

/// Estado de la validación EN VIVO (4.2), cacheado por la HUELLA de validación
/// del documento (6.9): [`editor_live_validation`] solo recalcula cuando la
/// geometría del plegado cambia de verdad — comparar un `u64` por frame en vez
/// del documento entero, y SIN clon almacenado. Más preciso además: editar una
/// guía, una referencia, una capa o una restricción no invalida nada (no
/// afecta al CP), así que no dispara un re-planarizado inútil.
#[derive(Resource, Default)]
pub struct EditorLiveValidationRes {
    /// Huella (`EditorDocument::validation_hash`) para la que `state` es válido
    /// (`None` = nunca calculado).
    computed_hash: Option<u64>,
    /// Estado puro (ver el límite honesto documentado en `editor_validation`:
    /// checks locales OK NO significa patrón construible).
    pub state: LiveValidation,
}

/// Recalcula la validación en vivo SOLO cuando la HUELLA del sketch cambia (la
/// huella por frame es O(creases) sin asignaciones; el recálculo — planarizar +
/// checks — solo ocurre al mutar la geometría del plegado: dibujar, borrar,
/// reasignar, mover, undo/redo). Con el editor inactivo no hace nada: el
/// overlay solo se pinta en modo editor y la caché sigue válida al volver.
pub fn editor_live_validation(
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    mut live: ResMut<EditorLiveValidationRes>,
) {
    if !mode.0 {
        return;
    }
    let hash = document.0.validation_hash();
    if live.computed_hash == Some(hash) {
        return;
    }
    live.state = editor_validation::live_validation(&document.0);
    live.computed_hash = Some(hash);
}

/// Tecla `E` (o botón "Editor") alterna el modo editor. Entrar fuerza la
/// vista 2D reutilizando la MISMA máquina de estados que Tab (guardando la
/// cámara 3D una vez por excursión, como `view_toggle`); salir vuelve siempre
/// a 3D. Con un gesto 3D en curso la conmutación se ignora (política simple:
/// sin estados a medio morir, mismo criterio que el resto de gates).
#[allow(clippy::too_many_arguments)]
pub fn editor_toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: MessageReader<UiActionMsg>,
    gesture_3d: Res<crate::app::GestureRes>,
    orbit: Res<OrbitRes>,
    mode: Res<EditorModeRes>,
    mut stage: ResMut<EditorStageRes>,
    mut transition: ResMut<ViewTransitionRes>,
    mut saved: ResMut<SavedOrbitRes>,
    mut draw_gesture: ResMut<EditorGestureRes>,
) {
    // El reader se drena SIEMPRE (aunque el gate descarte la conmutación):
    // mismo criterio que `cycle_candidates`.
    let button = actions.read().any(|msg| msg.0 == UiAction::ToggleEditor);
    if !(keys.just_pressed(KeyCode::KeyE) || button) {
        return;
    }
    if !matches!(gesture_3d.0, crate::app::ActiveGesture::None) {
        return;
    }
    if !mode.0 {
        // Vuelve a la fase de EDICIÓN en la que se estaba, no a una fija: quien
        // describía la forma y fue a ver cómo pliega, vuelve al árbol.
        stage.0.back_to_editor();
        // Cámara 3D guardada UNA vez por excursión (idéntico a Tab: si ya se
        // estaba en 2D, la excursión sigue siendo la misma y no se pisa).
        if saved.0.is_none() {
            saved.0 = Some(orbit.0);
        }
        if transition.0.target() == ViewMode::ThreeD {
            transition.0.toggle();
        }
    } else {
        stage.0.to_viewer();
        draw_gesture.0 = None;
        if transition.0.target() == ViewMode::TwoD {
            transition.0.toggle();
        }
    }
}

/// Cámara del modo editor: cenital encuadrando el RECTÁNGULO DE VISTA del
/// editor (6.4: zoom/paneo puros en `editor_view`; antes encuadraba el papel
/// fijo). Corre DESPUÉS de `view_toggle` y sobreescribe su órbita mientras
/// el editor está activo, con el mismo contrato de mezcla (blend 0 ⇒ cámara
/// 3D guardada exacta) — el zoom hereda gratis la transición 2D↔3D.
#[allow(clippy::too_many_arguments)]
pub fn editor_camera(
    mode: Res<EditorModeRes>,
    transition: Res<ViewTransitionRes>,
    saved: Res<SavedOrbitRes>,
    document: Res<EditorDocumentRes>,
    camera: Single<&Projection, With<Camera3d>>,
    free: Res<crate::ui::UiFreeAreaRes>,
    mut view: ResMut<EditorViewRes>,
    mut orbit: ResMut<OrbitRes>,
) {
    if !mode.0 {
        return;
    }
    let v = *view
        .0
        .get_or_insert_with(|| crate::editor_view::EditorView::reset(document.0.paper_extent()));
    let base = saved.0.unwrap_or(orbit.0);
    let (fov_y, aspect) = perspective_params(&camera);
    // Encuadre PROPIO del editor (no `top_down_orbit`): papel RECTO (yaw 0),
    // ajuste exacto al rectángulo de vista y centrado en el área que los
    // paneles de egui dejan libre. Ver `view_transition::editor_top_down_orbit`.
    let top = view_transition::editor_top_down_orbit(
        editor::paper_point_to_render(v.center),
        v.framed_half_extent() as f32,
        v.rotation as f32,
        fov_y,
        aspect,
        free.0,
    );
    orbit.0 = view_transition::blend_orbit(&base, &top, transition.0.blend());
}

/// Entrada de VISTA del editor (6.4), asentado en 2D: rueda = zoom al cursor
/// (una línea = un factor), MMB arrastra = paneo (re-anclando el punto de
/// papel agarrado bajo el cursor — convergente), `F` = reencuadrar el papel.
/// También publica la lectura en vivo del cursor para la barra de estado.
#[allow(clippy::too_many_arguments)]
pub fn editor_view_input(
    mode: Res<EditorModeRes>,
    transition: Res<ViewTransitionRes>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    scroll: Res<AccumulatedMouseScroll>,
    ui_hover: Res<ui::UiHoverRes>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    document: Res<EditorDocumentRes>,
    mut view: ResMut<EditorViewRes>,
    mut pan: ResMut<EditorPanGestureRes>,
    mut cursor_out: ResMut<EditorCursorRes>,
    tool: Res<EditorToolRes>,
) {
    if !mode.0 || !transition.0.is_settled_2d() {
        pan.0 = None;
        cursor_out.0 = None;
        return;
    }
    let (camera, camera_transform) = *camera;
    let cursor = cursor_paper_point(&window, camera, camera_transform);
    cursor_out.0 = cursor;
    let extent = document.0.paper_extent();
    let Some(v) = view.0 else {
        return;
    };

    // Zoom al cursor con la rueda (en el editor no hay plegado que la use;
    // `fold_scroll` está gateado a 3D asentado). CLAVE: normalizar por la UNIDAD
    // del scroll — el navegador y los trackpads reportan PÍXELES (~100 por
    // muesca), y elevar `ZOOM_PER_LINE` a ese exponente daba un zoom violento de
    // un golpe. Además se acota lo que un fotograma puede aportar.
    if scroll.delta.y != 0.0 && !ui_hover.0 {
        let raw = f64::from(scroll.delta.y);
        let lines = match scroll.unit {
            bevy::input::mouse::MouseScrollUnit::Line => raw,
            bevy::input::mouse::MouseScrollUnit::Pixel => raw / crate::editor_view::PIXELS_PER_LINE,
        }
        .clamp(
            -crate::editor_view::MAX_ZOOM_LINES_PER_FRAME,
            crate::editor_view::MAX_ZOOM_LINES_PER_FRAME,
        );
        let factor = crate::editor_view::ZOOM_PER_LINE.powf(lines);
        let target = cursor.unwrap_or(v.center);
        view.0 = Some(v.zoom_at(target, factor, extent));
    }

    // GIRO DE LA VISTA con el teclado: R en sentido horario, Shift+R en el otro,
    // de 15 en 15 grados (`EditorView::rotated_by_steps`). Sustituye al tirador
    // de la esquina, que giraba a mano alzada. Con Ctrl no: no es un atajo.
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    if keys.just_pressed(KeyCode::KeyR) && !ctrl {
        let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        view.0 = Some(v.rotated_by_steps(if shift { -1 } else { 1 }));
    }
    let cursor_px = window.cursor_position();

    // Paneo con MMB **o** con la MANO + botón izquierdo: la herramienta Mano (H)
    // o Espacio mantenido (ver `input_map::editor_hand_active`). Ambos re-anclan
    // el punto agarrado bajo el cursor, así que el papel «se pega» al puntero.
    let hand =
        input_map::editor_hand_active(tool.0 == EditorTool::Hand, keys.pressed(KeyCode::Space));
    // Un arrastre YA empezado sigue aunque el puntero cruce un panel; lo que no
    // se hace es EMPEZAR uno sobre la interfaz.
    let pan_pressed = buttons.pressed(MouseButton::Middle)
        || (hand && buttons.pressed(MouseButton::Left) && (pan.0.is_some() || !ui_hover.0));
    let pan_started = (buttons.just_pressed(MouseButton::Middle)
        || (hand && buttons.just_pressed(MouseButton::Left))
        || (hand && buttons.pressed(MouseButton::Left) && pan.0.is_none()))
        && !ui_hover.0;
    if pan_started {
        pan.0 = cursor_px;
    }
    if pan_pressed {
        // Desplazamiento INCREMENTAL: las dos muestras se convierten a papel con
        // la MISMA cámara, así que el retraso de la cámara se cancela en la
        // resta y no hay lazo que oscile. Ver `EditorPanGestureRes`.
        if let (Some(antes), Some(ahora), Some(current)) = (pan.0, cursor_px, view.0) {
            let paper_at = |px| {
                pick_ray_at(camera, camera_transform, px)
                    .and_then(|r| gizmo_arc::ray_plane_hit(&r, Vec3::ZERO, Vec3::Y))
                    .map(editor::paper_point_from_hit)
            };
            if let (Some(p0), Some(p1)) = (paper_at(antes), paper_at(ahora)) {
                view.0 = Some(current.pan((p0.0 - p1.0, p0.1 - p1.1), extent));
            }
        }
        pan.0 = cursor_px;
    } else if pan.0.is_some() {
        pan.0 = None;
    }

    // `F`: reencuadre del papel (mismo gesto que el encuadre 3D).
    if keys.just_pressed(KeyCode::KeyF) {
        view.0 = Some(crate::editor_view::EditorView::reset(extent));
    }
}

/// Ancho de la banda de regla alrededor del papel (fracción del lado): un
/// arrastre que EMPIEZA ahí crea una guía (vertical desde la banda
/// izquierda/derecha, horizontal desde la superior/inferior).
pub const RULER_BAND_RATIO: f64 = 0.06;
/// Zona MUERTA entre el papel y la banda de regla (fracción del lado): ahí el
/// clic es de la herramienta. Sin ella, empezar un trazo en el borde —el gesto
/// más común del origami— creaba una guía en cuanto el cursor caía un píxel
/// fuera del papel.
pub const RULER_DEAD_ZONE_RATIO: f64 = 0.02;

/// Entrada de GUÍAS (6.4), ANTES de las herramientas en la cadena: arrastrar
/// desde la banda de regla crea una guía; arrastrar una guía existente la
/// mueve; soltarla fuera del papel la elimina. Mientras hay gesto de guía,
/// las herramientas no ven el LMB (reclamo del puntero).
#[allow(clippy::too_many_arguments)]
pub fn editor_guide_input(
    mode: Res<EditorModeRes>,
    transition: Res<ViewTransitionRes>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    ui_hover: Res<ui::UiHoverRes>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut document: ResMut<EditorDocumentRes>,
    mut gesture: ResMut<EditorGuideGestureRes>,
    mut history: ResMut<EditorHistoryRes>,
    tool: Res<EditorToolRes>,
) {
    // La MANO reclama el LMB (ver `input_map::editor_hand_active`): arrastrar la
    // vista desde la banda de regla no debe crear una guía.
    if input_map::editor_hand_active(tool.0 == EditorTool::Hand, keys.pressed(KeyCode::Space)) {
        return;
    }
    use editor_core::document::GuideAxis;
    if !mode.0 || !transition.0.is_settled_2d() {
        gesture.0 = None;
        return;
    }
    let (camera, camera_transform) = *camera;
    let Some(p) = cursor_paper_point(&window, camera, camera_transform) else {
        return;
    };
    let (w, h) = document.0.paper_extent();
    let side = w.max(h);
    let band = side * RULER_BAND_RATIO;
    let grab_radius = side * DELETE_RADIUS_RATIO;

    if buttons.just_pressed(MouseButton::Left) && !ui_hover.0 {
        // 1. Guía existente bajo el cursor (solo si el cursor está sobre el
        //    papel o su banda — lejos no se pesca nada).
        let existing = document
            .0
            .guides()
            .iter()
            .filter(|g| {
                let d = match g.axis {
                    GuideAxis::Vertical => (p.0 - g.position).abs(),
                    GuideAxis::Horizontal => (p.1 - g.position).abs(),
                };
                d <= grab_radius
            })
            .min_by(|a, b| {
                let da = match a.axis {
                    GuideAxis::Vertical => (p.0 - a.position).abs(),
                    GuideAxis::Horizontal => (p.1 - a.position).abs(),
                };
                let db = match b.axis {
                    GuideAxis::Vertical => (p.0 - b.position).abs(),
                    GuideAxis::Horizontal => (p.1 - b.position).abs(),
                };
                da.partial_cmp(&db).unwrap()
            })
            .map(|g| g.id);
        if let Some(id) = existing {
            gesture.0 = Some(GuideDrag { id });
            return;
        }
        // 2. Banda de regla: crear guía nueva, PERO dejando una zona muerta
        //    pegada al papel — un pliegue que nace en el borde (lo normal en
        //    origami) es de la herramienta, no de la regla. Decisión pura y
        //    testeada en `editor::guide_band_axis`.
        let axis = editor::guide_band_axis(p, (w, h), band, side * RULER_DEAD_ZONE_RATIO);
        if let Some(axis) = axis {
            let pos = match axis {
                GuideAxis::Vertical => p.0,
                GuideAxis::Horizontal => p.1,
            };
            if let Some(id) = document.0.add_guide(axis, pos) {
                gesture.0 = Some(GuideDrag { id });
            }
        }
        return;
    }

    if buttons.pressed(MouseButton::Left) {
        if let Some(drag) = gesture.0 {
            if let Some(axis) = document.0.guides().iter().find(|g| g.id == drag.id).map(|g| g.axis)
            {
                let pos = match axis {
                    GuideAxis::Vertical => p.0,
                    GuideAxis::Horizontal => p.1,
                };
                let _ = document.0.set_guide_position(drag.id, pos);
            }
        }
        return;
    }

    if buttons.just_released(MouseButton::Left) {
        if let Some(drag) = gesture.0.take() {
            // Soltar fuera del papel = quitar la guía (gesto clásico).
            let outside = p.0 < 0.0 || p.0 > w || p.1 < 0.0 || p.1 > h;
            if outside {
                let _ = document.0.remove_guide(drag.id);
            }
            history.0.push_if_changed(document.0.clone());
        }
    }
}

/// Punto de papel bajo el cursor: rayo de picking contra el plano y = 0 del
/// render (donde vive el papel del editor), llevado a coordenadas del engine.
fn cursor_paper_point(
    window: &Window,
    camera: &Camera,
    camera_transform: &GlobalTransform,
) -> Option<(f64, f64)> {
    let cursor = window.cursor_position()?;
    let ray = pick_ray_at(camera, camera_transform, cursor)?;
    let hit = gizmo_arc::ray_plane_hit(&ray, Vec3::ZERO, Vec3::Y)?;
    Some(editor::paper_point_from_hit(hit))
}

/// Entrada de dibujo del modo editor (solo ASENTADO en 2D, mismo criterio que
/// la interacción 3D con `is_settled_3d`): arrastre LMB = nuevo trazo, RMB =
/// borrar cercano, `M`/`V` = pluma, `C` = reasignar cercano. Cada mutación
/// efectiva del sketch es UN gesto de historial (`push_if_changed`) e
/// invalida el veredicto de construcción anterior (el feedback describe el
/// dibujo actual o no describe nada).
#[allow(clippy::too_many_arguments)]
pub fn editor_draw_input(
    mode: Res<EditorModeRes>,
    tool: Res<EditorToolRes>,
    transition: Res<ViewTransitionRes>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    ui_hover: Res<ui::UiHoverRes>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    guide_gesture: Res<EditorGuideGestureRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut gesture: ResMut<EditorGestureRes>,
    pen: Res<EditorPenRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
) {
    // El gesto de guía (6.4) reclama el puntero: mientras exista, esta
    // herramienta no arranca ni continúa nada con el LMB. Lo MISMO vale para el
    // paneo con Espacio (`input_map::editor_pan_modifier`): el LMB es suyo
    // mientras dure, o dibujaríamos un trazo al arrastrar la vista.
    if guide_gesture.0.is_some() || input_map::editor_pan_modifier(keys.pressed(KeyCode::Space)) {
        gesture.0 = None;
        return;
    }
    if !mode.0 || tool.0 != EditorTool::Draw || !transition.0.is_settled_2d() {
        // Un arrastre no puede sobrevivir a un cambio de modo/vista/herramienta.
        if gesture.0.is_some() {
            gesture.0 = None;
        }
        return;
    }
    // (Las teclas de PLUMA ya NO viven aquí: ver `editor_tool_switch`.)

    let (camera, camera_transform) = *camera;
    let cursor = cursor_paper_point(&window, camera, camera_transform);
    let radius = document.0.paper_size() * DELETE_RADIUS_RATIO;
    let over_ui = ui_hover.0;

    // `C`: reasignar el trazo más cercano al cursor (corrección puntual).
    if keys.just_pressed(KeyCode::KeyC) {
        if let Some(p) = cursor {
            if document.0.toggle_assignment_near(p, radius).is_some() {
                history.0.push_if_changed(document.0.clone());
                feedback.0 = BuildFeedback::Idle;
            }
        }
    }

    // RMB: borrar el trazo más cercano (un click destinado a la UI es de la
    // UI, igual que en los gestos 3D).
    if buttons.just_pressed(MouseButton::Right) && !over_ui {
        if let Some(p) = cursor {
            if document.0.remove_near(p, radius).is_some() {
                history.0.push_if_changed(document.0.clone());
                feedback.0 = BuildFeedback::Idle;
            }
        }
    }

    // LMB: inicio / continuación / fin del arrastre de dibujo. Los extremos
    // crudos viven en el gesto; el snap es del modelo (preview y add).
    if buttons.just_pressed(MouseButton::Left) && !over_ui {
        if let Some(p) = cursor {
            // Un clic en el LIENZO —fuera del papel y de la banda de regla— es
            // de la CÁMARA, no de la pluma: ahí manda la manito. Se comprueba
            // aquí, en el instante de pulsar, y no consultando un gesto ajeno,
            // para que el resultado no dependa de en qué orden corran los
            // systems: la decisión la toma quien recibe el clic.
            //
            // Además arregla algo que ya estaba mal: un trazo empezado en mitad
            // del lienzo se recortaba al papel y aparecía pegado a un borde, sin
            // que nadie lo hubiera dibujado ahí.
            let band = document.0.paper_size() * (RULER_BAND_RATIO + RULER_DEAD_ZONE_RATIO);
            if editor::pointer_beyond_paper(p, document.0.paper_extent(), band) {
                return;
            }
            gesture.0 = Some(DrawGesture { start: p, current: p });
        }
        return;
    }
    if buttons.pressed(MouseButton::Left) {
        if let (Some(g), Some(p)) = (gesture.0.as_mut(), cursor) {
            g.current = p;
        }
        return;
    }
    if buttons.just_released(MouseButton::Left) {
        if let Some(g) = gesture.0.take() {
            // Degenerado tras snap ⇒ gesto sin efecto (click suelto): ni
            // trazo ni entrada de historial. El snap es de la HERRAMIENTA
            // (6.1): el documento recibe coordenadas YA resueltas. Ctrl =
            // «cualquier punto sobre línea» (7.1).
            let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
            if let Some((a, b, _)) = snapped_stroke(&document.0, g, ctrl) {
                // Pluma de CORTE: convivencia por GEOMETRÍA, sin modos (ADR-0003
                // + Fase 8). Si el trazo abarca el papel de borde a borde, RECORTA
                // la hoja (destructivo, conservando el trozo mayor) y el papel
                // pasa a ser un polígono. Si es una ranura interior, `cut_paper`
                // devuelve `NotBorderToBorder` y cae al camino de siempre: una
                // crease `Cut` que el motor convierte en cirugía kirigami al
                // simular. Deshacer funciona igual: el historial versiona el
                // documento entero por instantáneas.
                let reshaped = if pen.0 == SegmentAssignment::Cut {
                    match document.0.cut_paper(a, b) {
                        Ok(()) => true,
                        // Corte que NO abarca el papel: se RECHAZA con un motivo
                        // legible y sin dejar rastro en el lienzo. La pluma de
                        // corte son TIJERAS: recorta la hoja de borde a borde y
                        // nada más. Un trazo interior dejaba antes una línea
                        // púrpura (ranura kirigami) que se leía como un fallo:
                        // habías pedido cortar y el papel seguía entero.
                        Err(editor_core::paper_cut::CutError::NotBorderToBorder) => {
                            feedback.0 = BuildFeedback::EditNote(
                                "Corte inválido: solo se corta de borde a borde. Arrastra cruzando el papel de un lado al otro."
                                    .to_string(),
                            );
                            return;
                        }
                        Err(err) => {
                            warn!("corte de papel rechazado: {err}");
                            feedback.0 = BuildFeedback::EditNote(format!("Corte inválido: {err}"));
                            return;
                        }
                    }
                } else {
                    false
                };
                if reshaped {
                    history.0.push_if_changed(document.0.clone());
                    feedback.0 = BuildFeedback::Idle;
                } else if editor_core::document::segment_lies_on_border(
                    &document.0.paper_outline(),
                    a,
                    b,
                    document.0.paper_size() * BORDER_OVERLAP_RATIO,
                ) {
                    // Trazo APLASTADO sobre el borde: no es un pliegue, ese tramo
                    // ya es el canto del papel. Se descarta con aviso en vez de
                    // dejar que reviente al simular («Mountain sobre Border»),
                    // que además señalaba un punto aparentemente vacío porque la
                    // línea quedaba oculta bajo el contorno. Pasa sin buscarlo:
                    // tanto el snap de borde como la REJILLA llevan los extremos
                    // al contorno.
                    feedback.0 = BuildFeedback::EditNote(
                        "Ese trazo cae sobre el borde del papel: el borde no es un pliegue"
                            .to_string(),
                    );
                } else if document.0.add_crease(a, b, pen.0).ok().flatten().is_some() {
                    history.0.push_if_changed(document.0.clone());
                    feedback.0 = BuildFeedback::Idle;
                }
            }
        }
    }
}

/// Trae el patrón que se está viendo en 3D al EDITOR (`Ctrl+E`), como documento
/// editable.
///
/// Cierra el círculo que faltaba: el editor solo iba HACIA el 3D, así que un
/// preset, un candidato de la IA o un FOLD importado no se podían modificar —
/// había que redibujarlos desde cero. El importador existe desde 6.1
/// (`editor_core::import`); lo que faltaba era la puerta.
///
/// Es EXPLÍCITO a propósito, no un efecto de la tecla `E`: adoptar un documento
/// reemplaza lo que haya en el editor y reinicia su historial, y eso no puede
/// pasar por accidente al alternar de vista. Si hay una sesión de física activa
/// se toma SU patrón (es el que se está viendo), y si no, el del modelo rígido.
#[allow(clippy::too_many_arguments)]
pub fn edit_current_pattern(
    mut actions: MessageReader<UiActionMsg>,
    keys: Res<ButtonInput<KeyCode>>,
    model: Res<crate::app::FoldModelRes>,
    physics: Res<crate::app::PhysicsSessionRes>,
    // Derivado de la fase: solo lectura (ver `editor_build`).
    mode: Res<EditorModeRes>,
    mut transition: ResMut<ViewTransitionRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut selection: ResMut<EditorSelectionRes>,
    mut view: ResMut<EditorViewRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    mut stage: ResMut<EditorStageRes>,
) {
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let button = actions.read().any(|m| m.0 == UiAction::EditCurrentPattern);
    if mode.0 || !(button || (ctrl && keys.just_pressed(KeyCode::KeyE))) {
        return;
    }
    let cp = match physics.0.as_ref() {
        Some(view) => &view.cp,
        None => &model.0.cp,
    };
    // Si lo que se ve ES el patron del propio documento (el 3D salio de el), no hay nada que
    // traer: reimportarlo lo reemplazaba por una copia con la rejilla renombrada, los elementos
    // renumerados y los vertices con ruido de 1e-13, y lo dejaba «Sin guardar» (y el autoguardado
    // escribia esa copia) sin que nadie hubiera tocado nada. Se vuelve al editor con el documento
    // tal cual.
    if shows_the_documents_own_pattern(&document.0, cp) {
        enter_pattern_editor(&mut stage, &mut transition);
        return;
    }
    let divisions = document.0.grid_divisions();
    match editor_core::import::document_from_crease_pattern(cp, divisions) {
        Ok(imported) => {
            crate::file_io::adopt_document(
                imported,
                None,
                &mut document,
                &mut history,
                &mut selection,
                &mut view,
                &mut feedback,
            );
            // Traer un patrón al editor es, por definición, ir a AJUSTARLO.
            enter_pattern_editor(&mut stage, &mut transition);
        }
        Err(err) => {
            // `ImportError` no implementa `Display` (es un enum estructural del
            // crate puro); `Debug` basta para el aviso y evita inventar textos.
            warn!("editar patron: no se pudo importar: {err:?}");
            feedback.0 = BuildFeedback::Rejected(format!("No se pudo editar: {err:?}"));
        }
    }
}

/// ¿Es `cp` exactamente el patrón que sale de planarizar `document`? Entonces el 3D que se ve
/// es el del propio documento (la planarización es determinista). Compara por su forma
/// serializada: `CreasePattern` no es `PartialEq`.
fn shows_the_documents_own_pattern(
    document: &EditorDocument,
    cp: &engine::cp::CreasePattern,
) -> bool {
    let Ok(own) = document.to_crease_pattern() else {
        return false;
    };
    matches!((serde_json::to_string(&own), serde_json::to_string(cp)), (Ok(a), Ok(b)) if a == b)
}

/// Pliega el documento por FÍSICA (tecla `F6` o botón «Plegar fisica»).
///
/// Es la salida para el origami COMPLEJO: `bar_hinge_solve` certifica
/// trayectorias rígidas de 1 GDL —la disciplina del origami rígido— y los
/// diseños de Lang no tienen ninguna, así que «Simular en 3D» los rechaza sin
/// que haya nada malo en el patrón. Aquí se relaja hacia los ángulos objetivo
/// con `engine::physics`, sin exigir 1 GDL.
///
/// Solo LANZA: validar y montar la sesión corre en segundo plano (ver
/// `build_task`) y lo recoge [`editor_build_finish`], igual que `Enter`.
pub fn editor_fold_physics(
    mut actions: MessageReader<UiActionMsg>,
    keys: Res<ButtonInput<KeyCode>>,
    // Derivado de la fase: solo lectura (ver `editor_build`).
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    mut build_task: ResMut<EditorBuildTaskRes>,
    mut mv: ResMut<crate::mv_assign_ui::MvAssignRes>,
    mut out: BuildOutcome,
) {
    let button = actions.read().any(|m| m.0 == UiAction::FoldPhysics);
    if !mode.0 || !(button || keys.just_pressed(KeyCode::F6)) {
        return;
    }
    // Una construcción a la vez (ver `editor_build`).
    if build_task.is_computing() {
        return;
    }
    // ¿Ya está plegado por física ESTE dibujo? Entonces no se recalcula nada.
    if reuse_built(&mut out, &document.0, BuildRequest::Physics) {
        return;
    }
    let cp = match document.0.to_crease_pattern() {
        Ok(cp) => cp,
        Err(err) => {
            out.feedback.0 = BuildFeedback::Rejected(err.to_string());
            out.rejection.0 = Some(rejection_from_planar_error(&err));
            return;
        }
    };
    // Aquí Kawasaki era «innegociable» y NO tenía por qué serlo: este camino es
    // el de la FÍSICA, que no certifica nada — simula. Vetar aquí era la
    // contradicción más gorda del editor: se rechazaba el dibujo por no
    // APLANAR justo antes de entrar al único camino que nunca prometió
    // aplanarlo. Medido: un vértice de grado 4 con un rayo desviado 30° viola
    // Kawasaki y la física lo pliega con 0.00 % de deformación.
    //
    // Lo que sí se conserva es DECIRLO: el informe se guarda entero y el
    // diálogo lo enseña como aviso localizable en el lienzo.
    out.rejection.0 = None;
    // Sin montes y valles tampoco hay física que correr (ver `editor_build`).
    if require_assignment(&mut out, &mut mv, &document.0) {
        return;
    }
    build_task.start(cp, document.0.clone(), BuildRequest::Physics);
    out.feedback.0 = BuildFeedback::Computing;
}

/// Pre-chequeo INSTANTÁNEO de «Simular en 3D» / «Plegar física»: si el patrón
/// parece no traer montes y valles (el mismo criterio que el panel), avisa con
/// `NeedsAssignment`, pide al panel que baje a «Montes y valles» y devuelve
/// `true` (quien llama NO lanza nada). El modelo 3D no se toca.
fn require_assignment(
    out: &mut BuildOutcome,
    mv: &mut crate::mv_assign_ui::MvAssignRes,
    document: &EditorDocument,
) -> bool {
    if !mv.doc_looks_unassigned(document) {
        return false;
    }
    out.feedback.0 = BuildFeedback::NeedsAssignment;
    out.rejection.0 = None;
    mv.scroll_to_section = true;
    true
}

/// «1 vértice» / «N vértices»: la cuenta de bloqueos del aviso del papel rígido.
fn plural_vertices(n: usize) -> String {
    if n == 1 {
        "1 vértice".to_string()
    } else {
        format!("{n} vértices")
    }
}

/// El detalle LOCALIZABLE del aviso de 0 GDL, para el diálogo del editor: un
/// ítem por vértice bloqueante, con su posición para ir a él en el lienzo (igual
/// que las violaciones de Kawasaki/Maekawa). `None` si no hay nada que señalar.
fn physics_rejection(report: &ValidationReport, reason: PhysicsReason) -> Option<RejectionInfo> {
    if reason != PhysicsReason::NotRigid
        || report.rigid_dof != Some(0)
        || report.rigid_blockers.is_empty()
    {
        return None;
    }
    let items = report
        .rigid_blockers
        .iter()
        .map(|b| {
            let texto = if b.degree == 2 {
                "Vértice con 2 pliegues en ángulo (una V): no gira. Haz que alguno cruce \
                 recto el vértice y siga hasta el otro lado del papel, o añade un cuarto \
                 pliegue."
            } else {
                "Vértice con 3 pliegues en direcciones distintas: no gira. Haz que alguno \
                 cruce recto el vértice, o añade un cuarto pliegue."
            };
            (texto.to_string(), Some(b.position))
        })
        .collect();
    Some(RejectionInfo {
        warning: true,
        summary: format!(
            "El papel es rígido: {} sin giro. Se simula con física, de forma aproximada.",
            plural_vertices(report.rigid_blockers.len())
        ),
        items,
    })
}

/// El aviso de un plegado por FÍSICA, que SALIÓ ADELANTE (ámbar, no rojo).
fn physics_warning(report: &ValidationReport, reason: PhysicsReason) -> Option<String> {
    if reason == PhysicsReason::NotRigid {
        // Se pidió el camino rígido: lo que el usuario necesita saber es POR QUÉ
        // no lo hubo. El aviso NOMBRA el motivo, que no es el mismo en los dos
        // extremos del conteo de GDL; ver `ValidationReport::rigid_dof`.
        // Demasiado grande para el solver rígido: no se midió NADA, así que no se dice «rígido»
        // ni «no se pliega»; se dice lo que pasó. Sigue abriendo por física.
        if report.rigid_too_large {
            return Some(
                "El patrón es demasiado grande para comprobar si pliega sin deformarse. Se \
                 simula con física, de forma aproximada."
                    .to_string(),
            );
        }
        return Some(match report.rigid_dof {
            // Mensaje CORTO: este texto va en la barra de estado, y uno largo se
            // salia de la ventana. La explicacion entera (que hacer) va en el
            // dialogo, ver `physics_rejection`.
            Some(0) => match report.rigid_blockers.first() {
                Some(first) => format!(
                    "El papel es rígido: {} sin giro, el primero en ({:.2}, {:.2}). Se \
                     simula con física. Detalle: abre el editor (E).",
                    plural_vertices(report.rigid_blockers.len()),
                    first.position.0,
                    first.position.1
                ),
                None => "El papel es rígido (hay un vértice que no puede girar). Se simula con \
                         física, de forma aproximada."
                    .to_string(),
            },
            Some(n) if n > 1 => format!(
                "El papel tiene {n} grados de libertad: no hay una sola forma plegada sino una \
                 familia. Se simula con física, de forma aproximada."
            ),
            _ => "El papel no se pliega de forma rígida: se simula con física, de forma \
                  aproximada."
                .to_string(),
        });
    }
    // Maekawa es un AVISO (ADR-0001), no un veto, y el texto se reescribió
    // para que se lea como lo que es. El anterior empezaba por «Plegado
    // APROXIMADO» y hablaba del teorema antes que del papel; leído desde
    // el otro lado sonaba a «esto ha salido mal», cuando lo que dice es
    // que la figura no se dejará aplastar del todo. El plegado en 3D
    // funciona igual — medido: vértices que violan Maekawa los resuelve
    // `bar_hinge_solve` con trayectoria completa.
    //
    // Kawasaki entra en el mismo saco desde 6.2, y por el mismo motivo:
    // habla de APLANAR. Va primero porque es la condición de ángulos, y
    // un vértice que la viola no aplana ni cambiándole la asignación
    // M/V — mientras que Maekawa sí se arregla con la tecla C.
    match (report.kawasaki_violations.first(), report.maekawa_violations.first()) {
        (Some(k), _) => Some(format!(
            "Esta figura se pliega, pero no se aplanara del todo: los angulos de un \
             vertice no cierran (Kawasaki, residuo {:.2e}). Es una propiedad de tu \
             dibujo, no un fallo — el origami complejo lo hace constantemente.",
            k.residual
        )),
        (None, Some(v)) => Some(format!(
            "Esta figura se pliega, pero no se aplanara del todo: un vertice junta \
             {}M/{}V y para aplanarse tendria que haber dos de diferencia. Es una \
             propiedad de tu dibujo, no un fallo.",
            v.mountains, v.valleys
        )),
        (None, None) => None,
    }
}

/// Cruza el PUENTE: del muñeco de palos al crease pattern (8.10).
///
/// Aquí está el cambio de nivel que le faltaba al editor. Las herramientas de
/// dibujo trabajan sobre pliegues y chocan contra Kawasaki y Maekawa; esta pide
/// una FORMA y deja que el motor derive un patrón que pliega por construcción.
///
/// El resultado se adopta como documento por el MISMO camino que un generador o
/// un archivo importado (`file_io::adopt_document`), así que entra al historial
/// y se puede deshacer: un diseño no es un modo aparte, es un documento más.
#[allow(clippy::too_many_arguments)]
pub fn editor_design_from_tree(
    mut actions: MessageReader<UiActionMsg>,
    keys: Res<ButtonInput<KeyCode>>,
    mode: Res<EditorModeRes>,
    tree: Res<EditorTreeRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut selection: ResMut<EditorSelectionRes>,
    mut view: ResMut<EditorViewRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    mut stage: ResMut<EditorStageRes>,
) {
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let by_key = shift && keys.just_pressed(KeyCode::KeyT);
    let requested = actions.read().any(|m| m.0 == UiAction::DesignFromTree) || by_key;
    if !requested || !mode.0 {
        return;
    }
    let paper = document.0.paper_size();
    match editor_core::generators::tree_design_from_sketch(&tree.sketch, paper) {
        Ok(doc) => {
            crate::file_io::adopt_document(
                doc,
                None,
                &mut document,
                &mut history,
                &mut selection,
                &mut view,
                &mut feedback,
            );
            // Y se SALE de la fase árbol, por el mismo motivo que un generador:
            // traer un patrón al editor es ir a ajustarlo. Sin esto el patrón
            // recién nacido aparecía atenuado y sin ratón —la fase árbol quita
            // el ratón a lo que atenúa— y parecía que no hubiera pasado nada.
            // Los dos caminos que producen un patrón deben terminar igual.
            stage.0.go(DesignStage::Pattern);
        }
        // El diseño puede fallar por motivos REALES y declarados —el
        // empaquetado no cabe, un polígono activo no es convexo—, no por un
        // fallo del programa. Se enseña el motivo tal cual lo nombra el motor.
        Err(err) => {
            feedback.0 = BuildFeedback::Rejected(format!("No se pudo diseñar: {err}"));
        }
    }
}

/// Cambios de FASE por atajo (`T` / `P`) o por click en la barra (8.10).
///
/// La fase 3 (visor) NO se atiende aquí: ir al 3D es «Simular en 3D», que
/// valida, decide rígido o física y puede RECHAZAR. Tratarla como un cambio de
/// pestaña más prometería un viaje que a veces no ocurre.
pub fn editor_stage_input(
    mut actions: MessageReader<UiActionMsg>,
    keys: Res<ButtonInput<KeyCode>>,
    mode: Res<EditorModeRes>,
    mut stage: ResMut<EditorStageRes>,
) {
    let mut requested = None;
    for msg in actions.read() {
        match msg.0 {
            UiAction::StageTree => requested = Some(DesignStage::Tree),
            UiAction::StagePattern => requested = Some(DesignStage::Pattern),
            _ => {}
        }
    }
    if !mode.0 {
        // Desde el visor solo se vuelve por `E`/`Ctrl+E`, que ya saben a qué
        // fase devolverte. Un atajo de fase aquí saltaría a 2D por sorpresa.
        return;
    }
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    if !ctrl && !shift {
        // `Shift+T` es GENERAR el patrón, no cambiar de fase (ver
        // `editor_design_from_tree`); por eso la guarda de shift.
        if keys.just_pressed(KeyCode::KeyT) {
            requested = Some(DesignStage::Tree);
        }
        if keys.just_pressed(KeyCode::KeyP) {
            requested = Some(DesignStage::Pattern);
        }
    }
    if let Some(to) = requested {
        stage.0.go(to);
    }
}

/// Color del PAPEL en el lienzo 2D. Es contra esto contra lo que se atenúa un
/// pliegue, no contra el fondo de la escena: las líneas se pintan SOBRE la hoja.
const PAPER_SURFACE_COLOR: Color = Color::srgb(0.93, 0.91, 0.86);

/// Cómo pinta el overlay de validación un vértice: radio y color, o `None` si no se pinta.
///
/// * Kawasaki es GEOMETRÍA (ángulos): se ve siempre que falle.
/// * Maekawa / plano-plegabilidad hablan de la ASIGNACIÓN: mientras el patrón parezca no traer
///   montes y valles (`unassigned`) no hay nada que juzgar y el ámbar sería ruido.
/// * Con «Ver marcas» apagado (`marks_visible`) se ocultan los vértices que FALLAN; el verde
///   discreto de «todo bien» no es una marca de fallo.
fn vertex_marker_style(
    marker: &editor_validation::VertexMarker,
    unassigned: bool,
    marks_visible: bool,
) -> Option<(f32, Color)> {
    if !marker.kawasaki_ok {
        return marks_visible.then_some((MARKER_VIOLATION_RADIUS, VERTEX_KAWASAKI_COLOR));
    }
    if !marker.maekawa_ok || !marker.flat_fold_ok {
        return (marks_visible && !unassigned)
            .then_some((MARKER_VIOLATION_RADIUS, VERTEX_NOT_FLAT_COLOR));
    }
    Some((MARKER_OK_RADIUS, VERTEX_LOCAL_OK_COLOR))
}

/// Los marcadores del BORDE (franjas y abanicos que no pliegan, ver `editor_validation`): solo
/// existen si fallan, así que con «Ver marcas» apagado no se pinta ninguno. El color es el de
/// «no pliega plano» (el borde no tiene Kawasaki propio que lo distinga).
fn border_marker_style(
    marker: &editor_validation::BorderMarker,
    marks_visible: bool,
) -> Option<(f32, Color)> {
    let radius =
        if marker.is_fan() { MARKER_VIOLATION_RADIUS } else { MARKER_VIOLATION_RADIUS * 0.6 };
    marks_visible.then_some((radius, VERTEX_NOT_FLAT_COLOR))
}

/// Atenúa un color mezclándolo hacia el PAPEL en vez de bajarle el alfa.
///
/// Los gizmos de Bevy sobre WebGL2 no dan una mezcla alfa fiable —el resultado
/// depende del orden de pintado, que aquí no se controla—, así que un `alpha`
/// bajo daría líneas que a veces se ven y a veces no. Mezclar hacia el color de
/// la hoja es determinista y da exactamente lo que se busca: presente pero
/// callado.
pub(crate) fn dim_toward_paper(color: Color, factor: f32) -> Color {
    if factor >= 1.0 {
        return color;
    }
    let c = color.to_srgba();
    let paper = PAPER_SURFACE_COLOR.to_srgba();
    let mix = |a: f32, b: f32| b + (a - b) * factor;
    Color::srgb(mix(c.red, paper.red), mix(c.green, paper.green), mix(c.blue, paper.blue))
}

/// El editor habla en tuplas `(f64, f64)` y el motor en `Point2<f64>`. La
/// conversión vive AQUÍ, en la frontera, y en un solo sitio: el boceto usa el
/// vocabulario del motor porque es a `engine::tree` a quien alimenta.
fn to_sketch_point(p: (f64, f64)) -> nalgebra::Point2<f64> {
    nalgebra::Point2::new(p.0, p.1)
}

/// Traduce el ratón a operaciones sobre el BOCETO DE ÁRBOL (8.10).
///
/// El gesto está pensado para dibujar un muñeco de un tirón, sin modos: click
/// en vacío CRECE una punta desde el nodo seleccionado (o crea el primero),
/// click sobre un nodo lo selecciona, arrastrar lo mueve, `Supr` lo borra. Las
/// REGLAS (ciclos, duplicados, qué se puede borrar) no están aquí: viven en
/// `tree_sketch` y se testean sin abrir la app.
#[allow(clippy::too_many_arguments)]
pub fn editor_tree_input(
    transition: Res<ViewTransitionRes>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    ui_hover: Res<ui::UiHoverRes>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    document: Res<EditorDocumentRes>,
    mut tree: ResMut<EditorTreeRes>,
    stage: Res<EditorStageRes>,
) {
    // El paneo con Espacio reclama el LMB (ver `editor_draw_input`).
    if input_map::editor_pan_modifier(keys.pressed(KeyCode::Space)) {
        return;
    }
    if !stage.0.current().tree_is_interactive() || !transition.0.is_settled_2d() {
        tree.dragging = None;
        return;
    }
    let (camera, camera_transform) = *camera;
    let cursor = cursor_paper_point(&window, camera, camera_transform).map(to_sketch_point);
    let radius = document.0.paper_size() * TREE_NODE_PICK_RATIO;

    if keys.just_pressed(KeyCode::Delete) || keys.just_pressed(KeyCode::Backspace) {
        if let Some(i) = tree.selected {
            match tree.sketch.remove_node(i) {
                Ok(()) => {
                    tree.selected = None;
                    tree.last_error = None;
                }
                Err(err) => tree.last_error = Some(err.to_string()),
            }
        }
        return;
    }
    if keys.just_pressed(KeyCode::Escape) {
        tree.selected = None;
        return;
    }

    // ARRASTRE: mientras el botón siga pulsado, el nodo agarrado sigue al ratón.
    if let (Some(i), Some(p)) = (tree.dragging, cursor) {
        if buttons.pressed(MouseButton::Left) {
            let _ = tree.sketch.move_node(i, p);
            return;
        }
        tree.dragging = None;
    }
    if !buttons.just_pressed(MouseButton::Left) || ui_hover.0 {
        return;
    }
    let Some(p) = cursor else {
        return;
    };
    tree.last_error = None;
    match tree.sketch.nearest_node(p, radius) {
        // Sobre un nodo: seleccionarlo y quedar listo para arrastrar. Un click
        // sin mover lo deja seleccionado, que es de donde crecerá la siguiente
        // punta — el mismo gesto sirve para las dos cosas.
        Some(i) => {
            tree.selected = Some(i);
            tree.dragging = Some(i);
        }
        // En vacío: crecer desde el seleccionado, o sembrar el primer nodo.
        None => match tree.selected {
            Some(from) => match tree.sketch.grow_from(from, p) {
                Ok(new) => tree.selected = Some(new),
                Err(err) => tree.last_error = Some(err.to_string()),
            },
            None => {
                let i = tree.sketch.add_node(p);
                tree.selected = Some(i);
            }
        },
    }
}

/// Configuración de snapping de la herramienta de dibujo: el motor COMPLETO
/// de `editor_core::snapping` (rejilla con familias + extremos + medios +
/// intersecciones + guías + ángulos de 22.5°), con el radio de captura de
/// objetos igual al de borrado. `ctrl` activa «cualquier punto sobre línea»
/// (7.1, como ORIPA).
fn draw_snap_config(document: &EditorDocument, ctrl: bool) -> SnapConfig {
    let mut cfg = SnapConfig::all(document.paper_size() * DELETE_RADIUS_RATIO);
    cfg.any_point_on_line = ctrl;
    cfg
}

/// Trazo snapeado del gesto en curso: ancla por [`snapping::snap_point`],
/// extremo por [`snapping::snap_drag_end`] (con snap angular). `None` si
/// soltarlo ahora sería degenerado. Devuelve también el [`SnapKind`] del
/// extremo para el indicador visual del preview.
/// Un trazo ya snapeado: sus dos extremos y QUE lo capturo.
type SnappedStroke = ((f64, f64), (f64, f64), SnapKind);

fn snapped_stroke(document: &EditorDocument, g: DrawGesture, ctrl: bool) -> Option<SnappedStroke> {
    let cfg = draw_snap_config(document, ctrl);
    let start = snapping::snap_point(document, g.start, &cfg).point;
    let end = snapping::snap_drag_end(document, start, g.current, &cfg);
    (start != end.point).then_some((start, end.point, end.kind))
}

/// Cambia la herramienta activa (`S`/`D`, o los botones — mismo camino vía
/// `UiActionMsg`, contrato de 4.4). Cambiar de herramienta aborta el gesto
/// de la otra (sin estados a medio morir).
// Sistema de Bevy: cada argumento es un recurso que inyecta el planificador,
// no un parametro que nadie tenga que pasar a mano.
#[allow(clippy::too_many_arguments)]
pub fn editor_tool_switch(
    mode: Res<EditorModeRes>,
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: MessageReader<UiActionMsg>,
    mut tool: ResMut<EditorToolRes>,
    mut pen: ResMut<EditorPenRes>,
    mut draw_gesture: ResMut<EditorGestureRes>,
    mut select_gesture: ResMut<EditorSelectGestureRes>,
    mut context_menu: ResMut<EditorContextMenuRes>,
    mut axiom: ResMut<EditorAxiomToolRes>,
    mut selection: ResMut<EditorSelectionRes>,
) {
    let mut requested: Option<EditorTool> = None;
    for msg in actions.read() {
        match msg.0 {
            UiAction::ToolSelect => requested = Some(EditorTool::Select),
            UiAction::ToolDraw => requested = Some(EditorTool::Draw),
            UiAction::ToolAxiom => requested = Some(EditorTool::Axiom),
            UiAction::ToolHand => requested = Some(EditorTool::Hand),
            _ => {}
        }
    }
    if !mode.0 {
        return;
    }
    // Con Ctrl pulsado NINGUNA de estas teclas es un atajo de herramienta:
    // `Ctrl+D` DUPLICA y `Ctrl+C/V` son portapapeles. Sin esta guarda, duplicar
    // te sacaba de la herramienta Seleccionar en mitad del gesto.
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    if !ctrl {
        if keys.just_pressed(KeyCode::KeyS) {
            requested = Some(EditorTool::Select);
        }
        if keys.just_pressed(KeyCode::KeyD) {
            requested = Some(EditorTool::Draw);
        }
        if keys.just_pressed(KeyCode::KeyA) {
            requested = Some(EditorTool::Axiom);
        }
        if keys.just_pressed(KeyCode::KeyH) {
            requested = Some(EditorTool::Hand);
        }

        // PLUMA (M/V/X). Antes vivían dentro de `editor_draw_input`, GATEADAS a
        // la herramienta Dibujar: con Seleccionar activa no hacían nada, pero los
        // botones del panel sí cambiaban la pluma. Resultado: la pluma se quedaba
        // «pegada» (pulsar V no la sacaba de Corte) y el arrastre hacía
        // rubber-band cuando el usuario creía estar cortando.
        //
        // Elegir pluma es DECIR QUE QUIERES DIBUJAR con ella, así que además
        // activa la herramienta Dibujar: pulsar X y arrastrar corta, sin pasos
        // intermedios que memorizar.
        let pen_key = if keys.just_pressed(KeyCode::KeyM) {
            Some(SegmentAssignment::Mountain)
        } else if keys.just_pressed(KeyCode::KeyV) {
            Some(SegmentAssignment::Valley)
        } else if keys.just_pressed(KeyCode::KeyX) {
            Some(SegmentAssignment::Cut)
        } else {
            None
        };
        if let Some(p) = pen_key {
            pen.0 = p;
            requested = Some(EditorTool::Draw);
        }
    }
    if let Some(t) = requested {
        if t != tool.0 {
            // La selección se vacía (con su hover) solo al pasar a una herramienta
            // que CREA geometría (ver `tool_clears_selection`): con ella activa el
            // trazo seguiría marcado sin que nada pudiera actuar sobre él. La
            // MANO (navegación, cuando exista) conserva la selección A PROPÓSITO:
            // mover la vista no cambia lo seleccionado (criterio Figma/ORIPA).
            if tool_clears_selection(t) {
                selection.0.clear();
                selection.0.set_hover(None);
            }
            tool.0 = t;
            draw_gesture.0 = None;
            select_gesture.0 = None;
            context_menu.0 = None;
            // Al entrar en Axiomas por primera vez, arranca en O1 (el panel
            // permite cambiarlo); un axioma ya en curso se conserva.
            if t == EditorTool::Axiom && axiom.tool.is_none() {
                axiom.tool = Some(AxiomTool::new(axiom_tool::Axiom::O1));
            }
        }
    }
}

/// Entrada de la herramienta AXIOMAS (6.6), solo asentado en 2D. Cada LMB
/// aporta la siguiente entrada que el axioma pide: un PUNTO (cursor snapeado
/// con el motor completo) o una RECTA (la del trazo/guía/borde más cercano,
/// vía [`axiom_tool::line_under_cursor`]). Al completar el axioma se resuelve
/// y cada recta solución se recorta al papel y se inserta como REFERENCIA;
/// luego el axioma se reinicia para repetir. `Esc`/`Retroceso` deshacen el
/// último clic. El estado y la geometría son PUROS: aquí solo se traduce input.
#[allow(clippy::too_many_arguments)]
pub fn editor_axiom_input(
    mode: Res<EditorModeRes>,
    tool: Res<EditorToolRes>,
    transition: Res<ViewTransitionRes>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    ui_hover: Res<ui::UiHoverRes>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut document: ResMut<EditorDocumentRes>,
    mut axiom: ResMut<EditorAxiomToolRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
) {
    // El paneo con Espacio reclama el LMB (ver `editor_draw_input`).
    if input_map::editor_pan_modifier(keys.pressed(KeyCode::Space)) {
        return;
    }
    if !mode.0 || tool.0 != EditorTool::Axiom || !transition.0.is_settled_2d() {
        return;
    }
    let output = axiom.output; // se lee antes del préstamo mutable de `t`
    let Some(t) = axiom.tool.as_mut() else {
        return;
    };
    // Deshacer el último pick.
    if keys.just_pressed(KeyCode::Escape) || keys.just_pressed(KeyCode::Backspace) {
        t.undo();
        return;
    }
    if !buttons.just_pressed(MouseButton::Left) || ui_hover.0 {
        return;
    }
    let (camera, camera_transform) = *camera;
    let Some(p) = cursor_paper_point(&window, camera, camera_transform) else {
        return;
    };
    let radius = document.0.paper_size() * DELETE_RADIUS_RATIO;
    let advanced = match t.next_input() {
        Some(axiom_tool::InputKind::Point) => {
            let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
            let snapped =
                snapping::snap_point(&document.0, p, &draw_snap_config(&document.0, ctrl)).point;
            t.push_point(snapped)
        }
        Some(axiom_tool::InputKind::Line) => {
            match axiom_tool::line_under_cursor(&document.0, p, radius) {
                Some(line) => t.push_line(line),
                None => false,
            }
        }
        None => false,
    };
    if !advanced || !t.is_ready() {
        return;
    }
    // Construcción completa: resolver y materializar cada resultado (7.4). Las
    // RECTAS (O1–O7) se recortan al papel; los SEGMENTOS (incentro, por valor)
    // se insertan tal cual. El modo de salida decide referencia o crease M/V.
    let outline = document.0.paper_outline();
    let mut inserted = 0usize;
    for c in t.solve() {
        let seg = match c {
            Construction::Line(l) => axioms::clip_to_paper(l, &outline),
            Construction::Segment(a, b) => Some((a, b)),
        };
        if let Some((a, b)) = seg {
            let ok = match output {
                AxiomOutput::Reference => document.0.add_reference(a, b),
                AxiomOutput::Mountain => document.0.add_crease(a, b, SegmentAssignment::Mountain),
                AxiomOutput::Valley => document.0.add_crease(a, b, SegmentAssignment::Valley),
            };
            if ok.ok().flatten().is_some() {
                inserted += 1;
            }
        }
    }
    t.reset();
    let noun = match output {
        AxiomOutput::Reference => "referencia(s)",
        _ => "pliegue(s)",
    };
    axiom.status = if inserted > 0 {
        format!("{inserted} {noun} generado(s)")
    } else {
        "Sin solución para esta configuración".to_string()
    };
    if inserted > 0 {
        history.0.push_if_changed(document.0.clone());
        feedback.0 = BuildFeedback::Idle;
    }
}

/// Radio de los handles de extremo (fracción del lado, algo mayor que el de
/// borrado para que agarrar un extremo gane a agarrar el trazo).
const HANDLE_RADIUS_RATIO: f64 = 0.02;
/// Umbral de rubber-band minúsculo que degrada a CLICK (fracción del lado).
const CLICK_RECT_RATIO: f64 = 0.005;

/// Estado mutable de la herramienta Seleccionar agrupado (Bevy admite 16
/// parámetros por system; agrupar los `ResMut` mantiene la firma legible).
#[derive(bevy::ecs::system::SystemParam)]
pub struct SelectToolState<'w> {
    pub document: ResMut<'w, EditorDocumentRes>,
    pub selection: ResMut<'w, EditorSelectionRes>,
    pub gesture: ResMut<'w, EditorSelectGestureRes>,
    pub clipboard: ResMut<'w, EditorClipboardRes>,
    pub history: ResMut<'w, EditorHistoryRes>,
    pub feedback: ResMut<'w, EditorFeedbackRes>,
    pub context_menu: ResMut<'w, EditorContextMenuRes>,
    pub focus: ResMut<'w, EditorFocusRes>,
    pub constraints: ResMut<'w, EditorConstraintStateRes>,
}

/// Entrada de la herramienta SELECCIONAR (6.3), solo asentado en 2D:
/// - hover del elemento editable más cercano;
/// - LMB: handle de extremo de un seleccionado → mover extremo; elemento →
///   seleccionar (click/Ctrl) y mover selección; vacío → rubber-band (que
///   al soltar minúsculo degrada a click);
/// - Supr/Retroceso borra la selección; Ctrl+C/V/D copia/pega/duplica;
/// - RMB abre el menú contextual (posición de pantalla para egui).
#[allow(clippy::too_many_arguments)]
pub fn editor_select_input(
    mode: Res<EditorModeRes>,
    tool: Res<EditorToolRes>,
    transition: Res<ViewTransitionRes>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    ui_hover: Res<ui::UiHoverRes>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    guide_gesture: Res<EditorGuideGestureRes>,
    mut state: SelectToolState,
) {
    let SelectToolState {
        document,
        selection,
        gesture,
        clipboard,
        history,
        feedback,
        context_menu,
        focus,
        constraints: constraint_state,
    } = &mut state;
    // El gesto de guía (6.4) y el paneo con Espacio reclaman el puntero (ver
    // editor_draw_input).
    if guide_gesture.0.is_some() || input_map::editor_pan_modifier(keys.pressed(KeyCode::Space)) {
        gesture.0 = None;
        return;
    }
    if !mode.0 || tool.0 != EditorTool::Select || !transition.0.is_settled_2d() {
        if gesture.0.is_some() {
            gesture.0 = None;
        }
        return;
    }
    let (camera, camera_transform) = *camera;
    let cursor = cursor_paper_point(&window, camera, camera_transform);
    let side = document.0.paper_size();
    let pick_radius = side * DELETE_RADIUS_RATIO;
    let handle_radius = side * HANDLE_RADIUS_RATIO;
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let over_ui = ui_hover.0;

    // Hover (fuera de gesto).
    if gesture.0.is_none() {
        let hover = cursor.and_then(|p| document.0.nearest_editable(p, pick_radius));
        selection.0.set_hover(hover);
    }

    // Atajos de edición (independientes del puntero).
    if keys.just_pressed(KeyCode::Delete) || keys.just_pressed(KeyCode::Backspace) {
        let ids: Vec<ElementId> = selection.0.selected().to_vec();
        if document.0.delete_elements(&ids) > 0 {
            selection.0.retain_existing(|id| document.0.element(id).is_some());
            history.0.push_if_changed(document.0.clone());
            feedback.0 = BuildFeedback::Idle;
        }
    }
    if ctrl && keys.just_pressed(KeyCode::KeyC) {
        let ids: Vec<ElementId> = selection.0.selected().to_vec();
        if !ids.is_empty() {
            clipboard.0 = document.0.copy_elements(&ids);
        }
    }
    let paste_offset = document.0.grid_step();
    if ctrl && keys.just_pressed(KeyCode::KeyV) && !clipboard.0.is_empty() {
        if let Ok(new_ids) = document.0.paste(&clipboard.0, (paste_offset, paste_offset)) {
            if !new_ids.is_empty() {
                selection.0.select_exact(&new_ids);
                history.0.push_if_changed(document.0.clone());
                feedback.0 = BuildFeedback::Idle;
            }
        }
    }
    if ctrl && keys.just_pressed(KeyCode::KeyD) {
        let ids: Vec<ElementId> = selection.0.selected().to_vec();
        if let Ok(new_ids) = document.0.duplicate_elements(&ids, (paste_offset, paste_offset)) {
            if !new_ids.is_empty() {
                selection.0.select_exact(&new_ids);
                history.0.push_if_changed(document.0.clone());
                feedback.0 = BuildFeedback::Idle;
            }
        }
    }

    // Menú contextual: RMB (la posición de pantalla es la del cursor).
    if buttons.just_pressed(MouseButton::Right) && !over_ui {
        if let Some(pos) = window.cursor_position() {
            context_menu.0 = Some((pos.x, pos.y));
        }
    }

    // Gesto LMB.
    if buttons.just_pressed(MouseButton::Left) && !over_ui {
        focus.0 = None;
        if let Some(p) = cursor {
            gesture.0 = Some(start_select_gesture(
                &document.0,
                &mut selection.0,
                p,
                ctrl,
                pick_radius,
                handle_radius,
            ));
        }
    } else if buttons.pressed(MouseButton::Left) {
        if let (Some(g), Some(p)) = (gesture.0.as_mut(), cursor) {
            advance_select_gesture(&mut document.0, &selection.0, g, p);
        }
    } else if buttons.just_released(MouseButton::Left) {
        if let Some(g) = gesture.0.take() {
            // Extremos que el arrastre FIJA (6.7): el solver ajustará el resto.
            let pinned = pinned_for_gesture(&g, &selection.0);
            finish_select_gesture(&mut document.0, &mut selection.0, g, ctrl, pick_radius, side);
            // Re-resolución de restricciones alrededor del arrastre: los
            // extremos movidos mandan, la variedad se reproyecta (análogo 2D
            // de `project_to_valid_configuration`).
            if let Some(pins) = pinned {
                if !document.0.constraints().is_empty() {
                    let cs = document.0.constraints().to_vec();
                    let out =
                        constraints::solve(&mut document.0, &cs, &pins, &SolverConfig::default());
                    constraint_state.statuses = out.statuses;
                    constraint_state.residual = out.residual_norm;
                }
            }
            if history.0.push_if_changed(document.0.clone()) {
                feedback.0 = BuildFeedback::Idle;
            }
        }
    }
}

/// Extremos que un gesto de la herramienta Seleccionar mantiene FIJOS al
/// re-resolver restricciones (6.7): el extremo o los elementos que se
/// arrastraron. `None` para el rubber-band (no mueve geometría).
fn pinned_for_gesture(g: &SelectGesture, selection: &Selection2D) -> Option<Vec<PointRef>> {
    match g {
        SelectGesture::MoveEndpoint { id, end } => Some(vec![PointRef::new(*id, *end)]),
        SelectGesture::MoveElements { .. } => {
            let pins: Vec<PointRef> = selection
                .selected()
                .iter()
                .flat_map(|&id| {
                    [PointRef::new(id, EndpointRef::P1), PointRef::new(id, EndpointRef::P2)]
                })
                .collect();
            Some(pins)
        }
        SelectGesture::RubberBand { .. } => None,
    }
}

/// Decide el gesto que arranca un LMB de la herramienta Seleccionar.
fn start_select_gesture(
    document: &EditorDocument,
    selection: &mut Selection2D,
    p: (f64, f64),
    ctrl: bool,
    pick_radius: f64,
    handle_radius: f64,
) -> SelectGesture {
    // 1. Handle de extremo de un elemento YA seleccionado.
    for &id in selection.selected() {
        if let Some(e) = document.element(id) {
            if !document.element_editable(e) {
                continue;
            }
            let (p1, p2) = e.kind.endpoints();
            let d1 = ((p.0 - p1.0).powi(2) + (p.1 - p1.1).powi(2)).sqrt();
            let d2 = ((p.0 - p2.0).powi(2) + (p.1 - p2.1).powi(2)).sqrt();
            if d1 <= handle_radius && d1 <= d2 {
                return SelectGesture::MoveEndpoint { id, end: EndpointRef::P1 };
            }
            if d2 <= handle_radius {
                return SelectGesture::MoveEndpoint { id, end: EndpointRef::P2 };
            }
        }
    }
    // 2. Elemento bajo el cursor: seleccionar y preparar movimiento.
    if let Some(id) = document.nearest_editable(p, pick_radius) {
        if !selection.is_selected(id) {
            selection.click(id, ctrl);
        }
        let orig_ref = document
            .element(selection.selected().first().copied().unwrap_or(id))
            .map(|e| e.kind.endpoints().0)
            .unwrap_or(p);
        return SelectGesture::MoveElements { grab: p, orig_ref, applied: (0.0, 0.0) };
    }
    // 3. Vacío: rubber-band (multi conserva lo previo al soltar).
    SelectGesture::RubberBand { start: p, current: p, multi: ctrl }
}

/// Avanza el gesto frame a frame.
fn advance_select_gesture(
    document: &mut EditorDocument,
    selection: &Selection2D,
    g: &mut SelectGesture,
    p: (f64, f64),
) {
    // El arrastre de selección no usa «cualquier punto sobre línea» (ese modo
    // es del trazado); Ctrl aquí sigue reservado a la multi-selección.
    let cfg = draw_snap_config(document, false);
    match g {
        SelectGesture::RubberBand { current, .. } => *current = p,
        SelectGesture::MoveEndpoint { id, end } => {
            // Snap completo con ancla en el OTRO extremo (permite el snap
            // angular de 22.5° al reposicionar).
            if let Some(e) = document.element(*id) {
                let (p1, p2) = e.kind.endpoints();
                let anchor = match end {
                    EndpointRef::P1 => p2,
                    EndpointRef::P2 => p1,
                };
                let snapped = snapping::snap_drag_end(document, anchor, p, &cfg);
                let _ = document.move_endpoint(*id, *end, snapped.point);
            }
        }
        SelectGesture::MoveElements { grab, orig_ref, applied } => {
            // El punto de referencia (primer extremo del primer seleccionado
            // en el agarre) se re-snapea; se aplica solo el delta restante.
            let desired = snapping::snap_point(
                document,
                (orig_ref.0 + (p.0 - grab.0), orig_ref.1 + (p.1 - grab.1)),
                &cfg,
            )
            .point;
            let total = (desired.0 - orig_ref.0, desired.1 - orig_ref.1);
            let step = (total.0 - applied.0, total.1 - applied.1);
            if step != (0.0, 0.0) {
                let ids: Vec<ElementId> = selection.selected().to_vec();
                document.translate_elements(&ids, step);
                *applied = total;
            }
        }
    }
}

/// Cierra el gesto al soltar.
fn finish_select_gesture(
    document: &mut EditorDocument,
    selection: &mut Selection2D,
    g: SelectGesture,
    ctrl: bool,
    pick_radius: f64,
    side: f64,
) {
    if let SelectGesture::RubberBand { start, current, multi } = g {
        let (min_x, max_x) = (start.0.min(current.0), start.0.max(current.0));
        let (min_y, max_y) = (start.1.min(current.1), start.1.max(current.1));
        let tiny = side * CLICK_RECT_RATIO;
        if (max_x - min_x) < tiny && (max_y - min_y) < tiny {
            // Click: seleccionar lo más cercano o limpiar en vacío.
            match document.nearest_editable(current, pick_radius) {
                Some(id) => selection.click(id, ctrl),
                None => selection.click_empty(ctrl),
            }
            return;
        }
        // Selección por ventana: elementos EDITABLES con ambos extremos dentro.
        let inside = |p: (f64, f64)| p.0 >= min_x && p.0 <= max_x && p.1 >= min_y && p.1 <= max_y;
        let ids: Vec<ElementId> = document
            .elements()
            .iter()
            .filter(|e| document.element_editable(e))
            .filter(|e| {
                let (p1, p2) = e.kind.endpoints();
                inside(p1) && inside(p2)
            })
            .map(|e| e.id)
            .collect();
        selection.rubber_band(&ids, multi);
    }
}

/// Poda la selección tras cualquier mutación del documento (borrado,
/// undo/redo): una selección jamás apunta a IDs inexistentes.
pub fn editor_selection_prune(
    document: Res<EditorDocumentRes>,
    mut selection: ResMut<EditorSelectionRes>,
) {
    if document.is_changed() {
        selection.0.retain_existing(|id| document.0.element(id).is_some());
    }
}

/// Ctrl+Z / Ctrl+Y (o Ctrl+Shift+Z) sobre el historial del SKETCH, solo con
/// el editor activo y sin arrastre en curso. El undo/redo de plegado 3D
/// (`app::undo_redo`) queda inactivo fuera de la vista 3D asentada por su
/// propio gate: ambos historiales nunca compiten por la misma pulsación.
#[allow(clippy::too_many_arguments)]
pub fn editor_undo_redo(
    mode: Res<EditorModeRes>,
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: MessageReader<crate::ui::UiActionMsg>,
    gesture: Res<EditorGestureRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    mut view: ResMut<EditorViewRes>,
) {
    // Drenado del reader ANTES de los gates (mismo convenio que el resto).
    let (mut undo_button, mut redo_button) = (false, false);
    for msg in actions.read() {
        match msg.0 {
            crate::ui_panel::UiAction::Undo => undo_button = true,
            crate::ui_panel::UiAction::Redo => redo_button = true,
            _ => {}
        }
    }
    if !mode.0 || gesture.0.is_some() {
        return;
    }
    let restored = match input_map::history_action(
        keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight),
        keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight),
        keys.just_pressed(KeyCode::KeyZ),
        keys.just_pressed(KeyCode::KeyY),
        undo_button,
        redo_button,
    ) {
        input_map::HistoryAction::Undo => history.0.undo().cloned(),
        input_map::HistoryAction::Redo => history.0.redo().cloned(),
        input_map::HistoryAction::None => None,
    };
    if let Some(snapshot) = restored {
        view.0 = view_after_history(view.0, document.0.paper_extent(), snapshot.paper_extent());
        document.0 = snapshot;
        feedback.0 = BuildFeedback::Idle;
    }
}

/// La vista tras deshacer/rehacer: se conserva si el papel restaurado tiene la misma
/// extensión que el actual y, si difiere (p. ej. tras «Empezar de cero»), se SUELTA para que
/// `editor_camera` la reencuadre al papel nuevo en vez de dejar el zoom del anterior.
pub(crate) fn view_after_history(
    view: Option<crate::editor_view::EditorView>,
    current_extent: (f64, f64),
    restored_extent: (f64, f64),
) -> Option<crate::editor_view::EditorView> {
    if current_extent == restored_extent {
        view
    } else {
        None
    }
}

/// `Enter` (o el botón "Construir 3D"): sketch → `to_crease_pattern` →
/// validación local OBLIGATORIA → `FoldModel::from_cp`, por el MISMO camino
/// de documento-nuevo que candidatos (2.8) y presets (3.3). Cualquier rechazo
/// deja el sketch INTACTO y el motivo consultable en [`EditorFeedbackRes`]
/// (más log; el color del botón lo pinta `ui::button_visuals`).
///
/// Este system solo hace lo BARATO (planarizar y mirar que haya algo que
/// plegar) y LANZA lo caro —validación y trayectoria— como tarea de fondo; lo
/// recoge [`editor_build_finish`]. Ver `build_task` para el porqué.
pub fn editor_build(
    keys: Res<ButtonInput<KeyCode>>,
    mut actions: MessageReader<UiActionMsg>,
    document: Res<EditorDocumentRes>,
    // `Res` y NO `ResMut` a propósito: este flag lo DERIVA
    // `sync_editor_mode_from_stage` de la fase. Pedirlo mutable seria dejar la
    // puerta abierta a una segunda fuente de verdad, que es justo lo que el
    // refactor de fases quito. Ahora lo impide el compilador.
    mode: Res<EditorModeRes>,
    mut build_task: ResMut<EditorBuildTaskRes>,
    mut mv: ResMut<crate::mv_assign_ui::MvAssignRes>,
    mut out: BuildOutcome,
) {
    // Drenado incondicional del reader, mismo criterio que el resto.
    let button = actions.read().any(|msg| msg.0 == UiAction::BuildFromSketch);
    if !mode.0 {
        return;
    }
    if !(keys.just_pressed(KeyCode::Enter) || button) {
        return;
    }
    // Una construcción a la vez: un segundo `Enter` mientras calcula no
    // lanza otra (competirían por el mismo hueco y la CPU).
    if build_task.is_computing() {
        return;
    }
    // 0. ¿Ya está construido ESTE dibujo? Volver del editor sin tocarlo no debe
    //    pagar otra vez validación, recorrido y afinado: se sale al visor con
    //    lo que sigue en memoria.
    if reuse_built(&mut out, &document.0, BuildRequest::Rigid) {
        return;
    }
    // 1. Planarización (geometría del engine; el error es explicable en
    //    términos del trazado y NO cambia de documento).
    let cp = match document.0.to_crease_pattern() {
        Ok(cp) => cp,
        Err(err) => {
            warn!("simular en 3D: el trazado no planariza: {err}");
            out.feedback.0 = BuildFeedback::Rejected(err.to_string());
            out.rejection.0 = Some(rejection_from_planar_error(&err));
            return;
        }
    };
    // 1b. ¿Hay algo que plegar? Un papel SIN montes ni valles no es un patrón
    //     difícil: es un patrón vacío. Sin esta guarda seguía camino y acababa
    //     en el fallback de física con el mensaje equivocado («sin plegado
    //     rígido»), que culpa a la geometría de algo que solo es una hoja en
    //     blanco. El motor ya se defiende del panic (`NoFoldCreases`); esto es
    //     para que el usuario lea la causa REAL.
    if !cp.creases.iter().any(|c| c.assignment.is_fold()) {
        out.feedback.0 = BuildFeedback::Rejected(
            "No hay nada que plegar: dibuja al menos un monte (M) o un valle (V).".to_string(),
        );
        out.rejection.0 = None;
        return;
    }
    // 1c. ¿El patrón NO trae montes y valles? Sin ellos no hay plegado que
    //     simular: se avisa AL INSTANTE con la salida («Calcular montes y
    //     valles») en vez de lanzar una tarea que acabaría en un fallo.
    if require_assignment(&mut out, &mut mv, &document.0) {
        return;
    }
    // 2. Validación local OBLIGATORIA (principio nº 1: NADA se muestra
    //    plegado sin `validate_crease_pattern`; misma puerta que candidatos
    //    y presets) + trayectoria: la parte CARA, en segundo plano.
    build_task.start(cp, document.0.clone(), BuildRequest::Rigid);
    out.feedback.0 = BuildFeedback::Computing;
}

/// «Cancelar» lo que se está calculando (botón, o `Escape` mientras calcula): ver
/// [`crate::build_task::CancelTarget`].
///
/// * La construcción: avisa al cálculo, libera el hueco y deja el aviso en reposo. El resultado
///   que llegue tarde se descarta en `poll`.
/// * En 3D, el recorrido de la física a medias: deshace el «Simular en 3D» (sin sesión, sin
///   trabajo, de vuelta al editor). El modelo rígido anterior y el documento no se tocan.
/// * En 3D, el afinado: se para con lo ya afinado.
/// * En 3D, el plegado completo: como el «Cancelar» del panel (no se relanza solo).
///
/// `Escape` solo cuenta mientras hay algo que cancelar (fuera de eso es de las herramientas, que
/// lo usan para deshacer un punto o quitar la selección: pueden actuar a la vez, es inocuo).
#[allow(clippy::too_many_arguments)]
pub fn editor_cancel_build(
    mut actions: MessageReader<UiActionMsg>,
    keys: Res<ButtonInput<KeyCode>>,
    mode: Res<EditorModeRes>,
    mut build_task: ResMut<EditorBuildTaskRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    mut view: CancelViewParams,
) {
    use crate::build_task::{cancel_target, work_in_flight, CancelTarget};
    // Drenado incondicional del reader, mismo criterio que el resto.
    let button = actions.read().any(|m| m.0 == UiAction::CancelBuild);
    if !(button || keys.just_pressed(KeyCode::Escape)) {
        return;
    }
    let work = match (view.physics.as_deref(), view.figure.as_deref()) {
        (Some(physics), Some(figure)) => {
            work_in_flight(build_task.is_computing(), mode.0, physics, figure)
        }
        // Sin los recursos del 3D (tests del editor solo): solo puede haber construcción.
        _ => crate::build_task::WorkInFlight {
            build: build_task.is_computing(),
            in_3d: false,
            folding: false,
            refining: false,
            full_fold: false,
        },
    };
    match cancel_target(work) {
        None => {}
        Some(CancelTarget::Build) => {
            build_task.cancel();
            // «Calculando» ya no describe nada: el intento se abandonó.
            if feedback.0 == BuildFeedback::Computing {
                feedback.0 = BuildFeedback::Idle;
            }
        }
        Some(CancelTarget::Simulation) => {
            if let Some(mut physics) = view.physics {
                physics.0 = None;
            }
            if let Some(mut figure) = view.figure {
                figure.cancel();
            }
            // Lo anotado describía el 3D que se acaba de tirar: reutilizarlo sería entrar a nada.
            if let Some(mut built) = view.built {
                built.invalidate();
            }
            feedback.0 = BuildFeedback::Idle;
            // De vuelta al editor por el MISMO camino que la tecla E.
            view.stage.0.back_to_editor();
            if let (Some(mut saved), Some(orbit)) = (view.saved, view.orbit) {
                if saved.0.is_none() {
                    saved.0 = Some(orbit.0);
                }
            }
            if view.transition.0.target() == ViewMode::ThreeD {
                view.transition.0.toggle();
            }
        }
        Some(CancelTarget::Refinement) => {
            if let Some(physics) = view.physics.as_deref_mut().and_then(|p| p.0.as_mut()) {
                physics.session.stop_refinement();
            }
        }
        Some(CancelTarget::FullFold) => {
            if let Some(mut figure) = view.figure {
                figure.cancel_by_user();
            }
        }
    }
}

/// Lo del 3D que «Cancelar» puede tocar. Opcional: los tests del editor montan solo el 2D.
#[derive(bevy::ecs::system::SystemParam)]
pub struct CancelViewParams<'w> {
    physics: Option<ResMut<'w, crate::app::PhysicsSessionRes>>,
    figure: Option<ResMut<'w, crate::final_figure::FinalFigureRes>>,
    built: Option<ResMut<'w, crate::build_task::Built3dRes>>,
    saved: Option<ResMut<'w, SavedOrbitRes>>,
    orbit: Option<Res<'w, OrbitRes>>,
    stage: ResMut<'w, EditorStageRes>,
    transition: ResMut<'w, ViewTransitionRes>,
}

/// Recoge la construcción que lanzó [`editor_build`] cuando termina, y aplica
/// su veredicto por el MISMO camino de documento-nuevo que candidatos (2.8) y
/// presets (3.3): selección, feedback, resaltado, historial 3D y animación
/// desde cero, reencuadre de cámara y salida del modo editor hacia 3D.
///
/// Si el dibujo cambió o se salió del editor mientras calculaba, el resultado
/// se descarta: describe un documento que ya no es el de la pantalla.
#[allow(clippy::too_many_arguments)]
pub fn editor_build_finish(
    document: Res<EditorDocumentRes>,
    camera: Single<&Projection, With<Camera3d>>,
    mode: Res<EditorModeRes>,
    mut build_task: ResMut<EditorBuildTaskRes>,
    mut saved: ResMut<SavedOrbitRes>,
    mut model: ResMut<FoldModelRes>,
    mut history_3d: ResMut<HistoryRes>,
    mut selection: ResMut<SelectionRes>,
    mut drag_feedback: ResMut<DragFeedbackRes>,
    mut highlight: ResMut<CollisionHighlightRes>,
    mut anim: ResMut<FoldAnimationRes>,
    mut physics: ResMut<crate::app::PhysicsSessionRes>,
    mut out: BuildOutcome,
) {
    // Se lee ANTES de `poll`: al entregar el resultado, la tarea se suelta.
    let request = build_task.pending_request();
    let computation = match build_task.poll(&document.0, mode.0) {
        BuildPoll::Idle | BuildPoll::Computing => return,
        BuildPoll::Stale => {
            // «Calculando» ya no describe nada: el intento se abandonó.
            if out.feedback.0 == BuildFeedback::Computing {
                out.feedback.0 = BuildFeedback::Idle;
            }
            return;
        }
        BuildPoll::Done(computation) => computation,
    };
    match computation {
        // ¿El ÚNICO impedimento es que no pliega RÍGIDO? Entonces no es un
        // patrón malo: es origami que no pertenece a la clase 1-GDL —como todo
        // el origami complejo—. En vez de rechazarlo, se pliega por FÍSICA
        // (8.9). `Enter` significa «lleva mi patrón al 3D», y eso es lo que hace:
        // por el camino certificado si puede, y por el aproximado si no, siempre
        // diciendo cuál usó.
        //
        // Kawasaki dejó de ser veto aquí, igual que dejó de serlo en el
        // validador (ADR-0001, ampliado en 6.2). Vetaba dibujos que pliegan:
        // medido sobre un vértice de grado 4 al que se le desvía un rayo,
        //
        //   desvío 0°   cumple Kawasaki   PLIEGA 1-GDL   deformación 0.01 %
        //   desvío 5°   VIOLA  Kawasaki   PLIEGA 1-GDL   deformación 0.00 %
        //   desvío 15°  VIOLA  Kawasaki   PLIEGA 1-GDL   deformación 0.00 %
        //   desvío 30°  VIOLA  Kawasaki   PLIEGA 1-GDL   deformación 0.00 %
        //
        // Kawasaki decide si el vértice APLANA, y `Enter` no pide aplanar:
        // pide llevar el dibujo al 3D. El origami complejo lo viola a diario.
        //
        // Las colisiones SÍ siguen siendo veto: eso es papel atravesando papel,
        // y no hay forma honesta de enseñarlo.
        BuildComputation::Physics { session: sesion, cp, report, reason, rigid_hint } => {
            // Reencuadre diferido, igual que el camino rígido: `view_toggle`
            // restaura `saved` al asentarse en 3D. SIN esto la cámara se quedaba
            // con la órbita CENITAL del editor, mirando el papel a plomo: se
            // entra al 3D sin ver nada del relieve.
            let (fov_y, aspect) = perspective_params(&camera);
            let folded: Vec<Vec3> =
                sesion.positions().iter().map(crate::fold_model::engine_to_render).collect();
            let mut framed = saved.0.unwrap_or(orbit_fallback());
            framed.pitch = DEFAULT_FOLDED_PITCH;
            framed.frame_points(&folded, fov_y, aspect, 0.5);
            saved.0 = Some(framed);
            out.feedback.0 = match physics_warning(&report, reason) {
                Some(t) => BuildFeedback::Warning(t),
                None => BuildFeedback::Idle,
            };
            physics.0 = Some(crate::app::PhysicsView::new(*sesion, cp).with_rigid_hint(rigid_hint));
            // Los vertices que bloquean (0 GDL) quedan como aviso localizable.
            out.rejection.0 = physics_rejection(&report, reason);
            // Un 3D nuevo: lo anotado antes ya no lo describe, lo de ahora sí.
            out.built.invalidate();
            if let Some(request) = request {
                out.built.record(document.0.clone(), request, out.feedback.0.clone());
            }
            // Salida a 3D por el MISMO camino que el plegado rígido.
            leave_editor_for_viewer(&mut out.stage, &mut out.draw_gesture, &mut out.transition);
        }
        BuildComputation::Invalid { cp, report } => {
            warn!("simular en 3D: el patrón no valida: {report:?}");
            // Un rechazo no deja copia que luego se salte la construcción.
            out.built.invalidate();
            let info = rejection_from_report(&cp, &report);
            out.feedback.0 = BuildFeedback::Rejected(info.summary.clone());
            out.rejection.0 = Some(info);
        }
        BuildComputation::Failed(err) => {
            // Defensivo: un CP validado debe resolver trayectoria, y una sesión
            // de física montarse; si no, se rechaza explicando, sin panic ni
            // documento a medias.
            warn!("construir 3D: no se pudo construir: {err}");
            out.built.invalidate();
            out.rejection.0 = None;
            out.feedback.0 = BuildFeedback::Rejected(err);
        }
        BuildComputation::Ready(new_model) => {
            // 3. Trayectoria + documento nuevo (mismo camino que 2.8/3.3).
            info!(
                "construir 3D: documento de {} elementos cargado como documento 3D",
                document.0.len()
            );
            out.rejection.0 = None;
            selection.0 = SelectionState::default();
            drag_feedback.0 = None;
            highlight.0.clear();
            history_3d.0 = History::new(new_model.snapshot(), DEFAULT_CAPACITY);
            anim.0 = FoldAnimation::default();
            // Reencuadre diferido: `view_toggle` restaura `saved` al asentarse
            // en 3D, así que el encuadre del documento nuevo se guarda AHÍ
            // (conservando el yaw del usuario), no en la órbita actual (que
            // sigue siendo la cenital del editor durante la transición).
            let (fov_y, aspect) = perspective_params(&camera);
            let mut framed = saved.0.unwrap_or(orbit_fallback());
            framed.frame_points(&new_model.current_positions(), fov_y, aspect, 0.5);
            saved.0 = Some(framed);
            model.0 = *new_model;
            // El rígido nuevo gobierna la escena: una sesión de física de un
            // plegado anterior le robaría el slider y la malla (`physics.0` manda).
            physics.0 = None;
            out.feedback.0 = BuildFeedback::Built;
            out.built.invalidate();
            if let Some(request) = request {
                out.built.record(document.0.clone(), request, BuildFeedback::Built);
            }
            // Salida del modo editor hacia 3D (mismo camino que la tecla E).
            leave_editor_for_viewer(&mut out.stage, &mut out.draw_gesture, &mut out.transition);
        }
    }
}

/// Detalle estructurado de un error de planarización: los que llevan (x, y)
/// dan item localizable en el lienzo.
pub(crate) fn rejection_from_planar_error(err: &PlanarError) -> RejectionInfo {
    let position = match err {
        PlanarError::ConflictingOverlap { x, y, .. }
        | PlanarError::DanglingCrease { x, y }
        | PlanarError::NonSimpleFace { x, y }
        | PlanarError::CutTooShort { x, y } => Some((*x, *y)),
        _ => None,
    };
    RejectionInfo {
        warning: false,
        summary: err.to_string(),
        items: vec![(err.to_string(), position)],
    }
}

/// Detalle estructurado del informe de validación: una entrada por violación
/// por vértice (con su posición de papel) y una por etapa fallida global.
/// Traduce el motivo técnico de «no pliega plano» a algo que un diseñador pueda
/// ACTUAR. El `{:?}` original volcaba la estructura en crudo —radianes incluidos—
/// y era ilegible justo donde el usuario más ayuda necesita.
fn flat_fold_message(kind: &engine::flat_fold::FlatFoldViolationKind) -> String {
    use engine::flat_fold::FlatFoldViolationKind as K;
    let deg = |r: &f64| format!("{:.1}", r.to_degrees());
    match kind {
        K::VertexOutOfRange => "Vértice inexistente en el patrón".to_string(),
        K::DegenerateGeometry { .. } => {
            "Geometría degenerada aquí (trazo de longitud cero o coordenada inválida)".to_string()
        }
        K::BorderCreaseAtInteriorVertex { .. } => {
            "Un pliegue del borde llega a un vértice interior: el papel se acaba ahí".to_string()
        }
        K::DegreeNotFoldable { degree } => format!(
            "Este vértice tiene {degree} pliegues: para plegar plano hacen falta un número PAR"
        ),
        K::Kawasaki { residual } => format!(
            "Kawasaki: los ángulos alternos no se compensan (sobran {}°). Ninguna asignación M/V lo arregla — hay que mover la geometría",
            deg(residual)
        ),
        K::BigLittleBig { little, shared, .. } => format!(
            "Big-Little-Big: el sector más pequeño ({}°) está delimitado por dos pliegues {:?} iguales; uno de los dos debe cambiar",
            deg(little),
            shared
        ),
        K::GeneralizedBigLittleBig { run_len, equal_sector, mountains, valleys, .. } => format!(
            "Big-Little-Big generalizado: {run_len} sectores iguales de {}° rodeados por otros mayores, con {mountains}M/{valleys}V en sus pliegues (la diferencia no puede pasar de 1)",
            deg(equal_sector)
        ),
        K::CrimpStuck { creases, sectors } => {
            let uniform = sectors
                .first()
                .map(|first| sectors.iter().all(|s| (s - first).abs() < 1e-9));
            let shape = match (uniform, sectors.first()) {
                (Some(true), Some(first)) => format!(" (todos de {}°)", deg(first)),
                _ => String::new(),
            };
            format!(
                "Con esta asignación M/V el vértice NO pliega plano: {} pliegues{}. Prueba a cambiar la montaña/valle de alguno con la tecla C",
                creases.len(),
                shape
            )
        }
    }
}

fn rejection_from_report(
    cp: &engine::cp::CreasePattern,
    report: &ValidationReport,
) -> RejectionInfo {
    let pos = |v: usize| (cp.vertices[v].position.x, cp.vertices[v].position.y);
    let mut items: Vec<(String, Option<(f64, f64)>)> = Vec::new();
    for k in &report.kawasaki_violations {
        items.push((
            format!(
                "Este vertice no APLANA (Kawasaki, residuo {:.2e}). No impide plegar en 3D: \
                 solo dice que la figura no quedara plana como una hoja doblada.",
                k.residual
            ),
            Some(pos(k.vertex)),
        ));
    }
    for m in &report.maekawa_violations {
        items.push((
            format!("Maekawa violado ({}M / {}V)", m.mountains, m.valleys),
            Some(pos(m.vertex)),
        ));
    }
    for f in &report.flat_fold_violations {
        items.push((flat_fold_message(&f.kind), Some(pos(f.vertex))));
    }
    if report.rigid_foldability == StageStatus::Failed {
        // El motivo NO es el mismo en los dos extremos, y decir siempre «malla
        // densa» era mentir en el caso más frecuente del editor: tres pliegues
        // que concurren en un punto dan un vértice RÍGIDO (0 GDL), que es lo
        // contrario de tener demasiados.
        items.push((
            match report.rigid_dof {
                _ if report.rigid_too_large => "El patron es demasiado grande para comprobar si \
                            pliega sin deformarse: no se ha podido medir. Se plegara con \
                            fisica, de forma aproximada."
                    .to_string(),
                Some(0) => "El papel no se DOBLA por aqui: hay un vertice interior donde los \
                            pliegues concurren sin dejar giro posible. Pasa con DOS pliegues \
                            en angulo (una V) y con TRES que salen en direcciones distintas. \
                            Solucion: haz que alguno pase RECTO por el vertice y siga hasta el \
                            otro lado del papel (una recta que cruza si gira), o anade un \
                            cuarto pliegue."
                    .to_string(),
                Some(n) if n > 1 => format!(
                    "El patron tiene {n} grados de libertad: no hay UNA forma plegada, hay una \
                     familia. Este solver solo certifica mecanismos de 1 GDL (tipo tira, como \
                     el Miura); se plegara con fisica, de forma aproximada."
                ),
                _ => "El solver rigido no ha podido recorrer este patron.".to_string(),
            },
            None,
        ));
    }
    if report.collision_free == StageStatus::Failed {
        items.push(("El plegado atraviesa el papel (colisión de caras)".to_string(), None));
    }
    let summary = match items.len() {
        0 => "el patrón no valida".to_string(),
        1 => items[0].0.clone(),
        n => format!("{n} problemas de validación (ver diálogo)"),
    };
    RejectionInfo { warning: false, summary, items }
}

/// Órbita de reserva si no había cámara guardada (imposible en la práctica:
/// entrar al editor siempre guarda una; defensivo, no camino real).
fn orbit_fallback() -> crate::camera_controller::OrbitState {
    crate::camera_controller::OrbitState { yaw: 0.6, ..Default::default() }
}

/// La malla del documento plegable se OCULTA en modo editor (la escena del
/// editor es el papel del sketch, no el CP del documento) y se restaura al
/// salir. Solo escribe si difiere, para no invalidar render en frames quietos.
/// Hundimiento de la rejilla en unidades de mundo (proporcional al papel, ver
/// [`GRID_DEPTH_RATIO`]).
fn grid_depth_offset(document: &EditorDocument) -> f32 {
    document.paper_size() as f32 * GRID_DEPTH_RATIO
}

/// Genera/actualiza la malla del papel BLANCO del editor y la muestra solo en
/// modo editor. El polígono del papel se triangula en ABANICO (el contorno del
/// documento es simple por construcción: cuadrado, rectángulo o el lazo de un CP
/// importado), y se hunde `PAPER_SURFACE_DROP_RATIO` del lado bajo el plano y=0
/// para que rejilla, contorno y pliegues —que los gizmos pintan en y=0— queden
/// siempre ENCIMA de la hoja y no peleen por el z-buffer a ningún tamaño.
pub fn editor_paper_surface(
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    mut paper: ResMut<crate::app::EditorPaperMesh>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surfaces: Query<&mut Visibility, With<crate::app::EditorPaperSurface>>,
) {
    let target = if mode.0 { Visibility::Inherited } else { Visibility::Hidden };
    for mut visibility in &mut surfaces {
        if *visibility != target {
            *visibility = target;
        }
    }
    // Regenerar SOLO si el contorno cambió (cambiar de papel, redimensionar,
    // importar): reconstruir la malla cada frame sería tirar trabajo.
    let outline = document.0.paper_outline();
    if outline == paper.outline {
        return;
    }
    if let Some(mesh) = meshes.get_mut(&paper.mesh) {
        let drop = document.0.paper_size() as f32 * PAPER_SURFACE_DROP_RATIO;
        let positions: Vec<[f32; 3]> = outline
            .iter()
            .map(|&(x, y)| {
                let p = editor::paper_point_to_render((x, y));
                [p.x, -drop, p.z]
            })
            .collect();
        // Abanico desde el vértice 0.
        let indices: Vec<u32> = (1..outline.len().saturating_sub(1))
            .flat_map(|k| [0_u32, k as u32, (k + 1) as u32])
            .collect();
        let normals = vec![[0.0_f32, 1.0, 0.0]; positions.len()];
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        mesh.insert_indices(bevy::mesh::Indices::U32(indices));
    }
    paper.outline = outline;
}

pub fn editor_visibility(
    mode: Res<EditorModeRes>,
    figure: Res<crate::final_figure::FinalFigureRes>,
    appearance: Res<crate::appearance::RenderAppearance>,
    mut papers: Query<&mut Visibility, With<PaperSurface>>,
    mut sides: Query<
        &mut Visibility,
        (With<crate::appearance_render::PaperSide>, Without<PaperSurface>),
    >,
) {
    // Con la figura final a la vista, el plegado animado se esconde (la figura es otra vista del
    // mismo papel; las dos juntas se mezclarían). El papel natural y los dos lados del modo de
    // apariencia son excluyentes: ver `appearance_render`.
    let shown = !(mode.0 || figure.displayed);
    let (natural, own) =
        crate::appearance_render::side_visibility(shown, appearance.effective_mode(figure.layers));
    for mut visibility in &mut papers {
        if *visibility != natural {
            *visibility = natural;
        }
    }
    for mut visibility in &mut sides {
        if *visibility != own {
            *visibility = own;
        }
    }
}

/// Lo que `draw_editor` pinta ENCIMA del papel y que depende del estado de la
/// vista (foco señalado, rejilla visible). Agrupado en un `SystemParam` porque
/// `draw_editor` rozaba el TOPE DE 16 parámetros de Bevy y los siguientes
/// cambios (marcas, asignación) añaden más. Sin cambio de comportamiento.
#[derive(bevy::ecs::system::SystemParam)]
pub struct EditorOverlay<'w> {
    pub focus: Res<'w, EditorFocusRes>,
    pub grid_view: Res<'w, EditorGridViewRes>,
    /// La vista: el radio de la cruz del foco sigue al zoom.
    pub view: Res<'w, EditorViewRes>,
    /// «Montes y valles»: de él sale si el patrón parece sin asignar.
    pub mv: Res<'w, crate::mv_assign_ui::MvAssignRes>,
    /// «Ver marcas».
    pub marks: Res<'w, crate::final_figure_ui::MarksVisibleRes>,
}

/// Escena del modo editor con gizmos (mismo camino de render que la vista 2D
/// del CP): contorno del papel, rejilla de snap tenue, trazos guardados con
/// los colores montaña/valle canónicos, preview snapeado del trazo en curso
/// (aclarado con el color de la pluma; ausente si soltarlo sería degenerado)
/// y el overlay de validación EN VIVO (4.2), SIEMPRE activo en modo editor
/// (decisión de UX: sin tecla nueva — el overlay es la razón de ser del
/// editor, apagarlo solo escondería información; el contrato de 4.4 de "un
/// camino por acción" no se toca porque no hay acción nueva): un marcador
/// esférico por vértice interior (verde discreto = checks locales OK, rojo =
/// viola Kawasaki, naranja = viola Maekawa) y contorno ámbar si el trazado no
/// planariza todavía.
// Sistema de Bevy: ver la nota de `editor_tool_switch`.
#[allow(clippy::too_many_arguments)]
pub fn draw_editor(
    overlay: EditorOverlay,
    mode: Res<EditorModeRes>,
    document: Res<EditorDocumentRes>,
    gesture: Res<EditorGestureRes>,
    pen: Res<EditorPenRes>,
    live: Res<EditorLiveValidationRes>,
    selection: Res<EditorSelectionRes>,
    select_gesture: Res<EditorSelectGestureRes>,
    tool: Res<EditorToolRes>,
    axiom: Res<EditorAxiomToolRes>,
    tree: Res<EditorTreeRes>,
    keys: Res<ButtonInput<KeyCode>>,
    mut gizmos: Gizmos,
    stage: Res<EditorStageRes>,
) {
    let EditorOverlay { focus, grid_view, view, mv, marks } = overlay;
    if !mode.0 {
        return;
    }
    // Rejilla tenue debajo de todo (7.1): solo si está visible y por familias
    // activas — H/V y las diagonales 45° (sus cruces son los centros de celda).
    if grid_view.show {
        let extent = document.0.paper_extent();
        let steps = document.0.grid_steps();
        // La rejilla se pinta HUNDIDA respecto a los pliegues. Sin esto, un trazo
        // que cae sobre una línea de rejilla —que es EL caso normal, porque el
        // snap lo lleva justo ahí— queda coplanar con ella y las dos pelean por
        // el mismo píxel: la crease parpadea o desaparece bajo la rejilla. Se
        // veía al hacer una X en valle (encima de las diagonales) o líneas por
        // el medio (encima de las H/V). El orden de profundidad del editor es
        // hoja < rejilla < pliegues, y todos los desniveles escalan con el papel.
        let sink = Vec3::new(0.0, -grid_depth_offset(&document.0), 0.0);
        // La rejilla se RECORTA al contorno del papel, no a su caja envolvente.
        // Con papel rectangular da lo mismo —la caja ES el papel—, pero en
        // cuanto se corta, la hoja pasa a ser un polígono y la rejilla se salía
        // por los trozos que ya no existen. Una referencia dibujada sobre papel
        // inexistente invita a dibujar donde no se puede.
        let contorno = document.0.paper_outline();
        let mut pintar = |a: Vec3, b: Vec3, color| {
            for (i, f) in editor_core::paper_cut::clip_segment_pieces(
                &contorno,
                editor::paper_point_from_hit(a),
                editor::paper_point_from_hit(b),
            ) {
                gizmos.line(
                    editor::paper_point_to_render(i) + sink,
                    editor::paper_point_to_render(f) + sink,
                    color,
                );
            }
        };
        for (a, b) in editor::grid_lines_layout_extent(extent, steps.vertical, steps.horizontal) {
            pintar(a, b, GRID_COLOR);
        }
        if let Some(sd) = steps.diag45 {
            for (a, b) in editor::grid_diagonals_layout_extent(extent, sd) {
                pintar(a, b, GRID_DIAGONAL_COLOR);
            }
        }
    }
    // Contorno del papel (cuadrado o poligonal, 6.1): ámbar informativo si
    // el trazado aún no planariza (ver la decisión documentada en los
    // colores del módulo).
    let outline_color = match live.state {
        LiveValidation::NotPlanar { .. } => PAPER_OUTLINE_NOT_PLANAR_COLOR,
        LiveValidation::Planar { .. } => PAPER_OUTLINE_COLOR,
    };
    let corners: Vec<_> =
        document.0.paper_outline().into_iter().map(editor::paper_point_to_render).collect();
    for i in 0..corners.len() {
        gizmos.line(corners[i], corners[(i + 1) % corners.len()], outline_color);
    }
    // Overlay por vértice interior (los de borde no llevan marcador: los
    // teoremas no aplican ahí).
    //
    // OJO a lo que estos marcadores NO significan, porque el color engaña: un
    // vértice rojo NO impide plegar el papel en 3D. Kawasaki y Maekawa son las
    // condiciones para APLANARLO del todo. Está medido: cuatro vértices
    // dibujados a mano —dos violando Kawasaki, uno violando Maekawa— los
    // resuelve `bar_hinge_solve` con 1 grado de libertad y trayectoria completa.
    // Se pliegan; lo que no harán es aplastarse.
    //
    // El orden se mantiene (Kawasaki primero) porque un vértice con los ángulos
    // desiguales es la noticia más informativa de las dos, no porque sea "más
    // grave". La leyenda del panel lo explica en palabras.
    // El aviso «parece sin montes y valles» lo calcula `drive_mv_assign` (una vez por cambio).
    let unassigned = mv.looks_unassigned(document.0.validation_hash()) == Some(true);
    for marker in live.state.markers() {
        let Some((radius, color)) = vertex_marker_style(marker, unassigned, marks.0) else {
            continue;
        };
        gizmos.sphere(editor::paper_point_to_render(marker.position), radius, color);
    }
    // El borde (franjas y abanicos rotos): una franja es un segmento con un punto en cada
    // extremo; un abanico, un punto. Los pinta el mismo overlay, bajo el mismo interruptor.
    for border in live.state.border_markers() {
        let Some((radius, color)) = border_marker_style(border, marks.0) else { continue };
        let (a, b) =
            (editor::paper_point_to_render(border.from), editor::paper_point_to_render(border.to));
        gizmos.sphere(a, radius, color);
        if !border.is_fan() {
            gizmos.sphere(b, radius, color);
            gizmos.line(a, b, color);
        }
    }
    // Elementos guardados, respetando la VISIBILIDAD de capa (la visibilidad
    // es de la vista; el build usa todo — decisión nº2 de editor_core). Las
    // referencias se pintan en gris azulado: geometría de construcción, no
    // pliegue.
    for element in document.0.elements() {
        if !document.0.element_visible(element) {
            continue;
        }
        let (p1, p2) = element.kind.endpoints();
        // Selección/hover (6.3) mandan sobre el color base del elemento.
        let selected = selection.0.is_selected(element.id);
        let color = if selected {
            SELECTED_COLOR
        } else if selection.0.hovered() == Some(element.id) {
            HOVER_COLOR
        } else {
            match element.kind {
                ElementKind::Crease { assignment: SegmentAssignment::Mountain, .. } => {
                    MOUNTAIN_COLOR
                }
                ElementKind::Crease { assignment: SegmentAssignment::Valley, .. } => VALLEY_COLOR,
                ElementKind::Crease { assignment: SegmentAssignment::Cut, .. } => CUT_COLOR,
                // «Sin plegar» no entra al documento (lo rechaza la integridad); gris por si acaso.
                ElementKind::Crease { assignment: SegmentAssignment::Unfolded, .. } => {
                    REFERENCE_COLOR
                }
                ElementKind::Reference { .. } => REFERENCE_COLOR,
            }
        };
        gizmos.line(
            editor::paper_point_to_render(p1),
            editor::paper_point_to_render(p2),
            // ATENUADO fuera de la fase PATRÓN. Los gizmos no tienen mezcla
            // alfa fiable en WebGL2, así que se atenúa mezclando hacia el fondo:
            // el efecto es el mismo y no depende del orden de pintado.
            dim_toward_paper(color, stage.0.current().pattern_alpha()),
        );
        if selected {
            // Handles de extremo: los puntos que la herramienta Seleccionar
            // puede agarrar para mover.
            gizmos.sphere(editor::paper_point_to_render(p1), HANDLE_RADIUS_RENDER, SELECTED_COLOR);
            gizmos.sphere(editor::paper_point_to_render(p2), HANDLE_RADIUS_RENDER, SELECTED_COLOR);
        }
    }
    // Guías (6.4): líneas que cruzan el papel entero.
    {
        let (w, h) = document.0.paper_extent();
        for g in document.0.guides() {
            use editor_core::document::GuideAxis;
            let (a, b) = match g.axis {
                GuideAxis::Vertical => ((g.position, 0.0), (g.position, h)),
                GuideAxis::Horizontal => ((0.0, g.position), (w, g.position)),
            };
            // Las guías se hunden como la rejilla: son ayudas de construcción y
            // el snap lleva los trazos justo encima, así que coplanares pelearían
            // por el píxel y el pliegue parpadearía.
            let sink = Vec3::new(0.0, -grid_depth_offset(&document.0), 0.0);
            gizmos.line(
                editor::paper_point_to_render(a) + sink,
                editor::paper_point_to_render(b) + sink,
                GUIDE_COLOR,
            );
        }
        // NOTA (no volver a añadirlos): aquí había TICKS de regla dibujados
        // FUERA del papel —de `(x,0)` a `(x,-len)` y de `(0,y)` a `(-len,y)`—.
        // Se retiraron porque se leían como líneas de la cuadrícula desbordando
        // la hoja, que es justo lo que un editor de patrones no debe sugerir: el
        // papel tiene bordes exactos y todo lo que se salga parece un error. La
        // referencia métrica ya la dan la REJILLA y la lectura EN VIVO de
        // coordenadas de la barra de estado; y la banda de regla sigue creando
        // guías al arrastrar desde el borde (documentado en la ayuda).
    }
    // Rubber-band en curso (herramienta Seleccionar).
    if let Some(SelectGesture::RubberBand { start, current, .. }) = select_gesture.0 {
        let corners = [
            (start.0, start.1),
            (current.0, start.1),
            (current.0, current.1),
            (start.0, current.1),
        ];
        for i in 0..4 {
            gizmos.line(
                editor::paper_point_to_render(corners[i]),
                editor::paper_point_to_render(corners[(i + 1) % 4]),
                RUBBER_BAND_COLOR,
            );
        }
    }
    // Crosshair del foco (click en el diálogo de violaciones).
    if let Some(p) = focus.0 {
        // Un poco por encima de las marcas (que se alzan `size * 0.003`).
        let c =
            editor::paper_point_to_render(p) + Vec3::Y * (document.0.paper_size() as f32 * 0.006);
        let half = view.0.map_or_else(
            || crate::editor_view::EditorView::reset(document.0.paper_extent()).half_extent,
            |v| v.half_extent,
        );
        let r = focus_radius(half);
        gizmos.line(
            c + Vec3::new(-r * 1.6, 0.0, 0.0),
            c + Vec3::new(r * 1.6, 0.0, 0.0),
            FOCUS_COLOR,
        );
        gizmos.line(
            c + Vec3::new(0.0, 0.0, -r * 1.6),
            c + Vec3::new(0.0, 0.0, r * 1.6),
            FOCUS_COLOR,
        );
        // Doble anillo en el plano del papel: se lee como «aquí», no como otra marca.
        let flat = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        gizmos.circle(Isometry3d::new(c, flat), r, FOCUS_COLOR);
        gizmos.circle(Isometry3d::new(c, flat), r * 0.55, FOCUS_COLOR);
    }
    // Preview del arrastre en curso, ya snapeado (lo que se guardará), con
    // indicador visual del snap capturado cuando NO es rejilla (6.1): el
    // usuario ve QUÉ agarró el cursor (extremo, cruce, medio, guía, ángulo).
    if let Some(g) = gesture.0 {
        let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
        if let Some((a, b, kind)) = snapped_stroke(&document.0, g, ctrl) {
            let color = match pen.0 {
                SegmentAssignment::Mountain => MOUNTAIN_PREVIEW_COLOR,
                SegmentAssignment::Valley => VALLEY_PREVIEW_COLOR,
                SegmentAssignment::Cut => CUT_PREVIEW_COLOR,
                SegmentAssignment::Unfolded => REFERENCE_COLOR,
            };
            gizmos.line(editor::paper_point_to_render(a), editor::paper_point_to_render(b), color);
            if !matches!(kind, SnapKind::Grid | SnapKind::Raw) {
                gizmos.sphere(
                    editor::paper_point_to_render(b),
                    SNAP_INDICATOR_RADIUS,
                    SNAP_INDICATOR_COLOR,
                );
            }
        }
    }
    // BOCETO DE ÁRBOL (8.10). Se pinta SIEMPRE que haya boceto, no solo con la
    // herramienta activa: es la descripción de la forma que se está diseñando, y
    // esconderla al cambiar de herramienta haría creer que se ha perdido.
    // El árbol se pinta SIEMPRE que haya boceto, atenuado fuera de su fase: es
    // la descripción de la forma que se está diseñando, y esconderla al pasar a
    // ajustar pliegues haría creer que se ha perdido.
    let tree_alpha = stage.0.current().tree_alpha();
    if !tree.sketch.is_empty() && tree_alpha > 0.0 {
        let node_radius = document.0.paper_size() as f32 * TREE_NODE_DRAW_RATIO;
        for e in tree.sketch.edges() {
            let a = tree.sketch.nodes()[e.a];
            let b = tree.sketch.nodes()[e.b];
            gizmos.line(
                editor::paper_point_to_render((a.x, a.y)),
                editor::paper_point_to_render((b.x, b.y)),
                dim_toward_paper(TREE_BONE_COLOR, tree_alpha),
            );
        }
        for (i, n) in tree.sketch.nodes().iter().enumerate() {
            // El COLOR dice el papel de cada nodo sin leer nada: verde = punta
            // (grado 1, se convertirá en solapa), ámbar = unión interior.
            let color = if tree.selected == Some(i) {
                TREE_SELECTED_COLOR
            } else if tree.sketch.degree(i) <= 1 {
                TREE_LEAF_COLOR
            } else {
                TREE_INNER_COLOR
            };
            gizmos.sphere(
                editor::paper_point_to_render((n.x, n.y)),
                node_radius,
                dim_toward_paper(color, tree_alpha),
            );
        }
    }
    // Picks en curso de la herramienta de axiomas (6.6): puntos como esferas,
    // rectas recortadas al papel. Magenta para no confundirse con pliegues.
    if tool.0 == EditorTool::Axiom {
        if let Some(t) = &axiom.tool {
            let outline = document.0.paper_outline();
            for pick in t.picks() {
                match pick {
                    axiom_tool::Pick::Point(p) => {
                        gizmos.sphere(
                            editor::paper_point_to_render(*p),
                            AXIOM_PICK_RADIUS,
                            AXIOM_PICK_COLOR,
                        );
                    }
                    axiom_tool::Pick::Line(l) => {
                        if let Some((a, b)) = axioms::clip_to_paper(*l, &outline) {
                            gizmos.line(
                                editor::paper_point_to_render(a),
                                editor::paper_point_to_render(b),
                                AXIOM_PICK_COLOR,
                            );
                        }
                    }
                }
            }
        }
    }
}

/// «Editor 2D» → «Simular en 3D» sin haber tocado el dibujo no debe recalcular
/// nada: validación, recorrido y afinado cuestan segundos. Los tests corren los
/// SISTEMAS REALES (`editor_build`, `editor_fold_physics`) con un `World` mínimo.
#[cfg(test)]
mod reuse_tests {
    use super::*;
    use crate::build_task::Built3dRes;
    use crate::view_transition::ViewTransition;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::tasks::{AsyncComputeTaskPool, TaskPool};
    use engine::planar::SegmentAssignment;

    fn doc() -> EditorDocument {
        let mut d = EditorDocument::default();
        d.add_crease((1.0, 0.0), (1.0, 2.0), SegmentAssignment::Mountain).unwrap();
        d
    }

    /// Editor abierto con `document`, y el 3D anotado como construido desde
    /// `built_from` con `request`.
    fn world(document: EditorDocument, built_from: EditorDocument, request: BuildRequest) -> World {
        AsyncComputeTaskPool::get_or_init(TaskPool::new);
        let mut world = World::new();
        world.insert_resource(ButtonInput::<KeyCode>::default());
        world.init_resource::<Messages<UiActionMsg>>();
        world.insert_resource(EditorDocumentRes(document));
        world.insert_resource(EditorModeRes(true));
        world.init_resource::<EditorBuildTaskRes>();
        // Asentada en 2D, como al estar en el editor.
        world.insert_resource(ViewTransitionRes(ViewTransition::settled_2d(0.3)));
        world.init_resource::<EditorGestureRes>();
        world.init_resource::<EditorFeedbackRes>();
        world.init_resource::<EditorRejectionRes>();
        world.init_resource::<EditorStageRes>();
        world.init_resource::<crate::mv_assign_ui::MvAssignRes>();
        let mut built = Built3dRes::default();
        built.record(built_from, request, BuildFeedback::Warning("aviso de ayer".into()));
        world.insert_resource(built);
        world
    }

    /// El editor en 3D con `document` Y su propio plegado a la vista (como tras «Simular en 3D»),
    /// listo para pulsar «Editar patron».
    fn viewer_of_own_document(document: EditorDocument) -> World {
        let mut world = world(document.clone(), document.clone(), BuildRequest::Rigid);
        let cp = document.to_crease_pattern().unwrap();
        world.insert_resource(crate::app::FoldModelRes(
            crate::fold_model::FoldModel::from_cp(cp).unwrap(),
        ));
        world.init_resource::<crate::app::PhysicsSessionRes>();
        world.insert_resource(EditorHistoryRes(History::new(document, DEFAULT_CAPACITY)));
        world.init_resource::<EditorSelectionRes>();
        world.init_resource::<EditorViewRes>();
        world.insert_resource(EditorModeRes(false));
        world.insert_resource(ViewTransitionRes(ViewTransition::new(0.3)));
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::ControlLeft);
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::KeyE);
        world
    }

    /// GARANTIZA (S3): «Editar patron» sobre el 3D que sale del PROPIO documento no lo reemplaza
    /// por una reimportacion (que renombraba la rejilla y lo dejaba «Sin guardar» sin que nadie
    /// lo tocara): vuelve al editor con el documento tal cual, rejilla incluida.
    #[test]
    fn edit_pattern_on_the_documents_own_3d_leaves_the_document_untouched() {
        use editor_core::document::GridFamilies;
        let mut document = editor_core::generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap();
        document.set_grid_families(GridFamilies { vertical: 12, horizontal: 3, diag45: 2 });
        let before = document.clone();
        let mut world = viewer_of_own_document(document);
        world.run_system_once(edit_current_pattern).unwrap();
        assert_eq!(world.resource::<EditorDocumentRes>().0, before, "el documento no cambia");
        assert_eq!(world.resource::<EditorHistoryRes>().0.current(), &before);
        assert!(!world.resource::<EditorHistoryRes>().0.can_undo(), "ni se anota como edicion");
        assert_eq!(world.resource::<EditorStageRes>().0.current(), DesignStage::Pattern);
        assert!(!in_viewer(&world), "vuelve al editor");
    }

    /// GARANTIZA: si el 3D que se ve NO es el del documento (un preset, un candidato…), «Editar
    /// patron» sigue trayendolo al editor: ese es su cometido.
    #[test]
    fn edit_pattern_on_a_foreign_3d_still_adopts_it() {
        let mut world = viewer_of_own_document(doc());
        let other = editor_core::generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap();
        let cp = other.to_crease_pattern().unwrap();
        world.insert_resource(crate::app::FoldModelRes(
            crate::fold_model::FoldModel::from_cp(cp).unwrap(),
        ));
        world.run_system_once(edit_current_pattern).unwrap();
        assert_ne!(world.resource::<EditorDocumentRes>().0, doc(), "se adopto el otro patron");
    }

    fn in_viewer(world: &World) -> bool {
        world.resource::<EditorStageRes>().0.current() == DesignStage::Viewer
            && world.resource::<ViewTransitionRes>().0.target() == ViewMode::ThreeD
    }

    fn computing(world: &World) -> bool {
        world.resource::<EditorBuildTaskRes>().is_computing()
    }

    /// GARANTIZA: Enter con el documento idéntico sale al visor SIN lanzar
    /// ninguna construcción, y devuelve el veredicto que se mostró entonces.
    #[test]
    fn enter_on_an_unchanged_document_goes_to_the_viewer_without_building() {
        let mut world = world(doc(), doc(), BuildRequest::Rigid);
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Enter);
        world.run_system_once(editor_build).unwrap();
        assert!(in_viewer(&world), "sale al visor por el mismo camino de salida");
        assert!(!computing(&world), "no recalcula");
        assert_eq!(
            world.resource::<EditorFeedbackRes>().0,
            BuildFeedback::Warning("aviso de ayer".into())
        );
        assert!(world.resource::<EditorGestureRes>().0.is_none());
    }

    /// GARANTIZA: si el documento cambió, se reconstruye como siempre.
    #[test]
    fn enter_on_an_edited_document_builds_again() {
        let mut edited = doc();
        edited.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Valley).unwrap();
        let mut world = world(edited, doc(), BuildRequest::Rigid);
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Enter);
        world.run_system_once(editor_build).unwrap();
        assert!(computing(&world));
        assert!(!in_viewer(&world));
    }

    /// GARANTIZA: lo construido por física no sirve a Enter (otro tipo), y
    /// viceversa: cada tipo reutiliza solo lo suyo.
    #[test]
    fn a_physics_build_is_not_reused_by_enter() {
        let mut world = world(doc(), doc(), BuildRequest::Physics);
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Enter);
        world.run_system_once(editor_build).unwrap();
        assert!(computing(&world));
        assert!(!in_viewer(&world));
    }

    /// GARANTIZA: F6 con el documento idéntico y construido por física también
    /// sale sin recalcular.
    #[test]
    fn f6_on_an_unchanged_document_goes_to_the_viewer_without_building() {
        let mut world = world(doc(), doc(), BuildRequest::Physics);
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::F6);
        world.run_system_once(editor_fold_physics).unwrap();
        assert!(in_viewer(&world));
        assert!(!computing(&world));
    }

    /// GARANTIZA: F6 sobre algo construido en rígido calcula la física.
    #[test]
    fn f6_after_a_rigid_build_builds_the_physics() {
        let mut world = world(doc(), doc(), BuildRequest::Rigid);
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::F6);
        world.run_system_once(editor_fold_physics).unwrap();
        assert!(computing(&world));
        assert!(!in_viewer(&world));
    }

    /// Un patrón de 10×10 con todos los pliegues en valle: ningún vértice
    /// cumple Maekawa, así que «parece no traer montes y valles».
    fn unassigned_doc() -> EditorDocument {
        let mut d = EditorDocument::new(10.0, 10).unwrap();
        for k in 1..10 {
            let k = f64::from(k);
            for j in 0..10 {
                let (j0, j1) = (f64::from(j), f64::from(j) + 1.0);
                d.add_crease((k, j0), (k, j1), SegmentAssignment::Valley).unwrap();
                d.add_crease((j0, k), (j1, k), SegmentAssignment::Valley).unwrap();
            }
        }
        d
    }

    /// GARANTIZA (decisión 1): Enter sobre un patrón sin asignar NO lanza ninguna
    /// construcción, avisa «Faltan los montes y valles» y se queda en el editor.
    #[test]
    fn editor_build_unassigned_needs_assignment() {
        let mut world = world(unassigned_doc(), doc(), BuildRequest::Rigid);
        world.resource_mut::<Built3dRes>().invalidate();
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Enter);
        world.run_system_once(editor_build).unwrap();
        assert!(!computing(&world), "no hay tarea de fondo");
        assert!(!in_viewer(&world), "se queda en el editor");
        assert_eq!(world.resource::<EditorFeedbackRes>().0, BuildFeedback::NeedsAssignment);
    }

    /// GARANTIZA: lo mismo con F6 (la física tampoco corre sin asignar).
    #[test]
    fn editor_fold_physics_unassigned_needs_assignment() {
        let mut world = world(unassigned_doc(), doc(), BuildRequest::Physics);
        world.resource_mut::<Built3dRes>().invalidate();
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::F6);
        world.run_system_once(editor_fold_physics).unwrap();
        assert!(!computing(&world));
        assert!(!in_viewer(&world));
        assert_eq!(world.resource::<EditorFeedbackRes>().0, BuildFeedback::NeedsAssignment);
    }

    /// GARANTIZA: el aviso pide que el panel baje a «Montes y valles», y el panel
    /// consume la petición (una sola vez).
    #[test]
    fn scroll_to_mv_section() {
        let mut world = world(unassigned_doc(), doc(), BuildRequest::Rigid);
        world.resource_mut::<Built3dRes>().invalidate();
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Enter);
        world.run_system_once(editor_build).unwrap();
        assert!(world.resource::<crate::mv_assign_ui::MvAssignRes>().scroll_to_section);
        let doc = world.resource::<EditorDocumentRes>().0.clone();
        let ctx = bevy_egui::egui::Context::default();
        let mut mv = world.resource_mut::<crate::mv_assign_ui::MvAssignRes>();
        let _ = ctx.run(bevy_egui::egui::RawInput::default(), |ctx| {
            bevy_egui::egui::CentralPanel::default().show(ctx, |ui| {
                crate::mv_assign_ui::mv_assign_panel(ui, &mut mv, &doc, &[]);
            });
        });
        assert!(!mv.scroll_to_section, "el panel consume la petición");
    }

    /// GARANTIZA: sin nada anotado (tras un preset, un rechazo, …) se calcula.
    #[test]
    fn an_invalidated_copy_builds_again() {
        let mut world = world(doc(), doc(), BuildRequest::Rigid);
        world.resource_mut::<Built3dRes>().invalidate();
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Enter);
        world.run_system_once(editor_build).unwrap();
        assert!(computing(&world));
    }

    /// Añade lo que pide `editor_build_finish` (cámara 3D, modelo, historial…).
    fn with_3d_resources(world: &mut World) {
        use crate::app::{
            CollisionHighlightRes, DragFeedbackRes, FoldAnimationRes, HistoryRes, OrbitRes,
            PhysicsSessionRes, SelectionRes,
        };
        let model =
            crate::fold_model::FoldModel::from_json(crate::fold_model::MIURA_3X3_JSON).unwrap();
        world.insert_resource(HistoryRes(History::new(model.snapshot(), DEFAULT_CAPACITY)));
        world.insert_resource(FoldModelRes(model));
        world.init_resource::<SavedOrbitRes>();
        world.init_resource::<SelectionRes>();
        world.init_resource::<DragFeedbackRes>();
        world.init_resource::<CollisionHighlightRes>();
        world.init_resource::<FoldAnimationRes>();
        world.init_resource::<PhysicsSessionRes>();
        world.insert_resource(OrbitRes(crate::camera_controller::OrbitState::default()));
        world.spawn((Camera3d::default(), Projection::default()));
    }

    /// Lanza la construcción con Enter y espera a que `editor_build_finish` la
    /// recoja.
    fn build_and_finish(world: &mut World) {
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Enter);
        world.run_system_once(editor_build).unwrap();
        assert!(computing(world), "la construcción debía lanzarse");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while computing(world) && std::time::Instant::now() < deadline {
            world.run_system_once(editor_build_finish).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(!computing(world), "la construcción debía terminar");
    }

    /// GARANTIZA: lo que una construcción TERMINADA deja en pantalla se anota, y
    /// el siguiente Enter con el mismo documento no vuelve a calcular. Recorre el
    /// ciclo real: Enter → tarea → `editor_build_finish` → volver al editor →
    /// Enter.
    #[test]
    fn a_finished_build_is_recorded_and_the_next_enter_reuses_it() {
        let mut world = world(doc(), EditorDocument::default(), BuildRequest::Rigid);
        world.resource_mut::<Built3dRes>().invalidate();
        with_3d_resources(&mut world);
        build_and_finish(&mut world);
        let fb = world.resource::<EditorFeedbackRes>().0.clone();
        assert!(in_viewer(&world), "el patrón construyó y se salió al visor: {fb:?}");
        // De vuelta en el editor, sin tocar el dibujo.
        world.resource_mut::<EditorStageRes>().0.back_to_editor();
        world.resource_mut::<ViewTransitionRes>().0 = ViewTransition::settled_2d(0.3);
        world.resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::Enter);
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Enter);
        world.run_system_once(editor_build).unwrap();
        assert!(!computing(&world), "mismo documento: no recalcula");
        assert!(in_viewer(&world));
    }

    /// Lanza una construcción que NO acaba hasta que se la cancele (su `keep_going` es el de
    /// «Cancelar»), para probar el botón sin carreras.
    fn start_a_build_that_waits(world: &mut World) {
        world.resource_mut::<EditorBuildTaskRes>().start_work(
            doc(),
            BuildRequest::Rigid,
            |keep_going| {
                while keep_going() {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                None
            },
        );
        world.resource_mut::<EditorFeedbackRes>().0 = BuildFeedback::Computing;
    }

    fn press_cancel(world: &mut World) {
        world.resource_mut::<Messages<UiActionMsg>>().write(UiActionMsg(UiAction::CancelBuild));
    }

    /// GARANTIZA: «Cancelar» detiene la construcción en vuelo, deja el aviso en reposo y NO toca
    /// el documento ni lo construido antes.
    #[test]
    fn cancel_button_stops_the_build_and_touches_nothing_else() {
        let mut world = world(doc(), doc(), BuildRequest::Rigid);
        start_a_build_that_waits(&mut world);
        assert!(computing(&world));
        press_cancel(&mut world);
        world.run_system_once(editor_cancel_build).unwrap();
        assert!(!computing(&world), "no queda tarea viva");
        assert_eq!(world.resource::<EditorFeedbackRes>().0, BuildFeedback::Idle);
        assert_eq!(world.resource::<EditorDocumentRes>().0, doc(), "el documento no cambia");
        assert!(
            world.resource::<Built3dRes>().reusable(&doc(), BuildRequest::Rigid).is_some(),
            "lo construido antes sigue siendo reutilizable"
        );
    }

    /// GARANTIZA: sin cálculo en vuelo «Cancelar» no hace nada (ni cambia un aviso que no es suyo).
    #[test]
    fn cancel_without_a_build_does_nothing() {
        let mut world = world(doc(), doc(), BuildRequest::Rigid);
        world.resource_mut::<EditorFeedbackRes>().0 = BuildFeedback::Warning("aviso".into());
        press_cancel(&mut world);
        world.run_system_once(editor_cancel_build).unwrap();
        assert_eq!(world.resource::<EditorFeedbackRes>().0, BuildFeedback::Warning("aviso".into()));
    }

    /// GARANTIZA: Escape también cancela, pero SOLO mientras calcula (sin cálculo es de otros).
    #[test]
    fn escape_cancels_only_while_computing() {
        let mut world = world(doc(), doc(), BuildRequest::Rigid);
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Escape);
        world.run_system_once(editor_cancel_build).unwrap();
        assert_eq!(world.resource::<EditorFeedbackRes>().0, BuildFeedback::Idle);
        world.resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::Escape);
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
        start_a_build_that_waits(&mut world);
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Escape);
        world.run_system_once(editor_cancel_build).unwrap();
        assert!(!computing(&world));
        assert_eq!(world.resource::<EditorFeedbackRes>().0, BuildFeedback::Idle);
    }

    /// GARANTIZA: un resultado que llega DESPUÉS de cancelar no cambia el modelo ni el panel.
    #[test]
    fn a_result_after_cancelling_changes_nothing() {
        let mut world = world(doc(), doc(), BuildRequest::Rigid);
        with_3d_resources(&mut world);
        let before = world.resource::<FoldModelRes>().0.cp.vertices.len();
        world.resource_mut::<EditorBuildTaskRes>().start_work(doc(), BuildRequest::Rigid, |_| {
            // Tarda lo bastante como para que la cancelación llegue primero.
            std::thread::sleep(std::time::Duration::from_millis(30));
            Some(figure_protocol::BuildOutcome::Failed("tarde".to_string()))
        });
        world.resource_mut::<EditorFeedbackRes>().0 = BuildFeedback::Computing;
        press_cancel(&mut world);
        world.run_system_once(editor_cancel_build).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        world.run_system_once(editor_build_finish).unwrap();
        assert_eq!(world.resource::<EditorFeedbackRes>().0, BuildFeedback::Idle);
        assert_eq!(world.resource::<FoldModelRes>().0.cp.vertices.len(), before);
        assert!(!computing(&world));
    }

    /// Pone en vuelo un veredicto ya decidido, sobre un documento con copia
    /// anotada, y deja que `editor_build_finish` lo recoja.
    fn finish_with_verdict(verdict: BuildComputation) -> World {
        let mut world = world(doc(), doc(), BuildRequest::Rigid);
        with_3d_resources(&mut world);
        world.resource_mut::<EditorBuildTaskRes>().start_with_verdict(
            doc(),
            BuildRequest::Rigid,
            verdict,
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while computing(&world) && std::time::Instant::now() < deadline {
            world.run_system_once(editor_build_finish).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(!computing(&world));
        world
    }

    /// GARANTIZA: un rechazo (el patrón no valida) no deja una copia que luego
    /// se salte la construcción.
    #[test]
    fn an_invalid_verdict_leaves_no_copy() {
        let cp =
            engine::cp::CreasePattern::from_json_str(crate::fold_model::MIURA_3X3_JSON).unwrap();
        let report = engine::validate::validate_crease_pattern(
            &cp,
            &engine::validate::ValidationConfig::default(),
        );
        let world = finish_with_verdict(BuildComputation::Invalid { cp, report });
        let built = world.resource::<Built3dRes>();
        assert!(built.reusable(&doc(), BuildRequest::Rigid).is_none());
        assert!(!in_viewer(&world), "un rechazo no sale al visor");
    }

    /// GARANTIZA: un fallo defensivo (trayectoria o sesión) tampoco la deja.
    #[test]
    fn a_failed_verdict_leaves_no_copy() {
        let world = finish_with_verdict(BuildComputation::Failed("no se pudo".into()));
        let built = world.resource::<Built3dRes>();
        assert!(built.reusable(&doc(), BuildRequest::Rigid).is_none());
    }

    /// GARANTIZA: un plegado RÍGIDO nuevo gobierna la escena. Si la sesión de
    /// física de un plegado anterior sobrevive, el slider y la malla obedecen a
    /// ELLA (`physics.0` manda sobre el modelo) y el patrón nuevo no se mueve.
    /// Y la reutilización posterior de ese rígido tampoco la resucita.
    #[test]
    fn a_rigid_build_drops_the_old_physics_session_and_reuse_keeps_it_off() {
        use crate::app::{PhysicsSessionRes, PhysicsView};
        let mut world = world(doc(), EditorDocument::default(), BuildRequest::Rigid);
        world.resource_mut::<Built3dRes>().invalidate();
        with_3d_resources(&mut world);
        let cp = world.resource::<FoldModelRes>().0.cp.clone();
        let session = engine::physics::PhysicsSession::folded_from_pattern(
            &cp,
            &engine::physics::PhysicsParams::default(),
            engine::physics::Material::default(),
        )
        .unwrap();
        world.resource_mut::<PhysicsSessionRes>().0 = Some(PhysicsView::new(session, cp));
        // Veredicto rígido ya decidido: el finish aplica un `Ready`.
        let model =
            crate::fold_model::FoldModel::from_json(crate::fold_model::MIURA_3X3_JSON).unwrap();
        world.resource_mut::<EditorBuildTaskRes>().start_with_verdict(
            doc(),
            BuildRequest::Rigid,
            BuildComputation::Ready(Box::new(model)),
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while computing(&world) && std::time::Instant::now() < deadline {
            world.run_system_once(editor_build_finish).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(world.resource::<PhysicsSessionRes>().0.is_none(), "el rígido gobierna");
        // Volver al editor y reutilizar: la física sigue apagada.
        world.resource_mut::<EditorStageRes>().0.back_to_editor();
        world.resource_mut::<ViewTransitionRes>().0 = ViewTransition::settled_2d(0.3);
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Enter);
        world.run_system_once(editor_build).unwrap();
        assert!(in_viewer(&world) && !computing(&world), "reutiliza el rígido");
        assert!(world.resource::<PhysicsSessionRes>().0.is_none());
    }

    // ----- «Cancelar» / Esc en la vista 3D -----
    //
    // El escritorio lo destapó: con Hu Tao la construcción dura 0,7 s y lo largo llega DESPUÉS, ya
    // en 3D («Plegando por fisica… N%», 17 s medidos; con GenericMan16 además «Calculando el
    // plegado: etapa k de N», 31 s). Esc solo cancelaba la construcción, así que ahí no hacía nada.

    /// El editor en 3D tras «Simular en 3D» por física: sesión de `cp` a la vista, documento
    /// intacto y lo construido anotado (como deja `editor_build_finish`).
    fn viewer_with_physics(
        (session, cp): (engine::physics::PhysicsSession, engine::cp::CreasePattern),
    ) -> World {
        use crate::app::{PhysicsSessionRes, PhysicsView};
        let mut world = world(doc(), doc(), BuildRequest::Rigid);
        with_3d_resources(&mut world);
        world.init_resource::<crate::final_figure::FinalFigureRes>();
        world.resource_mut::<PhysicsSessionRes>().0 = Some(PhysicsView::new(session, cp));
        world.insert_resource(EditorModeRes(false));
        world.resource_mut::<EditorStageRes>().0.to_viewer();
        world.insert_resource(ViewTransitionRes(ViewTransition::new(0.3)));
        world.resource_mut::<EditorFeedbackRes>().0 = BuildFeedback::Warning("elástico".into());
        world
    }

    /// Sesión de física de un waterbomb 2×2 (pliega por física y se puede afinar) y su patrón.
    fn waterbomb_session() -> (engine::physics::PhysicsSession, engine::cp::CreasePattern) {
        let cp = editor_core::generators::waterbomb(2, 0.5).unwrap().to_crease_pattern().unwrap();
        let session = engine::physics::PhysicsSession::folded_from_pattern(
            &cp,
            &engine::physics::PhysicsParams::default(),
            engine::physics::Material::default(),
        )
        .unwrap();
        (session, cp)
    }

    /// La misma sesión con el recorrido COMPLETO.
    fn waterbomb_folded() -> (engine::physics::PhysicsSession, engine::cp::CreasePattern) {
        let (mut session, cp) = waterbomb_session();
        session.precompute_trajectory(6);
        (session, cp)
    }

    /// En 3D con el recorrido de la física A MEDIAS.
    fn viewer_folding() -> World {
        let (mut session, cp) = waterbomb_session();
        session.begin_trajectory(6);
        assert!(session.is_building_trajectory());
        viewer_with_physics((session, cp))
    }

    fn press_escape(world: &mut World) {
        world.resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::Escape);
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
        world.resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Escape);
    }

    fn physics_view(world: &World) -> Option<&crate::app::PhysicsView> {
        world.resource::<crate::app::PhysicsSessionRes>().0.as_ref()
    }

    /// GARANTIZA (el caso de Hu Tao): Esc mientras la física calcula el recorrido de un 3D recién
    /// construido CANCELA ese «Simular en 3D»: no queda sesión ni trabajo, se vuelve al editor, el
    /// aviso queda en reposo y el documento no cambia. Y lo anotado se olvida: volver a pulsar
    /// «Simular en 3D» calcula de nuevo (no «reutiliza» un 3D que ya no existe).
    #[test]
    fn escape_while_the_physics_folds_cancels_the_simulation() {
        let mut world = viewer_folding();
        press_escape(&mut world);
        world.run_system_once(editor_cancel_build).unwrap();
        assert!(physics_view(&world).is_none(), "no queda sesión de física");
        assert!(!in_viewer(&world), "vuelve al editor");
        assert_eq!(world.resource::<EditorFeedbackRes>().0, BuildFeedback::Idle);
        assert_eq!(world.resource::<EditorDocumentRes>().0, doc(), "el documento no cambia");
        assert!(
            world.resource::<Built3dRes>().reusable(&doc(), BuildRequest::Rigid).is_none(),
            "lo cancelado no se reutiliza"
        );
    }

    /// GARANTIZA: cancelar el «Simular en 3D» mientras también se calcula el plegado completo lo
    /// corta y NO lo relanza en el mismo fotograma (medido con GenericMan16: el fotograma de la
    /// cancelación aún es 3D para `drive_final_figure`, que lanzaba otro cálculo que seguía en el
    /// 2D).
    #[test]
    fn cancelling_the_simulation_does_not_restart_the_full_fold() {
        let mut world = viewer_folding();
        world.init_resource::<crate::final_figure::TrackDiskRes>();
        let cp = doc().to_crease_pattern().unwrap();
        world.resource_mut::<crate::final_figure::FinalFigureRes>().request(7, cp);
        press_escape(&mut world);
        world.run_system_once(editor_cancel_build).unwrap();
        world.run_system_once(crate::final_figure::drive_final_figure).unwrap();
        assert!(
            !world.resource::<crate::final_figure::FinalFigureRes>().is_busy(),
            "no queda ni se relanza el cálculo del plegado completo"
        );
    }

    /// GARANTIZA: el botón «Cancelar calculo (Esc)» hace lo mismo que Esc.
    #[test]
    fn the_cancel_button_while_the_physics_folds_cancels_the_simulation() {
        let mut world = viewer_folding();
        press_cancel(&mut world);
        world.run_system_once(editor_cancel_build).unwrap();
        assert!(physics_view(&world).is_none());
        assert!(!in_viewer(&world));
    }

    /// GARANTIZA: Esc mientras se AFINA para el afinado y se queda con lo calculado: el 3D sigue a
    /// la vista y se puede recorrer.
    #[test]
    fn escape_while_refining_stops_it_and_keeps_the_fold() {
        let (mut session, cp) = waterbomb_folded();
        // Lo que `sync_physics_mesh` hace al decidir afinar (aquí sin la puerta de coste).
        assert!(session.begin_refinement(&cp), "el waterbomb se puede afinar");
        let mut world = viewer_with_physics((session, cp));
        press_escape(&mut world);
        world.run_system_once(editor_cancel_build).unwrap();
        let view = physics_view(&world).expect("la sesión sigue");
        assert!(!view.session.is_refining(), "el afinado se paró");
        assert!(view.session.trajectory_is_ready(), "el recorrido sigue completo");
        assert!(in_viewer(&world), "se queda en 3D");
    }

    /// GARANTIZA: Esc mientras se calcula el PLEGADO COMPLETO (figura y pista) hace lo que el
    /// «Cancelar» del panel: corta el cálculo y no lo relanza solo; el 3D sigue a la vista.
    #[test]
    fn escape_while_the_full_fold_computes_cancels_it_like_the_panel() {
        let (session, cp) = waterbomb_folded();
        let mut world = viewer_with_physics((session, cp.clone()));
        world.resource_mut::<crate::final_figure::FinalFigureRes>().request(7, cp);
        assert!(world.resource::<crate::final_figure::FinalFigureRes>().is_busy());
        press_escape(&mut world);
        world.run_system_once(editor_cancel_build).unwrap();
        let figure = world.resource::<crate::final_figure::FinalFigureRes>();
        assert!(!figure.is_busy(), "el cálculo se cortó");
        assert_eq!(figure.cancelled_hash, Some(7), "como el «Cancelar» del panel");
        assert!(physics_view(&world).is_some() && in_viewer(&world), "el 3D sigue");
    }

    /// GARANTIZA: en 3D sin nada que calcular, Esc no toca nada.
    #[test]
    fn escape_in_3d_with_nothing_running_does_nothing() {
        let mut world = viewer_with_physics(waterbomb_folded());
        press_escape(&mut world);
        world.run_system_once(editor_cancel_build).unwrap();
        assert!(physics_view(&world).is_some() && in_viewer(&world));
        assert_eq!(
            world.resource::<EditorFeedbackRes>().0,
            BuildFeedback::Warning("elástico".into())
        );
    }

    /// GARANTIZA: en el 2D el recorrido está en PAUSA y Esc es de las herramientas: no cancela nada.
    #[test]
    fn escape_in_2d_does_not_cancel_the_paused_simulation() {
        let mut world = viewer_folding();
        world.insert_resource(EditorModeRes(true));
        world.resource_mut::<EditorStageRes>().0.back_to_editor();
        press_escape(&mut world);
        world.run_system_once(editor_cancel_build).unwrap();
        assert!(physics_view(&world).is_some(), "la sesión pausada sigue");
    }
}

/// El aviso de 0 GDL: CORTO en la barra y con el detalle localizable en el
/// diálogo. Funciones puras: no hace falta un `World`.
#[cfg(test)]
mod warning_tests {
    use super::*;
    use engine::validate::RigidBlocker;

    fn report(blockers: Vec<RigidBlocker>) -> ValidationReport {
        ValidationReport {
            kawasaki: StageStatus::Passed,
            kawasaki_violations: Vec::new(),
            maekawa: StageStatus::Passed,
            maekawa_violations: Vec::new(),
            local_flat_foldability: StageStatus::Passed,
            flat_fold_violations: Vec::new(),
            rigid_foldability: StageStatus::Failed,
            rigid_dof: Some(0),
            rigid_blockers: blockers,
            rigid_too_large: false,
            collision_free: StageStatus::Skipped,
            is_valid: false,
        }
    }

    fn blocker(vertex: usize, x: f64, y: f64, degree: usize) -> RigidBlocker {
        RigidBlocker { vertex, position: (x, y), degree }
    }

    /// El aviso nombra CUÁNTOS vértices bloquean y DÓNDE está el primero, y cabe
    /// en una línea corta (el original pasaba de 200 caracteres y se salía).
    #[test]
    fn the_zero_dof_warning_names_the_count_and_the_first_position() {
        let r = report(vec![blocker(7, 1.5, 2.25, 2), blocker(9, 3.0, 3.0, 2)]);
        let text = physics_warning(&r, PhysicsReason::NotRigid).unwrap();
        assert!(text.contains("2 vértices"), "{text}");
        assert!(text.contains("(1.50, 2.25)"), "{text}");
        assert!(text.chars().count() < 140, "demasiado largo: {} chars", text.chars().count());
    }

    #[test]
    fn a_single_blocker_is_named_in_singular() {
        let r = report(vec![blocker(7, 1.0, 1.0, 3)]);
        let text = physics_warning(&r, PhysicsReason::NotRigid).unwrap();
        assert!(text.contains("1 vértice "), "{text}");
    }

    /// Sin bloqueos localizados el aviso no inventa ningún sitio.
    #[test]
    fn without_blockers_the_warning_points_nowhere() {
        let r = report(Vec::new());
        let text = physics_warning(&r, PhysicsReason::NotRigid).unwrap();
        assert!(!text.contains("el primero"), "{text}");
        assert!(physics_rejection(&r, PhysicsReason::NotRigid).is_none());
    }

    /// Cada bloqueo es un ítem LOCALIZABLE del diálogo, en su posición.
    #[test]
    fn each_blocker_becomes_a_locatable_dialog_item() {
        let r = report(vec![blocker(7, 1.5, 2.25, 2), blocker(9, 3.0, 4.0, 3)]);
        let info = physics_rejection(&r, PhysicsReason::NotRigid).unwrap();
        assert!(info.warning);
        let pos: Vec<_> = info.items.iter().map(|(_, p)| *p).collect();
        assert_eq!(pos, vec![Some((1.5, 2.25)), Some((3.0, 4.0))]);
        assert!(info.items[0].0.contains("2 pliegues"));
        assert!(info.items[1].0.contains("3 pliegues"));
    }

    /// E.4: los avisos que ve el usuario no llevan jerga («GDL»), ni mayusculas sin
    /// tilde («RIGIDO», «FISICA»), ni «vertice»/«anade» sin acento.
    #[test]
    fn visible_physics_notices_have_no_jargon_nor_missing_accents() {
        let mut texts = Vec::new();
        for dof in [Some(0), Some(3), None] {
            for blockers in [Vec::new(), vec![blocker(7, 1.5, 2.25, 2), blocker(9, 3.0, 4.0, 3)]] {
                let mut r = report(blockers);
                r.rigid_dof = dof;
                texts.extend(physics_warning(&r, PhysicsReason::NotRigid));
                if let Some(info) = physics_rejection(&r, PhysicsReason::NotRigid) {
                    texts.push(info.summary);
                    texts.extend(info.items.into_iter().map(|(t, _)| t));
                }
            }
        }
        assert!(texts.len() >= 6, "{texts:?}");
        for t in &texts {
            for bad in ["GDL", "RIGIDO", "FISICA", "RECTO", "vertice", "Vertice", "anade", "angulo"]
            {
                assert!(!t.contains(bad), "{bad:?} en {t:?}");
            }
        }
    }

    /// Un patrón DEMASIADO GRANDE para el solver rígido no se presenta como rígido ni como
    /// «no pliega»: el aviso dice que no se pudo comprobar, y el diálogo no señala ningún vértice.
    #[test]
    fn a_pattern_too_large_to_check_says_so_and_never_claims_rigid() {
        let mut r = report(Vec::new());
        r.rigid_dof = None;
        r.rigid_too_large = true;
        let aviso = physics_warning(&r, PhysicsReason::NotRigid).unwrap();
        assert!(aviso.contains("demasiado grande para comprobar"), "{aviso}");
        assert!(aviso.contains("física"), "sigue abriendo por física: {aviso}");
        for no in ["rígido", "grados de libertad", "no se pliega"] {
            assert!(!aviso.contains(no), "{no:?} en {aviso:?}");
        }
        assert!(physics_rejection(&r, PhysicsReason::NotRigid).is_none());
        // Y el diálogo de rechazo (cuando se pide el camino rígido y se rechaza) dice lo mismo.
        let cp = engine::cp::CreasePattern { vertices: vec![], creases: vec![], faces: vec![] };
        let info = rejection_from_report(&cp, &r);
        assert!(info.items.iter().any(|(t, _)| t.contains("demasiado grande para comprobar")));
        assert!(info
            .items
            .iter()
            .all(|(t, _)| !t.contains("no se DOBLA") && !t.contains("rígido")));
    }

    /// Solo el camino NotRigid con 0 GDL abre este detalle.
    #[test]
    fn other_reasons_open_no_dialog() {
        let r = report(vec![blocker(7, 1.0, 1.0, 2)]);
        assert!(physics_rejection(&r, PhysicsReason::Requested).is_none());
    }
}

/// La selección es de la herramienta Seleccionar: al salir de ella se vacía.
#[cfg(test)]
mod tool_switch_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// Editor en la herramienta `tool` con un trazo seleccionado (y otro bajo
    /// el cursor).
    fn world(tool: EditorTool) -> World {
        let mut world = World::new();
        world.insert_resource(ButtonInput::<KeyCode>::default());
        world.init_resource::<Messages<UiActionMsg>>();
        world.insert_resource(EditorModeRes(true));
        world.insert_resource(EditorToolRes(tool));
        world.init_resource::<EditorPenRes>();
        world.init_resource::<EditorGestureRes>();
        world.init_resource::<EditorSelectGestureRes>();
        world.init_resource::<EditorContextMenuRes>();
        world.init_resource::<EditorAxiomToolRes>();
        let mut selection = EditorSelectionRes::default();
        selection.0.select_exact(&[1]);
        selection.0.set_hover(Some(2));
        world.insert_resource(selection);
        world
    }

    fn press(world: &mut World, key: KeyCode) {
        world.resource_mut::<ButtonInput<KeyCode>>().press(key);
        world.run_system_once(editor_tool_switch).unwrap();
    }

    fn vacia(world: &World) -> bool {
        let s = &world.resource::<EditorSelectionRes>().0;
        s.is_empty() && s.hovered().is_none()
    }

    /// GARANTIZA: Seleccionar → Dibujar (tecla D) deja la selección vacía.
    #[test]
    fn pasar_de_seleccionar_a_dibujar_vacia_la_seleccion() {
        let mut world = world(EditorTool::Select);
        press(&mut world, KeyCode::KeyD);
        assert_eq!(world.resource::<EditorToolRes>().0, EditorTool::Draw);
        assert!(vacia(&world));
    }

    /// GARANTIZA: elegir pluma (V) activa Dibujar y también vacía la selección.
    #[test]
    fn elegir_pluma_desde_seleccionar_vacia_la_seleccion() {
        let mut world = world(EditorTool::Select);
        press(&mut world, KeyCode::KeyV);
        assert_eq!(world.resource::<EditorToolRes>().0, EditorTool::Draw);
        assert!(vacia(&world));
    }

    /// GARANTIZA: Seleccionar → Axioma (tecla A) vacía la selección: el
    /// axioma trabaja con rectas y no debe dejar un trazo resaltado de antes.
    #[test]
    fn pasar_de_seleccionar_a_axioma_vacia_la_seleccion() {
        let mut world = world(EditorTool::Select);
        press(&mut world, KeyCode::KeyA);
        assert_eq!(world.resource::<EditorToolRes>().0, EditorTool::Axiom);
        assert!(vacia(&world));
    }

    /// GARANTIZA: quedarse en Seleccionar (S estando ya en ella) NO toca la
    /// selección: borrar, reasignar y mover dependen de ella.
    #[test]
    fn pulsar_s_estando_en_seleccionar_conserva_la_seleccion() {
        let mut world = world(EditorTool::Select);
        press(&mut world, KeyCode::KeyS);
        assert_eq!(world.resource::<EditorSelectionRes>().0.selected(), &[1]);
    }

    /// GARANTIZA la REGLA: solo las herramientas que CREAN geometría (Dibujar,
    /// Axioma) vaciaban la selección; Seleccionar la conserva. Una herramienta de
    /// navegación (la Mano, cuando exista) no debe añadirse a esta lista.
    #[test]
    fn solo_las_herramientas_que_crean_geometria_vacian_la_seleccion() {
        assert!(tool_clears_selection(EditorTool::Draw));
        assert!(tool_clears_selection(EditorTool::Axiom));
        assert!(!tool_clears_selection(EditorTool::Select));
    }
}

/// Deshacer/rehacer reencuadra la vista SOLO si cambia el papel.
#[cfg(test)]
mod undo_view_tests {
    use super::*;
    use crate::editor_view::EditorView;
    use bevy::ecs::system::RunSystemOnce;

    fn paper(side: f64) -> EditorDocument {
        EditorDocument::new(side, 8).unwrap()
    }

    /// Editor con `before` como historial previo y `now` como documento actual; la vista
    /// es la de `now` acercada (para distinguirla de un reencuadre).
    fn world(before: EditorDocument, now: EditorDocument) -> (World, EditorView) {
        let mut world = World::new();
        let mut keys = ButtonInput::<KeyCode>::default();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::KeyZ);
        world.insert_resource(keys);
        world.init_resource::<Messages<UiActionMsg>>();
        world.insert_resource(EditorModeRes(true));
        world.init_resource::<EditorGestureRes>();
        world.init_resource::<EditorFeedbackRes>();
        let mut history = EditorHistoryRes(History::new(before, DEFAULT_CAPACITY));
        history.0.push(now.clone());
        world.insert_resource(history);
        let mut zoomed = EditorView::reset(now.paper_extent());
        zoomed.half_extent *= 0.25;
        world.insert_resource(EditorViewRes(Some(zoomed)));
        world.insert_resource(EditorDocumentRes(now));
        (world, zoomed)
    }

    /// GARANTIZA: tras «Empezar de cero» (otro papel), deshacer deja la vista sin fijar
    /// para que `editor_camera` la reencuadre al papel restaurado.
    #[test]
    fn undo_after_reset_refits_view() {
        let (mut world, _) = world(paper(373.0), paper(2.0));
        world.run_system_once(editor_undo_redo).unwrap();
        assert_eq!(world.resource::<EditorDocumentRes>().0.paper_extent(), (373.0, 373.0));
        assert_eq!(
            world.resource::<EditorViewRes>().0,
            None,
            "el papel cambio: hay que reencuadrar"
        );
    }

    /// GARANTIZA: un deshacer que no cambia el papel conserva zoom y posicion.
    #[test]
    fn undo_same_paper_keeps_view() {
        let (mut world, zoomed) = world(paper(2.0), paper(2.0));
        world.run_system_once(editor_undo_redo).unwrap();
        assert_eq!(world.resource::<EditorViewRes>().0, Some(zoomed));
    }

    /// La decision aislada: solo una extension distinta suelta la vista.
    #[test]
    fn view_after_history_only_drops_it_when_the_extent_changes() {
        let v = Some(EditorView::reset((2.0, 2.0)));
        assert_eq!(view_after_history(v, (2.0, 2.0), (2.0, 2.0)), v);
        assert_eq!(view_after_history(v, (2.0, 2.0), (373.0, 373.0)), None);
        assert_eq!(view_after_history(v, (2.0, 2.0), (2.0, 3.0)), None);
        assert_eq!(view_after_history(None, (2.0, 2.0), (3.0, 3.0)), None);
    }
}

#[cfg(test)]
mod focus_cross_tests {
    use super::*;

    /// GARANTIZA (#13): el radio de la cruz crece con el zoom-out y encoge con el zoom-in en la
    /// misma proporción que lo visible, así que en PANTALLA mide siempre lo mismo.
    #[test]
    fn focus_radius_is_proportional_to_the_visible_extent() {
        let near = focus_radius(0.25);
        let far = focus_radius(2.0);
        assert!(near > 0.0 && far > near, "{near} {far}");
        assert!((far / near - 8.0).abs() < 1e-4, "proporcional: {}", far / near);
    }

    /// GARANTIZA (#13): con el encuadre de arranque la cruz es mayor que cualquier marcador y su
    /// color es cian (ni rojo, ni ámbar, ni el rosa de antes).
    #[test]
    fn focus_cross_is_bigger_than_the_markers_and_cyan() {
        let start = crate::editor_view::EditorView::reset((2.0, 2.0)).half_extent;
        assert!(focus_radius(start) > MARKER_VIOLATION_RADIUS);
        let c = FOCUS_COLOR.to_srgba();
        assert!(c.blue > 0.9 && c.green > 0.8 && c.red < 0.4, "cian: {c:?}");
    }
}

#[cfg(test)]
mod marker_style_tests {
    use super::*;
    use crate::editor_validation::VertexMarker;

    fn marker(kawasaki_ok: bool, maekawa_ok: bool, flat_fold_ok: bool) -> VertexMarker {
        VertexMarker { position: (0.5, 0.5), kawasaki_ok, maekawa_ok, flat_fold_ok }
    }

    /// GARANTIZA (#20/#12): un patrón SIN montes y valles no enseña los vértices ámbar de Maekawa
    /// (no hay asignación que juzgar), pero Kawasaki sigue: es geometría.
    #[test]
    fn maekawa_markers_are_hidden_while_the_pattern_looks_unassigned() {
        let ambar = marker(true, false, true);
        let rojo = marker(false, false, false);
        let verde = marker(true, true, true);
        assert!(vertex_marker_style(&ambar, false, true).is_some(), "asignado: se ve");
        assert!(vertex_marker_style(&ambar, true, true).is_none(), "sin asignar: oculto");
        assert!(vertex_marker_style(&rojo, true, true).is_some(), "Kawasaki es geometría");
        assert!(vertex_marker_style(&verde, true, true).is_some());
    }

    /// GARANTIZA (3.8): el borde se pinta como «no pliega» y «Ver marcas» apagado lo oculta; una
    /// franja es más fina que un abanico (lleva además su línea).
    #[test]
    fn border_markers_follow_the_marks_switch() {
        use crate::editor_validation::BorderMarker;
        let fan = BorderMarker { from: (1.0, 0.0), to: (1.0, 0.0) };
        let strip = BorderMarker { from: (1.0, 0.0), to: (2.0, 0.0) };
        assert!(border_marker_style(&fan, false).is_none());
        assert!(border_marker_style(&strip, false).is_none());
        let (fan_r, fan_c) = border_marker_style(&fan, true).unwrap();
        let (strip_r, strip_c) = border_marker_style(&strip, true).unwrap();
        assert_eq!(fan_c, VERTEX_NOT_FLAT_COLOR);
        assert_eq!(strip_c, VERTEX_NOT_FLAT_COLOR);
        assert!(strip_r < fan_r);
    }

    /// GARANTIZA (#20): «Ver marcas» apagado oculta los vértices que fallan; el verde discreto
    /// no es un fallo y se queda.
    #[test]
    fn hiding_marks_hides_the_failing_vertices_only() {
        assert!(vertex_marker_style(&marker(false, true, true), false, false).is_none());
        assert!(vertex_marker_style(&marker(true, false, true), false, false).is_none());
        assert!(vertex_marker_style(&marker(true, true, true), false, false).is_some());
    }
}
