//! Los TEMAS en la ventana de ajustes: la galería y el editor de los que crea el usuario.
//!
//! El editor enseña primero cinco colores, de los que salen los secundarios; el resto está
//! plegado. Todo se aplica al momento sobre la aplicación, que queda a la vista.

use super::*;
use crate::theme::custom::{self, Group, FIELDS};

/// Las tarjetas de todos los temas y qué hacer con el elegido.
pub(super) fn gallery(
    ui: &mut egui::Ui,
    values: &mut Preferences,
    editing: &mut bool,
    deleting: &mut bool,
) {
    title(ui, "Tema");
    let before = values.theme;
    ui.horizontal_wrapped(|ui| {
        for id in ThemeId::ALL {
            let choice = ThemeChoice::BuiltIn(id);
            if theme_card(ui, id.label(), id.palette(), values.theme == choice).clicked() {
                values.theme = choice;
            }
        }
        for theme in &values.custom {
            let choice = ThemeChoice::Custom(theme.id);
            if theme_card(ui, &theme.name, &theme.palette, values.theme == choice).clicked() {
                values.theme = choice;
            }
        }
    });
    if values.theme != before {
        *deleting = false;
    }
    ui.add_space(4.0);
    let own = match values.theme {
        ThemeChoice::Custom(id) => values.custom.iter().position(|c| c.id == id),
        ThemeChoice::BuiltIn(_) => None,
    };
    ui.horizontal(|ui| match own {
        Some(k) if *deleting => {
            ui.label(format!("¿Eliminar «{}»?", values.custom[k].name));
            if ui.button(icons::with_text(icons::DELETE, "Eliminar")).clicked() {
                // Se queda con el tema de serie que más se le parece: nada salta de oscuro a claro.
                let dark = values.custom.remove(k).palette.dark;
                let next = if dark { ThemeId::Graphite } else { ThemeId::Light };
                values.theme = ThemeChoice::BuiltIn(next);
                *deleting = false;
            }
            if ui.button("Conservar").clicked() {
                *deleting = false;
            }
        }
        _ => {
            if own.is_some() && ui.add(icons::primary(ui, icons::DRAW, "Editar")).clicked() {
                *editing = true;
            }
            let (icon, label) = if own.is_some() {
                (icons::DUPLICATE, "Duplicar")
            } else {
                (icons::ADD, "Crear un tema a partir de este")
            };
            if ui.button(icons::with_text(icon, label)).clicked() {
                create(values);
                *editing = true;
            }
            if own.is_some() && ui.button(icons::with_text(icons::DELETE, "Eliminar")).clicked() {
                *deleting = true;
            }
        }
    });
    ui.weak("Cambia toda la aplicación, también el lienzo. No cambia tus proyectos.");
}

/// Crea un tema con los colores del que está en uso y lo elige.
pub(super) fn create(values: &mut Preferences) {
    let theme = CustomTheme {
        id: uuid::Uuid::new_v4(),
        name: free_name(&values.custom),
        palette: values.palette(),
    };
    values.theme = ThemeChoice::Custom(theme.id);
    values.custom.push(theme);
}

/// «Mi tema», «Mi tema 2»…: el primero sin usar.
fn free_name(themes: &[CustomTheme]) -> String {
    (1..)
        .map(|n| if n == 1 { "Mi tema".to_string() } else { format!("Mi tema {n}") })
        .find(|name| themes.iter().all(|t| t.name != *name))
        .expect("siempre hay un número libre")
}

/// El editor del tema propio elegido; `false` = cerrar los ajustes.
pub(super) fn editor_window(
    ctx: &egui::Context,
    view: &mut View,
    values: &mut Preferences,
) -> bool {
    let ThemeChoice::Custom(id) = values.theme else {
        view.editing = false;
        return true;
    };
    let Some(theme) = values.custom.iter_mut().find(|c| c.id == id) else {
        view.editing = false;
        return true;
    };
    let mut back = false;
    // A la izquierda, pasada la barra de herramientas, y sin oscurecer lo de detrás.
    let area = egui::Modal::default_area(egui::Id::new("editor de temas"))
        .anchor(egui::Align2::LEFT_CENTER, [76.0, 0.0]);
    let height = (ctx.content_rect().height() - 120.0).min(540.0);
    let modal = egui::Modal::new(egui::Id::new("editor de temas"))
        .area(area)
        .backdrop_color(egui::Color32::TRANSPARENT)
        .frame(egui::Frame::window(&ctx.style()))
        .show(ctx, |ui| {
            ui.set_width(330.0_f32.min(ctx.content_rect().width() - 110.0));
            // Alto fijo: que no salte al aparecer un aviso o desplegar los colores.
            ui.set_height(height);
            ui.horizontal(|ui| {
                back = ui.button(icons::with_text(icons::BACK, "Temas")).clicked();
                ui.add(
                    egui::TextEdit::singleline(&mut theme.name)
                        .hint_text("Nombre del tema")
                        .char_limit(40)
                        .desired_width(f32::INFINITY),
                );
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| colors(ui, &mut theme.palette));
        });
    // Un clic fuera es mirar el resultado, no cerrar.
    let outside = modal.backdrop_response.clicked();
    if back || (modal.should_close() && !outside) {
        if theme.name.trim().is_empty() {
            theme.name = "Mi tema".into();
        }
        view.editing = false;
    }
    true
}

fn colors(ui: &mut egui::Ui, palette: &mut Palette) {
    let main = |ui: &mut egui::Ui, palette: &mut Palette| {
        for field in FIELDS.iter().filter(|f| f.main.is_some()) {
            let label = field.main.unwrap_or(field.label);
            if color_row(ui, label, (field.color)(palette)) {
                custom::derive(palette);
            }
        }
    };
    title(ui, "Colores principales");
    main(ui, palette);
    ui.weak("Los botones, las líneas y la rejilla se calculan a partir de estos.");

    let hard = custom::hard_to_read(palette);
    if !hard.is_empty() {
        ui.add_space(8.0);
        let names: Vec<_> = hard.iter().map(|h| h.what).collect();
        let text = format!("Cuesta leer: {}.", names.join(", "));
        ui.colored_label(theme::of(ui.ctx()).warning, icons::with_text(icons::WARNING, &text));
        if ui
            .button("Corregir el contraste")
            .on_hover_text("Aclara u oscurece solo esos colores, lo justo para que se lean")
            .clicked()
        {
            custom::fix_contrast(palette);
        }
    }
    ui.add_space(8.0);
    icons::section(ui, icons::THEME, "Todos los colores", false, |ui| {
        for group in Group::ALL {
            title(ui, group.label());
            for field in FIELDS.iter().filter(|f| f.group == group && f.main.is_none()) {
                color_row(ui, field.label, (field.color)(palette));
            }
        }
    });
    ui.add_space(8.0);
    ui.menu_button(icons::with_text(icons::UNDO, "Volver a los colores de…"), |ui| {
        for id in ThemeId::ALL {
            if ui.button(id.label()).clicked() {
                *palette = *id.palette();
                ui.close();
            }
        }
    });
}

/// Nombre, muestra (abre el selector) y código del color. `true` si cambió.
fn color_row(ui: &mut egui::Ui, label: &str, color: &mut egui::Color32) -> bool {
    let before = *color;
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            hex_field(ui, label, color);
            egui::color_picker::color_edit_button_srgba(
                ui,
                color,
                egui::color_picker::Alpha::Opaque,
            );
        });
    });
    *color != before
}

