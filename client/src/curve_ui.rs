//! Herramienta CURVA: dibujar pliegues y bordes curvos por puntos y retocarlos después.
//!
//! La geometría es de `editor_core::curve`. Aquí está el gesto: [`CurveToolRes`] sabe qué curva se
//! retoca y qué punto se arrastra, sin nada de Bevy; los sistemas de abajo solo le pasan el ratón
//! y las teclas. Mientras se arrastra, el documento no cambia: se dibuja la curva como quedaría y
//! se guarda al soltar, de una vez, para que Ctrl+Z la devuelva entera.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::egui;
use editor_core::curve::{Curve, CurveId, CurveShape, Handle, MAX_COPIES, MAX_INNER};
use editor_core::document::{EditorDocument, ElementId};
use editor_core::snapping::{snap_point, SnapConfig};
use engine::planar::SegmentAssignment;

use crate::editor;
use crate::editor_ui::{self, EditorTool};
use crate::editor_view::EditorView;
use crate::round_ui::{number_with_presets, RoundToolsRes};
use crate::{icons, input_map, theme};

type Point2 = (f64, f64);

/// Alcance del ratón, relativo a la mitad de lo que se ve: agarra igual a cualquier zoom.
const REACH: f64 = 0.03;
/// Dos clics más juntos que esto, en segundos, son un doble clic.
const DOUBLE_CLICK: f64 = 0.35;
/// Lo que mueve un punto cada flecha, relativo a la mitad de lo que se ve.
const NUDGE: f64 = 0.005;

pub(crate) fn dist(a: Point2, b: Point2) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Un punto agarrado.
#[derive(Debug, Clone)]
struct Drag {
    handle: Handle,
    /// La curva como quedaría al soltar.
    curve: Curve,
    /// El dibujo sin la curva: el imán no puede llevar un punto a la línea que él mismo mueve.
    rest: EditorDocument,
    from: Point2,
    changed: bool,
    /// El punto es nuevo: si no se puede poner, no queda ninguno elegido.
    added: bool,
}

#[derive(Resource, Debug, Clone, Default)]
pub struct CurveToolRes {
    /// La curva que se retoca. Tras deshacer puede que ya no exista.
    pub curve: Option<CurveId>,
    /// El punto elegido de esa curva.
    point: Option<usize>,
    /// Los puntos de la que se está dibujando.
    draft: Vec<Point2>,
    drag: Option<Drag>,
    last_click: Option<(f64, Point2)>,
    /// Por qué no se hizo lo último que se pidió.
    note: Option<String>,
}

/// Lo que se dibuja encima del papel.
struct Scene {
    curve: Curve,
    /// Se está dibujando o moviendo: sus tramos aún no son del documento.
    floating: bool,
    point: Option<usize>,
}

