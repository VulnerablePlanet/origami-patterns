//! El PINTADO de la pantalla de proyectos: egui sobre el estado de `ProjectsScreenRes`.
//! Solo pinta y anota lo pedido (`Intent`); no ejecuta nada.

use super::*;
use crate::editor_panels::{CLOSE_ICON, MORE_ACTIONS_ICON};
use crate::icons;
use crate::keyboard::{grid_move, NavKey, Stop};
use crate::projects_view::visible_range;
use crate::toasts::{Toast, ToastAction};

/// El relleno es OPACO a propósito: por detrás del lienzo de egui sigue la
/// escena 3D del editor, y en la lista de proyectos no debe asomar nada de ella.
pub fn screen_frame(ctx: &egui::Context) -> egui::Frame {
    let mut fill = ctx.style().visuals.panel_fill;
    fill = egui::Color32::from_rgb(fill.r(), fill.g(), fill.b());
    egui::Frame::new().fill(fill).inner_margin(24.0)
}

const CARD_WIDTH: f32 = 220.0;
const CARD_HEIGHT: f32 = 178.0;
const THUMB_HEIGHT: f32 = 112.0;
const GAP: f32 = 12.0;

/// Pinta y anota lo pedido; no ejecuta nada.
pub fn paint_projects(ctx: &egui::Context, state: &mut ProjectsScreenRes, now: UtcMillis) {
    if let Some(problem) = state.root_problem().cloned() {
        paint_root_problem(ctx, state, &problem);
        return;
    }
    let mut requested = Vec::new();
    let mut focused = None;
    egui::CentralPanel::default().frame(screen_frame(ctx)).show(ctx, |ui| match state.view() {
        ListView::Projects => paint_list(ui, state, now, &mut requested, &mut focused),
        ListView::Trash => paint_trash(ui, state, now, &mut requested),
    });
    paint_confirm(ctx, state, &mut requested);
    paint_toasts(ctx, state, &mut requested, |_| true);
    state.focus_card(focused);
    for intent in requested {
        state.request(intent);
    }
}

fn paint_notices(ui: &mut egui::Ui, state: &ProjectsScreenRes, out: &mut Vec<Intent>) {
    for (i, notice) in state.notices().iter().enumerate() {
        ui.horizontal_wrapped(|ui| {
            let color = match notice.level {
                Level::Info => crate::theme::of(ui.ctx()).text,
                Level::Warning => crate::theme::of(ui.ctx()).warning,
                Level::Error => crate::theme::of(ui.ctx()).error,
            };
            ui.colored_label(color, &notice.text);
            if let Some(id) = notice.open {
                if ui.button("Abrir").clicked() {
                    out.push(Intent::Open(id));
                }
            }
            if ui.small_button(CLOSE_ICON).on_hover_text("Cerrar este aviso").clicked() {
                out.push(Intent::DismissNotice(i));
            }
        });
        // El error técnico, plegado: la frase de arriba basta para la mayoría.
        if let Some(details) = &notice.details {
            ui.collapsing("Detalles", |ui| {
                ui.weak(details);
            });
        }
    }
}

/// La lista de proyectos activos.
fn paint_list(
    ui: &mut egui::Ui,
    state: &mut ProjectsScreenRes,
    now: UtcMillis,
    requested: &mut Vec<Intent>,
    focused: &mut Option<ProjectId>,
) {
    let cards = state.cards(now);
    let busy = state.is_busy();
    let focus = std::mem::take(&mut state.focus_pending);
    ui.horizontal(|ui| {
        ui.heading("Tus proyectos");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::button(ui, icons::SETTINGS, "Ajustes (Ctrl+,)", false).clicked() {
                requested.push(Intent::OpenSettings);
            }
        });
    });
    ui.add_space(8.0);
    let has_resume = cards.first().is_some_and(|c| c.kind == CardKind::Resume);
    let mut stop: Option<Stop> = None;
    ui.horizontal(|ui| {
        let new = ui.add_enabled(!busy, icons::primary(ui, icons::ADD, "Nuevo proyecto"));
        if new.has_focus() {
            stop = Some(Stop::NewProject);
        }
        if focus && !has_resume {
            new.request_focus();
        }
        if new.clicked() {
            requested.push(Intent::New);
        }
        ui.weak("Ctrl+N");
        let import =
            ui.add_enabled(!busy, egui::Button::new(icons::with_text(icons::IMPORT, "Importar…")));
        if import.has_focus() {
            stop = Some(Stop::Import);
        }
        if import.clicked() {
            requested.push(Intent::Import);
        }
        // Solo escritorio: la web no tiene carpeta de proyectos que elegir.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let folder = ui.button(icons::with_text(icons::PROJECTS, "Carpeta de proyectos…"));
            if folder.has_focus() {
                stop = Some(Stop::FolderSettings);
            }
            if folder.clicked() {
                requested.push(Intent::OpenFolderSettings);
            }
        }
        let in_trash = state.trash_count();
        let label = if in_trash > 0 { format!("Papelera ({in_trash})") } else { "Papelera".into() };
        let trash = ui.button(icons::with_text(icons::DELETE, &label));
        if trash.has_focus() {
            stop = Some(Stop::Trash);
        }
        if trash.clicked() {
            requested.push(Intent::ShowTrash);
        }
    });
    if let Some(text) = state.importing_text() {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(text);
        });
    }
    ui.add_space(8.0);
    stop = paint_search_and_order(ui, state).or(stop);
    ui.add_space(4.0);
    paint_notices(ui, state, requested);
    ui.separator();
    state.focused_stop = stop;
    if cards.is_empty() {
        ui.add_space(24.0);
        match state.list_message() {
            Some(message) => {
                ui.label(&message);
                if state.query().trim().is_empty() {
                    ui.weak("Crea el primero con «+ Nuevo proyecto».");
                }
            }
            None if state.load_failed() => {
                ui.colored_label(
                    crate::theme::of(ui.ctx()).error,
                    "No se pudo cargar tu lista de proyectos.",
                );
                if ui.button("Reintentar").clicked() {
                    requested.push(Intent::RetryList);
                }
            }
            None => {
                ui.weak("Cargando tus proyectos…");
            }
        }
        return;
    }
    let mut rename_text = state.rename_text().map(str::to_string);
    let rename_focus = std::mem::take(&mut state.rename_focus_pending);
    // La rejilla se pinta a mano para pintar (y pedir miniaturas de) solo lo que se
    // ve: con cientos de proyectos no se tocan los que quedan fuera de pantalla.
    let cols = (((ui.available_width() + GAP) / (CARD_WIDTH + GAP)).floor() as usize).max(1);
    let row_height = CARD_HEIGHT + GAP;
    let rows = cards.len().div_ceil(cols);
    let mut wanted = 0..0;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show_viewport(ui, |ui, viewport| {
        ui.set_min_height(rows as f32 * row_height);
        let origin = ui.min_rect().min;
        let (top, height) = (viewport.min.y, viewport.height());
        let painted = visible_range(cards.len(), cols, row_height, top, height, 0.0);
        // Una pantalla de margen por arriba y por abajo para las miniaturas.
        wanted = visible_range(cards.len(), cols, row_height, top, height, height);
        let rect_of = |index: usize| {
            let (row, col) = (index / cols, index % cols);
            let offset = egui::vec2(col as f32 * (CARD_WIDTH + GAP), row as f32 * row_height);
            egui::Rect::from_min_size(origin + offset, egui::vec2(CARD_WIDTH, CARD_HEIGHT))
        };
        // La tarjeta a la que hay que dar el foco (flechas, o tras eliminar la que lo
        // tenía). Si aún no está pintada, se desplaza hasta ella y entra el próximo
        // fotograma.
        let target = state.focus_target().and_then(|id| cards.iter().position(|c| c.id == id));
        match target {
            Some(i) if !painted.contains(&i) => ui.scroll_to_rect(rect_of(i), None),
            Some(_) => {}
            None => state.focus_target = None,
        }
        for index in painted {
            let card = &cards[index];
            let rect = rect_of(index);
            let focus_here = target == Some(index);
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                match (&mut rename_text, card.renaming) {
                    (Some(text), true) => paint_rename(ui, text, rename_focus, requested),
                    _ => {
                        let thumb = thumb_for(ui.ctx(), state, card.id);
                        paint_card(ui, card, &thumb, busy, focus, focus_here, requested, focused);
                    }
                }
            });
            if focus_here {
                ui.scroll_to_rect(rect, None);
                state.focus_target = None;
            }
        }
        // Flechas, Inicio y Fin: se mueven por la cuadrícula desde la tarjeta con foco.
        if let (Some(id), Some(key)) = (*focused, nav_key(ui)) {
            if let Some(from) = cards.iter().position(|c| c.id == id) {
                let to = grid_move(from, cards.len(), cols, key);
                if to != from {
                    requested.push(Intent::FocusCard(cards[to].id));
                }
            }
        }
    });
    if let Some(id) = *focused {
        if let Some(i) = cards.iter().position(|c| c.id == id) {
            state.focused_stop = Some(Stop::Card(i));
        }
    }
    state.set_viewport(wanted);
    if let Some(text) = rename_text {
        state.set_rename_text(&text);
    }
}

