//! Pestaña ÁRBOL: el editor del muñeco de palos del que sale el patrón.
//!
//! Tiene su propio lienzo (egui), con su cámara y sus unidades: describir una figura no
//! necesita ver el papel. Las reglas del dibujo son puras (`editor_core::tree_sketch` y
//! `tree_ops`); aquí se traducen ratón, teclado y botones, y se pinta.
//!
//! Botones, menú contextual y teclas producen el mismo [`TreeCommand`], que resuelve
//! [`apply_command`]: una acción, un camino. El árbol vive en el documento, así que
//! `Ctrl+Z`, el guardado y el autoguardado son los de siempre: cada gesto terminado es una
//! entrada del historial.

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use editor_core::stage::DesignStage;
use editor_core::tree_ops::{snap_grid, snap_polar, BranchClip, Mirror, OpError, BODY};
use editor_core::tree_sketch::{Ridge, SketchStatus, TreeSketch};
use editor_core::tree_templates::TreeTemplate;
use nalgebra::{Point2, Vector2};

use crate::confirm;
use crate::editor::BuildFeedback;
use crate::editor_ui::{
    EditorDocumentRes, EditorFeedbackRes, EditorHistoryRes, EditorStageRes, EditorTool,
    EditorToolRes,
};
use crate::icons;
use crate::settings::PreferencesRes;
use crate::theme::{self, Palette};
use crate::tool_palette::{self, entry, Entry, Look};
use crate::tree_picture::{Picture, PictureAsk};
use crate::ui::UiActionMsg;
use crate::ui_panel::UiAction;

/// Paso del encaje: longitudes enteras, que son las que mejor aprovecha una rejilla.
const SNAP_STEP: f64 = 1.0;
/// Radio de agarre de un nodo y de un hueso, en puntos de pantalla.
const NODE_GRAB: f32 = 13.0;
const BONE_GRAB: f32 = 8.0;
/// Límites del zoom, en puntos por unidad.
const ZOOM_RANGE: std::ops::RangeInclusive<f32> = 6.0..=400.0;
const DEFAULT_ZOOM: f32 = 48.0;

/// Qué parte del árbol se ve: centro (unidades del árbol) y puntos por unidad.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeCamera {
    pub center: Point2<f64>,
    pub zoom: f32,
}

impl Default for TreeCamera {
    fn default() -> Self {
        TreeCamera { center: Point2::origin(), zoom: DEFAULT_ZOOM }
    }
}

impl TreeCamera {
    /// Encuadra el árbol entero dejando sitio para las etiquetas.
    fn fit(sketch: &TreeSketch, rect: egui::Rect) -> TreeCamera {
        TreeCamera::around(sketch.nodes().iter().copied(), rect)
    }

    /// El árbol y la imagen de referencia, si se ve.
    fn fit_all(sketch: &TreeSketch, picture: Option<&Picture>, rect: egui::Rect) -> TreeCamera {
        let corners = picture.filter(|p| p.visible).map(Picture::corners).into_iter().flatten();
        TreeCamera::around(sketch.nodes().iter().copied().chain(corners), rect)
    }

    fn around(points: impl Iterator<Item = Point2<f64>>, rect: egui::Rect) -> TreeCamera {
        let mut points = points;
        let Some(first) = points.next() else { return TreeCamera::default() };
        let (mut lo, mut hi) = (first, first);
        for p in points {
            lo = Point2::new(lo.x.min(p.x), lo.y.min(p.y));
            hi = Point2::new(hi.x.max(p.x), hi.y.max(p.y));
        }
        let (w, h) = ((hi.x - lo.x).max(1.0) as f32, (hi.y - lo.y).max(1.0) as f32);
        let zoom = (rect.width() * 0.7 / w).min(rect.height() * 0.7 / h).min(90.0);
        TreeCamera {
            center: nalgebra::center(&lo, &hi),
            zoom: zoom.clamp(*ZOOM_RANGE.start(), *ZOOM_RANGE.end()),
        }
    }

    /// La `y` del árbol crece hacia ARRIBA; la de la pantalla, hacia abajo.
    fn to_screen(self, rect: egui::Rect, p: Point2<f64>) -> egui::Pos2 {
        let d = p - self.center;
        rect.center() + egui::vec2(d.x as f32, -d.y as f32) * self.zoom
    }

    fn to_tree(self, rect: egui::Rect, s: egui::Pos2) -> Point2<f64> {
        let d = (s - rect.center()) / self.zoom;
        self.center + Vector2::new(f64::from(d.x), -f64::from(d.y))
    }

    /// Zoom dejando quieto el punto bajo el cursor.
    fn zoom_at(self, rect: egui::Rect, at: egui::Pos2, factor: f32) -> TreeCamera {
        let zoom = (self.zoom * factor).clamp(*ZOOM_RANGE.start(), *ZOOM_RANGE.end());
        let before = self.to_tree(rect, at);
        let after = TreeCamera { zoom, ..self }.to_tree(rect, at);
        TreeCamera { center: self.center + (before - after), zoom }
    }
}

/// Un nodo que se está moviendo: dónde estaba y qué pareja lo acompaña.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Moving {
    node: usize,
    twin: Option<usize>,
    from: Point2<f64>,
}

#[derive(Debug, Clone, PartialEq)]
enum Gesture {
    /// Trazar una línea desde donde se pulsó.
    Line {
        from: Point2<f64>,
    },
    /// Mover la selección; `grabbed` es el nodo bajo el cursor al empezar.
    Move {
        grabbed: usize,
        start: Point2<f64>,
        items: Vec<Moving>,
    },
    /// Rectángulo de selección.
    Band {
        start: Point2<f64>,
        add: bool,
    },
    Pan,
}

/// Estado de la pestaña: solo interacción. El árbol está en el documento.
#[derive(Resource)]
pub struct EditorTreeRes {
    pub selected: Vec<usize>,
    pub last_error: Option<String>,
    /// Se está calculando el patrón (`tree_design`).
    pub designing: bool,
    gesture: Option<Gesture>,
    /// Arranque de una línea a dos clics: espera al segundo.
    line_from: Option<Point2<f64>>,
    /// Se eligió «Dibujar desde cero»: lienzo vacío en vez de las figuras de partida.
    blank: bool,
    /// Lo que se dibuja a un lado aparece también al otro.
    pub symmetry: bool,
    /// Si la figura es simétrica, que el patrón 2D también lo sea.
    pub symmetric_pattern: bool,
    pub snap: bool,
    pub show_lengths: bool,
    camera: Option<TreeCamera>,
    clip: Option<BranchClip>,
    /// Preguntando si se borra todo.
    asking_clear: bool,
    repeat_total: usize,
    /// La imagen sobre la que se dibuja. No se guarda con el proyecto.
    pub picture: Option<Picture>,
    /// La lectura en marcha: la de otro proyecto no debe acabar en este.
    pub loading_picture: Option<u64>,
    /// Lo que se ha pedido con la imagen y falta hacer (`tree_picture`).
    pub picture_ask: Option<PictureAsk>,
    /// El árbol que esta vista vio por última vez: si cambia por fuera (deshacer, otro
    /// documento) los índices seleccionados ya no significan nada.
    seen: TreeSketch,
}

impl Default for EditorTreeRes {
    fn default() -> Self {
        EditorTreeRes {
            selected: Vec::new(),
            last_error: None,
            designing: false,
            gesture: None,
            line_from: None,
            blank: false,
            symmetry: false,
            symmetric_pattern: true,
            snap: true,
            show_lengths: true,
            camera: None,
            clip: None,
            asking_clear: false,
            repeat_total: 4,
            picture: None,
            loading_picture: None,
            picture_ask: None,
            seen: TreeSketch::new(),
        }
    }
}

