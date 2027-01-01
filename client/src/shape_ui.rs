//! Herramienta FORMAS: círculos, cuadrados y polígonos arrastrando desde el centro.
//!
//! Una forma es un objeto del documento (`editor_core::curve`, [`Curve::is_shape`]): después de
//! dibujarla se estira por sus esquinas, se mueve por el centro y se le cambia lo que lleva dentro.
//! Lo elegido en el panel vale para la siguiente y, si hay una elegida, también para ella.
//!
//! Como en la herramienta Curva, mientras se arrastra el documento no cambia.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy_egui::egui;
use editor_core::curve::{Curve, CurveId, CurveShape, Handle, MAX_COPIES, MAX_INNER};
use editor_core::document::{EditorDocument, ElementId};
use engine::planar::SegmentAssignment;

use crate::curve_ui::{dist, fold_pen, paint_floating, put_following, reach_of, CurveInput};
use crate::editor_ui::{self, snapped_stroke, DrawGesture, EditorTool};
use crate::editor_view::EditorView;
use crate::round_ui::{number_with_presets, RoundToolsRes};
use crate::{editor, icons, input_map, theme};

type Point2 = (f64, f64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShapeForm {
    #[default]
    Square,
    Circle,
    Polygon,
}

/// Qué se está haciendo con el ratón.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Grab {
    New,
    Corner(Handle),
    Whole,
}

#[derive(Debug, Clone)]
struct Drag {
    grab: Grab,
    /// La forma como quedaría al soltar.
    curve: Curve,
    /// El dibujo sin ella: el imán no puede llevarla a sus propias líneas.
    rest: EditorDocument,
    from: Point2,
    changed: bool,
}

#[derive(Resource, Debug, Clone)]
pub struct ShapeToolRes {
    form: ShapeForm,
    /// Lados del polígono.
    sides: u32,
    /// Copias a escala hacia dentro, alternando monte y valle.
    inner: u32,
    /// Pliegues del centro a las esquinas de un cuadrado o polígono.
    diagonals: bool,
    /// Radios de un círculo (0 = ninguno).
    radii: u32,
    /// La forma elegida. Tras deshacer puede que ya no exista.
    pub shape: Option<CurveId>,
    drag: Option<Drag>,
    /// Por qué no se hizo lo último que se pidió.
    note: Option<String>,
}

impl Default for ShapeToolRes {
    fn default() -> Self {
        ShapeToolRes {
            form: ShapeForm::Square,
            sides: 6,
            inner: 0,
            diagonals: false,
            radii: 0,
            shape: None,
            drag: None,
            note: None,
        }
    }
}