/// Lo que se pinta en el hueco de la miniatura.
enum ThumbPaint {
    Image {
        id: egui::TextureId,
        size: egui::Vec2,
    },
    /// Aún no hay (o no existe): un papel.
    Paper,
}

/// La textura de la miniatura de `id`, subiéndola a la GPU la primera vez.
fn thumb_for(ctx: &egui::Context, state: &mut ProjectsScreenRes, id: ProjectId) -> ThumbPaint {
    if state.thumb_texture(id).is_none() {
        if let Some(thumb) = state.thumb_image(id) {
            let size = [thumb.width as usize, thumb.height as usize];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, &thumb.rgba);
            let handle = ctx.load_texture(
                format!("miniatura-{}", id.as_dir_name()),
                image,
                egui::TextureOptions::LINEAR,
            );
            state.set_thumb_texture(id, handle);
        }
    }
    match (state.thumb_texture(id), state.thumb_image(id)) {
        (Some(texture), Some(thumb)) => ThumbPaint::Image {
            id: texture.id(),
            size: egui::vec2(thumb.width as f32, thumb.height as f32),
        },
        _ => ThumbPaint::Paper,
    }
}

/// El cuadro de búsqueda (filtra al escribir) y el selector de orden.
/// Devuelve qué puesto de la fila tiene el foco, si alguno.
fn paint_search_and_order(ui: &mut egui::Ui, state: &mut ProjectsScreenRes) -> Option<Stop> {
    use crate::projects_view::SortOrder;
    let mut stop = None;
    ui.horizontal(|ui| {
        let mut query = state.query().to_string();
        let search = egui::TextEdit::singleline(&mut query)
            .hint_text("Buscar proyectos…")
            .desired_width(240.0);
        let response = ui.add(search);
        if std::mem::take(&mut state.search_focus_pending) {
            response.request_focus();
        }
        if response.has_focus() {
            stop = Some(Stop::Search);
        }
        if response.changed() {
            state.set_query(&query);
        }
        let mut order = state.order();
        let combo = egui::ComboBox::from_id_salt("orden_de_proyectos")
            .selected_text(order.label())
            .show_ui(ui, |ui| {
                for option in SortOrder::ALL {
                    ui.selectable_value(&mut order, option, option.label());
                }
            });
        if combo.response.has_focus() {
            stop = Some(Stop::Sort);
        }
        if order != state.order() {
            state.request(Intent::SetOrder(order));
        }
    });
    stop
}

/// El cuadro de texto que sustituye a la tarjeta mientras se renombra. Enter o
/// perder el foco confirman; Escape cancela (y se mira primero: Escape también
/// quita el foco).
fn paint_rename(ui: &mut egui::Ui, text: &mut String, focus: bool, out: &mut Vec<Intent>) {
    let edit = egui::TextEdit::singleline(text)
        .char_limit(crate::rename::NAME_LIMIT)
        .desired_width(CARD_WIDTH)
        .margin(egui::vec2(8.0, 8.0));
    let response = ui.add_sized(egui::vec2(CARD_WIDTH, CARD_HEIGHT), edit);
    if focus {
        response.request_focus();
    }
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        out.push(Intent::RenameCancel);
    } else if response.lost_focus() {
        out.push(Intent::RenameConfirm);
    }
}

/// La tecla de movimiento por la cuadrícula pulsada en este fotograma (la consume).
fn nav_key(ui: &egui::Ui) -> Option<NavKey> {
    const KEYS: [(egui::Key, NavKey); 6] = [
        (egui::Key::ArrowLeft, NavKey::Left),
        (egui::Key::ArrowRight, NavKey::Right),
        (egui::Key::ArrowUp, NavKey::Up),
        (egui::Key::ArrowDown, NavKey::Down),
        (egui::Key::Home, NavKey::Home),
        (egui::Key::End, NavKey::End),
    ];
    ui.input_mut(|i| {
        KEYS.iter()
            .find_map(|(key, nav)| i.consume_key(egui::Modifiers::NONE, *key).then_some(*nav))
    })
}

