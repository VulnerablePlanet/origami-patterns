//! Las DOS CARAS de la figura plegada, planas y a dos colores: lo que se ve por delante y, dándole
//! la vuelta, por detrás.
//!
//! Sale de la figura certificada, así que está lista en cuanto hay figura, sin esperar al
//! movimiento de la barra. Qué papel asoma por cada lado lo decide [`figure_protocol::sides`];
//! aquí solo se coloca y se pinta. La malla se rehace cuando cambia algo de lo que se ve, no en
//! cada fotograma.

use std::sync::Arc;

use bevy::prelude::Resource;
use bevy_egui::egui;
use figure_protocol::sides::{sides, SideView, Sides};
use figure_protocol::FigureMesh;

use crate::appearance::RenderAppearance;
use crate::{icons, theme, tool_palette};

/// Hueco entre las dos vistas y alrededor (puntos).
const GAP: f32 = 14.0;
/// Hasta dónde se acerca la rueda.
const CLOSEST: f32 = 40.0;
/// Lo que ocupan el título, los controles y el pie de la ventanita.
const CONTROLS: f32 = 110.0;
/// Sitio de sobra alrededor de una figura estrecha, para poder acercarla.
const AIR: f32 = 160.0;
/// Cuánto oscurece la zona con más capas.
const DARKEST: f32 = 0.6;

/// Cómo se reparten las dos vistas y cómo se le da la vuelta a la figura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    /// Una encima de otra: la figura gira sobre su eje horizontal.
    Stacked,
    /// Una al lado de otra: gira sobre el vertical, como al pasar una hoja.
    Beside,
}

/// Lo que se elige en la ventanita y lo ya calculado.
#[derive(Resource, Debug)]
pub struct TwoSidesRes {
    lines: bool,
    /// Más oscuro donde hay más capas.
    thickness: bool,
    zoom: f32,
    /// Desplazamiento, en puntos de pantalla.
    pan: egui::Vec2,
    ready: Option<Ready>,
}

impl Default for TwoSidesRes {
    fn default() -> Self {
        TwoSidesRes { lines: true, thickness: false, zoom: 1.0, pan: egui::Vec2::ZERO, ready: None }
    }
}

#[derive(Debug)]
struct Ready {
    /// La figura de la que sale: otra figura es otra asignación de memoria.
    figure: Arc<FigureMesh>,
    sides: Sides,
    painted: Option<(Key, [Arc<egui::Mesh>; 2])>,
}

/// Todo lo que cambia el dibujo.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Key {
    rect: egui::Rect,
    zoom: f32,
    pan: egui::Vec2,
    lines: bool,
    thickness: bool,
    colors: [[u8; 3]; 2],
}

/// De la figura (y hacia arriba) a la pantalla (y hacia abajo) dentro de `room`.
#[derive(Debug, Clone, Copy)]
struct Place {
    center: egui::Pos2,
    middle: [f64; 2],
    scale: [f64; 2],
}

impl Place {
    fn at(&self, p: [f64; 2]) -> egui::Pos2 {
        let axis = |k: usize| ((p[k] - self.middle[k]) * self.scale[k]) as f32;
        self.center + egui::vec2(axis(0), axis(1))
    }
}

/// El reparto que deja la figura más grande, el sitio de cada vista y su colocación.
fn arrange(
    bounds: ([f64; 2], [f64; 2]),
    rect: egui::Rect,
    zoom: f32,
    pan: egui::Vec2,
) -> [(egui::Rect, Place); 2] {
    let (lo, hi) = bounds;
    let size = [0, 1].map(|k| (hi[k] - lo[k]).max(f64::MIN_POSITIVE));
    let split = |layout: Layout| {
        let (a, b) = match layout {
            Layout::Stacked => rect.split_top_bottom_at_fraction(0.5),
            Layout::Beside => rect.split_left_right_at_fraction(0.5),
        };
        let fit = |r: egui::Rect| {
            let r = r.shrink(GAP);
            (f64::from(r.width()) / size[0]).min(f64::from(r.height()) / size[1]).max(0.0)
        };
        (fit(a), layout, [a, b])
    };
    let (stacked, beside) = (split(Layout::Stacked), split(Layout::Beside));
    let (fit, layout, rooms) = if stacked.0 >= beside.0 { stacked } else { beside };
    let s = fit * f64::from(zoom);
    let middle = [0, 1].map(|k| 0.5 * (lo[k] + hi[k]));
    let place = |room: egui::Rect, scale: [f64; 2], pan: egui::Vec2| {
        (room, Place { center: room.center() + pan, middle, scale })
    };
    // Dar la vuelta refleja también el desplazamiento: las dos vistas enseñan la misma zona.
    let turned = match layout {
        Layout::Stacked => ([s, s], egui::vec2(pan.x, -pan.y)),
        Layout::Beside => ([-s, -s], egui::vec2(-pan.x, pan.y)),
    };
    [place(rooms[0], [s, -s], pan), place(rooms[1], turned.0, turned.1)]
}