impl CurveToolRes {
    /// La curva que se está retocando.
    fn selected<'a>(&self, document: &'a EditorDocument) -> Option<&'a Curve> {
        document.curve(self.curve?).filter(|c| !c.is_shape())
    }

    /// Elegir una curva para retocarla.
    pub fn select(&mut self, curve: Option<CurveId>) {
        *self = CurveToolRes { curve, last_click: self.last_click, ..Default::default() };
    }

    /// ¿Hay algo a medias que Ctrl+Z tenga que deshacer antes que el dibujo?
    fn busy(&self) -> bool {
        self.drag.is_some() || !self.draft.is_empty()
    }

    /// Los tramos que no hay que pintar: los de la curva que se está moviendo.
    pub fn hidden(&self) -> &[ElementId] {
        self.drag.as_ref().map_or(&[], |d| if d.changed { d.curve.pieces() } else { &[] })
    }

    /// ¿Se está moviendo el borde del papel?
    pub fn moves_edge(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.changed && d.curve.edge)
    }

    /// Guarda una curva. `true` si el documento cambió.
    fn put(
        &mut self,
        document: &mut EditorDocument,
        view: &mut Option<EditorView>,
        curve: Curve,
    ) -> bool {
        match put_following(document, view, curve) {
            Ok(id) => {
                self.curve = Some(id);
                self.note = None;
                true
            }
            Err(why) => {
                self.note = Some(why);
                false
            }
        }
    }

    /// La que se está dibujando, con la simetría de la barra si está puesta.
    fn drafted(
        &self,
        document: &EditorDocument,
        shape: CurveShape,
        pen: SegmentAssignment,
        round: &RoundToolsRes,
    ) -> Curve {
        let mut c = Curve::new(self.draft.clone(), shape, fold_pen(pen));
        c.center = document.paper_center();
        if round.repeat {
            (c.copies, c.mirror) = (round.copies, round.mirror);
        }
        c
    }

    /// Termina la curva que se está dibujando.
    fn finish(
        &mut self,
        document: &mut EditorDocument,
        view: &mut Option<EditorView>,
        shape: CurveShape,
        pen: SegmentAssignment,
        round: &RoundToolsRes,
    ) -> bool {
        let curve = self.drafted(document, shape, pen, round);
        let done = self.put(document, view, curve);
        if done {
            self.draft.clear();
        }
        done
    }

    /// Lo que ha hecho el botón izquierdo en este fotograma: si se ha pulsado sobre el papel y si
    /// se ha soltado. `true` si el documento cambió.
    #[allow(clippy::too_many_arguments)]
    fn left_button(
        &mut self,
        document: &mut EditorDocument,
        view: &mut Option<EditorView>,
        (pressed, released): (Option<Point2>, bool),
        click: (f64, f64, bool),
        pen: SegmentAssignment,
        round: &RoundToolsRes,
    ) -> bool {
        let mut changed = false;
        if let Some(at) = pressed {
            changed |= self.press(document, view, at, click, pen, round);
        }
        // Un toque rápido pulsa y suelta en el mismo fotograma.
        if released {
            changed |= self.release(document, view);
        }
        changed
    }

    /// Botón izquierdo pulsado en `at`. `true` si el documento cambió.
    #[allow(clippy::too_many_arguments)]
    fn press(
        &mut self,
        document: &mut EditorDocument,
        view: &mut Option<EditorView>,
        at: Point2,
        (time, reach, ctrl): (f64, f64, bool),
        pen: SegmentAssignment,
        round: &RoundToolsRes,
    ) -> bool {
        let near = |p: Point2| dist(p, at) <= reach;
        let double = self.last_click.is_some_and(|(t, p)| time - t <= DOUBLE_CLICK && near(p));
        self.last_click = (!double).then_some((time, at));
        self.note = None;
        if !self.draft.is_empty() {
            if double && self.draft.len() >= 2 {
                return self.finish(document, view, CurveShape::Open, pen, round);
            }
            if self.draft.len() >= 3 && near(self.draft[0]) {
                return self.finish(document, view, CurveShape::Closed, pen, round);
            }
            self.start_point(document, at, (reach, ctrl), pen, round);
            return false;
        }
        if let Some(curve) = self.selected(document).cloned() {
            let handle = curve
                .handles()
                .into_iter()
                .filter(|h| near(h.at))
                .min_by(|a, b| dist(a.at, at).total_cmp(&dist(b.at, at)));
            if let Some(handle) = handle {
                if double {
                    self.point = Some(handle.point);
                    return self.remove_point(document, view);
                }
                self.grab(document, curve, handle, at, false);
                return false;
            }
            if curve.distance(at) <= reach {
                let mut curve = curve;
                if let Some(handle) = curve.insert_point(at, magnet(reach)) {
                    self.grab(document, curve, handle, at, true);
                } else {
                    self.note = Some("la curva ya no admite más puntos".to_string());
                }
                return false;
            }
        }
        if let Some(id) = curve_at(document, at, reach) {
            self.select(Some(id));
        } else if self.curve.is_some() && self.selected(document).is_some() {
            self.select(None);
        } else {
            self.start_point(document, at, (reach, ctrl), pen, round);
        }
        false
    }

    /// Otro punto de la curva que se está dibujando.
    fn start_point(
        &mut self,
        document: &EditorDocument,
        at: Point2,
        (reach, ctrl): (f64, bool),
        pen: SegmentAssignment,
        round: &RoundToolsRes,
    ) {
        self.curve = None;
        let at = snapped(document, at, reach, ctrl);
        let at = self.drafted(document, CurveShape::Open, pen, round).on_axis(at, magnet(reach));
        if self.draft.last() != Some(&at) {
            self.draft.push(at);
        }
    }

    fn grab(
        &mut self,
        document: &EditorDocument,
        curve: Curve,
        handle: Handle,
        from: Point2,
        added: bool,
    ) {
        self.point = Some(handle.point);
        let mut rest = document.clone();
        rest.remove_curve(curve.id);
        self.drag = Some(Drag { handle, curve, rest, from, changed: added, added });
    }

    /// El ratón se mueve con el botón pulsado.
    fn drag_to(&mut self, at: Point2, reach: f64, ctrl: bool) {
        let Some(drag) = self.drag.as_mut() else { return };
        // Un clic con el pulso flojo no es un arrastre.
        if !drag.changed && dist(at, drag.from) < reach * 0.3 {
            return;
        }
        drag.changed = true;
        // El borde de la hoja se mueve con la curva: no hay a qué pegarla.
        let at = if drag.curve.edge { at } else { snapped(&drag.rest, at, reach, ctrl) };
        drag.curve.move_handle(&drag.handle, at, magnet(reach));
    }

    /// Botón soltado. `true` si el documento cambió.
    fn release(&mut self, document: &mut EditorDocument, view: &mut Option<EditorView>) -> bool {
        match self.drag.take() {
            Some(drag) if drag.changed => {
                let done = self.put(document, view, drag.curve);
                if drag.added && !done {
                    self.point = None;
                }
                done
            }
            _ => false,
        }
    }

    /// Quita el punto elegido.
    fn remove_point(
        &mut self,
        document: &mut EditorDocument,
        view: &mut Option<EditorView>,
    ) -> bool {
        let (Some(curve), Some(point)) = (self.selected(document), self.point.take()) else {
            return false;
        };
        let mut curve = curve.clone();
        if !curve.remove_point(point) {
            self.note = Some("con un punto menos no quedaría curva".to_string());
            return false;
        }
        self.put(document, view, curve)
    }

    fn remove_curve(&mut self, document: &mut EditorDocument, id: CurveId) -> bool {
        let done = document.remove_curve(id);
        if done && self.curve == Some(id) {
            self.select(None);
        }
        done
    }

    /// Mueve el punto elegido.
    fn nudge(
        &mut self,
        document: &mut EditorDocument,
        view: &mut Option<EditorView>,
        by: Point2,
    ) -> bool {
        let (Some(curve), Some(point)) = (self.selected(document), self.point) else {
            return false;
        };
        let mut curve = curve.clone();
        let Some(p) = curve.points.get_mut(point) else { return false };
        *p = (p.0 + by.0, p.1 + by.1);
        self.put(document, view, curve)
    }

    /// Cambia el monte o valle de la curva elegida.
    pub fn set_pen(&mut self, document: &mut EditorDocument, pen: SegmentAssignment) -> bool {
        match self.selected(document) {
            Some(c) if c.pen != fold_pen(pen) => {
                let mut curve = c.clone();
                curve.pen = fold_pen(pen);
                self.put(document, &mut None, curve)
            }
            _ => false,
        }
    }

    /// Pone en el papel una curva cerrada que se repite, lista para darle forma. En una hoja en
    /// blanco es además su borde.
    fn add_rosette(
        &mut self,
        document: &mut EditorDocument,
        view: &mut Option<EditorView>,
        pen: SegmentAssignment,
        round: &RoundToolsRes,
    ) -> bool {
        let edge = document.is_empty() && document.curves().is_empty();
        let (w, h) = document.paper_extent();
        let radius = w.min(h) * if edge { 0.5 } else { 0.4 };
        let copies = if round.repeat { round.copies } else { 3 };
        let mut curve = Curve::rosette(document.paper_center(), radius, copies, fold_pen(pen));
        curve.edge = edge;
        self.select(None);
        self.put(document, view, curve)
    }

    /// Lo que hay que pintar ahora mismo. `cursor` es el último punto de la que se dibuja.
    fn scene(
        &self,
        document: &EditorDocument,
        cursor: Option<Point2>,
        reach: f64,
        pen: SegmentAssignment,
        round: &RoundToolsRes,
    ) -> Option<Scene> {
        if !self.draft.is_empty() {
            let closes =
                self.draft.len() >= 3 && cursor.is_some_and(|p| dist(p, self.draft[0]) <= reach);
            let shape = if closes { CurveShape::Closed } else { CurveShape::Open };
            let mut curve = self.drafted(document, shape, pen, round);
            curve.points.extend(cursor.filter(|_| !closes));
            return Some(Scene { curve, floating: true, point: None });
        }
        if let Some(drag) = &self.drag {
            return Some(Scene {
                curve: drag.curve.clone(),
                floating: drag.changed,
                point: self.point,
            });
        }
        let curve = self.selected(document)?.clone();
        Some(Scene { curve, floating: false, point: self.point })
    }
}