/// El texto de la insignia de un proyecto que otra ventana tiene abierto.
const BADGE_OTHER_WINDOW: &str = "Abierto en otra ventana";

/// Una insignia (píldora con fondo) en `pos`, sobre la miniatura: su propia línea, que
/// nunca compite con la fecha por el ancho de la tarjeta.
fn paint_badge(painter: &egui::Painter, pos: egui::Pos2, text: &str) {
    let galley = painter.layout_no_wrap(
        text.to_string(),
        egui::FontId::proportional(11.0),
        egui::Color32::WHITE,
    );
    let rect = egui::Rect::from_min_size(pos, galley.size() + egui::vec2(12.0, 4.0));
    painter.rect_filled(rect, 8.0, egui::Color32::from_rgba_unmultiplied(40, 40, 40, 215));
    painter.galley(rect.min + egui::vec2(6.0, 2.0), galley, egui::Color32::WHITE);
}

/// Una tarjeta: miniatura arriba, nombre y fecha debajo. Clic o Enter abren; doble
/// clic sobre el nombre lo renombra; «⋯» y el botón derecho dan las demás acciones.
#[allow(clippy::too_many_arguments)]
fn paint_card(
    ui: &mut egui::Ui,
    card: &Card,
    thumb: &ThumbPaint,
    busy: bool,
    focus: bool,
    focus_here: bool,
    out: &mut Vec<Intent>,
    focused: &mut Option<ProjectId>,
) {
    let mut title = card.name.clone();
    if card.kind == CardKind::Resume {
        title = format!("Reanudar · {title}");
    }
    let mut detail = card.when.clone();
    if card.damaged.is_some() {
        detail.push_str(" · Dañado");
    }
    if card.opening {
        detail = "Abriendo…".to_string();
    }
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(CARD_WIDTH, CARD_HEIGHT), egui::Sense::click());
    response.widget_info(|| {
        let other = if card.locked_elsewhere { ". Abierto en otra ventana" } else { "" };
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            !busy,
            format!("{title}. {detail}{other}"),
        )
    });
    if (focus && card.kind == CardKind::Resume) || focus_here {
        response.request_focus();
    }
    if response.has_focus() {
        *focused = Some(card.id);
        // Las flechas son de la cuadrícula (las gestiona `paint_list`), no del foco de egui.
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            );
        });
    }
    if response.clicked() && !busy {
        out.push(Intent::Open(card.id));
    }

    let visuals = ui.visuals().clone();
    let painter = ui.painter();
    let fill =
        if response.hovered() { visuals.widgets.hovered.bg_fill } else { visuals.faint_bg_color };
    painter.rect_filled(rect, 6.0, fill);
    if card.highlighted {
        let stroke = egui::Stroke::new(2.0_f32, crate::theme::of(ui.ctx()).accent);
        painter.rect_stroke(rect, 6.0, stroke, egui::StrokeKind::Inside);
    }
    if response.has_focus() {
        painter.rect_stroke(rect, 6.0, visuals.selection.stroke, egui::StrokeKind::Outside);
    }
    let thumb_rect = egui::Rect::from_min_size(
        rect.min + egui::vec2(8.0, 8.0),
        egui::vec2(CARD_WIDTH - 16.0, THUMB_HEIGHT),
    );
    match &card.damaged {
        Some(reason) => paint_damaged_body(painter, thumb_rect, reason),
        None => paint_thumb(painter, thumb_rect, thumb),
    }
    if card.locked_elsewhere {
        paint_badge(painter, thumb_rect.left_top() + egui::vec2(6.0, 6.0), BADGE_OTHER_WINDOW);
    }
    let name_rect = egui::Rect::from_min_size(
        rect.min + egui::vec2(8.0, THUMB_HEIGHT + 14.0),
        egui::vec2(CARD_WIDTH - 16.0, 20.0),
    );
    painter.with_clip_rect(name_rect).text(
        name_rect.left_center(),
        egui::Align2::LEFT_CENTER,
        &title,
        egui::FontId::proportional(15.0),
        visuals.text_color(),
    );
    let detail_rect = egui::Rect::from_min_size(
        name_rect.left_bottom() + egui::vec2(0.0, 2.0),
        egui::vec2(CARD_WIDTH - 16.0, 16.0),
    );
    painter.with_clip_rect(detail_rect).text(
        detail_rect.left_center(),
        egui::Align2::LEFT_CENTER,
        &detail,
        egui::FontId::proportional(12.0),
        visuals.weak_text_color(),
    );
    // Doble clic sobre el nombre: renombrar. Un clic solo no hace nada (abrir es de
    // la tarjeta); por eso el nombre es una zona aparte, encima de la tarjeta.
    if card.damaged.is_none() {
        let name = ui.interact(name_rect, response.id.with("nombre"), egui::Sense::click());
        if name.on_hover_text("Doble clic para cambiar el nombre").double_clicked() {
            out.push(Intent::BeginRename(card.id));
        }
    }
    // Las mismas acciones con el botón derecho y con «⋯».
    response.context_menu(|ui| card_menu(ui, card, out));
    let menu_rect = egui::Rect::from_min_size(
        egui::pos2(rect.max.x - 36.0, rect.min.y + 10.0),
        egui::vec2(28.0, 24.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(menu_rect), |ui| {
        ui.menu_button(MORE_ACTIONS_ICON, |ui| card_menu(ui, card, out))
            .response
            .on_hover_text("Más acciones");
    });
    // Un proyecto dañado no se abre: su fila ofrece lo único que tiene sentido hacer.
    if card.damaged.is_some() {
        let rows = egui::Rect::from_min_size(
            rect.min + egui::vec2(8.0, THUMB_HEIGHT - 18.0),
            egui::vec2(CARD_WIDTH - 16.0, 24.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(rows), |ui| {
            ui.horizontal(|ui| {
                for action in card.row_actions() {
                    if ui.small_button(action.label()).clicked() {
                        out.push(match action {
                            RowAction::ExportRaw => Intent::Export(card.id),
                            RowAction::Delete => Intent::Delete(card.id),
                        });
                    }
                }
            });
        });
    }
}

/// El hueco de la miniatura de un proyecto dañado: el error, a la vista y sin diálogo.
fn paint_damaged_body(painter: &egui::Painter, area: egui::Rect, reason: &str) {
    painter.rect_filled(area, 4.0, crate::theme::of(painter.ctx()).raised);
    let galley = painter.layout(
        format!("No se puede abrir: {reason}"),
        egui::FontId::proportional(12.0),
        crate::theme::of(painter.ctx()).error,
        area.width() - 12.0,
    );
    painter.with_clip_rect(area).galley(
        area.min + egui::vec2(6.0, 4.0),
        galley,
        crate::theme::of(painter.ctx()).error,
    );
}

/// El hueco de la miniatura: la imagen ajustada, o un papel mientras no hay.
fn paint_thumb(painter: &egui::Painter, area: egui::Rect, thumb: &ThumbPaint) {
    match thumb {
        ThumbPaint::Image { id, size } => {
            let scale = (area.width() / size.x).min(area.height() / size.y);
            let fitted = egui::Rect::from_center_size(area.center(), *size * scale);
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(*id, fitted, uv, egui::Color32::WHITE);
        }
        ThumbPaint::Paper => {
            let side = area.height().min(area.width()) - 10.0;
            let sheet = egui::Rect::from_center_size(area.center(), egui::vec2(side, side));
            painter.rect_filled(sheet, 2.0, egui::Color32::from_rgb(245, 242, 235));
            let line = egui::Stroke::new(1.0_f32, egui::Color32::from_gray(190));
            painter.rect_stroke(sheet, 2.0, line, egui::StrokeKind::Inside);
            painter.line_segment([sheet.right_top(), sheet.left_bottom()], line);
            painter.text(
                sheet.center_bottom() - egui::vec2(0.0, 6.0),
                egui::Align2::CENTER_BOTTOM,
                "papel",
                egui::FontId::proportional(11.0),
                egui::Color32::from_gray(140),
            );
        }
    }
}

/// Las acciones de una tarjeta (menú «⋯»).
fn card_menu(ui: &mut egui::Ui, card: &Card, out: &mut Vec<Intent>) {
    if card.damaged.is_none() && ui.button("Renombrar").clicked() {
        out.push(Intent::BeginRename(card.id));
        ui.close();
    }
    if card.damaged.is_none() && ui.button("Exportar…").clicked() {
        out.push(Intent::Export(card.id));
        ui.close();
    }
    if ui.button("Eliminar").clicked() {
        out.push(Intent::Delete(card.id));
        ui.close();
    }
}

/// La vista «Papelera»: cada proyecto con los días que le quedan.
fn paint_trash(
    ui: &mut egui::Ui,
    state: &mut ProjectsScreenRes,
    now: UtcMillis,
    requested: &mut Vec<Intent>,
) {
    let rows = state.trash_rows(now);
    ui.heading("Papelera");
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        if ui.button("‹ Proyectos").clicked() {
            requested.push(Intent::ShowProjects);
        }
        if !rows.is_empty() && ui.button("Vaciar la papelera").clicked() {
            requested.push(Intent::AskEmptyTrash);
        }
    });
    ui.weak("Los proyectos eliminados se conservan 30 días y después se borran.");
    ui.add_space(8.0);
    paint_notices(ui, state, requested);
    ui.separator();
    if rows.is_empty() {
        ui.add_space(24.0);
        ui.label("La papelera está vacía");
        return;
    }
    egui::ScrollArea::vertical().show(ui, |ui| {
        for row in &rows {
            ui.horizontal(|ui| {
                ui.strong(&row.name);
                let color = if row.days_left == 0 {
                    crate::theme::of(ui.ctx()).warning
                } else {
                    crate::theme::of(ui.ctx()).text_weak
                };
                ui.colored_label(color, &row.label);
                if ui.button("Restaurar").clicked() {
                    requested.push(Intent::Restore(row.id));
                }
                if ui.button("Exportar").clicked() {
                    requested.push(Intent::Export(row.id));
                }
                if ui.button("Eliminar definitivamente").clicked() {
                    requested.push(Intent::AskPurge(row.id));
                }
            });
        }
    });
}

