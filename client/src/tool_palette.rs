//! La BARRA DE HERRAMIENTAS flotante, sobre el lienzo.
//!
//! Vertical y compacta, solo iconos: nombre, tecla y para qué sirve salen al pasar el ratón.
//! Distingue la herramienta ELEGIDA (con borde) de la que se está USANDO (rellena): casi
//! siempre son la misma, salvo al mantener Espacio, que presta la mano un momento.

use bevy_egui::egui;

use crate::icons;
use crate::theme;

/// Cómo se ve un botón de la barra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Idle,
    /// La herramienta en uso.
    InUse,
    /// Un interruptor encendido: más discreto, para no confundirse con la herramienta.
    On,
    /// La elegida, mientras otra la sustituye un momento.
    Waiting,
}

impl Look {
    /// El de una herramienta: `chosen` es la elegida; `borrowed`, la prestada (si la hay).
    pub fn of_tool<T: PartialEq>(tool: T, chosen: &T, borrowed: Option<&T>) -> Look {
        if tool == *borrowed.unwrap_or(chosen) {
            Look::InUse
        } else if tool == *chosen {
            Look::Waiting
        } else {
            Look::Idle
        }
    }

    pub fn of_switch(on: bool) -> Look {
        if on {
            Look::On
        } else {
            Look::Idle
        }
    }
}

/// Un botón de la barra; `Separator` parte los grupos.
pub enum Entry<T> {
    Button {
        icon: &'static str,
        name: &'static str,
        key: &'static str,
        hint: &'static str,
        look: Look,
        /// Color del dibujo en reposo (las plumas llevan el de su pliegue).
        tint: Option<egui::Color32>,
        /// Abre una ventanita con más opciones (ver [`popover`]).
        opens: bool,
        does: T,
    },
    Separator,
}

/// Un botón sin color propio.
pub fn entry<T>(
    icon: &'static str,
    name: &'static str,
    key: &'static str,
    hint: &'static str,
    look: Look,
    does: T,
) -> Entry<T> {
    Entry::Button { icon, name, key, hint, look, tint: None, opens: false, does }
}

/// Un botón que abre su ventanita de opciones.
pub fn menu<T>(
    icon: &'static str,
    name: &'static str,
    hint: &'static str,
    look: Look,
    does: T,
) -> Entry<T> {
    Entry::Button { icon, name, key: "", hint, look, tint: None, opens: true, does }
}

const SIDE: f32 = 32.0;
const GAP: f32 = 3.0;
const MARGIN: f32 = 12.0;

/// Lo que deja la barra al pintarse.
pub struct Shown<T> {
    pub pressed: Option<T>,
    /// Dónde quedó cada botón: junto a él se abre su ventanita.
    buttons: Vec<(T, egui::Rect)>,
}

impl<T: PartialEq> Shown<T> {
    pub fn place_of(&self, button: &T) -> Option<egui::Rect> {
        self.buttons.iter().find(|(b, _)| b == button).map(|(_, rect)| *rect)
    }
}

/// Pinta la barra en la esquina superior izquierda de `canvas` y devuelve lo pulsado. Si el
/// lienzo es bajo, los botones pasan a otra columna en vez de salirse.
pub fn show<T: Copy>(
    ctx: &egui::Context,
    canvas: egui::Rect,
    enabled: bool,
    entries: &[Entry<T>],
) -> Shown<T> {
    let mut shown = Shown { pressed: None, buttons: Vec::new() };
    let room = canvas.height() - 2.0 * MARGIN - 12.0;
    egui::Area::new(egui::Id::new("barra de herramientas"))
        .order(egui::Order::Middle)
        .fixed_pos(canvas.left_top() + egui::vec2(MARGIN, MARGIN))
        .show(ctx, |ui| {
            floating_frame(ctx).inner_margin(5.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::splat(GAP);
                ui.horizontal_top(|ui| {
                    for column in columns(entries, room) {
                        ui.vertical(|ui| {
                            for entry in column {
                                paint(ui, entry, enabled, &mut shown);
                            }
                        });
                    }
                });
            });
        });
    shown
}