impl ShapeToolRes {
    fn selected<'a>(&self, document: &'a EditorDocument) -> Option<&'a Curve> {
        document.curve(self.shape?).filter(|c| c.is_shape())
    }

    /// Elige una forma (o ninguna). El panel pasa a enseñar cómo es.
    pub fn select(&mut self, document: &EditorDocument, id: Option<CurveId>) {
        self.shape = id;
        self.drag = None;
        self.note = None;
        let Some(c) = self.selected(document) else {
            self.shape = None;
            return;
        };
        let (shape, copies, spokes, inner) = (c.shape, c.copies, c.spokes, c.inner);
        self.inner = inner;
        if shape == CurveShape::Circle {
            self.form = ShapeForm::Circle;
            self.radii = if spokes { copies } else { 0 };
        } else {
            self.form = if copies == 4 { ShapeForm::Square } else { ShapeForm::Polygon };
            self.diagonals = spokes;
            if self.form == ShapeForm::Polygon {
                self.sides = copies;
            }
        }
    }

    /// Los tramos que no hay que pintar: los de la forma que se está moviendo.
    pub fn hidden(&self) -> &[ElementId] {
        self.drag.as_ref().map_or(&[], |d| if d.changed { d.curve.pieces() } else { &[] })
    }

    /// ¿Se está moviendo el borde del papel? Al recortar uno nuevo no: se ve por dónde cae.
    pub fn moves_edge(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.changed && d.curve.edge && d.grab != Grab::New)
    }

    /// Elige qué se dibuja. Otro tipo es para la siguiente forma: la elegida se queda como está.
    fn choose(&mut self, form: ShapeForm) {
        if self.form != form {
            self.shape = None;
        }
        self.form = form;
    }

    /// Le pone a una forma lo elegido en el panel, sin moverla ni cambiarle el tamaño.
    fn dress(&self, curve: &mut Curve) {
        (curve.shape, curve.copies, curve.spokes) = match self.form {
            ShapeForm::Square => (CurveShape::Polygon, 4, self.diagonals),
            ShapeForm::Polygon => (CurveShape::Polygon, self.sides, self.diagonals),
            ShapeForm::Circle => (CurveShape::Circle, self.radii.max(1), self.radii > 0),
        };
        curve.inner = self.inner;
    }

    fn put(
        &mut self,
        document: &mut EditorDocument,
        view: &mut Option<EditorView>,
        curve: Curve,
    ) -> bool {
        match put_following(document, view, curve) {
            Ok(id) => {
                (self.shape, self.note) = (Some(id), None);
                true
            }
            Err(why) => {
                self.note = Some(why);
                false
            }
        }
    }

    /// Botón izquierdo pulsado en `at`.
    fn press(&mut self, document: &EditorDocument, at: Point2, reach: f64, pen: SegmentAssignment) {
        self.note = None;
        let near = |p: Point2| dist(p, at) <= reach;
        let (grab, curve) = match self.selected(document) {
            Some(c) => {
                let corner = c.handles().into_iter().filter(|h| near(h.at));
                let corner = corner.min_by(|a, b| dist(a.at, at).total_cmp(&dist(b.at, at)));
                match corner {
                    Some(h) => (Grab::Corner(h), Some(c.clone())),
                    // La hoja no se mueve: siempre empieza en el origen.
                    None if near(c.center) && !c.edge => (Grab::Whole, Some(c.clone())),
                    None => (Grab::New, None),
                }
            }
            None => (Grab::New, None),
        };
        let mut rest = document.clone();
        let curve = match curve {
            Some(c) => {
                rest.remove_curve(c.id);
                c
            }
            None => {
                let mut c = Curve::polygon(at, at, 4, fold_pen(pen));
                self.dress(&mut c);
                // Con las tijeras, la forma es la hoja que queda.
                c.edge = pen == SegmentAssignment::Cut;
                c
            }
        };
        self.drag = Some(Drag { grab, curve, rest, from: at, changed: false });
    }

    /// El ratón se mueve con el botón pulsado.
    fn drag_to(&mut self, at: Point2, reach: f64, ctrl: bool) {
        let Some(drag) = self.drag.as_mut() else { return };
        // Un clic con el pulso flojo no es un arrastre.
        if !drag.changed && dist(at, drag.from) < reach * 0.3 {
            return;
        }
        let start = if drag.grab == Grab::New { drag.from } else { drag.curve.center };
        let stroke = snapped_stroke(&drag.rest, DrawGesture { start, current: at }, ctrl);
        match drag.grab {
            Grab::New => {
                drag.changed = stroke.is_some();
                if let Some((center, corner, _)) = stroke {
                    drag.curve.center = center;
                    drag.curve.points = vec![corner];
                }
            }
            Grab::Corner(handle) => {
                drag.changed = true;
                // El borde de la hoja se mueve con la forma: no hay a qué pegarla.
                let to = stroke.filter(|_| !drag.curve.edge).map_or(at, |s| s.1);
                drag.curve.move_handle(&handle, to, 0.0);
            }
            Grab::Whole => {
                drag.changed = true;
                // Sin trazo el imán la ha dejado donde está.
                if let Some((_, to, _)) = stroke {
                    drag.curve.move_to(to);
                }
            }
        }
    }

    /// Lo que quedaría si se soltara ahora: la forma y, si es nueva, sus copias alrededor.
    fn pending(&self, document: &EditorDocument, round: &RoundToolsRes) -> Vec<Curve> {
        let Some(drag) = self.drag.as_ref().filter(|d| d.changed) else { return Vec::new() };
        if drag.grab == Grab::New && round.repeat && !drag.curve.edge {
            drag.curve.around(&round.radial(document))
        } else {
            vec![drag.curve.clone()]
        }
    }

    /// Botón soltado. `true` si el documento cambió.
    fn release(
        &mut self,
        document: &mut EditorDocument,
        view: &mut Option<EditorView>,
        reach: f64,
        round: &RoundToolsRes,
    ) -> bool {
        let pending = self.pending(document, round);
        let Some(drag) = self.drag.take() else { return false };
        if pending.is_empty() {
            if drag.grab == Grab::New {
                // Un clic elige la forma que hay debajo, o suelta la que había.
                let shape = document.curve_near(drag.from, reach);
                self.select(document, shape);
            }
            return false;
        }
        let mut first = None;
        let mut why = None;
        for curve in pending {
            // Las copias que caen fuera del papel no son un error si alguna queda dentro.
            if self.put(document, view, curve) {
                first = first.or(self.shape);
            } else {
                why = why.or(self.note.take());
            }
        }
        if first.is_some() {
            self.shape = first;
        } else {
            self.note = why;
        }
        first.is_some()
    }

    fn remove(&mut self, document: &mut EditorDocument, id: CurveId) -> bool {
        let done = document.remove_curve(id);
        if done && self.shape == Some(id) {
            self.shape = None;
        }
        done
    }

    /// Cambia el monte o valle de la forma elegida.
    pub fn set_pen(&mut self, document: &mut EditorDocument, pen: SegmentAssignment) -> bool {
        match self.selected(document).cloned() {
            Some(mut c) if c.pen != fold_pen(pen) => {
                c.pen = fold_pen(pen);
                self.put(document, &mut None, c)
            }
            _ => false,
        }
    }
}