fn color_of([r, g, b]: [u8; 3], layers: u32, most: u32, thickness: bool) -> egui::Color32 {
    let base = egui::Color32::from_rgb(r, g, b);
    if !thickness || most < 2 {
        return base;
    }
    // En logaritmo: pasar de 1 a 2 capas se tiene que notar aunque en otro sitio haya cien.
    let deep = (layers.max(1) as f32).ln() / (most as f32).ln();
    base.lerp_to_gamma(egui::Color32::BLACK, DARKEST * deep)
}

fn paint(points: &[[f64; 2]], view: &SideView, most: u32, place: &Place, key: &Key) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    for patch in &view.patches {
        let first = mesh.vertices.len() as u32;
        let paper = key.colors[usize::from(patch.back)];
        let color = color_of(paper, patch.layers, most, key.thickness);
        for i in patch.points {
            mesh.colored_vertex(place.at(points[i as usize]), color);
        }
        mesh.add_triangle(first, first + 1, first + 2);
    }
    if key.lines {
        // Finas de lejos, para que un patrón denso no quede negro.
        let half = (0.35 + 0.15 * key.zoom).min(0.8);
        for ends in &view.lines {
            let [a, b] = ends.map(|i| place.at(points[i as usize]));
            let side = (b - a).normalized().rot90() * half;
            let first = mesh.vertices.len() as u32;
            for p in [a + side, b + side, b - side, a - side] {
                mesh.colored_vertex(p, egui::Color32::BLACK);
            }
            mesh.add_triangle(first, first + 1, first + 2);
            mesh.add_triangle(first, first + 2, first + 3);
        }
    }
    mesh
}

impl TwoSidesRes {
    /// Acerca o aleja por `factor` dejando quieto lo que hay bajo `at`, en la vista `center`.
    fn zoom_at(&mut self, factor: f32, at: egui::Vec2) {
        let zoom = (self.zoom * factor).clamp(1.0, CLOSEST);
        self.pan = at - (at - self.pan) * (zoom / self.zoom);
        self.zoom = zoom;
        if zoom == 1.0 {
            self.pan = egui::Vec2::ZERO;
        }
    }

    fn ready(&mut self, figure: &Arc<FigureMesh>) -> &mut Ready {
        let ready = match self.ready.take() {
            Some(r) if Arc::ptr_eq(&r.figure, figure) => r,
            _ => {
                // Otra figura: el encuadre de la anterior ya no dice nada.
                (self.zoom, self.pan) = (1.0, egui::Vec2::ZERO);
                Ready { figure: Arc::clone(figure), sides: sides(figure), painted: None }
            }
        };
        self.ready.insert(ready)
    }

    /// El alto que piden las dos vistas una sobre otra con ese ancho.
    fn height_for(&mut self, figure: &Arc<FigureMesh>, width: f32) -> f32 {
        let (lo, hi) = self.ready(figure).sides.bounds;
        let slope = ((hi[1] - lo[1]) / (hi[0] - lo[0]).max(f64::MIN_POSITIVE)) as f32;
        2.0 * (slope * width + AIR)
    }

    fn meshes(&mut self, figure: &Arc<FigureMesh>, key: Key) -> ([Arc<egui::Mesh>; 2], u32) {
        let ready = self.ready(figure);
        let most = ready.sides.most_layers;
        if let Some((_, meshes)) = ready.painted.as_ref().filter(|(k, _)| *k == key) {
            return (meshes.clone(), most);
        }
        let places = arrange(ready.sides.bounds, key.rect, key.zoom, key.pan);
        let view =
            |v: &SideView, p: &Place| Arc::new(paint(&ready.figure.points, v, most, p, &key));
        let meshes =
            [view(&ready.sides.front, &places[0].1), view(&ready.sides.rear, &places[1].1)];
        ready.painted = Some((key, meshes.clone()));
        (meshes, most)
    }