impl EditorTreeRes {
    /// Hay un arrastre a medias: el árbol del documento está cambiando.
    pub fn in_gesture(&self) -> bool {
        self.gesture.is_some()
    }

    /// Vuelve a encuadrar todo en el próximo fotograma.
    pub fn show_all(&mut self) {
        self.camera = None;
    }

    fn only(&self) -> Option<usize> {
        match self.selected[..] {
            [i] => Some(i),
            _ => None,
        }
    }

    fn sync_with(&mut self, sketch: &TreeSketch) {
        if self.seen != *sketch {
            if self.seen.nodes().len() != sketch.nodes().len() {
                self.selected.clear();
            }
            self.gesture = None;
            self.line_from = None;
            self.seen = sketch.clone();
        }
    }
}

/// Todo lo que se puede pedir sobre el árbol.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TreeCommand {
    Start(TreeTemplate),
    StartEmpty,
    Clear,
    SelectAll,
    SelectBranch,
    Duplicate,
    Mirror(Mirror),
    Repeat(usize),
    Split,
    Copy,
    Paste,
    Delete,
    SetBody,
    SetLength(f64),
    SetBodyWidth(Option<f64>),
    /// Cambia la cresta con ese número, o la quita; con el siguiente al último, añade una.
    SetRidge(usize, Option<Ridge>),
    CompleteSymmetry,
    Picture(PictureAsk),
}

/// Aplica una orden. Si no se puede, el árbol queda como estaba y `last_error` dice por qué.
pub fn apply_command(command: TreeCommand, sketch: &mut TreeSketch, state: &mut EditorTreeRes) {
    state.last_error = None;
    let mut next = sketch.clone();
    match run(command, &mut next, state) {
        Ok(selected) => {
            *sketch = next;
            state.selected = selected;
        }
        Err(why) => state.last_error = Some(why),
    }
}

fn run(
    command: TreeCommand,
    sketch: &mut TreeSketch,
    state: &mut EditorTreeRes,
) -> Result<Vec<usize>, String> {
    let text = |e: OpError| e.to_string();
    let one = state.only().ok_or_else(|| "elige un solo nodo".to_string());
    let symmetry = state.symmetry;
    // Una rama nueva, con su pareja si la simetría está activa.
    let finish = |sketch: &mut TreeSketch, new: usize| {
        if symmetry {
            sketch.complete_twin(new);
        }
        vec![new]
    };
    Ok(match command {
        TreeCommand::Start(template) => {
            *sketch = template.build();
            state.camera = None;
            vec![BODY]
        }
        TreeCommand::StartEmpty => {
            *sketch = TreeSketch::new();
            state.camera = None;
            state.blank = true;
            Vec::new()
        }
        TreeCommand::Clear => {
            *sketch = TreeSketch::new();
            state.camera = None;
            state.blank = false;
            Vec::new()
        }
        TreeCommand::SelectAll => (0..sketch.nodes().len()).collect(),
        TreeCommand::SelectBranch => sketch.branch(one?),
        TreeCommand::Duplicate => {
            let new = sketch.duplicate_branch(branch_root(sketch, state)?).map_err(text)?;
            finish(sketch, new)
        }
        TreeCommand::Mirror(m) => {
            let new = sketch.mirror_branch(branch_root(sketch, state)?, m).map_err(text)?;
            finish(sketch, new)
        }
        TreeCommand::Repeat(total) => {
            let i = branch_root(sketch, state)?;
            let made = sketch.repeat_around(i, total).map_err(text)?;
            if symmetry {
                for &new in &made {
                    sketch.complete_twin(new);
                }
            }
            made
        }
        TreeCommand::Split => {
            let i = one?;
            let bone = sketch.bone_of(i).ok_or("elige la punta del hueso que quieres dividir")?;
            let twin = sketch.twin(i).filter(|&t| symmetry && t != i);
            let new = sketch.split_bone(bone, 0.5).map_err(text)?;
            if let Some(bone) = twin.and_then(|t| sketch.bone_of(t)) {
                sketch.split_bone(bone, 0.5).map_err(text)?;
            }
            vec![new]
        }
        TreeCommand::Copy => {
            let clip = sketch.copy_branch(branch_root(sketch, state)?).map_err(text)?;
            state.clip = Some(clip);
            state.selected.clone()
        }
        TreeCommand::Paste => {
            let clip = state.clip.as_ref().ok_or("primero copia una rama")?;
            let new = sketch.paste_branch(one?, clip).map_err(text)?;
            finish(sketch, new)
        }
        TreeCommand::Delete => {
            let mut picked = state.selected.clone();
            if symmetry {
                picked.extend(state.selected.iter().filter_map(|&i| sketch.twin(i)));
            }
            sketch.delete_nodes(&picked).map_err(text)?;
            sketch.drop_lone_nodes();
            Vec::new()
        }
        TreeCommand::SetBody => {
            sketch.set_body(one?).map_err(text)?;
            vec![BODY]
        }
        TreeCommand::SetLength(length) => {
            for child in picked_bones(sketch, state) {
                let twin = sketch.twin(child).filter(|&t| symmetry && t != child);
                for i in std::iter::once(child).chain(twin) {
                    if let Some(bone) = sketch.bone_of(i) {
                        sketch.set_bone_length(bone, length).map_err(text)?;
                    }
                }
            }
            state.selected.clone()
        }
        TreeCommand::SetBodyWidth(width) => {
            if !sketch.set_body_width(width) {
                return Err("ese ancho no vale".to_string());
            }
            state.selected.clone()
        }
        TreeCommand::SetRidge(k, ridge) => {
            let mut all = sketch.ridges().to_vec();
            let k = k.min(all.len());
            all.splice(k..(k + 1).min(all.len()), ridge);
            sketch.set_ridges(all)?;
            state.selected.clone()
        }
        TreeCommand::CompleteSymmetry => {
            sketch.complete_symmetry();
            Vec::new()
        }
        TreeCommand::Picture(ask) => {
            state.picture_ask = Some(ask);
            state.selected.clone()
        }
    })
}

/// La rama a la que se refiere la selección: el nodo del que cuelga todo lo elegido. Así
/// vale igual haber elegido la punta, la rodilla o (con doble clic) la pata entera.
fn branch_root(sketch: &TreeSketch, state: &EditorTreeRes) -> Result<usize, String> {
    state
        .selected
        .iter()
        .copied()
        .find(|&i| {
            let branch = sketch.branch(i);
            state.selected.iter().all(|s| branch.contains(s))
        })
        .ok_or_else(|| "elige una sola rama".to_string())
}

/// Los huesos elegidos, por su nodo lejano al cuerpo.
fn picked_bones(sketch: &TreeSketch, state: &EditorTreeRes) -> Vec<usize> {
    state.selected.iter().copied().filter(|&i| sketch.bone_of(i).is_some()).collect()
}

/// Lo que hay bajo el cursor.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Node(usize),
    /// Hueso y fracción de su recorrido.
    Bone(usize, f64),
    Nothing,
}

fn hit(sketch: &TreeSketch, p: Point2<f64>, zoom: f32) -> Hit {
    if let Some(i) = sketch.nearest_node(p, f64::from(NODE_GRAB / zoom)) {
        return Hit::Node(i);
    }
    let reach = f64::from(BONE_GRAB / zoom);
    let near = sketch.edges().iter().enumerate().map(|(k, e)| {
        let (a, b) = (sketch.nodes()[e.a], sketch.nodes()[e.b]);
        let v = b - a;
        let t = ((p - a).dot(&v) / v.norm_squared().max(1e-12)).clamp(0.0, 1.0);
        (k, t, (a + v * t - p).norm())
    });
    match near.min_by(|x, y| x.2.total_cmp(&y.2)) {
        Some((k, t, d)) if d <= reach => Hit::Bone(k, t),
        _ => Hit::Nothing,
    }
}