/// Guarda una curva o una forma. Si es el borde, la hoja se ajusta a ella y con la hoja el origen:
/// la vista lo sigue para que no se mueva en pantalla.
pub(crate) fn put_following(
    document: &mut EditorDocument,
    view: &mut Option<EditorView>,
    curve: Curve,
) -> Result<CurveId, String> {
    let center = curve.center;
    let id = document.put_curve(curve)?;
    if let (Some(view), Some(now)) = (view.as_mut(), document.curve(id)) {
        view.center.0 += now.center.0 - center.0;
        view.center.1 += now.center.1 - center.1;
    }
    Ok(id)
}

/// La curva por puntos que hay junto a `at`. Las formas son de su herramienta.
fn curve_at(document: &EditorDocument, at: Point2, reach: f64) -> Option<CurveId> {
    let near = document.curve_near(at, reach)?;
    document.curve(near).filter(|c| !c.is_shape()).map(|c| c.id)
}

/// Las curvas son montes o valles: con las tijeras puestas, montes.
pub(crate) fn fold_pen(pen: SegmentAssignment) -> SegmentAssignment {
    match pen {
        SegmentAssignment::Valley => pen,
        _ => SegmentAssignment::Mountain,
    }
}

/// A qué distancia tira el eje del espejo de un punto.
fn magnet(reach: f64) -> f64 {
    reach * 0.6
}

/// Una curva se dibuja a pulso: el imán solo tira de lo que hay al lado. Con Ctrl, también la
/// rejilla.
fn snapped(document: &EditorDocument, at: Point2, reach: f64, ctrl: bool) -> Point2 {
    let config =
        SnapConfig { grid: ctrl, midpoints: false, angles: false, ..SnapConfig::all(reach * 0.6) };
    snap_point(document, at, &config).point
}

/// El apartado «Curva» del panel, con la herramienta puesta. `true` si el documento cambió.
pub fn panel(
    ui: &mut egui::Ui,
    tool: &mut CurveToolRes,
    document: &mut EditorDocument,
    view: &mut Option<EditorView>,
    pen: &mut SegmentAssignment,
    round: &RoundToolsRes,
) -> bool {
    let mut changed = false;
    if !tool.draft.is_empty() {
        ui.label(format!("Dibujando: {} puntos", tool.draft.len()));
        ui.weak(
            "Doble clic o Intro la termina. Un clic en el primer punto la cierra. Con Ctrl, los \
             puntos se pegan a la rejilla.",
        );
        ui.horizontal(|ui| {
            let n = tool.draft.len();
            if ui.add_enabled(n >= 2, egui::Button::new("Terminar")).clicked() {
                changed |= tool.finish(document, view, CurveShape::Open, *pen, round);
            }
            if ui.add_enabled(n >= 3, egui::Button::new("Cerrar")).clicked() {
                changed |= tool.finish(document, view, CurveShape::Closed, *pen, round);
            }
            if ui.button("Cancelar").clicked() {
                tool.draft.clear();
            }
        });
    } else if let Some(curve) = tool.selected(document).cloned() {
        changed |= edit_panel(ui, tool, document, view, pen, curve);
    } else {
        let big = egui::vec2(ui.available_width(), 28.0);
        let button = egui::Button::new(icons::with_text(icons::RADIAL, "Curva que se repite"));
        if ui
            .add(button.min_size(big))
            .on_hover_text(
                "Una curva cerrada alrededor del centro, con curvas dentro y radios, para darle \
                 forma arrastrando sus puntos. En una hoja en blanco es también su borde",
            )
            .clicked()
        {
            changed |= tool.add_rosette(document, view, *pen, round);
        }
        ui.weak(
            "O dibuja la tuya: un clic por cada punto en el papel. Un clic en una curva ya hecha \
             la retoca.",
        );
    }
    if let Some(why) = &tool.note {
        ui.colored_label(theme::of(ui.ctx()).warning, format!("No se puede: {why}"));
    }
    changed
}