/// El código `#RRGGBB`, para escribirlo o pegarlo. A medio escribir no cambia nada.
fn hex_field(ui: &mut egui::Ui, label: &str, color: &mut egui::Color32) {
    let id = ui.id().with(("hex", label));
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| custom::to_hex(*color));
    let edit = egui::TextEdit::singleline(&mut text)
        .id(id.with("campo"))
        .font(egui::TextStyle::Monospace)
        .desired_width(64.0);
    let response = ui.add(edit);
    if response.changed() {
        if let Some(typed) = custom::from_hex(&text) {
            *color = typed;
        }
    }
    // Mientras se escribe manda lo escrito; al salir, el color.
    let typing = response.has_focus();
    ui.data_mut(|d| {
        if typing {
            d.insert_temp(id, text);
        } else {
            d.remove::<String>(id);
        }
    });
}

/// Un tema en miniatura: su lienzo, su panel y dos pliegues, con sus colores de verdad.
fn theme_card(ui: &mut egui::Ui, name: &str, p: &Palette, chosen: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(140.0, 108.0), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, chosen, name)
    });
    let now = theme::of(ui.ctx());
    let painter = ui.painter_at(rect);
    let picture = rect.with_max_y(rect.max.y - 26.0).shrink(3.0);
    paint_miniature(&painter, picture, p);
    let (width, color) = if chosen {
        (2.5_f32, now.accent)
    } else if response.hovered() || response.has_focus() {
        (1.5, now.text)
    } else {
        (1.0, now.line)
    };
    let stroke = egui::Stroke::new(width, color);
    painter.rect_stroke(picture, 7.0, stroke, egui::StrokeKind::Outside);
    let label = if chosen { icons::with_text(icons::CHECK, name) } else { name.to_string() };
    let font = egui::TextStyle::Body.resolve(ui.style());
    let mut job = egui::text::LayoutJob::simple_singleline(label, font, now.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 6.0);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let at = egui::pos2(rect.center().x, rect.max.y - 12.0) - galley.size() / 2.0;
    painter.galley(at, galley, now.text);
    response
}

fn paint_miniature(painter: &egui::Painter, area: egui::Rect, p: &Palette) {
    let corner = egui::CornerRadius::same(7);
    painter.rect_filled(area, corner, p.canvas);
    let bar = area.with_max_y(area.top() + 13.0);
    painter.rect_filled(bar, egui::CornerRadius { sw: 0, se: 0, ..corner }, p.panel);
    painter.rect_filled(
        egui::Rect::from_center_size(bar.center(), egui::vec2(30.0, 6.0)),
        3.0,
        p.accent,
    );
    let side = egui::Rect::from_min_max(egui::pos2(area.right() - 38.0, bar.bottom()), area.max);
    painter.rect_filled(side, egui::CornerRadius { nw: 0, sw: 0, ne: 0, ..corner }, p.panel);
    for (k, color) in [p.text, p.text_weak, p.text_weak].into_iter().enumerate() {
        let y = side.top() + 10.0 + 9.0 * k as f32;
        let line = [egui::pos2(side.left() + 7.0, y), egui::pos2(side.right() - 7.0, y)];
        painter.line_segment(line, egui::Stroke::new(2.0_f32, color));
    }
    let middle =
        egui::pos2((area.left() + side.left()) / 2.0, (bar.bottom() + area.bottom()) / 2.0);
    let sheet = egui::Rect::from_center_size(middle, egui::Vec2::splat(52.0));
    let edge = egui::Stroke::new(1.0_f32, p.sheet_edge);
    painter.rect(sheet, 0.0, p.sheet, edge, egui::StrokeKind::Inside);
    let mountain = egui::Stroke::new(1.5_f32, p.mountain);
    let valley = egui::Stroke::new(1.5_f32, p.valley);
    painter.line_segment([sheet.left_top(), sheet.right_bottom()], mountain);
    painter.line_segment([sheet.right_top(), sheet.left_bottom()], mountain);
    painter.line_segment([sheet.left_center(), sheet.right_center()], valley);
}