/// Un punto de un hueso; con encaje, a una distancia entera de su unión.
fn bone_point(sketch: &TreeSketch, bone: usize, t: f64, snap: bool) -> Point2<f64> {
    let e = sketch.edges()[bone];
    let child = sketch.bone_child(bone).unwrap_or(e.b);
    let up = if child == e.b { e.a } else { e.b };
    let (from, to) = (sketch.nodes()[up], sketch.nodes()[child]);
    let length = (to - from).norm();
    // `f`: fracción contada desde el lado del cuerpo.
    let mut f = if child == e.b { t } else { 1.0 - t };
    if snap && length >= 2.0 * SNAP_STEP {
        let d = (f * length / SNAP_STEP).round() * SNAP_STEP;
        f = d.clamp(SNAP_STEP, length - SNAP_STEP) / length;
    }
    from + (to - from) * f
}

/// Dónde empieza una línea al pulsar en `p`: en el nodo o el hueso que haya ahí o, en vacío,
/// donde se pulsó.
fn line_start(sketch: &TreeSketch, p: Point2<f64>, zoom: f32, snap: bool) -> Point2<f64> {
    match hit(sketch, p, zoom) {
        Hit::Node(i) => sketch.nodes()[i],
        Hit::Bone(k, t) => bone_point(sketch, k, t, snap),
        Hit::Nothing if snap => snap_grid(p, SNAP_STEP),
        Hit::Nothing => p,
    }
}

/// Dónde acabaría una línea que sale de `from` con el cursor en `p`: lo que haya debajo manda
/// sobre el encaje. `None` = se ha vuelto al principio.
fn line_end(
    sketch: &TreeSketch,
    from: Point2<f64>,
    p: Point2<f64>,
    zoom: f32,
    snap: bool,
) -> Option<Point2<f64>> {
    if (p - from).norm() <= f64::from(NODE_GRAB / zoom) {
        return None;
    }
    let end = match hit(sketch, p, zoom) {
        Hit::Node(i) => sketch.nodes()[i],
        Hit::Bone(k, t) => bone_point(sketch, k, t, snap),
        Hit::Nothing if snap => snap_polar(from, p, SNAP_STEP),
        Hit::Nothing => p,
    };
    ((end - from).norm() > editor_core::tree_ops::SAME_PLACE).then_some(end)
}

/// Traza la línea, con su pareja si hay simetría, y elige su final.
fn draw(sketch: &mut TreeSketch, state: &mut EditorTreeRes, from: Point2<f64>, to: Point2<f64>) {
    match sketch.draw_line(from, to, state.symmetry) {
        Ok(end) => {
            state.last_error = None;
            state.selected = vec![end];
        }
        Err(e) => state.last_error = Some(e.to_string()),
    }
}

/// Lleva los nodos que se mueven a donde pide el cursor.
fn drag_nodes(
    sketch: &mut TreeSketch,
    grabbed: usize,
    delta: Vector2<f64>,
    items: &[Moving],
    snap: bool,
    symmetry: bool,
) {
    let axis = sketch.axis_x();
    let Some(origin) = items.iter().find(|m| m.node == grabbed).map(|m| m.from) else { return };
    let mut target = origin + delta;
    if snap {
        target = match (items, sketch.parent(grabbed)) {
            // Una sola punta: ángulo y longitud limpios respecto a su unión.
            ([_], Some(up)) => snap_polar(sketch.nodes()[up], target, SNAP_STEP),
            ([_], None) => snap_grid(target, SNAP_STEP),
            _ => origin + snap_grid(Point2::from(delta), SNAP_STEP).coords,
        };
    }
    let shift = target - origin;
    for m in items {
        let mut p = m.from + shift;
        if symmetry && m.twin == Some(m.node) {
            p.x = axis;
        }
        // En el eje, los dos lados de una pareja caerían uno encima del otro.
        if m.twin.is_some_and(|t| t != m.node) && (p.x - axis).abs() < 1e-3 {
            continue;
        }
        let _ = sketch.move_node(m.node, p);
        if let Some(twin) = m.twin.filter(|&t| t != m.node) {
            let _ = sketch.move_node(twin, Point2::new(2.0 * axis - p.x, p.y));
        }
    }
}

/// Los nodos de la selección con sus parejas. Si los dos de una pareja están elegidos manda
/// el que se agarró; el otro lo sigue en espejo.
fn moving(sketch: &TreeSketch, state: &EditorTreeRes, grabbed: usize) -> Vec<Moving> {
    let mut order = vec![grabbed];
    order.extend(state.selected.iter().copied().filter(|&i| i != grabbed));
    let mut out: Vec<Moving> = Vec::new();
    for node in order {
        if out.iter().any(|m| m.twin == Some(node)) {
            continue;
        }
        let twin = if state.symmetry { sketch.twin(node) } else { None };
        out.push(Moving { node, twin, from: sketch.nodes()[node] });
    }
    out
}

/// Condición: se está en la pestaña del PATRÓN. Las herramientas de pliegue no deben oír el
/// ratón ni el teclado mientras se dibuja el árbol.
pub fn in_pattern_stage(stage: Res<EditorStageRes>) -> bool {
    stage.0.current().pattern_is_interactive()
}