fn edit_panel(
    ui: &mut egui::Ui,
    tool: &mut CurveToolRes,
    document: &mut EditorDocument,
    view: &mut Option<EditorView>,
    pen: &mut SegmentAssignment,
    curve: Curve,
) -> bool {
    let mut c = curve.clone();
    let around = c.shape == CurveShape::Around;
    ui.horizontal(|ui| {
        ui.label(if c.inner > 0 || c.spokes { "Empieza por" } else { "Pliegue" });
        ui.selectable_value(&mut c.pen, SegmentAssignment::Mountain, "Monte");
        ui.selectable_value(&mut c.pen, SegmentAssignment::Valley, "Valle");
    });
    if !around {
        let mut closed = c.is_closed();
        let enough = closed || c.points.len() >= 3;
        if ui.add_enabled(enough, egui::Checkbox::new(&mut closed, "Cerrada")).changed() {
            c.shape = if closed { CurveShape::Closed } else { CurveShape::Open };
        }
    }
    let least = if around { 2 } else { 1 };
    // Los justos para que quepan en el ancho del panel.
    let presets: &[u32] = if around { &[3, 4, 5, 6] } else { &[1, 3, 4, 6] };
    let mut copies = c.copies;
    number_with_presets(ui, "Se repite", &mut copies, least..=MAX_COPIES, presets);
    if copies != c.copies {
        c.repeat(copies);
    }
    ui.checkbox(&mut c.mirror, "En espejo")
        .on_hover_text("Cada copia, además, reflejada: al mover un punto se mueve su gemelo");
    // Una curva suelta empieza a repetirse alrededor del centro del papel, no de donde la llevaron.
    if curve.copies == 1 && !curve.mirror && (c.copies > 1 || c.mirror) {
        c.center = document.paper_center();
    }
    if c.is_closed() {
        ui.add_space(4.0);
        number_with_presets(ui, "Hacia dentro", &mut c.inner, 0..=MAX_INNER, &[0, 1, 2, 3]);
        if around {
            ui.checkbox(&mut c.spokes, "Radios que cambian en cada cruce")
                .on_hover_text("Un radio entre cada dos copias, de monte a valle en cada curva");
        }
        ui.checkbox(&mut c.edge, "Es el borde del papel")
            .on_hover_text("La hoja toma la forma de la curva y lo de fuera se recorta");
    }
    let mut changed = false;
    if c != curve {
        *pen = c.pen;
        changed |= tool.put(document, view, c);
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let point = ui.add_enabled(tool.point.is_some(), egui::Button::new("Quitar el punto"));
        if point.on_hover_text("O doble clic en él").clicked() {
            changed |= tool.remove_point(document, view);
        }
        if ui.button(icons::with_text(icons::DELETE, "Borrar la curva")).clicked() {
            changed |= tool.remove_curve(document, curve.id);
        }
    });
    ui.weak(
        "Arrastra un punto para darle forma; un clic sobre la curva añade otro. Las flechas mueven \
         el elegido.",
    );
    changed
}

/// Alcance del ratón en unidades de papel.
pub(crate) fn reach_of(view: Option<EditorView>, document: &EditorDocument) -> f64 {
    REACH * view.unwrap_or_else(|| EditorView::reset(document.paper_extent())).half_extent
}

/// Lo que comparten los sistemas de esta herramienta y los de Formas (`shape_ui`).
#[derive(bevy::ecs::system::SystemParam)]
pub struct CurveInput<'w> {
    mode: Res<'w, crate::editor_ui::EditorModeRes>,
    tool: Res<'w, editor_ui::EditorToolRes>,
    transition: Res<'w, crate::app::ViewTransitionRes>,
    stage: Res<'w, editor_ui::EditorStageRes>,
    pub(crate) round: Res<'w, RoundToolsRes>,
    pub(crate) pen: Res<'w, editor_ui::EditorPenRes>,
    curves: ResMut<'w, CurveToolRes>,
    pub(crate) shapes: ResMut<'w, crate::shape_ui::ShapeToolRes>,
    pub(crate) document: ResMut<'w, editor_ui::EditorDocumentRes>,
    pub(crate) view: ResMut<'w, editor_ui::EditorViewRes>,
    history: ResMut<'w, editor_ui::EditorHistoryRes>,
    feedback: ResMut<'w, editor_ui::EditorFeedbackRes>,
}

impl CurveInput<'_> {
    pub(crate) fn is_active(&self, tool: EditorTool) -> bool {
        self.mode.0
            && self.tool.0 == tool
            && self.transition.0.is_settled_2d()
            && self.stage.0.current().pattern_is_interactive()
    }

    pub(crate) fn remember(&mut self) {
        self.document.set_changed();
        self.view.set_changed();
        self.history.0.push_if_changed(self.document.0.clone());
        self.feedback.0 = editor::BuildFeedback::Idle;
    }
}