/// El apartado «Formas» del panel, con la herramienta puesta. `true` si el documento cambió.
pub fn panel(
    ui: &mut egui::Ui,
    tool: &mut ShapeToolRes,
    document: &mut EditorDocument,
    view: &mut Option<EditorView>,
    pen: &mut SegmentAssignment,
) -> bool {
    ui.horizontal(|ui| {
        for (form, name) in [
            (ShapeForm::Square, "Cuadrado"),
            (ShapeForm::Circle, "Círculo"),
            (ShapeForm::Polygon, "Polígono"),
        ] {
            if ui.selectable_label(tool.form == form, name).clicked() {
                tool.choose(form);
            }
        }
    });
    let old = tool.selected(document).cloned();
    if tool.form == ShapeForm::Polygon {
        number_with_presets(ui, "Lados", &mut tool.sides, 3..=24, &[3, 5, 6, 8]);
    }
    number_with_presets(ui, "Hacia dentro", &mut tool.inner, 0..=MAX_INNER, &[0, 1, 2, 3])
        .on_hover_text("Copias más pequeñas dentro, cambiando de monte a valle");
    if tool.form == ShapeForm::Circle {
        number_with_presets(ui, "Radios", &mut tool.radii, 0..=MAX_COPIES, &[0, 4, 8, 16])
            .on_hover_text("Pliegues del centro al círculo, que cambian en cada cruce");
    } else {
        ui.checkbox(&mut tool.diagonals, "Pliegues a las esquinas")
            .on_hover_text("Del centro a cada esquina, cambiando de monte a valle en cada cruce");
    }
    let mut changed = false;
    if let Some(old) = old {
        let mut c = old.clone();
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(if c.inner > 0 { "Empieza por" } else { "Pliegue" });
            ui.selectable_value(&mut c.pen, SegmentAssignment::Mountain, "Monte");
            ui.selectable_value(&mut c.pen, SegmentAssignment::Valley, "Valle");
        });
        ui.horizontal(|ui| {
            ui.label(if c.shape == CurveShape::Circle { "Radio" } else { "Lado" });
            let most = 4.0 * document.paper_size();
            let mut size = c.size();
            let field = egui::DragValue::new(&mut size)
                .speed(0.002 * document.paper_size())
                .range(1e-3 * most..=most)
                .max_decimals(4);
            if ui.add(field).changed() {
                c.set_size(size);
            }
        });
        ui.checkbox(&mut c.edge, "Es el borde del papel")
            .on_hover_text("La hoja toma su forma y lo de fuera se recorta");
        tool.dress(&mut c);
        if c != old {
            if c.pen != old.pen {
                *pen = c.pen;
            }
            changed |= tool.put(document, view, c);
        }
        ui.add_space(4.0);
        if ui.button(icons::with_text(icons::DELETE, "Borrar la forma")).clicked() {
            changed |= tool.remove(document, old.id);
        }
        ui.weak("Arrastra una esquina para estirarla o girarla, y el centro para moverla.");
    } else {
        ui.weak(
            "Arrastra desde el centro hasta una esquina: en diagonal sale derecho y en recto, en \
             rombo. Con la pluma de corte, recorta la hoja.",
        );
    }
    if let Some(why) = &tool.note {
        ui.colored_label(theme::of(ui.ctx()).warning, format!("No se puede: {why}"));
    }
    changed
}