/// La pestaña entera: panel y lienzo.
#[allow(clippy::too_many_arguments)]
pub fn tree_view_ui(
    mut contexts: EguiContexts,
    stage: Res<EditorStageRes>,
    session: Res<crate::project_session::ProjectSessionRes>,
    mut tool: ResMut<EditorToolRes>,
    mut state: ResMut<EditorTreeRes>,
    mut document: ResMut<EditorDocumentRes>,
    mut history: ResMut<EditorHistoryRes>,
    mut feedback: ResMut<EditorFeedbackRes>,
    design: Res<crate::tree_design::TreeDesignRes>,
    mut prefs: ResMut<PreferencesRes>,
    mut writer: MessageWriter<UiActionMsg>,
) -> Result {
    if stage.0.current() != DesignStage::Tree {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let writable = session.allows_edits();
    let mut sketch = document.0.tree().clone();
    state.sync_with(&sketch);
    state.designing = design.is_running();
    // El encaje y las longitudes son del usuario, no del proyecto: se recuerdan.
    (state.snap, state.show_lengths) = (prefs.values.tree_snap, prefs.values.tree_lengths);

    let mut picked_tool = tool.0;
    let actions = show(ctx, &mut sketch, &mut state, &mut picked_tool, writable);
    if (state.snap, state.show_lengths) != (prefs.values.tree_snap, prefs.values.tree_lengths) {
        prefs.values.tree_snap = state.snap;
        prefs.values.tree_lengths = state.show_lengths;
    }
    if picked_tool != tool.0 {
        tool.0 = picked_tool;
    }
    for action in actions {
        writer.write(UiActionMsg(action));
    }
    // El documento solo se toca si el árbol cambió de verdad: marcarlo como cambiado en cada
    // fotograma despertaría la validación y el autoguardado.
    if writable && sketch != *document.0.tree() {
        document.0.set_tree(sketch.clone());
        if feedback.0.is_rejected() {
            feedback.0 = BuildFeedback::Idle;
        }
    }
    // Un gesto, una entrada: mientras se arrastra no se registra nada.
    if writable
        && !matches!(state.gesture, Some(Gesture::Move { .. }))
        && history.0.current().tree() != document.0.tree()
    {
        history.0.push_if_changed(document.0.clone());
    }
    state.seen = document.0.tree().clone();
    Ok(())
}

/// Panel y lienzo sobre un árbol suelto (sin ECS: es lo que prueban los tests). Devuelve las
/// acciones generales que se han pedido.
fn show(
    ctx: &egui::Context,
    sketch: &mut TreeSketch,
    state: &mut EditorTreeRes,
    tool: &mut EditorTool,
    writable: bool,
) -> Vec<UiAction> {
    let mut commands = Vec::new();
    let mut actions = Vec::new();
    crate::editor_panels::editor_side_panel(ctx, |ui| {
        ui.add_enabled_ui(writable, |ui| {
            panel(ui, sketch, state, &mut commands, &mut actions);
        });
    });
    if state.asking_clear {
        let body = "Se borra el esqueleto entero. El patrón 2D no se toca, y Ctrl+Z lo recupera.";
        if let Some(yes) = confirm::ask(ctx, "¿Borrar toda la figura?", body, "Borrar todo") {
            state.asking_clear = false;
            if yes && writable {
                commands.push(TreeCommand::Clear);
            }
        }
    }
    let area = ctx.available_rect();
    let starting = sketch.is_empty() && !state.blank && state.picture.is_none();
    if !starting {
        tool_bar(ctx, area, state, tool, writable);
    }
    if !writable || active_tool(*tool) != EditorTool::Draw {
        state.line_from = None;
    }
    let canvas_color = theme::of(ctx).canvas;
    egui::CentralPanel::default().frame(egui::Frame::new().fill(canvas_color)).show(ctx, |ui| {
        if starting {
            start_screen(ui, writable, &mut commands, &mut actions);
        } else {
            canvas(ui, sketch, state, *tool, writable, &mut commands);
        }
    });
    if writable {
        for command in commands {
            if matches!(command, TreeCommand::StartEmpty | TreeCommand::Start(_)) {
                *tool = EditorTool::Draw;
            }
            apply_command(command, sketch, state);
        }
    }
    actions
}

/// Lo que hace cada botón de la barra flotante.
#[derive(Debug, Clone, Copy, PartialEq)]
enum BarAction {
    Tool(EditorTool),
    Symmetry,
    Snap,
    Lengths,
    Fit,
}

/// La barra flotante del árbol: herramientas, ayudas al dibujo y encuadre.
fn tool_bar(
    ctx: &egui::Context,
    area: egui::Rect,
    state: &mut EditorTreeRes,
    tool: &mut EditorTool,
    writable: bool,
) {
    let lent = (ctx.input(|i| i.key_down(egui::Key::Space)) && !ctx.wants_keyboard_input())
        .then_some(EditorTool::Hand);
    let look = |t: EditorTool| Look::of_tool(t, &active_tool(*tool), lent.as_ref());
    let entries = [
        entry(
            icons::SELECT,
            "Seleccionar",
            "S",
            "Elige, mueve y edita nodos y ramas",
            look(EditorTool::Select),
            BarAction::Tool(EditorTool::Select),
        ),
        entry(
            icons::LINE,
            "Dibujar línea",
            "D",
            "Pulsa donde quieras que empiece y arrastra, o haz clic en los dos extremos",
            look(EditorTool::Draw),
            BarAction::Tool(EditorTool::Draw),
        ),
        entry(
            icons::HAND,
            "Mano",
            "H",
            "Mueve la vista. También con Espacio o con el botón central",
            look(EditorTool::Hand),
            BarAction::Tool(EditorTool::Hand),
        ),
        Entry::Separator,
        entry(
            icons::SYMMETRY,
            "Simetría izquierda y derecha",
            "",
            "Lo que dibujes, muevas o borres a un lado se repite en el otro",
            Look::of_switch(state.symmetry),
            BarAction::Symmetry,
        ),
        entry(
            icons::SNAP,
            "Ajustar a medidas exactas",
            "",
            "Longitudes enteras y ángulos de 15 grados. Alt lo desactiva un momento",
            Look::of_switch(state.snap),
            BarAction::Snap,
        ),
        entry(
            icons::LENGTHS,
            "Mostrar longitudes",
            "",
            "",
            Look::of_switch(state.show_lengths),
            BarAction::Lengths,
        ),
        Entry::Separator,
        entry(icons::FIT, "Ver toda la figura", "F", "", Look::Idle, BarAction::Fit),
    ];
    // En solo lectura se puede mirar: la barra sigue viva y el lienzo no deja cambiar nada.
    match tool_palette::show(ctx, area, true, &entries).pressed {
        Some(BarAction::Tool(t)) => *tool = t,
        Some(BarAction::Symmetry) if writable => state.symmetry = !state.symmetry,
        Some(BarAction::Snap) => state.snap = !state.snap,
        Some(BarAction::Lengths) => state.show_lengths = !state.show_lengths,
        Some(BarAction::Fit) => state.camera = None,
        _ => {}
    }
}

/// Lo primero que se ve sin árbol: figuras de partida en vez de un lienzo mudo.
fn start_screen(
    ui: &mut egui::Ui,
    writable: bool,
    commands: &mut Vec<TreeCommand>,
    actions: &mut Vec<UiAction>,
) {
    ui.add_enabled_ui(writable, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.12).max(12.0));
                ui.heading("¿Qué figura quieres plegar?");
                ui.label("Dibuja su esqueleto: cada punta será una solapa del modelo.");
                ui.add_space(16.0);
                ui.allocate_ui(egui::vec2(ui.available_width().min(460.0), 0.0), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for template in TreeTemplate::ALL {
                            if template_card(ui, template).clicked() {
                                commands.push(TreeCommand::Start(template));
                            }
                        }
                    });
                });
                ui.add_space(16.0);
                if ui.add(icons::primary(ui, icons::DRAW, "Dibujar desde cero")).clicked() {
                    commands.push(TreeCommand::StartEmpty);
                }
                if crate::tree_picture::AVAILABLE {
                    ui.add_space(4.0);
                    let label = icons::with_text(icons::IMAGE, "Partir de una imagen…");
                    if ui.button(label).clicked() {
                        commands.push(TreeCommand::Picture(PictureAsk::Load));
                    }
                }
                ui.add_space(4.0);
                if ui.link("Prefiero dibujar los pliegues a mano").clicked() {
                    actions.push(UiAction::StagePattern);
                }
            });
        });
    });
}

/// Tarjeta con la figura en miniatura y su nombre.
fn template_card(ui: &mut egui::Ui, template: TreeTemplate) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(140.0, 130.0), egui::Sense::click());
    let label = template.label();
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &label)
    });
    let style = ui.style().interact(&response);
    let painter = ui.painter_at(rect);
    painter.rect(rect, 6.0, style.bg_fill, style.bg_stroke, egui::StrokeKind::Inside);
    let sketch = template.build();
    let picture = rect.with_max_y(rect.max.y - 24.0).shrink(10.0);
    let camera = TreeCamera::fit(&sketch, picture);
    // En miniatura se aprovecha todo el hueco.
    let camera = TreeCamera { zoom: camera.zoom * 1.35, ..camera };
    let p = theme::of(ui.ctx());
    paint_bones(&painter, &sketch, picture, camera, 2.0, p.bone);
    for (i, node) in sketch.nodes().iter().enumerate() {
        painter.circle_filled(camera.to_screen(picture, *node), 3.0, node_color(&sketch, i, &p));
    }
    painter.text(
        rect.center_bottom() - egui::vec2(0.0, 8.0),
        egui::Align2::CENTER_BOTTOM,
        label,
        egui::FontId::proportional(13.0),
        style.text_color(),
    );
    response
}

fn node_color(sketch: &TreeSketch, i: usize, p: &Palette) -> egui::Color32 {
    if sketch.degree(i) <= 1 {
        p.tip
    } else {
        p.joint
    }
}

