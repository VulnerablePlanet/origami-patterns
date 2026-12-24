//! La PREGUNTA antes de borrarlo todo: una ventana modal con las dos salidas.

use bevy_egui::egui;

use crate::icons;
use crate::theme;

/// Pregunta y devuelve lo que se decidió (`None`: sigue abierta). El foco nace en «Cancelar», y
/// Escape o un clic fuera cancelan: por descuido no se borra nada.
pub fn ask(ctx: &egui::Context, title: &str, body: &str, yes: &str) -> Option<bool> {
    let modal = egui::Modal::new(egui::Id::new("confirmar")).show(ctx, |ui| {
        ui.set_max_width(360.0);
        ui.heading(title);
        ui.add_space(6.0);
        ui.label(body);
        ui.add_space(12.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let go = ui.add(danger(ui, icons::DELETE, yes)).clicked();
            let cancel = ui.button("Cancelar");
            if ui.memory(|m| m.focused().is_none()) {
                cancel.request_focus();
            }
            go.then_some(true).or(cancel.clicked().then_some(false))
        })
        .inner
    });
    modal.inner.or(modal.should_close().then_some(false))
}

/// Un botón que borra: con el color de los errores, para que se distinga de los demás.
pub fn danger(ui: &egui::Ui, icon: &str, text: &str) -> egui::Button<'static> {
    let ink = theme::of(ui.ctx()).error;
    egui::Button::new(egui::RichText::new(icons::with_text(icon, text)).color(ink))
        .stroke(egui::Stroke::new(1.0_f32, ink))
}

/// Pinta `show` como lo haría la aplicación, pulsando `click` (el texto de un botón) si está.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// Un clic en `at` (o ninguno) y dos fotogramas para que se note.
    pub fn frame(ctx: &egui::Context, events: Vec<egui::Event>, show: impl FnMut(&egui::Context)) {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1024.0, 700.0));
        let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
        let mut show = show;
        let _ = ctx.run(input, |ctx| show(ctx));
    }

    pub fn key(key: egui::Key) -> Vec<egui::Event> {
        [true, false]
            .map(|pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
            .to_vec()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{frame, key};
    use super::*;

    fn answer(events: Vec<egui::Event>) -> Option<bool> {
        let ctx = egui::Context::default();
        let mut got = None;
        for events in [vec![], vec![], events, vec![]] {
            frame(&ctx, events, |ctx| got = got.or(ask(ctx, "¿Seguro?", "Se borra todo.", "Sí")));
        }
        got
    }

    /// GARANTIZA: sin responder no pasa nada, y tanto Escape como Intro sin pensar cancelan.
    #[test]
    fn a_careless_key_never_erases() {
        assert_eq!(answer(vec![]), None);
        assert_eq!(answer(key(egui::Key::Escape)), Some(false));
        assert_eq!(answer(key(egui::Key::Enter)), Some(false));
    }
}