/// Las teclas de la herramienta. Va antes de deshacer: con un arrastre a medias, Ctrl+Z y Esc lo
/// dejan.
pub fn shape_keys(mut input: CurveInput, mut keys: ResMut<ButtonInput<KeyCode>>) {
    if !input.is_active(EditorTool::Shape) {
        // Nada a medias sobrevive a un cambio de herramienta o de vista.
        if input.shapes.drag.is_some() {
            input.shapes.drag = None;
        }
        return;
    }
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let step = reach_of(input.view.0, &input.document.0) / 6.0;
    let CurveInput { shapes, document, view, .. } = &mut input;
    // Mirar no es cambiar: lo que cambie lo anota `remember`.
    let document = &mut document.bypass_change_detection().0;
    let view = &mut view.bypass_change_detection().0;
    let shapes = &mut **shapes;
    let mut changed = false;
    if shapes.drag.is_some() {
        let undo = ctrl && keys.clear_just_pressed(KeyCode::KeyZ);
        if keys.clear_just_pressed(KeyCode::Escape) || undo {
            shapes.drag = None;
        }
    } else if let Some(mut curve) = shapes.selected(document).filter(|_| !ctrl).cloned() {
        if keys.just_pressed(KeyCode::Escape) {
            shapes.select(document, None);
        }
        for (key, pen) in [
            (KeyCode::KeyM, SegmentAssignment::Mountain),
            (KeyCode::KeyV, SegmentAssignment::Valley),
        ] {
            if keys.just_pressed(key) {
                changed |= shapes.set_pen(document, pen);
            }
        }
        if [KeyCode::Backspace, KeyCode::Delete].iter().any(|&k| keys.just_pressed(k)) {
            changed |= shapes.remove(document, curve.id);
        } else if !curve.edge {
            for (key, by) in [
                (KeyCode::ArrowLeft, (-step, 0.0)),
                (KeyCode::ArrowRight, (step, 0.0)),
                (KeyCode::ArrowDown, (0.0, -step)),
                (KeyCode::ArrowUp, (0.0, step)),
            ] {
                if keys.just_pressed(key) {
                    curve.move_to((curve.center.0 + by.0, curve.center.1 + by.1));
                    changed |= shapes.put(document, view, curve.clone());
                }
            }
        }
    }
    if changed {
        input.remember();
    }
}

/// El ratón de la herramienta.
#[allow(clippy::too_many_arguments)]
pub fn shape_pointer(
    mut input: CurveInput,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    ui_hover: Res<crate::ui::UiHoverRes>,
    window: Single<&Window, With<PrimaryWindow>>,
    camera: Single<(&Camera, &GlobalTransform)>,
    guide: Res<editor_ui::EditorGuideGestureRes>,
) {
    let taken = guide.0.is_some() || input_map::editor_pan_modifier(keys.pressed(KeyCode::Space));
    if !input.is_active(EditorTool::Shape) || taken {
        return;
    }
    let (camera, transform) = *camera;
    let cursor = editor_ui::cursor_paper_point(&window, camera, transform);
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let reach = reach_of(input.view.0, &input.document.0);
    let CurveInput { shapes, document, view, pen, round, .. } = &mut input;
    let document = &mut document.bypass_change_detection().0;
    let view = &mut view.bypass_change_detection().0;
    let shapes = &mut **shapes;
    let mut changed = false;
    // Lejos del papel el arrastre es de la cámara.
    let band = document.paper_size() * editor_ui::RULER_BAND_RATIO;
    let on_paper = |at: &Point2| {
        !ui_hover.0 && !editor::pointer_beyond_paper(*at, document.paper_extent(), band)
    };
    if let Some(at) = cursor.filter(on_paper) {
        if buttons.just_pressed(MouseButton::Left) {
            shapes.press(document, at, reach, pen.0);
        } else if buttons.just_pressed(MouseButton::Right) && shapes.drag.is_none() {
            // Como en Dibujar, el botón derecho borra lo que tiene debajo.
            let near = document.curve_near(at, reach);
            let near = near.filter(|&id| document.curve(id).is_some_and(Curve::is_shape));
            changed |= near.is_some_and(|id| shapes.remove(document, id));
        }
    }
    if shapes.drag.is_some() {
        if let Some(at) = cursor {
            shapes.drag_to(at, reach, ctrl);
        }
        if !buttons.pressed(MouseButton::Left) {
            changed |= shapes.release(document, view, reach, round);
        }
    }
    if changed {
        input.remember();
    }
}