fn paint_bones(
    painter: &egui::Painter,
    sketch: &TreeSketch,
    rect: egui::Rect,
    camera: TreeCamera,
    width: f32,
    color: egui::Color32,
) {
    for e in sketch.edges() {
        let ends = [e.a, e.b].map(|i| camera.to_screen(rect, sketch.nodes()[i]));
        painter.line_segment(ends, egui::Stroke::new(width, color));
    }
}

/// Panel lateral: la figura entera, lo elegido y «Generar patrón».
fn panel(
    ui: &mut egui::Ui,
    sketch: &TreeSketch,
    state: &mut EditorTreeRes,
    commands: &mut Vec<TreeCommand>,
    actions: &mut Vec<UiAction>,
) {
    icons::section(ui, icons::TREE, "Figura", true, |ui| {
        status_section(ui, sketch, state, actions);
        if state.symmetry
            && (0..sketch.nodes().len()).any(|i| sketch.twin(i).is_none())
            && ui.button(icons::with_text(icons::SYMMETRY, "Completar la otra mitad")).clicked()
        {
            commands.push(TreeCommand::CompleteSymmetry);
        }
        if !sketch.is_empty() {
            width_row(ui, sketch.body_width(), commands);
        }
    });
    if !sketch.is_empty() {
        ui.separator();
        icons::section(ui, icons::SELECT, "Selección", true, |ui| {
            selection_section(ui, sketch, state, commands);
        });
    }
    if crate::tree_picture::AVAILABLE {
        ui.separator();
        icons::section(ui, icons::IMAGE, "Imagen de referencia", true, |ui| {
            if let Some(ask) = crate::tree_picture::section(ui, state) {
                commands.push(TreeCommand::Picture(ask));
            }
        });
    }
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.menu_button(icons::with_text(icons::TREE, "Otra figura"), |ui| {
            for template in TreeTemplate::ALL {
                if ui.button(template.label()).clicked() {
                    commands.push(TreeCommand::Start(template));
                    ui.close();
                }
            }
        });
        if !sketch.is_empty() && ui.add(confirm::danger(ui, icons::DELETE, "Borrar todo")).clicked()
        {
            state.asking_clear = true;
        }
    });
}

/// La herramienta que rige en el árbol: Axiomas, Curva y Formas son solo de pliegues
/// y aquí seleccionan.
fn active_tool(tool: EditorTool) -> EditorTool {
    match tool {
        EditorTool::Axiom | EditorTool::Curve | EditorTool::Shape => EditorTool::Select,
        t => t,
    }
}

/// Qué hay elegido y lo que se puede hacer con ello.
fn selection_section(
    ui: &mut egui::Ui,
    sketch: &TreeSketch,
    state: &mut EditorTreeRes,
    commands: &mut Vec<TreeCommand>,
) {
    let title = match state.selected[..] {
        [] => {
            ui.weak("Elige un nodo o un hueso para editarlo.");
            return;
        }
        [BODY] => "Cuerpo".to_string(),
        [i] if sketch.degree(i) <= 1 => "Punta".to_string(),
        [_] => "Articulación".to_string(),
        _ => format!("{} nodos", state.selected.len()),
    };
    ui.label(title);
    let bones = picked_bones(sketch, state);
    if let Some(length) =
        bones.first().and_then(|&i| sketch.bone_of(i)).and_then(|b| sketch.edge_length(b))
    {
        ui.horizontal(|ui| {
            ui.label(if bones.len() == 1 { "Longitud" } else { "Longitud de todos" });
            let mut value = length;
            let edit = ui.add(
                egui::DragValue::new(&mut value)
                    .speed(0.05)
                    .range(0.1..=1000.0)
                    .clamp_existing_to_range(false)
                    .max_decimals(2),
            );
            if edit.changed() {
                commands.push(TreeCommand::SetLength(value));
            }
        });
    }
    if let [i] = bones[..] {
        ridge_rows(ui, sketch, i, commands);
    }
    if branch_root(sketch, state).is_ok_and(|i| i != BODY) {
        ui.horizontal_wrapped(|ui| {
            let mut button = |icon: &str, label: &str, c: TreeCommand| {
                if icons::button(ui, icon, label, false).clicked() {
                    commands.push(c);
                }
            };
            button(icons::DUPLICATE, "Duplicar la rama al lado (Ctrl+D)", TreeCommand::Duplicate);
            button(
                icons::SYMMETRY,
                "Reflejar a los lados (M)",
                TreeCommand::Mirror(Mirror::LeftRight),
            );
            button(
                icons::FLIP_VERTICAL,
                "Reflejar arriba y abajo (Shift+M)",
                TreeCommand::Mirror(Mirror::UpDown),
            );
            button(
                icons::COPY,
                "Copiar la rama, para pegarla en otro nodo (Ctrl+C)",
                TreeCommand::Copy,
            );
        });
        ui.horizontal(|ui| {
            if ui
                .button(icons::with_text(icons::REPEAT, "Repetir en círculo"))
                .on_hover_text("Reparte copias iguales alrededor del nodo de unión")
                .clicked()
            {
                commands.push(TreeCommand::Repeat(state.repeat_total));
            }
            ui.add(egui::DragValue::new(&mut state.repeat_total).range(2..=12).suffix(" en total"));
        });
    }
    ui.horizontal_wrapped(|ui| {
        if let Some(i) = state.only() {
            if state.clip.is_some()
                && ui
                    .button(icons::with_text(icons::PASTE, "Pegar aquí"))
                    .on_hover_text("Ctrl+V")
                    .clicked()
            {
                commands.push(TreeCommand::Paste);
            }
            if i != BODY {
                if ui
                    .button(icons::with_text(icons::SPLIT, "Dividir hueso"))
                    .on_hover_text("Añade una articulación")
                    .clicked()
                {
                    commands.push(TreeCommand::Split);
                }
                if ui
                    .button(icons::with_text(icons::BODY, "Usar como cuerpo"))
                    .on_hover_text("Las ramas y la simetría se cuentan desde el cuerpo")
                    .clicked()
                {
                    commands.push(TreeCommand::SetBody);
                }
            }
        }
        if ui.button(icons::with_text(icons::DELETE, "Borrar")).on_hover_text("Supr").clicked() {
            commands.push(TreeCommand::Delete);
        }
    });
}

/// El ancho del cuerpo, que es de la figura entera.
fn width_row(ui: &mut egui::Ui, width: Option<f64>, commands: &mut Vec<TreeCommand>) {
    ui.horizontal(|ui| {
        let mut on = width.is_some();
        let toggle = ui.checkbox(&mut on, "Cuerpo ancho").on_hover_text(
            "Una espalda lisa de la cabeza a la cola, con las patas a los lados. La figura tiene que \
             ser simétrica y tener una punta en cada extremo del tronco. Gasta papel, y la cabeza y la \
             cola salen igual de anchas",
        );
        if toggle.changed() {
            commands.push(TreeCommand::SetBodyWidth(on.then_some(3.0)));
        }
        let Some(mut value) = width else { return };
        let edit = ui.add(
            egui::DragValue::new(&mut value)
                .speed(0.05)
                .range(TreeSketch::BODY_WIDTHS)
                .max_decimals(2),
        );
        if edit.changed() && !toggle.changed() {
            commands.push(TreeCommand::SetBodyWidth(Some(value)));
        }
    });
}

