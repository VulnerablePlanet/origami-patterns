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
    Entry::Button { icon, name, key, hint, look, tint: None, does }
}

const SIDE: f32 = 32.0;
const GAP: f32 = 3.0;
const MARGIN: f32 = 12.0;

/// Pinta la barra en la esquina superior izquierda de `canvas` y devuelve lo pulsado. Si el
/// lienzo es bajo, los botones pasan a otra columna en vez de salirse.
pub fn show<T: Copy>(
    ctx: &egui::Context,
    canvas: egui::Rect,
    enabled: bool,
    entries: &[Entry<T>],
) -> Option<T> {
    let p = theme::of(ctx);
    let mut pressed = None;
    let room = canvas.height() - 2.0 * MARGIN - 12.0;
    egui::Area::new(egui::Id::new("barra de herramientas"))
        .order(egui::Order::Middle)
        .fixed_pos(canvas.left_top() + egui::vec2(MARGIN, MARGIN))
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(p.raised)
                .stroke(egui::Stroke::new(1.0_f32, p.line))
                .corner_radius(10.0)
                .inner_margin(5.0)
                .shadow(egui::Shadow {
                    offset: [0, 2],
                    blur: 12,
                    spread: 0,
                    color: egui::Color32::from_black_alpha(70),
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::splat(GAP);
                    ui.horizontal_top(|ui| {
                        for column in columns(entries, room) {
                            ui.vertical(|ui| {
                                for entry in column {
                                    if let Some(does) = paint(ui, entry, enabled) {
                                        pressed = Some(does);
                                    }
                                }
                            });
                        }
                    });
                });
        });
    pressed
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

fn paint<T: Copy>(ui: &mut egui::Ui, entry: &Entry<T>, enabled: bool) -> Option<T> {
    let p = theme::of(ui.ctx());
    let Entry::Button { icon, name, key, hint, look, tint, does } = entry else {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(SIDE, 5.0), egui::Sense::hover());
        let stroke = egui::Stroke::new(1.0_f32, p.line);
        ui.painter().hline(rect.shrink(4.0).x_range(), rect.center().y, stroke);
        return None;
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
    button.clicked().then_some(*does)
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
