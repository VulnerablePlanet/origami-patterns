//! Los TEMAS en la ventana de ajustes: la galería y el editor de los que crea el usuario.
//!
//! El editor es otra página de la ventana de ajustes. Enseña primero cinco colores, de los que
//! salen los secundarios; el resto está plegado. Al lado, una vista previa con sus colores.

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

fn chosen(values: &mut Preferences) -> Option<&mut CustomTheme> {
    let ThemeChoice::Custom(id) = values.theme else { return None };
    values.custom.iter_mut().find(|c| c.id == id)
}

/// Vuelve a la galería. Un tema sin nombre no se podría distinguir en ella.
pub(super) fn leave_editor(view: &mut View, values: &mut Preferences) {
    if let Some(theme) = chosen(values).filter(|t| t.name.trim().is_empty()) {
        theme.name = "Mi tema".into();
    }
    view.editing = false;
}

/// El editor del tema propio elegido: los colores a la izquierda y cómo quedan a la derecha.
pub(super) fn editor_page(ui: &mut egui::Ui, view: &mut View, values: &mut Preferences) {
    let Some(theme) = chosen(values) else {
        view.editing = false;
        return;
    };
    let area = ui.available_rect_before_wrap();
    // En una ventana estrecha los colores se quedan con todo el ancho.
    let preview = if area.width() > 560.0 { 330.0 } else { 0.0 };
    let (left, right) = area.split_left_right_at_x(area.right() - preview);
    ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
        ui.add(
            egui::TextEdit::singleline(&mut theme.name)
                .hint_text("Nombre del tema")
                .char_limit(40)
                .desired_width(f32::INFINITY),
        );
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("colores del tema")
            .auto_shrink([false, false])
            .show(ui, |ui| colors(ui, &mut theme.palette));
    });
    if preview > 0.0 {
        paint_preview(ui, right.with_min_x(right.left() + 20.0), &theme.palette);
    }
}

/// La aplicación en pequeño con los colores del tema tal cual, también los que no se leen.
fn paint_preview(ui: &egui::Ui, area: egui::Rect, p: &Palette) {
    let painter = ui.painter_at(area.expand(1.0));
    let font = |size| egui::FontId::proportional(size);
    let line = egui::Stroke::new(1.0_f32, p.line);
    let corner = egui::CornerRadius::same(8);
    painter.rect_filled(area, corner, p.canvas);
    let bar = area.with_max_y(area.top() + 34.0);
    painter.rect_filled(bar, egui::CornerRadius { sw: 0, se: 0, ..corner }, p.panel);
    painter.hline(bar.x_range(), bar.bottom(), line);
    let middle = egui::Align2::CENTER_CENTER;
    painter.text(bar.left_center() + egui::vec2(36.0, 0.0), middle, "Archivo", font(13.0), p.text);
    let tab = egui::Rect::from_center_size(bar.center(), egui::vec2(82.0, 22.0));
    painter.rect_filled(tab, 5.0, p.accent);
    painter.text(tab.center(), middle, "Patrón 2D", font(13.0), p.on_accent);
    // Un panel con textos, un botón y los avisos.
    let panel = area.with_min_y(area.bottom() - 132.0);
    painter.rect_filled(panel, egui::CornerRadius { nw: 0, ne: 0, ..corner }, p.panel);
    painter.hline(panel.x_range(), panel.top(), line);
    let write = |y: f32, text: &str, color| {
        let at = panel.left_top() + egui::vec2(14.0, y);
        painter.text(at, egui::Align2::LEFT_CENTER, text, font(13.0), color);
    };
    write(18.0, "Texto normal", p.text);
    write(38.0, "Texto secundario", p.text_weak);
    write(64.0, "Correcto", p.ok);
    write(84.0, "Aviso", p.warning);
    write(104.0, "Error", p.error);
    for (k, fill) in [p.control, p.control_hover].into_iter().enumerate() {
        let at = panel.right_top() + egui::vec2(-62.0, 28.0 + 34.0 * k as f32);
        let button = egui::Rect::from_center_size(at, egui::vec2(92.0, 26.0));
        painter.rect_filled(button, 5.0, fill);
        painter.text(button.center(), middle, "Botón", font(13.0), p.text);
    }
    // El papel, con su rejilla y cada clase de línea, y un árbol pequeño.
    let free = egui::Rect::from_min_max(bar.left_bottom(), panel.right_top());
    let side = (free.height() - 32.0).min(free.width() * 0.56);
    let sheet = egui::Rect::from_min_size(
        egui::pos2(free.left() + 16.0, free.center().y - side / 2.0),
        egui::Vec2::splat(side),
    );
    painter.rect_filled(sheet, 0.0, p.sheet);
    for k in 1..4 {
        let t = k as f32 / 4.0;
        let grid = egui::Stroke::new(1.0_f32, p.grid);
        painter.hline(sheet.x_range(), egui::lerp(sheet.y_range(), t), grid);
        painter.vline(egui::lerp(sheet.x_range(), t), sheet.y_range(), grid);
    }
    let at = |x: f32, y: f32| sheet.lerp_inside(egui::vec2(x, y));
    for (a, b, color) in [
        (at(0.0, 0.0), at(1.0, 1.0), p.mountain),
        (at(1.0, 0.0), at(0.0, 1.0), p.mountain),
        (at(0.0, 0.5), at(1.0, 0.5), p.valley),
        (at(0.5, 0.0), at(0.5, 0.5), p.selected),
        (at(0.25, 0.75), at(0.5, 1.0), p.cut),
        (at(0.75, 0.75), at(0.5, 1.0), p.reference),
    ] {
        painter.line_segment([a, b], egui::Stroke::new(2.0_f32, color));
    }
    let edge = egui::Stroke::new(1.5_f32, p.sheet_edge);
    painter.rect_stroke(sheet, 0.0, edge, egui::StrokeKind::Inside);
    let trunk = egui::pos2((sheet.right() + free.right()) / 2.0, free.center().y);
    for turn in 0..5 {
        let angle = std::f32::consts::TAU * turn as f32 / 5.0 - std::f32::consts::FRAC_PI_2;
        let tip = trunk + egui::Vec2::angled(angle) * 38.0;
        painter.line_segment([trunk, tip], egui::Stroke::new(2.5_f32, p.bone));
        painter.circle_filled(tip, 4.0, p.tip);
    }
    painter.circle_filled(trunk, 5.0, p.joint);
    painter.rect_stroke(area, corner, line, egui::StrokeKind::Inside);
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