/// Las crestas del hueso que acaba en `child`, si es del tronco de un cuerpo ancho. Las posiciones se
/// enseñan desde el extremo que está más cerca del cuerpo.
fn ridge_rows(
    ui: &mut egui::Ui,
    sketch: &TreeSketch,
    child: usize,
    commands: &mut Vec<TreeCommand>,
) {
    let Some(start) = sketch.parent(child) else { return };
    let on_trunk = [start, child].iter().all(|&i| sketch.on_axis(i));
    if sketch.body_width().is_none() || !on_trunk {
        return;
    }
    let length = (sketch.nodes()[child] - sketch.nodes()[start]).norm();
    let inside = 0.01 * length..=0.99 * length;
    let mut here = 0;
    for (k, r) in sketch.ridges().iter().enumerate() {
        let forward = r.bone == [start, child];
        if !forward && r.bone != [child, start] {
            continue;
        }
        here += 1;
        ui.horizontal(|ui| {
            ui.label("Cresta a");
            let mut at = length * if forward { r.at } else { 1.0 - r.at };
            let mut height = r.height;
            let drag = |v| egui::DragValue::new(v).speed(0.05).max_decimals(2);
            let moved = ui.add(drag(&mut at).range(inside.clone()));
            ui.label("alto");
            let raised = ui.add(drag(&mut height).range(TreeSketch::RIDGE_HEIGHTS));
            if moved.changed() || raised.changed() {
                let r = Ridge { bone: [start, child], at: at / length, height };
                commands.push(TreeCommand::SetRidge(k, Some(r)));
            }
            if icons::button(ui, icons::DELETE, "Quitar la cresta", false).clicked() {
                commands.push(TreeCommand::SetRidge(k, None));
            }
        });
    }
    let room = sketch.ridges().len() < TreeSketch::MAX_RIDGES;
    let add = ui.add_enabled(room, egui::Button::new("Añadir cresta")).on_hover_text(
        "Reserva papel para un pliegue que cruza la espalda, como una fila de escamas. Acorta la espalda \
         el doble de su alto; los lados no se acortan y asoman más",
    );
    let add = add.on_disabled_hover_text(format!("Hasta {} por figura", TreeSketch::MAX_RIDGES));
    if add.clicked() {
        // Cada una en el hueco mayor: en medio, y luego en medio de lo que queda.
        let at = [0.5, 0.25, 0.75, 0.125][here.min(3)];
        let ridge = Ridge { bone: [start, child], at, height: 1.0 };
        commands.push(TreeCommand::SetRidge(sketch.ridges().len(), Some(ridge)));
    }
}

/// Si el árbol está listo, y el paso al patrón.
fn status_section(
    ui: &mut egui::Ui,
    sketch: &TreeSketch,
    state: &mut EditorTreeRes,
    actions: &mut Vec<UiAction>,
) {
    let p = theme::of(ui.ctx());
    let status = sketch.status();
    let (color, text) = match &status {
        SketchStatus::Empty => (ui.visuals().weak_text_color(), "Aún no hay figura.".to_string()),
        SketchStatus::Incomplete { unconnected } => {
            let loose = if *unconnected == 1 { "punto suelto" } else { "puntos sueltos" };
            let text = format!("{unconnected} {loose}: traza una línea que los una al resto.");
            (p.warning, text)
        }
        SketchStatus::Ready { leaves } => {
            let total: f64 = (0..sketch.edges().len()).filter_map(|i| sketch.edge_length(i)).sum();
            (p.ok, format!("{leaves} puntas, longitud total {}", number(total)))
        }
        SketchStatus::Invalid { reason } => (p.error, reason.clone()),
    };
    ui.colored_label(color, text);
    if let Some(error) = &state.last_error {
        ui.colored_label(p.error, error);
    }
    ui.add_space(4.0);
    if state.designing {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Calculando el patrón…");
            if ui.button("Cancelar").clicked() {
                actions.push(UiAction::CancelBuild);
            }
        });
        ui.weak("Con muchas puntas puede tardar unos segundos.");
        return;
    }
    ui.checkbox(&mut state.symmetric_pattern, "Patrón simétrico")
        .on_hover_text("Si la figura es simétrica, el patrón también. Quítalo para buscar otro");
    let generate = icons::primary(ui, icons::GENERATE, "Generar patrón 2D");
    if ui
        .add_enabled(status.is_ready(), generate)
        .on_hover_text("Calcula los pliegues y pasa a la pestaña del patrón (Shift+T)")
        .clicked()
    {
        actions.push(UiAction::DesignFromTree);
    }
    ui.weak("Tu árbol se guarda con el proyecto: puedes volver, cambiarlo y generar otra vez.");
}

/// Un número sin decimales de sobra.
fn number(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    format!("{r}")
}

/// El lienzo: vista, gestos, teclas y dibujo.
fn canvas(
    ui: &mut egui::Ui,
    sketch: &mut TreeSketch,
    state: &mut EditorTreeRes,
    tool: EditorTool,
    writable: bool,
    commands: &mut Vec<TreeCommand>,
) {
    let (rect, response) =
        ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
    let mut camera =
        state.camera.unwrap_or_else(|| TreeCamera::fit_all(sketch, state.picture.as_ref(), rect));
    // Con una ventana modal encima (los ajustes, una alerta) las teclas son suyas: Supr no debe
    // borrar una rama que ni se ve.
    let modal = ui.ctx().memory(|m| m.top_modal_layer()).is_some();
    let free_keys = !ui.ctx().wants_keyboard_input() && !modal;

    // Vista: rueda, pellizco y F.
    if let Some(at) = response.hover_pos().filter(|_| !modal) {
        let factor = ui.input(|i| (i.smooth_scroll_delta.y * 0.004).exp() * i.zoom_delta());
        if factor != 1.0 {
            camera = camera.zoom_at(rect, at, factor);
        }
    }
    if free_keys && ui.input(|i| i.key_pressed(egui::Key::F)) {
        camera = TreeCamera::fit_all(sketch, state.picture.as_ref(), rect);
    }

    let (alt, shift, space) =
        ui.input(|i| (i.modifiers.alt, i.modifiers.shift, i.key_down(egui::Key::Space)));
    let snap = state.snap && !alt;
    let hand = active_tool(tool) == EditorTool::Hand || (space && free_keys);
    let at = response.interact_pointer_pos().or(response.hover_pos());
    let cursor = at.map(|s| camera.to_tree(rect, s));

    // Empezar un arrastre: manda dónde se PULSÓ, no dónde estaba ya el ratón al detectarlo.
    if response.drag_started() {
        let press = ui.input(|i| i.pointer.press_origin()).map(|s| camera.to_tree(rect, s));
        let middle = response.drag_started_by(egui::PointerButton::Middle);
        let primary = response.drag_started_by(egui::PointerButton::Primary);
        let drawing = active_tool(tool) == EditorTool::Draw;
        state.gesture = match press {
            Some(_) if middle || (primary && hand) => Some(Gesture::Pan),
            // Con un arranque ya puesto, arrastrar es llevar esa línea a su final.
            Some(p) if primary && drawing => writable.then(|| Gesture::Line {
                from: state
                    .line_from
                    .take()
                    .unwrap_or_else(|| line_start(sketch, p, camera.zoom, snap)),
            }),
            Some(p) if primary => start_gesture(sketch, state, writable, shift, p, &camera),
            _ => None,
        };
    }
    if response.dragged() {
        match state.gesture.clone() {
            Some(Gesture::Pan) => {
                let d = response.drag_delta() / camera.zoom;
                camera.center += Vector2::new(-f64::from(d.x), f64::from(d.y));
            }
            Some(Gesture::Move { grabbed, start, items }) => {
                if let Some(p) = cursor {
                    drag_nodes(sketch, grabbed, p - start, &items, snap, state.symmetry);
                }
            }
            _ => {}
        }
    }
    if response.drag_stopped() {
        match (state.gesture.take(), cursor) {
            (Some(Gesture::Line { from }), Some(p)) => {
                if let Some(to) = line_end(sketch, from, p, camera.zoom, snap) {
                    draw(sketch, state, from, to);
                }
            }
            (Some(Gesture::Band { start, add }), Some(p)) => {
                select_in_band(sketch, state, start, p, add);
            }
            _ => {}
        }
    }

    // Un arrastre cortado a medias (se cambió de pestaña con el botón pulsado) se olvida.
    if !response.dragged() {
        state.gesture = None;
    }

    // Clics.
    if let Some(p) = cursor {
        let under = hit(sketch, p, camera.zoom);
        let drawing = active_tool(tool) == EditorTool::Draw && writable;
        if response.clicked() && drawing && !hand && !shift {
            click_line(sketch, state, p, under, camera.zoom, snap);
        } else if response.double_clicked() && !hand {
            if let Hit::Node(i) = under {
                state.selected = vec![i];
                commands.push(TreeCommand::SelectBranch);
            }
        } else if response.clicked() && !hand {
            click(sketch, state, shift, under);
        } else if response.secondary_clicked() {
            state.line_from = None;
            select_under(sketch, state, under);
        }
    }
    if writable {
        response.context_menu(|ui| {
            ui.set_min_width(200.0);
            selection_section(ui, sketch, state, commands);
        });
        if free_keys {
            keyboard(ui, state, commands);
        }
    }
    state.camera = Some(camera);

    paint(ui, rect, sketch, state, tool, cursor.filter(|_| response.hovered()), snap && writable);
}