pub(crate) fn floating_frame(ctx: &egui::Context) -> egui::Frame {
    let p = theme::of(ctx);
    egui::Frame::new()
        .fill(p.raised)
        .stroke(egui::Stroke::new(1.0_f32, p.line))
        .corner_radius(10.0)
        .shadow(egui::Shadow {
            offset: [0, 2],
            blur: 12,
            spread: 0,
            color: egui::Color32::from_black_alpha(70),
        })
}

const POPOVER_WIDTH: f32 = 272.0;

/// La ventanita de opciones de un botón, a su derecha. Sigue abierta mientras se trabaja en el
/// lienzo, para ver el efecto de lo que se toca; `false` = se pidió cerrarla.
pub fn popover(
    ctx: &egui::Context,
    canvas: egui::Rect,
    beside: egui::Rect,
    icon: &str,
    title: &str,
    add: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut open = true;
    let inside = canvas.shrink(MARGIN);
    let tallest = (inside.height() - 60.0).max(80.0);
    egui::Area::new(egui::Id::new(("ventanita", title)))
        .order(egui::Order::Middle)
        .fixed_pos(egui::pos2(beside.right() + 14.0, beside.top() - 5.0))
        .constrain_to(inside)
        .show(ctx, |ui| {
            floating_frame(ctx).inner_margin(10.0).show(ui, |ui| {
                ui.set_width(POPOVER_WIDTH);
                ui.horizontal(|ui| {
                    ui.strong(icons::with_text(icon, title));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        open = !icons::button(ui, icons::REMOVE, "Cerrar", false).clicked();
                    });
                });
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(tallest)
                    // Sin esto la ventanita no crece: egui le ofrece el alto del fotograma anterior.
                    .min_scrolled_height(tallest)
                    .show(ui, add);
            });
        });
    open
}

/// Reparte los botones en columnas que quepan en `room`.
fn columns<T>(entries: &[Entry<T>], room: f32) -> Vec<&[Entry<T>]> {
    let fit = ((room / (SIDE + GAP)) as usize).max(3);
    let mut out = Vec::new();
    let mut rest = entries;
    while rest.len() > fit {
        // Mejor cortar entre grupos que por la mitad de uno.
        let cut = rest[..fit]
            .iter()
            .rposition(|e| matches!(e, Entry::Separator))
            .filter(|&k| k > 0)
            .unwrap_or(fit);
        out.push(&rest[..cut]);
        rest = &rest[cut..];
        if let [Entry::Separator, tail @ ..] = rest {
            rest = tail;
        }
    }
    out.push(rest);
    out
}