    /// El dibujo y lo que se hace sobre él: rueda para acercar, arrastrar para mover, doble clic
    /// para volver a verla entera.
    fn canvas(&mut self, ui: &mut egui::Ui, figure: &Arc<FigureMesh>, colors: [[u8; 3]; 2]) -> u32 {
        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
        let bounds = self.ready(figure).sides.bounds;
        let rooms = arrange(bounds, rect, self.zoom, self.pan);
        // En la vista de detrás el gesto va reflejado, como la figura.
        let turn = |at: egui::Pos2, v: egui::Vec2| {
            let (_, rear) = rooms[1];
            match rooms[1].0.contains(at) {
                true if rear.scale[0] < 0.0 => egui::vec2(-v.x, v.y),
                true => egui::vec2(v.x, -v.y),
                false => v,
            }
        };
        if let Some(at) = response.hover_pos() {
            let wheel = ui.input(|i| i.smooth_scroll_delta.y);
            if wheel != 0.0 {
                let room = rooms.iter().find(|r| r.0.contains(at)).unwrap_or(&rooms[0]).0;
                self.zoom_at((wheel * 0.004).exp(), turn(at, at - room.center()));
            }
        }
        if let Some(at) = response.interact_pointer_pos().filter(|_| response.dragged()) {
            self.pan += turn(at - response.drag_delta(), response.drag_delta());
        }
        if response.double_clicked() {
            (self.zoom, self.pan) = (1.0, egui::Vec2::ZERO);
        }
        let key = Key {
            rect,
            zoom: self.zoom,
            pan: self.pan,
            lines: self.lines,
            thickness: self.thickness,
            colors,
        };
        let (meshes, most) = self.meshes(figure, key);
        let p = theme::of(ui.ctx());
        for (mesh, ((room, _), name)) in
            meshes.into_iter().zip(rooms.iter().zip(["Por delante", "Por detrás"]))
        {
            let painter = ui.painter_at(*room);
            painter.add(egui::Shape::mesh(mesh));
            let font = egui::TextStyle::Small.resolve(ui.style());
            let at = room.left_top() + egui::vec2(4.0, 2.0);
            painter.text(at, egui::Align2::LEFT_TOP, name, font, p.text_weak);
        }
        most
    }
}