fn start_gesture(
    sketch: &TreeSketch,
    state: &mut EditorTreeRes,
    writable: bool,
    shift: bool,
    p: Point2<f64>,
    camera: &TreeCamera,
) -> Option<Gesture> {
    let under = hit(sketch, p, camera.zoom);
    match under {
        Hit::Nothing => Some(Gesture::Band { start: p, add: shift }),
        _ if !writable => None,
        Hit::Node(i) => {
            if !state.selected.contains(&i) {
                state.selected = vec![i];
            }
            Some(Gesture::Move { grabbed: i, start: p, items: moving(sketch, state, i) })
        }
        // Arrastrar un hueso se lleva la rama que cuelga de él.
        Hit::Bone(k, _) => {
            let i = sketch.bone_child(k)?;
            if !state.selected.contains(&i) {
                state.selected = sketch.branch(i);
            }
            Some(Gesture::Move { grabbed: i, start: p, items: moving(sketch, state, i) })
        }
    }
}

fn select_in_band(
    sketch: &TreeSketch,
    state: &mut EditorTreeRes,
    a: Point2<f64>,
    b: Point2<f64>,
    add: bool,
) {
    let inside = |p: &Point2<f64>| {
        (a.x.min(b.x)..=a.x.max(b.x)).contains(&p.x) && (a.y.min(b.y)..=a.y.max(b.y)).contains(&p.y)
    };
    if !add {
        state.selected.clear();
    }
    for (i, p) in sketch.nodes().iter().enumerate() {
        if inside(p) && !state.selected.contains(&i) {
            state.selected.push(i);
        }
    }
}

/// Elige lo que hay bajo el cursor para el menú contextual, sin perder una selección que ya
/// lo incluye.
fn select_under(sketch: &TreeSketch, state: &mut EditorTreeRes, under: Hit) {
    let picked = match under {
        Hit::Node(i) => Some(i),
        Hit::Bone(k, _) => sketch.bone_child(k),
        Hit::Nothing => None,
    };
    match picked {
        Some(i) if !state.selected.contains(&i) => state.selected = vec![i],
        Some(_) => {}
        None => state.selected.clear(),
    }
}

/// Un clic dibujando: el primero pone el arranque, el segundo termina la línea. La siguiente
/// empieza donde se vuelva a pulsar, no donde acabó esta.
fn click_line(
    sketch: &mut TreeSketch,
    state: &mut EditorTreeRes,
    p: Point2<f64>,
    under: Hit,
    zoom: f32,
    snap: bool,
) {
    state.last_error = None;
    let Some(from) = state.line_from.take() else {
        state.line_from = Some(line_start(sketch, p, zoom, snap));
        // El nodo pulsado queda elegido: su panel, Supr y Ctrl+D siguen a mano.
        state.selected = match under {
            Hit::Node(i) => vec![i],
            _ => Vec::new(),
        };
        return;
    };
    match line_end(sketch, from, p, zoom, snap) {
        Some(to) => draw(sketch, state, from, to),
        // Dos clics en el mismo sitio de un hueso: solo la articulación.
        None => {
            if let Hit::Bone(bone, _) = under {
                let twin = sketch
                    .bone_child(bone)
                    .is_some_and(|i| state.symmetry && sketch.twin(i).is_some_and(|t| t != i));
                let mirrored = sketch.reflected(from);
                state.selected = vec![sketch.node_at(from)];
                if twin {
                    sketch.node_at(mirrored);
                }
            }
        }
    }
}

/// Un clic eligiendo (o con Shift, que suma y resta en cualquier herramienta).
fn click(sketch: &TreeSketch, state: &mut EditorTreeRes, shift: bool, under: Hit) {
    match under {
        Hit::Node(i) if shift => match state.selected.iter().position(|&s| s == i) {
            Some(k) => {
                state.selected.remove(k);
            }
            None => state.selected.push(i),
        },
        Hit::Node(i) => state.selected = vec![i],
        Hit::Bone(..) => select_under(sketch, state, under),
        Hit::Nothing if !shift => state.selected.clear(),
        Hit::Nothing => {}
    }
}

fn keyboard(ui: &egui::Ui, state: &mut EditorTreeRes, commands: &mut Vec<TreeCommand>) {
    use egui::{Event, Key};
    // Según la plataforma, Ctrl+C y Ctrl+V llegan como tecla o como evento de portapapeles.
    let (copy, paste) = ui.input(|i| {
        let seen = |f: fn(&Event) -> bool| i.events.iter().any(f);
        (
            seen(|e| matches!(e, Event::Copy)) || (i.modifiers.command && i.key_pressed(Key::C)),
            seen(|e| matches!(e, Event::Paste(_)))
                || (i.modifiers.command && i.key_pressed(Key::V)),
        )
    });
    if copy {
        commands.push(TreeCommand::Copy);
    }
    if paste {
        commands.push(TreeCommand::Paste);
    }
    ui.input(|i| {
        let ctrl = i.modifiers.command;
        if ctrl && i.key_pressed(Key::D) {
            commands.push(TreeCommand::Duplicate);
        }
        if ctrl && i.key_pressed(Key::A) {
            commands.push(TreeCommand::SelectAll);
        }
        if !ctrl && i.key_pressed(Key::M) {
            let mirror = if i.modifiers.shift { Mirror::UpDown } else { Mirror::LeftRight };
            commands.push(TreeCommand::Mirror(mirror));
        }
        if (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace))
            && !state.selected.is_empty()
        {
            commands.push(TreeCommand::Delete);
        }
        // Escape suelta primero la línea a medias; la selección, a la segunda.
        if i.key_pressed(Key::Escape) && state.line_from.take().is_none() {
            state.selected.clear();
            state.last_error = None;
        }
    });
}