/// Las teclas de la herramienta. Va antes de deshacer y de «Simular en 3D»: con una curva a medias,
/// Ctrl+Z quita su último punto e Intro la termina.
pub fn curve_keys(mut input: CurveInput, mut keys: ResMut<ButtonInput<KeyCode>>) {
    if !input.is_active(EditorTool::Curve) {
        // Nada a medias sobrevive a un cambio de herramienta o de vista.
        if input.curves.busy() {
            let curve = input.curves.curve;
            input.curves.select(curve);
        }
        return;
    }
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let reach = reach_of(input.view.0, &input.document.0);
    let CurveInput { curves, document, view, pen, round, .. } = &mut input;
    // Mirar no es cambiar: lo que cambie lo anota `remember`.
    let document = &mut document.bypass_change_detection().0;
    let view = &mut view.bypass_change_detection().0;
    let curves = &mut **curves;
    let mut changed = false;
    if curves.busy() {
        if keys.clear_just_pressed(KeyCode::Escape) {
            let curve = curves.curve;
            curves.select(curve);
            return;
        }
        let undo = ctrl && keys.just_pressed(KeyCode::KeyZ);
        let back = [KeyCode::Backspace, KeyCode::Delete].iter().any(|&k| keys.just_pressed(k));
        if undo || back {
            keys.clear_just_pressed(KeyCode::KeyZ);
            curves.drag = None;
            curves.draft.pop();
            return;
        }
        // Rehacer cambiaría el dibujo por debajo de la curva a medias.
        if ctrl {
            keys.clear_just_pressed(KeyCode::KeyY);
        }
        if curves.draft.len() >= 2 && keys.clear_just_pressed(KeyCode::Enter) {
            changed |= curves.finish(document, view, CurveShape::Open, pen.0, round);
        }
    } else if curves.selected(document).is_some() && !ctrl {
        if keys.just_pressed(KeyCode::Escape) {
            let curve = curves.curve.filter(|_| curves.point.is_some());
            curves.select(curve);
        }
        for (key, pen) in [
            (KeyCode::KeyM, SegmentAssignment::Mountain),
            (KeyCode::KeyV, SegmentAssignment::Valley),
        ] {
            if keys.just_pressed(key) {
                changed |= curves.set_pen(document, pen);
            }
        }
        if [KeyCode::Backspace, KeyCode::Delete].iter().any(|&k| keys.just_pressed(k)) {
            changed |= match (curves.point, curves.curve) {
                (Some(_), _) => curves.remove_point(document, view),
                (None, Some(id)) => curves.remove_curve(document, id),
                _ => false,
            };
        }
        let step = reach * NUDGE / REACH;
        for (key, by) in [
            (KeyCode::ArrowLeft, (-step, 0.0)),
            (KeyCode::ArrowRight, (step, 0.0)),
            (KeyCode::ArrowDown, (0.0, -step)),
            (KeyCode::ArrowUp, (0.0, step)),
        ] {
            if keys.just_pressed(key) {
                changed |= curves.nudge(document, view, by);
            }
        }
    }
    if changed {
        input.remember();
    }
}

/// El ratón de la herramienta.
#[allow(clippy::too_many_arguments)]
pub fn curve_pointer(
    mut input: CurveInput,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    ui_hover: Res<crate::ui::UiHoverRes>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    guide: Res<editor_ui::EditorGuideGestureRes>,
    time: Res<Time>,
) {
    // Las guías y el paneo con Espacio reclaman el ratón, como en las demás herramientas.
    let taken = guide.0.is_some() || input_map::editor_pan_modifier(keys.pressed(KeyCode::Space));
    if !input.is_active(EditorTool::Curve) || taken {
        return;
    }
    let (camera, transform) = *camera;
    let cursor = editor_ui::cursor_paper_point(&window, camera, transform);
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let reach = reach_of(input.view.0, &input.document.0);
    let CurveInput { curves, document, view, pen, round, .. } = &mut input;
    // Mirar no es cambiar: lo que cambie lo anota `remember`.
    let document = &mut document.bypass_change_detection().0;
    let view = &mut view.bypass_change_detection().0;
    let curves = &mut **curves;
    let mut changed = false;
    // Lejos del papel el arrastre es de la cámara.
    let band = document.paper_size() * editor_ui::RULER_BAND_RATIO;
    let pressed = cursor.filter(|&at| {
        buttons.just_pressed(MouseButton::Left)
            && !ui_hover.0
            && !editor::pointer_beyond_paper(at, document.paper_extent(), band)
    });
    let released = buttons.just_released(MouseButton::Left);
    if pressed.is_some() || released {
        let click = (time.elapsed_secs_f64(), reach, ctrl);
        changed |= curves.left_button(document, view, (pressed, released), click, pen.0, round);
    } else if buttons.pressed(MouseButton::Left) {
        if let Some(at) = cursor {
            // Sin tocar el recurso si no hay nada agarrado.
            if curves.drag.is_some() {
                curves.drag_to(at, reach, ctrl);
            }
        }
    } else if buttons.just_pressed(MouseButton::Right) && !ui_hover.0 {
        // Como en Dibujar, el botón derecho borra lo que tiene debajo.
        if curves.draft.pop().is_none() {
            if let Some(id) = cursor.and_then(|at| curve_at(document, at, reach)) {
                changed |= curves.remove_curve(document, id);
            }
        }
    }
    if changed {
        input.remember();
    }
}

/// Pinta una curva o una forma que aún no es del documento.
pub(crate) fn paint_floating(
    gizmos: &mut Gizmos,
    curve: &Curve,
    outline: &[Point2],
    up: Vec3,
    p: &theme::Palette,
) {
    let at = |q: Point2| editor::paper_point_to_render(q) + up;
    let drawn = curve.drawn(outline);
    for ((a, b), pen) in drawn.strokes {
        let color = if pen == SegmentAssignment::Valley { p.valley } else { p.mountain };
        gizmos.line(at(a), at(b), theme::scene(color));
    }
    if let Some(edge) = drawn.edge {
        for i in 0..edge.len() {
            gizmos.line(at(edge[i]), at(edge[(i + 1) % edge.len()]), theme::scene(p.accent));
        }
    }
}