/// La pregunta antes de borrar para siempre. «Cancelar» es lo que tiene el foco y
/// Escape también cancela: lo irreversible nunca es la salida por accidente.
fn paint_confirm(ctx: &egui::Context, state: &ProjectsScreenRes, out: &mut Vec<Intent>) {
    let Some(confirm) = state.confirming() else { return };
    let text = confirm.text();
    egui::Window::new("Confirmar")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.label(text);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let cancel = ui.button("Cancelar");
                if cancel.clicked() {
                    out.push(Intent::ConfirmNo);
                }
                if !ctx.memory(|m| m.focused().is_some()) {
                    cancel.request_focus();
                }
                if ui.button("Eliminar para siempre").clicked() {
                    out.push(Intent::ConfirmYes);
                }
            });
        });
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        out.push(Intent::ConfirmNo);
    }
}

/// En el EDITOR solo se pinta lo que el usuario puso en marcha con «Actualizar ahora»: el progreso (con
/// su «Cancelar») y el error. La aplicación va a cerrarse cuando termine; tiene que verse también si
/// mientras tanto abrió un proyecto. Los demás avisos siguen siendo de la lista.
pub fn paint_update_toasts(ctx: &egui::Context, state: &mut ProjectsScreenRes) {
    let mut requested = Vec::new();
    paint_toasts(ctx, state, &mut requested, |toast| {
        matches!(
            toast.action,
            Some(ToastAction::UpdateProgress { .. } | ToastAction::UpdateFailed { .. })
        )
    });
    for intent in requested {
        state.request(intent);
    }
}

/// Los avisos con acciones, abajo a la derecha. Los que tienen el cursor o el
/// foco encima se anotan para que su cuenta atrás se detenga.
/// `visible`: cuáles se pintan en esta pantalla.
fn paint_toasts(
    ctx: &egui::Context,
    state: &mut ProjectsScreenRes,
    out: &mut Vec<Intent>,
    visible: fn(&Toast) -> bool,
) {
    if !state.toasts.items().iter().any(visible) {
        state.hold_toasts(Vec::new());
        return;
    }
    let mut held = Vec::new();
    egui::Area::new(egui::Id::new("projects_toasts"))
        .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -16.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            for toast in state.toasts.items().iter().filter(|t| visible(t)) {
                let frame = egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(&toast.text);
                        match &toast.action {
                            Some(ToastAction::Undo(_)) => {
                                let undo = ui.button("Deshacer");
                                if undo.clicked() {
                                    out.push(Intent::UndoToast(toast.id));
                                }
                                if undo.has_focus() {
                                    held.push(toast.id);
                                }
                            }
                            Some(ToastAction::Update { page, install, .. }) => {
                                let mut buttons = Vec::new();
                                if *install {
                                    let now = ui.button("Actualizar ahora");
                                    if now.clicked() {
                                        out.push(Intent::UpdateInstall(toast.id));
                                    }
                                    buttons.push(now);
                                }
                                if page.is_some() {
                                    let open = ui.button("Ver la versión");
                                    if open.clicked() {
                                        out.push(Intent::UpdateOpen(toast.id));
                                    }
                                    buttons.push(open);
                                }
                                let dismiss = ui.button("No avisar de esta");
                                if dismiss.clicked() {
                                    out.push(Intent::UpdateDismiss(toast.id));
                                }
                                buttons.push(dismiss);
                                if buttons.iter().any(|b| b.has_focus()) {
                                    held.push(toast.id);
                                }
                            }
                            Some(ToastAction::UpdateProgress { .. }) => {
                                let cancel = ui.button("Cancelar");
                                if cancel.clicked() {
                                    out.push(Intent::UpdateCancel(toast.id));
                                }
                                if cancel.has_focus() {
                                    held.push(toast.id);
                                }
                            }
                            Some(ToastAction::UpdateFailed { page, .. }) => {
                                let retry = ui.button("Reintentar");
                                if retry.clicked() {
                                    out.push(Intent::UpdateInstall(toast.id));
                                }
                                let mut focused = retry.has_focus();
                                if page.is_some() {
                                    let open = ui.button("Ver la versión");
                                    if open.clicked() {
                                        out.push(Intent::UpdateOpen(toast.id));
                                    }
                                    focused |= open.has_focus();
                                }
                                if focused {
                                    held.push(toast.id);
                                }
                            }
                            None => {}
                        }
                        if ui.small_button(CLOSE_ICON).on_hover_text("Cerrar").clicked() {
                            out.push(Intent::DismissToast(toast.id));
                        }
                    });
                });
                if frame.response.contains_pointer() && !held.contains(&toast.id) {
                    held.push(toast.id);
                }
            }
        });
    state.hold_toasts(held);
}