fn paint<T: Copy>(ui: &mut egui::Ui, entry: &Entry<T>, enabled: bool, shown: &mut Shown<T>) {
    let p = theme::of(ui.ctx());
    let Entry::Button { icon, name, key, hint, look, tint, opens, does } = entry else {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(SIDE, 5.0), egui::Sense::hover());
        let stroke = egui::Stroke::new(1.0_f32, p.line);
        ui.painter().hline(rect.shrink(4.0).x_range(), rect.center().y, stroke);
        return;
    };
    let label = if key.is_empty() { (*name).to_string() } else { format!("{name} ({key})") };
    let button = ui
        .add_enabled_ui(enabled, |ui| {
            // Una pluma en uso conserva el color de su pliegue: el fondo va suave y el borde lo dice.
            let on = match (look, tint) {
                (Look::InUse, None) => Some((p.accent, p.on_accent)),
                (Look::InUse, Some(ink)) => Some((p.control, *ink)),
                (Look::On, _) => Some((p.control, p.text)),
                _ => None,
            };
            icons::painted_button(ui, icon, &label, on, SIDE, *tint)
        })
        .inner;
    let ring = match (look, tint) {
        (Look::InUse, Some(ink)) => Some(*ink),
        (Look::Waiting, ink) => Some(ink.unwrap_or(p.accent)),
        _ => None,
    };
    if let Some(color) = ring {
        let stroke = egui::Stroke::new(1.5_f32, color);
        ui.painter().rect_stroke(button.rect, 5.0, stroke, egui::StrokeKind::Inside);
    }
    if *look == Look::On {
        let mark = egui::Rect::from_min_size(
            button.rect.left_center() - egui::vec2(0.0, 7.0),
            egui::vec2(3.0, 14.0),
        );
        ui.painter().rect_filled(mark, 1.5, p.accent);
    }
    if *opens {
        // La esquina doblada: aquí hay más opciones.
        let corner = button.rect.right_bottom() - egui::Vec2::splat(3.0);
        let [left, up] = [corner - egui::vec2(6.0, 0.0), corner - egui::vec2(0.0, 6.0)];
        let ear =
            egui::Shape::convex_polygon(vec![corner, left, up], p.text_weak, egui::Stroke::NONE);
        ui.painter().add(ear);
    }
    // Al lado de la barra: debajo taparía los botones que siguen.
    let mut tooltip = egui::Tooltip::for_enabled(&button);
    tooltip.popup = tooltip.popup.align(egui::RectAlign::RIGHT_START).gap(12.0);
    tooltip.show(|ui| {
        ui.strong(label);
        if !hint.is_empty() {
            ui.set_max_width(240.0);
            ui.weak(*hint);
        }
    });
    if button.clicked() {
        shown.pressed = Some(*does);
    }
    shown.buttons.push((*does, button.rect));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holding_space_lends_the_hand_without_losing_the_tool() {
        assert_eq!(Look::of_tool('d', &'d', None), Look::InUse);
        assert_eq!(Look::of_tool('d', &'d', Some(&'h')), Look::Waiting);
        assert_eq!(Look::of_tool('h', &'d', Some(&'h')), Look::InUse);
        assert_eq!(Look::of_tool('s', &'d', Some(&'h')), Look::Idle);
    }

    /// GARANTIZA: la ventanita crece con su contenido (el informe de un cálculo, por ejemplo) y,
    /// si no cabe en el lienzo, se queda dentro y se desplaza.
    #[test]
    fn a_popover_grows_with_its_content_and_stays_on_the_canvas() {
        let ctx = egui::Context::default();
        let canvas = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0));
        let beside = egui::Rect::from_min_size(egui::pos2(18.0, 400.0), egui::Vec2::splat(32.0));
        let height = |rows: usize| {
            let mut seen = egui::Rect::NOTHING;
            for _ in 0..4 {
                crate::confirm::testing::frame(&ctx, vec![], |ctx| {
                    popover(ctx, canvas, beside, "x", "prueba", |ui| {
                        (0..rows).for_each(|i| drop(ui.label(format!("fila {i}"))));
                    });
                    let id = egui::Id::new(("ventanita", "prueba"));
                    seen = ctx.memory(|m| m.area_rect(id)).unwrap_or(seen);
                });
            }
            assert!(canvas.contains_rect(seen), "{rows} filas: {seen}");
            seen.height()
        };
        let (two, twelve, many) = (height(2), height(12), height(200));
        assert!(twelve > two + 100.0, "crece: {two} y {twelve}");
        assert!(many > 500.0, "y aprovecha el lienzo: {many}");
    }

    #[test]
    fn a_low_canvas_splits_the_bar_between_groups() {
        let button = || entry("x", "x", "", "", Look::Idle, ());
        let entries =
            [button(), button(), button(), Entry::Separator, button(), button(), button()];
        assert_eq!(columns(&entries, 1000.0).len(), 1);
        let low = columns(&entries, 5.0 * (SIDE + GAP));
        assert_eq!(low.iter().map(|c| c.len()).collect::<Vec<_>>(), [3, 3]);
        let total: usize = columns(&entries, 10.0).iter().map(|c| c.len()).sum();
        assert!(total >= 6, "ningún botón se pierde");
    }
}