/// Pinta la curva que se retoca: sus puntos, las copias, los ejes y, si se está moviendo, cómo
/// quedaría.
#[allow(clippy::too_many_arguments)]
pub fn draw_curve_tool(
    mode: Res<editor_ui::EditorModeRes>,
    tool: Res<editor_ui::EditorToolRes>,
    curves: Res<CurveToolRes>,
    document: Res<editor_ui::EditorDocumentRes>,
    view: Res<editor_ui::EditorViewRes>,
    round: Res<RoundToolsRes>,
    pen: Res<editor_ui::EditorPenRes>,
    theme: Res<theme::ThemeRes>,
    keys: Res<ButtonInput<KeyCode>>,
    ui_hover: Res<crate::ui::UiHoverRes>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    mut gizmos: Gizmos,
) {
    if !mode.0 || tool.0 != EditorTool::Curve {
        return;
    }
    let document = &document.0;
    let p = theme.palette;
    let ink = theme::scene;
    let reach = reach_of(view.0, document);
    let (camera, transform) = *camera;
    let raw = editor_ui::cursor_paper_point(&window, camera, transform).filter(|_| !ui_hover.0);
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let cursor = raw.map(|at| snapped(document, at, reach, ctrl));
    let Some(scene) = curves.scene(document, cursor, reach, pen.0, &round) else { return };
    let up = Vec3::Y * (reach * 0.1) as f32;
    let at = |q: Point2| editor::paper_point_to_render(q) + up;
    let curve = &scene.curve;
    if curves.drag.is_some() && curve.mirror {
        let far = document.paper_size();
        let sink = Vec3::Y * editor_ui::grid_depth_offset(document);
        for angle in curve.axes() {
            let end = editor_core::round::at_angle(curve.center, far, angle);
            let end = editor_core::round::exit_point(&document.paper_outline(), curve.center, end);
            let end = end.unwrap_or(curve.center);
            // Con la rejilla, debajo de los pliegues: los radios caen justo encima de los ejes.
            let [a, b] = [curve.center, end].map(|q| editor::paper_point_to_render(q) - sink);
            gizmos.line(a, b, ink(p.grid));
        }
    }
    if scene.floating {
        paint_floating(&mut gizmos, curve, &document.paper_outline(), up, &p);
    }
    let size = (reach * 0.4) as f32;
    let handles = curve.handles();
    for h in &handles {
        let (radius, color) = match (scene.point == Some(h.point), h.is_main()) {
            (true, true) => (size * 1.3, p.selected),
            (true, false) => (size, p.selected),
            (false, true) => (size, p.accent),
            (false, false) => (size * 0.7, p.preview(p.accent)),
        };
        gizmos.sphere(at(h.at), radius, ink(color));
    }
    // Un clic aquí añadiría un punto: se enseña dónde.
    if let Some(q) = raw.filter(|_| !curves.busy()) {
        let free = handles.iter().all(|h| dist(h.at, q) > reach);
        if free && curve.distance(q) <= reach {
            gizmos.sphere(at(q), size * 0.8, ink(p.preview(p.selected)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SegmentAssignment::{Mountain, Valley};

    /// La herramienta con un papel delante y un reloj: cada clic está lejos del anterior.
    struct Mesa {
        tool: CurveToolRes,
        doc: EditorDocument,
        view: Option<EditorView>,
        round: RoundToolsRes,
        time: f64,
    }

    impl Mesa {
        fn nueva() -> Mesa {
            Mesa {
                tool: CurveToolRes::default(),
                doc: EditorDocument::default(),
                view: Some(EditorView::reset((2.0, 2.0))),
                round: RoundToolsRes::default(),
                time: 0.0,
            }
        }

        fn alcance(&self) -> f64 {
            reach_of(self.view, &self.doc)
        }

        fn pulsar(&mut self, at: Point2, espera: f64) -> bool {
            self.time += espera;
            let click = (self.time, self.alcance(), false);
            let Mesa { tool, doc, view, round, .. } = self;
            tool.press(doc, view, at, click, Mountain, round)
        }

        fn soltar(&mut self) -> bool {
            self.tool.release(&mut self.doc, &mut self.view)
        }

        fn clic(&mut self, at: Point2) -> bool {
            self.pulsar(at, 1.0) | self.soltar()
        }

        fn doble(&mut self, at: Point2) -> bool {
            self.clic(at) | self.pulsar(at, 0.1) | self.soltar()
        }

        fn arrastrar(&mut self, de: Point2, a: Point2) -> bool {
            let reach = self.alcance();
            self.pulsar(de, 1.0);
            self.tool.drag_to(((de.0 + a.0) / 2.0, (de.1 + a.1) / 2.0), reach, false);
            self.tool.drag_to(a, reach, false);
            self.soltar()
        }

        fn curva(&self) -> &Curve {
            self.tool.selected(&self.doc).expect("una curva elegida")
        }

        fn flor(&mut self) {
            let Mesa { tool, doc, view, round, .. } = self;
            assert!(tool.add_rosette(doc, view, Valley, round));
        }
    }

    #[test]
    fn se_dibuja_punto_a_punto_y_el_doble_clic_la_termina() {
        let mut m = Mesa::nueva();
        assert!(!m.clic((0.3, 0.3)) && !m.clic((1.0, 0.9)));
        assert!(m.doc.is_empty(), "a medias no hay nada en el documento");
        assert!(m.doble((1.6, 0.4)));
        assert_eq!((m.curva().points.len(), m.curva().shape), (3, CurveShape::Open));
        assert!(!m.tool.busy() && m.doc.len() > 4);
    }

    #[test]
    fn un_clic_en_el_primer_punto_la_cierra() {
        let mut m = Mesa::nueva();
        for p in [(0.5, 0.5), (1.5, 0.6), (1.0, 1.4)] {
            m.clic(p);
        }
        assert!(m.clic((0.51, 0.5)));
        assert_eq!((m.curva().shape, m.curva().points.len()), (CurveShape::Closed, 3));
        assert!(m.doc.to_crease_pattern().is_ok());
    }

    /// El extremo va al borde exacto: a ojo se quedaría a un pelo y el pliegue no valdría.
    #[test]
    fn cerca_del_borde_el_punto_se_pega_a_el() {
        let mut m = Mesa::nueva();
        m.clic((0.004, 0.61));
        m.clic((1.0, 1.1));
        m.doble((1.995, 0.63));
        assert_eq!((m.curva().points[0].0, m.curva().points[2].0), (0.0, 2.0));
        assert_eq!(m.doc.to_crease_pattern().unwrap().faces.len(), 2);
    }

    #[test]
    fn la_flor_sale_hecha_y_se_deforma_por_cualquiera_de_sus_copias() {
        let mut m = Mesa::nueva();
        m.flor();
        assert!(m.curva().edge, "en una hoja en blanco es el borde");
        assert_eq!(m.doc.to_crease_pattern().unwrap().faces.len(), 9);
        let copia = *m.curva().handles().iter().find(|h| h.point == 1 && !h.is_main()).unwrap();
        let c = m.curva().center;
        let k = 0.8;
        let dentro = (c.0 + k * (copia.at.0 - c.0), c.1 + k * (copia.at.1 - c.1));
        let antes = m.doc.clone();
        assert!(m.arrastrar(copia.at, dentro));
        assert_ne!(m.doc, antes);
        assert_eq!(m.curva().copies, 3);
        assert_eq!(m.doc.to_crease_pattern().unwrap().faces.len(), 9);
    }

    /// Al cambiar el borde cambia el origen de la hoja: en pantalla no se tiene que notar.
    #[test]
    fn al_mover_el_borde_la_vista_acompana() {
        let mut m = Mesa::nueva();
        m.flor();
        let antes = (m.curva().center, m.view.unwrap().center);
        let punta = m.curva().handles()[0].at;
        m.arrastrar(punta, (punta.0, punta.1 + 0.3));
        let ahora = (m.curva().center, m.view.unwrap().center);
        let movido = |a: Point2, b: Point2| (b.0 - a.0, b.1 - a.1);
        assert!(dist(movido(antes.0, ahora.0), movido(antes.1, ahora.1)) < 1e-9);
        // Con algo ya dibujado, la flor no se lleva por delante la hoja.
        let mut m = Mesa::nueva();
        m.doc.add_crease((0.0, 0.0), (2.0, 2.0), Mountain).unwrap();
        m.flor();
        assert!(!m.curva().edge && m.doc.paper_extent() == (2.0, 2.0));
    }

    #[test]
    fn un_clic_en_la_curva_anade_un_punto_y_el_doble_clic_lo_quita() {
        let mut m = Mesa::nueva();
        for p in [(0.3, 1.0), (1.0, 1.0)] {
            m.clic(p);
        }
        m.doble((1.7, 1.0));
        assert!(m.arrastrar((0.65, 1.0), (0.65, 1.2)));
        assert_eq!(m.curva().points.len(), 4);
        assert!((m.curva().points[1].1 - 1.2).abs() < 1e-9);
        assert!(m.doble((0.65, 1.2)));
        assert_eq!(m.curva().points.len(), 3);
        // Y un clic a secas en un punto solo lo elige.
        let antes = m.doc.clone();
        assert!(!m.clic((1.0, 1.0)));
        assert_eq!((m.tool.point, m.doc), (Some(1), antes));
    }

    /// Un toque tan rápido que pulsa y suelta en el mismo fotograma no deja el punto agarrado.
    #[test]
    fn un_toque_de_un_solo_fotograma_no_deja_nada_agarrado() {
        let mut m = Mesa::nueva();
        m.flor();
        let punta = m.curva().handles()[0].at;
        let click = (m.time + 1.0, m.alcance(), false);
        let Mesa { tool, doc, view, round, .. } = &mut m;
        tool.left_button(doc, view, (Some(punta), true), click, Mountain, round);
        assert_eq!((tool.point, tool.drag.is_some()), (Some(0), false));
    }

    /// Un cambio rechazado no deja elegido un punto que la curva no tiene.
    #[test]
    fn un_punto_rechazado_no_se_queda_elegido() {
        let mut m = Mesa::nueva();
        let cuadro = vec![(0.5, 0.5), (1.5, 0.5), (1.5, 1.5), (0.5, 1.5)];
        let mut borde = Curve::new(cuadro, CurveShape::Closed, Mountain);
        borde.edge = true;
        assert!(m.tool.put(&mut m.doc, &mut m.view, borde));
        let c = m.curva().clone();
        // Un punto nuevo a media altura del lado de abajo, llevado más allá del de arriba.
        let (a, b, alto) = (c.points[0], c.points[1], c.points[2].1);
        let linea = c.drawn(&m.doc.paper_outline()).edge.unwrap();
        let x = (a.0 + b.0) / 2.0;
        let abajo = linea.iter().filter(|p| p.1 < (a.1 + alto) / 2.0);
        let en = *abajo.min_by(|p, q| (p.0 - x).abs().total_cmp(&(q.0 - x).abs())).unwrap();
        let antes = m.doc.clone();
        assert!(!m.arrastrar(en, (x, alto + 1.0)));
        assert!(m.tool.note.is_some() && m.doc == antes);
        assert_eq!(m.tool.point, None);
    }

    /// Mientras se mueve el borde, el de antes no se pinta: serían dos hojas a la vez.
    #[test]
    fn al_mover_el_borde_no_se_pinta_el_de_antes() {
        let mut m = Mesa::nueva();
        m.flor();
        let punta = m.curva().handles()[0].at;
        m.pulsar(punta, 1.0);
        assert!(!m.tool.moves_edge());
        let reach = m.alcance();
        m.tool.drag_to((punta.0, punta.1 + 0.3), reach, false);
        assert!(m.tool.moves_edge());
        m.soltar();
        assert!(!m.tool.moves_edge());
    }

    #[test]
    fn un_clic_fuera_suelta_la_curva_y_otro_en_ella_la_retoma() {
        let mut m = Mesa::nueva();
        m.clic((0.3, 1.0));
        m.doble((1.7, 1.0));
        let id = m.tool.curve;
        m.clic((1.0, 0.3));
        assert!(m.tool.curve.is_none() && !m.tool.busy(), "no empieza otra sin querer");
        m.clic((1.0, 1.01));
        assert_eq!(m.tool.curve, id);
    }

    #[test]
    fn una_curva_con_la_simetria_puesta_sale_repetida() {
        let mut m = Mesa::nueva();
        m.round = RoundToolsRes { repeat: true, copies: 5, mirror: false };
        for p in [(1.0, 1.0), (1.3, 1.3)] {
            m.clic(p);
        }
        m.doble((1.2, 2.0));
        assert_eq!(m.curva().copies, 5);
        assert_eq!(m.doc.to_crease_pattern().unwrap().faces.len(), 5);
        assert!(m.tool.set_pen(&mut m.doc, Valley));
        assert!(!m.tool.set_pen(&mut m.doc, Valley), "ya lo era");
    }

    #[test]
    fn deshacer_por_debajo_no_deja_una_curva_fantasma() {
        let mut m = Mesa::nueva();
        m.clic((0.3, 1.0));
        m.doble((1.7, 1.0));
        m.doc = EditorDocument::default();
        assert!(m.tool.scene(&m.doc, None, 0.03, Mountain, &m.round).is_none());
        // El siguiente clic empieza otra, sin pedir que se suelte la que ya no está.
        m.clic((0.5, 0.5));
        assert_eq!(m.tool.draft.len(), 1);
    }

    /// Los sistemas reales, con el editor abierto en 2D y la herramienta puesta.
    fn mundo(tool: CurveToolRes, doc: EditorDocument) -> World {
        let mut world = World::new();
        world.insert_resource(editor_ui::EditorModeRes(true));
        world.insert_resource(editor_ui::EditorToolRes(EditorTool::Curve));
        world.insert_resource(crate::app::ViewTransitionRes(
            crate::view_transition::ViewTransition::settled_2d(0.3),
        ));
        world.init_resource::<editor_ui::EditorStageRes>();
        world.init_resource::<RoundToolsRes>();
        world.init_resource::<editor_ui::EditorPenRes>();
        world.insert_resource(tool);
        world.init_resource::<crate::shape_ui::ShapeToolRes>();
        world.insert_resource(editor_ui::EditorDocumentRes(doc));
        world.init_resource::<editor_ui::EditorViewRes>();
        world.init_resource::<editor_ui::EditorHistoryRes>();
        world.init_resource::<editor_ui::EditorFeedbackRes>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world
    }

    fn teclas(world: &mut World, pulsadas: &[KeyCode]) {
        let mut keys = ButtonInput::<KeyCode>::default();
        pulsadas.iter().for_each(|&k| keys.press(k));
        world.insert_resource(keys);
        bevy::ecs::system::RunSystemOnce::run_system_once(world, curve_keys).unwrap();
    }

    /// Con una curva a medias, Ctrl+Z e Intro son suyos: ni deshacen el dibujo ni abren el 3D.
    #[test]
    fn las_teclas_de_una_curva_a_medias_no_llegan_a_nadie_mas() {
        let mut m = Mesa::nueva();
        for p in [(0.3, 0.3), (1.0, 0.9), (1.6, 0.4)] {
            m.clic(p);
        }
        let mut world = mundo(m.tool, m.doc);
        teclas(&mut world, &[KeyCode::ControlLeft, KeyCode::KeyZ]);
        assert_eq!(world.resource::<CurveToolRes>().draft.len(), 2);
        assert!(!world.resource::<ButtonInput<KeyCode>>().just_pressed(KeyCode::KeyZ));
        teclas(&mut world, &[KeyCode::Enter]);
        assert!(!world.resource::<ButtonInput<KeyCode>>().just_pressed(KeyCode::Enter));
        assert_eq!(world.resource::<editor_ui::EditorDocumentRes>().0.curves().len(), 1);
        assert!(world.resource::<editor_ui::EditorHistoryRes>().0.can_undo());
        // Terminada, Intro vuelve a ser de «Simular en 3D».
        teclas(&mut world, &[KeyCode::Enter]);
        assert!(world.resource::<ButtonInput<KeyCode>>().just_pressed(KeyCode::Enter));
    }

    #[test]
    fn las_teclas_retocan_la_curva_elegida() {
        let mut m = Mesa::nueva();
        m.clic((0.3, 1.0));
        m.clic((1.0, 1.2));
        m.doble((1.7, 1.0));
        m.clic((1.0, 1.2));
        let mut world = mundo(m.tool, m.doc);
        let curva = |w: &World| {
            w.resource::<editor_ui::EditorDocumentRes>().0.curves().first().map(|c| (*c).clone())
        };
        world.clear_trackers();
        let cambiado = |w: &World| w.is_resource_changed::<editor_ui::EditorDocumentRes>();
        teclas(&mut world, &[]);
        assert!(!cambiado(&world), "sin tocar nada no se recalcula nada");
        teclas(&mut world, &[KeyCode::ArrowUp]);
        assert!(cambiado(&world));
        assert!(curva(&world).unwrap().points[1].1 > 1.2);
        teclas(&mut world, &[KeyCode::KeyV]);
        assert_eq!(curva(&world).unwrap().pen, Valley);
        teclas(&mut world, &[KeyCode::Delete]);
        assert_eq!(curva(&world).unwrap().points.len(), 2, "primero, el punto elegido");
        teclas(&mut world, &[KeyCode::Delete]);
        assert!(curva(&world).is_none() && world.resource::<CurveToolRes>().curve.is_none());
    }
}