/// «No se encuentra tu carpeta de proyectos»: ni lista ni «Nuevo proyecto» (no hay
/// dónde guardar), solo las salidas. La de por defecto la elige el usuario; nunca se
/// salta sola.
fn paint_root_problem(ctx: &egui::Context, state: &mut ProjectsScreenRes, problem: &RootProblem) {
    let mut choice = None;
    egui::CentralPanel::default().frame(screen_frame(ctx)).show(ctx, |ui| {
        ui.heading("No se encuentra tu carpeta de proyectos");
        ui.add_space(8.0);
        ui.label(&problem.message);
        if let Some(note) = state.root_note() {
            ui.colored_label(crate::theme::of(ui.ctx()).warning, note);
        }
        ui.add_space(4.0);
        egui::CollapsingHeader::new("Detalles").show(ui, |ui| {
            ui.weak(&problem.detail);
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if problem.can_retry && ui.button("Reintentar").clicked() {
                choice = Some(RootChoice::Retry);
            }
            // Elegir otra carpeta: solo escritorio (la web no tiene carpeta que elegir).
            #[cfg(not(target_arch = "wasm32"))]
            if ui.button("Elegir otra carpeta…").clicked() {
                choice = Some(RootChoice::ChooseOther);
            }
            if let Some(dir) = &problem.default_dir {
                let label = format!("Usar la carpeta por defecto ({})", dir.display());
                if ui.button(label).clicked() {
                    choice = Some(RootChoice::UseDefault);
                }
            }
        });
    });
    if let Some(choice) = choice {
        state.choose_root(choice);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{client, existing, listed, pump};
    use super::*;

    /// Todo el texto que una pasada de egui dejó pintado (nombres, botones, avisos).
    fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        shapes.iter().for_each(|s| walk(&s.shape, &mut out));
        out
    }

    /// Pinta DOS fotogramas (el primero no conoce los tamaños) y devuelve el texto.
    fn pintado(state: &mut ProjectsScreenRes) -> Vec<String> {
        let ctx = egui::Context::default();
        let mut out = Vec::new();
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(pantalla), ..Default::default() };
            let full = ctx.run(input, |ctx| {
                paint_projects(ctx, state, UtcMillis(0));
            });
            out = texts(&full.shapes);
        }
        out
    }

    fn contiene(textos: &[String], parte: &str) -> bool {
        textos.iter().any(|t| t.contains(parte))
    }

    /// Spec «aviso largo con ajuste de línea»: con 400 px disponibles el texto baja de
    /// línea y NINGUNO de los textos del aviso (ni «Abrir» ni «×») pasa de los 400 px.
    #[test]
    fn la_lista_de_avisos_cabe_en_400_px_con_ajuste_de_linea() {
        fn derechas(shape: &egui::Shape, out: &mut Vec<(String, f32)>) {
            match shape {
                egui::Shape::Text(t) => {
                    out.push((t.galley.text().to_string(), t.visual_bounding_rect().right()))
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| derechas(s, out)),
                _ => {}
            }
        }
        let mut state = ProjectsScreenRes::default();
        let largo: String =
            "Aviso largo con muchas palabras ".repeat(10).chars().take(300).collect();
        let id = ProjectId::parse("0190a1b2-c3d4-4e5f-8a9b-0c1d2e3f4a5b").unwrap();
        state.push_notice(Level::Info, largo, Some(id));
        let ctx = egui::Context::default();
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0));
        let mut textos = Vec::new();
        for _ in 0..3 {
            textos.clear();
            let input = egui::RawInput { screen_rect: Some(pantalla), ..Default::default() };
            let full = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::new()).show(ctx, |ui| {
                    paint_notices(ui, &state, &mut Vec::new());
                });
            });
            full.shapes.iter().for_each(|s| derechas(&s.shape, &mut textos));
        }
        assert!(textos.iter().any(|(t, _)| t.starts_with("Aviso largo")), "{textos:?}");
        assert!(textos.iter().any(|(t, _)| t == "Abrir"), "{textos:?}");
        for (texto, derecha) in &textos {
            assert!(*derecha <= 400.0, "«{texto}» llega a {derecha} px de 400");
        }
    }

    /// LOW 1 (L19c): «Abierto en otra ventana» no se pega a la fecha (juntos medían
    /// 242 px y la tarjeta da 204): va aparte, como insignia, y NINGÚN texto de la
    /// tarjeta es más ancho que el espacio que tiene.
    #[test]
    fn la_insignia_de_otra_ventana_no_se_recorta() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        state.projects[0].locked_elsewhere = true;
        let ctx = egui::Context::default();
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
        let mut anchos: Vec<(String, f32)> = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(pantalla), ..Default::default() };
            let full = ctx.run(input, |ctx| paint_projects(ctx, &mut state, UtcMillis(0)));
            anchos.clear();
            fn walk(shape: &egui::Shape, out: &mut Vec<(String, f32)>) {
                match shape {
                    egui::Shape::Text(t) => {
                        out.push((t.galley.text().to_string(), t.galley.size().x))
                    }
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                    _ => {}
                }
            }
            full.shapes.iter().for_each(|s| walk(&s.shape, &mut anchos));
        }
        let insignia = anchos.iter().find(|(t, _)| t.contains("otra ventana")).expect("insignia");
        assert!(
            !insignia.0.contains("hace") && !insignia.0.contains("ahora"),
            "aparte de la fecha"
        );
        for (texto, ancho) in
            anchos.iter().filter(|(t, _)| t.contains("otra ventana") || t.contains("hace"))
        {
            assert!(*ancho <= CARD_WIDTH - 16.0, "«{texto}» mide {ancho} y no cabe en la tarjeta");
        }
    }

    /// LOW 2: mientras se importa, la lista lo dice.
    #[test]
    fn la_lista_dice_que_esta_importando() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        listed(&mut state, &mut c);
        state.batches.insert(1, ImportBatch { pending: 3, ..Default::default() });
        let t = pintado(&mut state);
        assert!(contiene(&t, "Importando 3 archivos…"), "{t:?}");
        state.batches.clear();
        let t = pintado(&mut state);
        assert!(!contiene(&t, "Importando"), "{t:?}");
    }
    #[test]
    fn la_lista_ofrece_ir_a_la_papelera_y_enseña_los_proyectos() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        let t = pintado(&mut state);
        assert!(contiene(&t, "Grulla"), "{t:?}");
        assert!(contiene(&t, "Papelera"), "{t:?}");
        assert!(!contiene(&t, "Restaurar"), "esto es la lista, no la papelera");
    }

    #[test]
    fn tras_eliminar_el_aviso_ofrece_deshacer() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let id = existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        state.delete_project(id, &mut c);
        pump(&mut state, &mut c);
        let t = pintado(&mut state);
        assert!(contiene(&t, "Se eliminó «Grulla»"), "{t:?}");
        assert!(contiene(&t, "Deshacer"), "{t:?}");
    }

    #[test]
    fn la_papelera_enseña_cada_proyecto_con_sus_acciones() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let id = existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        state.delete_project(id, &mut c);
        pump(&mut state, &mut c);
        state.show_trash(&mut c);
        pump(&mut state, &mut c);
        let t = pintado(&mut state);
        for esperado in
            ["Grulla", "Se elimina en 30 días", "Restaurar", "Exportar", "Eliminar definitivamente"]
        {
            assert!(contiene(&t, esperado), "falta «{esperado}»: {t:?}");
        }
        assert!(contiene(&t, "Vaciar la papelera"), "{t:?}");
    }

    #[test]
    fn una_papelera_sin_nada_lo_dice() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        listed(&mut state, &mut c);
        state.show_trash(&mut c);
        pump(&mut state, &mut c);
        let t = pintado(&mut state);
        assert!(contiene(&t, "La papelera está vacía"), "{t:?}");
        assert!(!contiene(&t, "Vaciar la papelera"), "nada que vaciar");
    }

    #[test]
    fn la_confirmacion_de_borrado_definitivo_se_pinta_con_cancelar() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let id = existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        state.delete_project(id, &mut c);
        pump(&mut state, &mut c);
        state.show_trash(&mut c);
        pump(&mut state, &mut c);
        state.ask_purge(id);
        let t = pintado(&mut state);
        assert!(contiene(&t, "para siempre"), "{t:?}");
        assert!(contiene(&t, "Cancelar"), "{t:?}");
        assert!(contiene(&t, "Grulla"), "{t:?}");
    }

    /// Con el cursor sobre el aviso, el pintado lo anota como retenido (y por tanto
    /// su «Deshacer» no caduca mientras se lee).
    #[test]
    fn el_cursor_sobre_un_aviso_lo_retiene() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let id = existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        state.delete_project(id, &mut c);
        pump(&mut state, &mut c);
        let ctx = egui::Context::default();
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        for hover in [false, true, true] {
            let mut input = egui::RawInput { screen_rect: Some(pantalla), ..Default::default() };
            if hover {
                input.events.push(egui::Event::PointerMoved(egui::pos2(770.0, 580.0)));
            }
            let _ = ctx.run(input, |ctx| paint_projects(ctx, &mut state, UtcMillis(0)));
            if !hover {
                assert!(state.toasts_held.is_empty(), "sin cursor no se retiene");
            }
        }
        assert_eq!(state.toasts_held.len(), 1, "con el cursor encima se retiene");
    }

    // ---- Renombrado en línea (T15.4) ----

    fn frame_con(ctx: &egui::Context, state: &mut ProjectsScreenRes, events: Vec<egui::Event>) {
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let input = egui::RawInput { screen_rect: Some(pantalla), events, ..Default::default() };
        let _ = ctx.run(input, |ctx| paint_projects(ctx, state, UtcMillis(0)));
    }

    fn tecla(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    fn renombrando() -> (ProjectsScreenRes, ProjectId) {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let id = existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        assert!(state.begin_rename(id));
        (state, id)
    }

    #[test]
    fn al_renombrar_la_tarjeta_enseña_un_cuadro_de_texto_con_lo_escrito_y_el_foco() {
        let (mut state, _) = renombrando();
        state.set_rename_text("Garza nueva");
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame_con(&ctx, &mut state, vec![]);
        }
        let full = ctx.run(egui::RawInput::default(), |ctx| {
            paint_projects(ctx, &mut state, UtcMillis(0));
        });
        assert!(contiene(&texts(&full.shapes), "Garza nueva"));
        assert!(ctx.memory(|m| m.focused().is_some()), "el cuadro de texto tiene el foco");
    }

    #[test]
    fn enter_confirma_y_escape_cancela() {
        for (key, esperado) in
            [(egui::Key::Enter, Intent::RenameConfirm), (egui::Key::Escape, Intent::RenameCancel)]
        {
            let (mut state, _) = renombrando();
            let ctx = egui::Context::default();
            for _ in 0..3 {
                frame_con(&ctx, &mut state, vec![]);
            }
            assert!(state.take_intents().is_empty(), "sin pulsar nada no se pide nada");
            frame_con(&ctx, &mut state, vec![tecla(key)]);
            assert_eq!(state.take_intents(), vec![esperado], "{key:?}");
        }
    }

    // ---- Búsqueda y orden (T16.1 / T16.2) ----

    #[test]
    fn la_lista_ofrece_buscar_y_elegir_el_orden() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        let t = pintado(&mut state);
        assert!(contiene(&t, "Buscar proyectos"), "{t:?}");
        assert!(contiene(&t, "Más recientes"), "el orden actual: {t:?}");
    }

    #[test]
    fn una_busqueda_sin_resultados_enseña_el_mensaje_y_no_las_tarjetas() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        state.set_query("zzz");
        let t = pintado(&mut state);
        assert!(contiene(&t, "Ningún proyecto coincide con «zzz»"), "{t:?}");
        assert!(!contiene(&t, "Grulla\n"), "la tarjeta no se pinta: {t:?}");
    }

    #[test]
    fn el_orden_elegido_se_ve_en_el_selector() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        state.set_order(crate::projects_view::SortOrder::Name, &mut c);
        let t = pintado(&mut state);
        assert!(contiene(&t, "Nombre"), "{t:?}");
    }

    // ---- Miniaturas (T16.3) ----

    #[test]
    fn el_pintado_anota_el_recorte_visible_y_sin_miniatura_se_pinta_el_papel() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        let t = pintado(&mut state);
        assert!(!state.viewport.is_empty(), "el pintado dijo qué tarjetas se ven");
        assert!(contiene(&t, "papel"), "marcador mientras no hay miniatura: {t:?}");
    }

    #[test]
    fn con_la_miniatura_llegada_se_sube_una_textura_y_no_se_pinta_el_papel() {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let id = existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        pintado(&mut state);
        assert_eq!(state.request_thumbs(&mut c), 1);
        pump(&mut state, &mut c);
        assert!(state.thumb_image(id).is_some());
        let t = pintado(&mut state);
        assert!(state.thumb_texture(id).is_some(), "textura subida");
        assert!(!contiene(&t, "papel"), "con miniatura no hace falta el marcador: {t:?}");
    }

    #[test]
    fn con_200_proyectos_el_pintado_no_recorta_mas_que_lo_que_cabe() {
        let (mut state, _c) = (ProjectsScreenRes::default(), client());
        let src = project_store::RandomIdsForTests::new(3);
        use project_store::IdSource;
        state.projects = (0..200)
            .map(|i| {
                let mut p = crate::projects_ui::tests_thumbs_support::proyecto(src.new_id(), i);
                p.meta.modified_at = UtcMillis(i as i64);
                p
            })
            .collect();
        state.loaded = true;
        pintado(&mut state);
        let r = state.viewport.clone();
        assert!(!r.is_empty() && r.len() < 100, "recorte razonable: {r:?}");
    }

    // ---- Interacción con la tarjeta ----

    /// La posición de un texto pintado (el centro de su caja).
    fn posicion_de(shapes: &[egui::epaint::ClippedShape], parte: &str) -> egui::Pos2 {
        fn walk(shape: &egui::Shape, parte: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text().contains(parte) => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                egui::Shape::Vec(v) => v.iter().find_map(|s| walk(s, parte)),
                _ => None,
            }
        }
        shapes.iter().find_map(|s| walk(&s.shape, parte)).unwrap_or_else(|| panic!("sin «{parte}»"))
    }

    fn pulsar(pos: egui::Pos2) -> Vec<egui::Event> {
        let boton = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        vec![egui::Event::PointerMoved(pos), boton(true), boton(false)]
    }

    fn frame_en(
        ctx: &egui::Context,
        state: &mut ProjectsScreenRes,
        time: f64,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
        let input = egui::RawInput {
            screen_rect: Some(pantalla),
            time: Some(time),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| paint_projects(ctx, state, UtcMillis(0)))
    }

    fn una_tarjeta() -> (ProjectsScreenRes, ProjectId) {
        let (mut state, mut c) = (ProjectsScreenRes::default(), client());
        let id = existing(&mut c, "Grulla");
        listed(&mut state, &mut c);
        (state, id)
    }

    #[test]
    fn un_clic_en_la_tarjeta_la_abre() {
        let (mut state, id) = una_tarjeta();
        let ctx = egui::Context::default();
        frame_en(&ctx, &mut state, 0.0, vec![]);
        let full = frame_en(&ctx, &mut state, 0.1, vec![]);
        // Un punto de la miniatura (encima del nombre), no del texto.
        let nombre = posicion_de(&full.shapes, "Grulla");
        let sobre_la_miniatura = nombre - egui::vec2(0.0, 60.0);
        frame_en(&ctx, &mut state, 0.2, pulsar(sobre_la_miniatura));
        frame_en(&ctx, &mut state, 0.3, vec![]);
        assert!(state.take_intents().contains(&Intent::Open(id)));
    }

    // ---- Aviso de versión nueva (instalador-escritorio, lote 7) ----

    fn con_aviso_de_version() -> (ProjectsScreenRes, u64) {
        let mut state = ProjectsScreenRes::default();
        let id = state.toasts.push_update(
            "Hay una versión nueva: v0.2.0.",
            "v0.2.0",
            Some("https://github.example/releases/v0.2.0".to_string()),
            false,
        );
        (state, id)
    }

    #[test]
    fn el_aviso_de_version_nueva_enseña_la_version_y_sus_dos_botones() {
        let (mut state, _) = con_aviso_de_version();
        let t = pintado(&mut state);
        for esperado in ["Hay una versión nueva: v0.2.0.", "Ver la versión", "No avisar de esta"]
        {
            assert!(contiene(&t, esperado), "falta «{esperado}»: {t:?}");
        }
        assert!(!contiene(&t, "Deshacer"), "no es un aviso de papelera: {t:?}");
    }

    /// El aviso llega con el usuario en el editor (el reloj corre, nadie pinta la lista) y se
    /// ve al volver: no caduca por el camino.
    #[test]
    fn el_aviso_que_llega_en_el_editor_se_ve_al_volver_a_la_lista() {
        let (mut state, _) = con_aviso_de_version();
        for _ in 0..300 {
            state.tick_toasts(1.0);
        }
        let t = pintado(&mut state);
        for esperado in ["Hay una versión nueva: v0.2.0.", "Ver la versión", "No avisar de esta"]
        {
            assert!(contiene(&t, esperado), "falta «{esperado}»: {t:?}");
        }
    }

    #[test]
    fn los_botones_del_aviso_de_version_piden_abrir_o_descartar() {
        for (boton, pedido) in [
            ("Ver la versión", Intent::UpdateOpen as fn(u64) -> Intent),
            ("No avisar de esta", Intent::UpdateDismiss as fn(u64) -> Intent),
        ] {
            let (mut state, id) = con_aviso_de_version();
            let ctx = egui::Context::default();
            frame_en(&ctx, &mut state, 0.0, vec![]);
            let full = frame_en(&ctx, &mut state, 0.1, vec![]);
            let pos = posicion_de(&full.shapes, boton);
            frame_en(&ctx, &mut state, 0.2, pulsar(pos));
            frame_en(&ctx, &mut state, 0.3, vec![]);
            let intents = state.take_intents();
            assert!(intents.contains(&pedido(id)), "{boton}: {intents:?}");
        }
    }

    // ---- «Actualizar ahora»: que botones salen en cada aviso (actualizacion-automatica, 1.13) ----

    fn aviso_con(install: bool, page: Option<&str>) -> (ProjectsScreenRes, u64) {
        let mut state = ProjectsScreenRes::default();
        let id = state.toasts.push_update(
            "Hay una versión nueva: v0.2.0.",
            "v0.2.0",
            page.map(str::to_string),
            install,
        );
        (state, id)
    }

    const PAGINA: &str = "https://github.com/o/r/releases/tag/v0.2.0";

    #[test]
    fn actualizar_ahora_sale_solo_con_install_y_ver_la_version_solo_con_page() {
        // (install, page) -> (hay «Actualizar ahora», hay «Ver la versión»)
        for (install, page, boton_actualizar, boton_ver) in [
            (true, Some(PAGINA), true, true),
            (true, None, true, false),
            (false, Some(PAGINA), false, true),
            (false, None, false, false),
        ] {
            let (mut state, _) = aviso_con(install, page);
            let t = pintado(&mut state);
            assert_eq!(
                contiene(&t, "Actualizar ahora"),
                boton_actualizar,
                "{install} {page:?}: {t:?}"
            );
            assert_eq!(contiene(&t, "Ver la versión"), boton_ver, "{install} {page:?}: {t:?}");
            assert!(contiene(&t, "No avisar de esta"), "siempre se puede descartar: {t:?}");
        }
    }

    #[test]
    fn el_boton_de_actualizar_ahora_pide_instalar() {
        let (mut state, id) = aviso_con(true, Some(PAGINA));
        let ctx = egui::Context::default();
        frame_en(&ctx, &mut state, 0.0, vec![]);
        let full = frame_en(&ctx, &mut state, 0.1, vec![]);
        let pos = posicion_de(&full.shapes, "Actualizar ahora");
        frame_en(&ctx, &mut state, 0.2, pulsar(pos));
        frame_en(&ctx, &mut state, 0.3, vec![]);
        let intents = state.take_intents();
        assert!(intents.contains(&Intent::UpdateInstall(id)), "{intents:?}");
    }

    #[test]
    fn una_descarga_en_curso_enseña_el_progreso_y_solo_cancelar() {
        let (mut state, id) = aviso_con(true, Some(PAGINA));
        state.toasts.show_update_progress("v0.2.0", 42, Some(100));
        let t = pintado(&mut state);
        assert!(contiene(&t, "42 %"), "{t:?}");
        assert!(contiene(&t, "Cancelar"), "{t:?}");
        for ausente in ["Actualizar ahora", "Ver la versión", "No avisar de esta"] {
            assert!(!contiene(&t, ausente), "no en una descarga: {ausente} {t:?}");
        }
        let ctx = egui::Context::default();
        frame_en(&ctx, &mut state, 0.0, vec![]);
        let full = frame_en(&ctx, &mut state, 0.1, vec![]);
        let pos = posicion_de(&full.shapes, "Cancelar");
        frame_en(&ctx, &mut state, 0.2, pulsar(pos));
        frame_en(&ctx, &mut state, 0.3, vec![]);
        assert!(state.take_intents().contains(&Intent::UpdateCancel(id)));
    }

    #[test]
    fn un_error_ofrece_reintentar_y_el_enlace_solo_si_lo_hay() {
        for (page, enlace) in [(Some(PAGINA), true), (None, false)] {
            let (mut state, _) = aviso_con(true, Some(PAGINA));
            state.toasts.show_update_error(
                "v0.2.0",
                "No se pudo actualizar: la firma no es válida.",
                page.map(str::to_string),
            );
            let t = pintado(&mut state);
            assert!(contiene(&t, "No se pudo actualizar: la firma no es válida."), "{t:?}");
            assert!(contiene(&t, "Reintentar"), "{t:?}");
            assert_eq!(contiene(&t, "Ver la versión"), enlace, "{page:?}: {t:?}");
            assert!(!contiene(&t, "Actualizar ahora"), "{t:?}");
        }
    }

    #[test]
    fn reintentar_pide_instalar_otra_vez() {
        let (mut state, id) = aviso_con(true, Some(PAGINA));
        state.toasts.show_update_error("v0.2.0", "Falló.", Some(PAGINA.to_string()));
        let ctx = egui::Context::default();
        frame_en(&ctx, &mut state, 0.0, vec![]);
        let full = frame_en(&ctx, &mut state, 0.1, vec![]);
        let pos = posicion_de(&full.shapes, "Reintentar");
        frame_en(&ctx, &mut state, 0.2, pulsar(pos));
        frame_en(&ctx, &mut state, 0.3, vec![]);
        assert!(state.take_intents().contains(&Intent::UpdateInstall(id)));
    }

    #[test]
    fn doble_clic_en_el_nombre_renombra_y_no_abre() {
        let (mut state, id) = una_tarjeta();
        let ctx = egui::Context::default();
        frame_en(&ctx, &mut state, 0.0, vec![]);
        let full = frame_en(&ctx, &mut state, 0.1, vec![]);
        let nombre = posicion_de(&full.shapes, "Grulla");
        frame_en(&ctx, &mut state, 0.2, pulsar(nombre));
        frame_en(&ctx, &mut state, 0.3, pulsar(nombre));
        frame_en(&ctx, &mut state, 0.4, vec![]);
        let intents = state.take_intents();
        assert!(intents.contains(&Intent::BeginRename(id)), "{intents:?}");
        assert!(!intents.contains(&Intent::Open(id)), "no abre al renombrar: {intents:?}");
    }

    /// T17.3: los botones de la fila dañada hacen lo que dicen (y no abren la tarjeta).
    #[test]
    fn los_botones_de_la_fila_danada_piden_exportar_y_eliminar_sin_abrir() {
        use super::super::tests_danado::danado;
        for (boton, esperado) in [("Exportar bruto", true), ("Eliminar", false)] {
            let (mut state, mut c) = (ProjectsScreenRes::default(), client());
            let id = danado(&mut c);
            listed(&mut state, &mut c);
            let ctx = egui::Context::default();
            frame_en(&ctx, &mut state, 0.0, vec![]);
            let full = frame_en(&ctx, &mut state, 0.1, vec![]);
            let pos = posicion_de(&full.shapes, boton);
            frame_en(&ctx, &mut state, 0.2, pulsar(pos));
            frame_en(&ctx, &mut state, 0.3, vec![]);
            let intents = state.take_intents();
            let pedido = if esperado { Intent::Export(id) } else { Intent::Delete(id) };
            assert!(intents.contains(&pedido), "{boton}: {intents:?}");
            assert!(!intents.contains(&Intent::Open(id)), "{boton} no abre: {intents:?}");
        }
    }
}