/// Pinta la forma que se dibuja o se retoca, con sus esquinas y su centro.
#[allow(clippy::too_many_arguments)]
pub fn draw_shape_tool(
    mode: Res<editor_ui::EditorModeRes>,
    tool: Res<editor_ui::EditorToolRes>,
    shapes: Res<ShapeToolRes>,
    document: Res<editor_ui::EditorDocumentRes>,
    view: Res<editor_ui::EditorViewRes>,
    round: Res<RoundToolsRes>,
    theme: Res<theme::ThemeRes>,
    mut gizmos: Gizmos,
) {
    if !mode.0 || tool.0 != EditorTool::Shape {
        return;
    }
    let document = &document.0;
    let p = theme.palette;
    let reach = reach_of(view.0, document);
    let up = Vec3::Y * (reach * 0.1) as f32;
    let outline = document.paper_outline();
    let pending = shapes.pending(document, &round);
    for curve in &pending {
        paint_floating(&mut gizmos, curve, &outline, up, &p);
    }
    let Some(curve) = pending.first().or_else(|| shapes.selected(document)) else { return };
    let at = |q: Point2| editor::paper_point_to_render(q) + up;
    let size = (reach * 0.4) as f32;
    let held = shapes.drag.as_ref().map(|d| d.grab);
    for h in curve.handles() {
        let on = matches!(held, Some(Grab::Corner(_)));
        let color = if on { p.selected } else { p.accent };
        gizmos.sphere(at(h.at), size, theme::scene(color));
    }
    if !curve.edge {
        let color = if held == Some(Grab::Whole) { p.selected } else { p.preview(p.accent) };
        gizmos.sphere(at(curve.center), size * 0.8, theme::scene(color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SegmentAssignment::{Cut, Mountain, Valley};

    struct Mesa {
        tool: ShapeToolRes,
        doc: EditorDocument,
        view: Option<EditorView>,
        round: RoundToolsRes,
        pen: SegmentAssignment,
    }

    impl Mesa {
        fn nueva() -> Mesa {
            Mesa {
                tool: ShapeToolRes::default(),
                doc: EditorDocument::default(),
                view: Some(EditorView::reset((2.0, 2.0))),
                round: RoundToolsRes::default(),
                pen: Mountain,
            }
        }

        fn arrastrar(&mut self, de: Point2, a: Point2) -> bool {
            let reach = reach_of(self.view, &self.doc);
            let Mesa { tool, doc, view, round, pen } = self;
            tool.press(doc, de, reach, *pen);
            tool.drag_to(((de.0 + a.0) / 2.0, (de.1 + a.1) / 2.0), reach, false);
            tool.drag_to(a, reach, false);
            tool.release(doc, view, reach, round)
        }

        fn forma(&self) -> &Curve {
            self.tool.selected(&self.doc).expect("hay una forma elegida")
        }
    }

    fn cerca(a: Point2, b: Point2) -> bool {
        dist(a, b) < 1e-9
    }

    /// Un gesto, un cuadrado, con el centro y la esquina en la rejilla aunque el pulso no atine.
    #[test]
    fn un_arrastre_desde_el_centro_dibuja_un_cuadrado_en_la_rejilla() {
        let mut m = Mesa::nueva();
        assert!(m.arrastrar((1.01, 0.99), (1.49, 1.51)));
        assert_eq!(m.doc.len(), 4);
        let c = m.forma();
        assert!(cerca(c.center, (1.0, 1.0)) && cerca(c.points[0], (1.5, 1.5)));
        // Un clic en el papel vacío la suelta, y uno en un lado la vuelve a elegir.
        let antes = m.doc.clone();
        assert!(!m.arrastrar((0.2, 0.2), (0.2, 0.2)));
        assert_eq!(m.tool.shape, None);
        assert!(!m.arrastrar((1.3, 1.5), (1.3, 1.5)));
        assert!(m.tool.shape.is_some() && m.doc == antes);
    }

    #[test]
    fn una_forma_se_estira_por_la_esquina_y_se_mueve_por_el_centro() {
        let mut m = Mesa::nueva();
        m.arrastrar((1.0, 1.0), (1.5, 1.5));
        assert!(m.arrastrar((0.5, 0.5), (0.75, 0.75)));
        assert_eq!(m.doc.len(), 4, "la misma, no otra");
        assert!((m.forma().size() - 0.5).abs() < 1e-9);
        assert!(m.arrastrar((1.0, 1.0), (0.5, 1.0)));
        assert!(cerca(m.forma().center, (0.5, 1.0)));
        assert!((m.forma().size() - 0.5).abs() < 1e-9 && m.doc.len() == 4);
    }

    /// Lo elegido en el panel vale para la que se dibuja, y cambiarlo viste a la elegida.
    #[test]
    fn el_panel_viste_la_forma_elegida() {
        let mut m = Mesa::nueva();
        (m.tool.inner, m.tool.diagonals) = (2, true);
        m.arrastrar((1.0, 1.0), (1.75, 1.75));
        assert_eq!(m.doc.to_crease_pattern().unwrap().faces.len(), 16);
        m.tool.form = ShapeForm::Circle;
        let mut c = m.forma().clone();
        let radio = dist(c.center, c.points[0]);
        m.tool.dress(&mut c);
        assert!(m.tool.put(&mut m.doc, &mut m.view, c));
        assert_eq!(m.forma().shape, CurveShape::Circle);
        assert!((m.forma().size() - radio).abs() < 1e-9);
        // Al elegir otra, el panel enseña cómo es.
        m.tool = ShapeToolRes::default();
        let id = m.doc.curves()[0].id;
        m.tool.select(&m.doc, Some(id));
        assert_eq!((m.tool.form, m.tool.inner, m.tool.radii), (ShapeForm::Circle, 2, 0));
    }

    /// Tras un cuadrado, pedir un círculo es para dibujar otro: el cuadrado se queda como está.
    #[test]
    fn cambiar_de_tipo_es_para_la_siguiente() {
        let mut m = Mesa::nueva();
        m.arrastrar((1.0, 1.0), (1.5, 1.5));
        m.tool.choose(ShapeForm::Square);
        assert!(m.tool.shape.is_some(), "el mismo tipo no la suelta");
        m.tool.choose(ShapeForm::Circle);
        assert_eq!(m.tool.shape, None);
        assert!(m.arrastrar((1.0, 1.0), (1.25, 1.0)));
        let tipos: Vec<_> = m.doc.curves().iter().map(|c| c.shape).collect();
        assert_eq!(tipos, [CurveShape::Polygon, CurveShape::Circle]);
    }

    #[test]
    fn con_la_simetria_puesta_sale_una_por_copia() {
        let mut m = Mesa::nueva();
        m.round = RoundToolsRes { repeat: true, copies: 4, mirror: false };
        assert!(m.arrastrar((1.0, 1.5), (1.25, 1.75)));
        assert_eq!((m.doc.curves().len(), m.doc.len()), (4, 16));
        // La que hay en la mano es la que se dibujó.
        assert!(cerca(m.forma().center, (1.0, 1.5)));
    }

    /// Con las tijeras la hoja queda con esa forma, y se puede seguir retocando.
    #[test]
    fn con_la_pluma_de_corte_recorta_la_hoja() {
        let mut m = Mesa::nueva();
        m.doc.add_crease((0.0, 1.0), (2.0, 1.0), Valley).unwrap();
        (m.pen, m.tool.form) = (Cut, ShapeForm::Circle);
        assert!(m.arrastrar((1.0, 1.0), (1.0, 1.5)));
        assert!((m.doc.round_paper().unwrap().radius - 0.5).abs() < 1e-9);
        assert_eq!(m.doc.to_crease_pattern().unwrap().faces.len(), 2);
        assert!(m.forma().edge);
    }

    /// Lo que no se puede no cambia nada, y se dice por qué.
    #[test]
    fn fuera_del_papel_no_queda_nada() {
        let mut m = Mesa::nueva();
        let antes = m.doc.clone();
        m.tool.press(&m.doc, (1.0, 1.0), 0.03, Mountain);
        let drag = m.tool.drag.as_mut().unwrap();
        drag.curve.center = (9.0, 9.0);
        drag.curve.points = vec![(9.5, 9.5)];
        drag.changed = true;
        assert!(!m.tool.release(&mut m.doc, &mut m.view, 0.03, &m.round));
        assert!(m.tool.note.is_some() && m.tool.shape.is_none());
        assert_eq!(m.doc.elements(), antes.elements());
    }
}