fn paint(
    ui: &egui::Ui,
    rect: egui::Rect,
    sketch: &TreeSketch,
    state: &EditorTreeRes,
    tool: EditorTool,
    cursor: Option<Point2<f64>>,
    snap: bool,
) {
    let painter = ui.painter_at(rect);
    let p = theme::of(ui.ctx());
    let camera = state.camera.unwrap_or_default();
    let at = |p: Point2<f64>| camera.to_screen(rect, p);

    // Cuadrícula de una unidad; de lejos, de cinco: nunca un muro de líneas.
    let step = if camera.zoom >= 16.0 { 1.0 } else { 5.0 };
    let (lo, hi) =
        (camera.to_tree(rect, rect.left_bottom()), camera.to_tree(rect, rect.right_top()));
    let stroke = egui::Stroke::new(1.0_f32, p.canvas_grid());
    for k in (lo.x / step).ceil() as i64..=(hi.x / step).floor() as i64 {
        painter.vline(at(Point2::new(k as f64 * step, 0.0)).x, rect.y_range(), stroke);
    }
    for k in (lo.y / step).ceil() as i64..=(hi.y / step).floor() as i64 {
        painter.hline(rect.x_range(), at(Point2::new(0.0, k as f64 * step)).y, stroke);
    }
    if state.symmetry {
        let x = at(Point2::new(sketch.axis_x(), 0.0)).x;
        painter.extend(egui::Shape::dashed_line(
            &[egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            egui::Stroke::new(1.5_f32, p.axis),
            8.0,
            6.0,
        ));
    }

    // El cuerpo ancho: una banda a lo largo del tronco, que son los nodos del eje.
    if let Some(width) = sketch.body_width() {
        let px = (at(Point2::new(width, 0.0)).x - at(Point2::origin()).x).abs();
        for e in sketch.edges().iter().filter(|e| [e.a, e.b].iter().all(|&i| sketch.on_axis(i))) {
            let ends = [e.a, e.b].map(|i| at(sketch.nodes()[i]));
            painter.line_segment(ends, egui::Stroke::new(px, p.bone.gamma_multiply(0.25)));
        }
    }

    if let Some(picture) = state.picture.as_ref().filter(|p| p.visible) {
        picture.paint(&painter, picture.corners().map(at));
        // Un borde del color del lienzo: el hueso se distingue sobre cualquier foto.
        paint_bones(&painter, sketch, rect, camera, 8.0, p.canvas);
    }
    paint_bones(&painter, sketch, rect, camera, 4.0, p.bone);
    // Las crestas cruzan la banda de lado a lado; sin cuerpo ancho no se pliegan y se ven apagadas.
    for r in sketch.ridges() {
        let bone = r.bone.map(|i| at(sketch.nodes()[i]));
        let across = (bone[1] - bone[0]).normalized().rot90();
        let unit = (at(Point2::new(1.0, 0.0)).x - at(Point2::origin()).x).abs();
        let half = (sketch.body_width().unwrap_or(1.0) as f32 * unit / 2.0).max(9.0);
        let c = at(sketch.ridge_point(r));
        let color = if sketch.body_width().is_some() { p.axis } else { p.axis.gamma_multiply(0.4) };
        painter.line_segment(
            [c - half * across, c + half * across],
            egui::Stroke::new(3.0_f32, color),
        );
    }
    for (k, e) in sketch.edges().iter().enumerate() {
        if sketch.bone_child(k).is_some_and(|i| state.selected.contains(&i)) {
            let ends = [e.a, e.b].map(|i| at(sketch.nodes()[i]));
            painter.line_segment(ends, egui::Stroke::new(5.0_f32, p.text));
        }
    }
    // Lo que aún no está unido al cuerpo se ve de un vistazo.
    let joined = sketch.joined_to_body();
    for (i, node) in sketch.nodes().iter().enumerate() {
        let c = at(*node);
        let radius = if i == BODY { 10.0 } else { 7.0 };
        painter.circle_filled(c, radius, node_color(sketch, i, &p));
        if i == BODY {
            painter.circle_filled(c, 4.0, p.canvas);
        }
        if !joined[i] {
            painter.circle_stroke(c, radius + 2.0, egui::Stroke::new(1.5_f32, p.warning));
        }
        if state.selected.contains(&i) {
            painter.circle_stroke(c, radius + 4.0, egui::Stroke::new(2.0_f32, p.text));
        }
    }
    if state.show_lengths {
        for (k, e) in sketch.edges().iter().enumerate() {
            let middle = nalgebra::center(&sketch.nodes()[e.a], &sketch.nodes()[e.b]);
            if let Some(l) = sketch.edge_length(k) {
                tag(&painter, at(middle), &number(l), &p);
            }
        }
    }

    // Vista previa: la línea que saldría y su longitud, antes de soltar.
    let from = match &state.gesture {
        Some(Gesture::Line { from }) => Some(*from),
        None => state.line_from,
        _ => None,
    };
    let axis = if sketch.is_empty() { from.map_or(0.0, |f| f.x) } else { sketch.axis_x() };
    let mirrored = |q: Point2<f64>| Point2::new(2.0 * axis - q.x, q.y);
    if let Some(from) = from {
        painter.circle_filled(at(from), 6.0, p.accent);
        if let Some(to) = cursor.and_then(|q| line_end(sketch, from, q, camera.zoom, snap)) {
            if state.symmetry {
                ghost(&painter, at(mirrored(from)), at(mirrored(to)), p.text_weak);
            }
            ghost(&painter, at(from), at(to), p.preview(p.bone));
            let above = at(to) + egui::vec2(0.0, -20.0);
            tag(&painter, above, &number((to - from).norm()), &p);
        }
    } else if let Some(q) = cursor {
        // Dónde empezaría la línea si se pulsara ahora.
        if active_tool(tool) == EditorTool::Draw && state.gesture.is_none() {
            let start = at(line_start(sketch, q, camera.zoom, snap));
            painter.circle_stroke(start, 6.0, egui::Stroke::new(1.5_f32, p.text));
        }
    }
    if let (Some(Gesture::Band { start, .. }), Some(q)) = (&state.gesture, cursor) {
        painter.rect(
            egui::Rect::from_two_pos(at(*start), at(q)),
            0.0,
            p.text.gamma_multiply(0.08),
            egui::Stroke::new(1.0_f32, p.text),
            egui::StrokeKind::Inside,
        );
    }
    tag_at(
        &painter,
        rect.left_bottom() + egui::vec2(12.0, -12.0),
        egui::Align2::LEFT_BOTTOM,
        hint(tool, state),
        p.text_weak,
        p.canvas,
    );
}

fn ghost(painter: &egui::Painter, a: egui::Pos2, b: egui::Pos2, color: egui::Color32) {
    painter.line_segment([a, b], egui::Stroke::new(3.0_f32, color));
    painter.circle_filled(b, 6.0, color);
}

fn tag(painter: &egui::Painter, at: egui::Pos2, text: &str, p: &Palette) {
    tag_at(painter, at, egui::Align2::CENTER_CENTER, text, p.text, p.canvas);
}

fn tag_at(
    painter: &egui::Painter,
    at: egui::Pos2,
    align: egui::Align2,
    text: &str,
    color: egui::Color32,
    back: egui::Color32,
) {
    let galley = painter.layout_no_wrap(text.to_string(), egui::FontId::proportional(13.0), color);
    let rect = align.anchor_size(at, galley.size());
    painter.rect_filled(rect.expand(3.0), 3.0, back.gamma_multiply(0.85));
    painter.galley(rect.min, galley, color);
}

/// Qué hacer ahora, según la herramienta y lo elegido.
fn hint(tool: EditorTool, state: &EditorTreeRes) -> &'static str {
    match active_tool(tool) {
        EditorTool::Hand => "Arrastra para mover la vista. Rueda: zoom. F: ver toda la figura.",
        EditorTool::Draw if state.line_from.is_some() => "Clic donde quieras que termine. Esc: cancelar.",
        EditorTool::Draw => {
            "Arrastra o haz dos clics: la línea empieza donde pulses. Dos clics en un hueso: articulación."
        }
        _ => "Arrastra para mover. Doble clic: rama entera. Shift: varios. Botón derecho: opciones.",
    }
}

#[cfg(test)]
#[path = "tree_view/tests.rs"]
mod tests;