/// La ventanita, junto a su botón. `figure` es `None` mientras no hay figura del patrón de ahora.
/// Devuelve `false` si se pidió cerrarla.
pub fn show(
    ctx: &egui::Context,
    canvas: egui::Rect,
    beside: egui::Rect,
    state: &mut TwoSidesRes,
    look: &mut RenderAppearance,
    figure: Option<&Arc<FigureMesh>>,
) -> bool {
    let mut open = true;
    let inside = canvas.shrink(12.0);
    // Por debajo del aviso de arriba, que sigue a la vista.
    let top = inside.top() + 46.0;
    let width = (0.42 * inside.width()).clamp(260.0, 560.0);
    let tallest = (inside.bottom() - top - CONTROLS).clamp(160.0, 760.0);
    let height = figure.map_or(tallest, |f| state.height_for(f, width).clamp(160.0, tallest));
    egui::Area::new(egui::Id::new("las dos caras"))
        .order(egui::Order::Middle)
        .fixed_pos(egui::pos2(beside.right() + 14.0, top))
        .constrain_to(inside)
        .show(ctx, |ui| {
            tool_palette::floating_frame(ctx).inner_margin(10.0).show(ui, |ui| {
                ui.set_width(width);
                ui.horizontal(|ui| {
                    ui.strong(icons::with_text(icons::BOTH_SIDES, "Las dos caras"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        open = !icons::button(ui, icons::REMOVE, "Cerrar", false).clicked();
                    });
                });
                let Some(figure) = figure else {
                    ui.weak("Se verá en cuanto esté la figura plegada de tu patrón.");
                    return;
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label("Anverso");
                    ui.color_edit_button_srgb(&mut look.front_color);
                    ui.label("Reverso");
                    ui.color_edit_button_srgb(&mut look.back_color);
                    ui.checkbox(&mut state.lines, "Líneas");
                    ui.checkbox(&mut state.thickness, "Grosor")
                        .on_hover_text("Más oscuro donde se juntan más capas de papel");
                });
                let mut most = 0;
                ui.allocate_ui(egui::vec2(width, height), |ui| {
                    most = state.canvas(ui, figure, [look.front_color, look.back_color]);
                });
                ui.weak(match most {
                    0 | 1 => "Rueda: acercar. Doble clic: verla entera.".to_string(),
                    n => format!("Hasta {n} capas. Rueda: acercar. Doble clic: verla entera."),
                });
            });
        });
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: egui::Rect =
        egui::Rect { min: egui::pos2(0.0, 0.0), max: egui::pos2(400.0, 600.0) };

    /// GARANTIZA: una figura ancha se pone una vista sobre otra y la de detrás se voltea de arriba
    /// abajo; una alta, al lado y como al pasar una hoja. En los dos casos las vistas son una el
    /// reflejo de la otra, y caben enteras.
    #[test]
    fn la_vista_de_detras_es_la_figura_vuelta() {
        for (bounds, stacked) in [(([0.0, 0.0], [4.0, 1.0]), true), (([0.0; 2], [1.0, 9.0]), false)]
        {
            let [(front_room, front), (rear_room, rear)] =
                arrange(bounds, ROOM, 1.0, egui::Vec2::ZERO);
            assert_eq!(front_room.center().x == rear_room.center().x, stacked);
            let corner = |place: &Place, p: [f64; 2]| place.at(p) - place.center;
            for p in [bounds.0, bounds.1, [bounds.0[0], bounds.1[1]]] {
                let (a, b) = (corner(&front, p), corner(&rear, p));
                let want = if stacked { egui::vec2(a.x, -a.y) } else { egui::vec2(-a.x, a.y) };
                assert!((b - want).length() < 1e-3, "{b:?} frente a {want:?}");
                assert!(front_room.contains(front.at(p)) && rear_room.contains(rear.at(p)));
            }
        }
    }

    /// GARANTIZA: al acercar con la rueda, lo que hay bajo el ratón no se mueve; y al volver al
    /// tamaño entero se centra.
    #[test]
    fn acercar_deja_quieto_lo_que_hay_bajo_el_raton() {
        let bounds = ([0.0, 0.0], [4.0, 1.0]);
        let mut state = TwoSidesRes::default();
        let mouse = egui::vec2(50.0, 20.0);
        let [(_, before), _] = arrange(bounds, ROOM, state.zoom, state.pan);
        let under = [0, 1].map(|k| before.middle[k] + f64::from(mouse[k]) / before.scale[k]);
        state.zoom_at(3.0, mouse);
        let [(room, after), _] = arrange(bounds, ROOM, state.zoom, state.pan);
        assert!((after.at(under) - (room.center() + mouse)).length() < 1e-2);
        state.zoom_at(0.01, mouse);
        assert_eq!((state.zoom, state.pan), (1.0, egui::Vec2::ZERO));
    }

    fn triangle() -> Arc<FigureMesh> {
        Arc::new(FigureMesh {
            points: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            nodes: vec![[0, 0], [1, 0], [2, 0]],
            triangles: vec![[0, 0, 1, 2]],
            face_flipped: vec![false],
            thickness: 0.01,
            notes: vec![],
            stats: Default::default(),
            bar_strain: None,
        })
    }

    /// GARANTIZA: el encuadre es de una figura: al llegar otra se ve entera.
    #[test]
    fn otra_figura_se_ve_entera() {
        let (one, other) = (triangle(), triangle());
        let mut state = TwoSidesRes::default();
        state.ready(&one);
        state.zoom_at(4.0, egui::vec2(10.0, 0.0));
        state.ready(&one);
        assert_eq!(state.zoom, 4.0);
        state.ready(&other);
        assert_eq!((state.zoom, state.pan), (1.0, egui::Vec2::ZERO));
    }

    /// GARANTIZA: el dibujo solo se rehace si cambia algo de lo que se ve.
    #[test]
    fn la_malla_se_reutiliza_mientras_nada_cambie() {
        let figure = triangle();
        let key = Key {
            rect: ROOM,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            lines: true,
            thickness: false,
            colors: [[255, 255, 50], [233, 233, 233]],
        };
        let mut state = TwoSidesRes::default();
        let (a, _) = state.meshes(&figure, key);
        let (b, _) = state.meshes(&figure, key);
        assert!(Arc::ptr_eq(&a[0], &b[0]));
        let (c, _) = state.meshes(&figure, Key { lines: false, ..key });
        assert_eq!(c[0].indices.len(), 3, "sin líneas queda el triángulo");
        assert_eq!(a[0].indices.len(), 3 + 3 * 6);
        assert_eq!(c[0].vertices[0].color, egui::Color32::from_rgb(255, 255, 50));
        assert_eq!(c[1].vertices[0].color, egui::Color32::from_rgb(233, 233, 233));
    }
}
