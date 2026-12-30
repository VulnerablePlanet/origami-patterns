//! La ALERTA de un archivo que no se puede abrir.
//!
//! Cuando el archivo que se abre, se suelta o se pega es de un tipo que el editor
//! no importa (o su contenido lo veta: un modelo plegado, un SVG que solo trae una
//! imagen…), la barra de estado no basta: el usuario puede no mirarla y concluir que
//! «no pasa nada». Sale un DIÁLOGO modal, centrado, que dice qué se detectó, por qué
//! no se abre y qué hacer. Un texto no reconocido ofrece además «Abrir igualmente como
//! .cp» (la única salida honesta: quien sabe que lo es, lo abre bajo su criterio, y se le
//! avisa de que revise el resultado).
//!
//! La lógica (el modelo de la alerta, sus líneas de texto, la elección del usuario) es
//! PURA y se prueba sin ventana; el pintado es un humo headless (como
//! `projects_ui::paint`). Una lista de proyectos con varios archivos fallidos enseña UN
//! solo diálogo con todos.

use crate::reconstruct_ui::Rebuild;
use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use formats::detect::{Unknown, UnknownKind, Unsupported};

/// Título del diálogo con un solo archivo.
pub const TITLE: &str = "Este archivo no se puede abrir";
/// Título del diálogo con varios archivos fallidos (lista de proyectos).
pub const TITLE_MANY: &str = "Estos archivos no se pueden abrir";
/// Título cuando el archivo SÍ abrió, pero a medias.
pub const TITLE_PARTIAL: &str = "Este patrón puede estar incompleto";
/// El botón que cierra el diálogo (lleva el foco: Intro lo pulsa).
pub const OK_LABEL: &str = "Entendido";
/// El botón del texto no reconocido.
pub const FORCE_LABEL: &str = "Abrir igualmente como .cp";
/// El botón de la imagen que se puede reconstruir.
pub const REBUILD_LABEL: &str = "Reconstruir";
/// Ancho máximo del contenido del diálogo: legible a 800 px de ventana y sin
/// líneas kilométricas en una grande.
pub const MAX_WIDTH: f32 = 460.0;

/// Una alerta: lo que se detectó, por qué no se abre y qué hacer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportAlert {
    /// El nombre del archivo, si se conoce (pegar no tiene).
    pub file: Option<String>,
    /// El tipo detectado, en lenguaje llano.
    pub kind: String,
    pub reason: String,
    pub advice: String,
    /// `true` si el tipo es CONOCIDO pero no soportado; `false` si no se reconoce.
    pub recognized: bool,
    /// Los bytes para «Abrir igualmente como .cp»: solo un texto no reconocible.
    pub force_cp: Option<Vec<u8>>,
    /// La imagen se puede reconstruir como borrador.
    pub rebuild: Option<Rebuild>,
    /// El archivo sí se abrió; la alerta solo ofrece algo mejor.
    pub opened: bool,
}

impl ImportAlert {
    /// Un tipo reconocido que no se importa (o un veto de contenido).
    pub fn from_unsupported(u: &Unsupported) -> Self {
        ImportAlert {
            file: None,
            kind: u.kind.label().to_string(),
            reason: u.reason.clone(),
            advice: u.suggestion.clone(),
            recognized: true,
            force_cp: None,
            rebuild: None,
            opened: false,
        }
    }

    /// Lo que no se reconoce. Solo el TEXTO ofrece abrirlo como `.cp`.
    pub fn from_unknown(u: &Unknown, bytes: &[u8]) -> Self {
        ImportAlert {
            file: None,
            kind: u.kind.label().to_string(),
            reason: u.reason.clone(),
            advice: u.suggestion.clone(),
            recognized: false,
            force_cp: (u.kind == UnknownKind::Text).then(|| bytes.to_vec()),
            rebuild: None,
            opened: false,
        }
    }

    pub fn with_file(mut self, name: &str) -> Self {
        if !name.is_empty() {
            self.file = Some(name.to_string());
            if let Some(rebuild) = &mut self.rebuild {
                rebuild.name = self.file.clone();
            }
        }
        self
    }

    /// La alerta de la lista de proyectos: allí no hay botón «Abrir igualmente»
    /// (importar crea proyectos, no abre un documento), así que no arrastra los bytes.
    pub fn for_list(mut self) -> Self {
        self.force_cp = None;
        self
    }

    /// Las líneas del diálogo: etiqueta y texto, en el orden en que se leen.
    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        if let Some(f) = &self.file {
            out.push(("Archivo", f.clone()));
        }
        out.push(("Tipo detectado", self.kind.clone()));
        out.push(("Motivo", self.reason.clone()));
        out.push(("Qué hacer", self.advice.clone()));
        out
    }
}

/// El texto de una sola línea (barra de estado, avisos de la lista, registro).
impl std::fmt::Display for ImportAlert {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.recognized {
            write!(f, "«{}» no está soportado: {}. {}", self.kind, self.reason, self.advice)
        } else {
            write!(f, "{}: {}. {}", self.kind, self.reason, self.advice)
        }
    }
}

/// Por qué un archivo no entró: una ALERTA (tipo no soportado o vetado, merece
/// diálogo) o un ERROR (una malformación: va a la barra de estado).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportFailure {
    Alert(Box<ImportAlert>),
    Error(String),
}

impl ImportFailure {
    pub fn with_file(self, name: &str) -> Self {
        match self {
            ImportFailure::Alert(a) => ImportFailure::Alert(Box::new(a.with_file(name))),
            e @ ImportFailure::Error(_) => e,
        }
    }
}

impl From<String> for ImportFailure {
    fn from(e: String) -> Self {
        ImportFailure::Error(e)
    }
}

impl std::fmt::Display for ImportFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportFailure::Alert(a) => a.fmt(f),
            ImportFailure::Error(e) => f.write_str(e),
        }
    }
}

/// El diálogo abierto (si lo hay) y lo que el usuario pidió con él.
#[derive(Resource, Default, Debug)]
pub struct ImportAlertRes {
    alerts: Vec<ImportAlert>,
    /// Recién abierto: el primer fotograma pone el foco en «Entendido».
    fresh: bool,
    /// Los bytes que el usuario pidió abrir como `.cp`, para quien los adopte.
    forced: Option<Vec<u8>>,
    /// La imagen que el usuario pidió reconstruir.
    rebuild: Option<Rebuild>,
}

impl ImportAlertRes {
    /// Abre el diálogo con estas alertas (si ya está abierto, las añade).
    pub fn show(&mut self, alerts: Vec<ImportAlert>) {
        if alerts.is_empty() {
            return;
        }
        if self.alerts.is_empty() {
            self.fresh = true;
        }
        self.alerts.extend(alerts);
    }

    pub fn is_open(&self) -> bool {
        !self.alerts.is_empty()
    }

    pub fn alerts(&self) -> &[ImportAlert] {
        &self.alerts
    }

    pub fn dismiss(&mut self) {
        self.alerts.clear();
        self.fresh = false;
    }

    /// «Abrir igualmente como .cp» sobre la alerta `index`: deja los bytes para
    /// adoptarlos y la quita del diálogo (que se cierra si no queda ninguna).
    pub fn open_anyway(&mut self, index: usize) {
        if index >= self.alerts.len() {
            return;
        }
        let alert = self.alerts.remove(index);
        if let Some(bytes) = alert.force_cp {
            self.forced = Some(bytes);
        }
        if self.alerts.is_empty() {
            self.fresh = false;
        }
    }

    /// «Reconstruir» sobre la alerta `index`: deja la oferta y la quita del diálogo.
    pub fn rebuild(&mut self, index: usize) {
        if index >= self.alerts.len() {
            return;
        }
        if let Some(offer) = self.alerts.remove(index).rebuild {
            self.rebuild = Some(offer);
        }
        if self.alerts.is_empty() {
            self.fresh = false;
        }
    }

    pub fn take_rebuild(&mut self) -> Option<Rebuild> {
        self.rebuild.take()
    }

    pub fn take_forced(&mut self) -> Option<Vec<u8>> {
        self.forced.take()
    }
}

/// Pinta el diálogo. Un `Modal` de egui: centrado, con el fondo oscurecido, sin
/// dejar pasar los clics; Escape y un clic fuera lo cierran.
pub fn paint_alert(ctx: &egui::Context, res: &mut ImportAlertRes) {
    if !res.is_open() {
        return;
    }
    let fresh = std::mem::take(&mut res.fresh);
    let title = if res.alerts().iter().all(|a| a.opened) {
        TITLE_PARTIAL
    } else if res.alerts().len() > 1 {
        TITLE_MANY
    } else {
        TITLE
    };
    let mut open_anyway = None;
    let mut rebuild = None;
    let mut dismiss = false;
    let modal = egui::Modal::new(egui::Id::new("import_alert")).show(ctx, |ui| {
        ui.set_max_width(MAX_WIDTH);
        ui.heading(title);
        ui.add_space(6.0);
        for (i, alert) in res.alerts().iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            egui::Grid::new(("import_alert_lines", i)).num_columns(2).spacing([10.0, 4.0]).show(
                ui,
                |ui| {
                    for (label, text) in alert.lines() {
                        ui.label(egui::RichText::new(label).strong());
                        ui.add(egui::Label::new(text).wrap());
                        ui.end_row();
                    }
                },
            );
            if alert.force_cp.is_some() && ui.button(FORCE_LABEL).clicked() {
                open_anyway = Some(i);
            }
            if let Some(offer) = &alert.rebuild {
                ui.add(egui::Label::new(offer.summary()).wrap());
                if ui.button(REBUILD_LABEL).clicked() {
                    rebuild = Some(i);
                }
            }
        }
        ui.add_space(8.0);
        let ok = ui.button(OK_LABEL);
        if fresh {
            ok.request_focus();
        }
        if ok.clicked() {
            dismiss = true;
        }
    });
    if let Some(i) = open_anyway {
        res.open_anyway(i);
    } else if let Some(i) = rebuild {
        res.rebuild(i);
    } else if dismiss || modal.should_close() {
        res.dismiss();
    }
}

/// El sistema: pinta el diálogo en CUALQUIER pantalla (la lista y el editor).
pub fn import_alert_ui(mut contexts: EguiContexts, mut res: ResMut<ImportAlertRes>) -> Result {
    let ctx = contexts.ctx_mut()?;
    paint_alert(ctx, &mut res);
    Ok(())
}

/// Lo que la lista de proyectos no pudo importar pasa al diálogo (uno solo, con todos).
pub fn deliver_import_alerts(
    mut state: ResMut<crate::projects_ui::ProjectsScreenRes>,
    mut res: ResMut<ImportAlertRes>,
) {
    let alerts = state.take_import_alerts();
    res.show(alerts);
}

#[cfg(test)]
mod tests {
    use super::*;
    use formats::detect::{detect, Detected};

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

    const JPEG: [u8; 12] = [0xFF, 0xD8, 0xFF, 0xE0, 0, 0x10, b'J', b'F', b'I', b'F', 0, 1];

    fn alerta_de(bytes: &[u8]) -> ImportAlert {
        match detect(bytes, None) {
            Detected::Unsupported(u) => ImportAlert::from_unsupported(&u),
            Detected::Unknown(u) => ImportAlert::from_unknown(&u, bytes),
            Detected::Supported(f) => panic!("soportado: {f:?}"),
        }
    }

    /// Un fotograma de egui con estos eventos; devuelve el texto pintado.
    fn frame(
        ctx: &egui::Context,
        res: &mut ImportAlertRes,
        events: Vec<egui::Event>,
    ) -> Vec<String> {
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let input = egui::RawInput { screen_rect: Some(pantalla), events, ..Default::default() };
        let full = ctx.run(input, |ctx| paint_alert(ctx, res));
        texts(&full.shapes)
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

    // ---- Lógica pura ----

    #[test]
    fn las_lineas_dicen_tipo_motivo_y_que_hacer() {
        let a = alerta_de(&JPEG).with_file("foto.jpg");
        let l = a.lines();
        let etiquetas: Vec<_> = l.iter().map(|(e, _)| *e).collect();
        assert_eq!(etiquetas, ["Archivo", "Tipo detectado", "Motivo", "Qué hacer"]);
        assert_eq!(l[0].1, "foto.jpg");
        assert!(l[1].1.contains("JPG"), "{:?}", l[1]);
        assert!(!l[2].1.is_empty() && !l[3].1.is_empty());
    }

    #[test]
    fn sin_nombre_no_hay_linea_de_archivo() {
        let a = alerta_de(&JPEG);
        assert_eq!(a.lines().first().map(|(e, _)| *e), Some("Tipo detectado"));
    }

    /// El texto de una línea conserva la forma de siempre: lo reconocido dice que no
    /// está soportado y lo desconocido no afirma ser nada.
    #[test]
    fn el_texto_de_una_linea_distingue_lo_reconocido_de_lo_desconocido() {
        let r = alerta_de(&JPEG).to_string();
        assert!(r.contains("no está soportado") && r.contains("JPG"), "{r}");
        let d = alerta_de(b"hola mundo, esto no es un patron").to_string();
        assert!(d.contains("no reconocido") && !d.contains("no está soportado"), "{d}");
    }

    #[test]
    fn solo_el_texto_no_reconocido_ofrece_abrir_como_cp() {
        assert!(alerta_de(b"hola mundo, esto no es un patron").force_cp.is_some());
        assert!(alerta_de(&JPEG).force_cp.is_none(), "un tipo conocido no se fuerza");
        assert!(alerta_de(b"  \n").force_cp.is_none(), "un archivo vacío no se fuerza");
        assert!(alerta_de(&[0x80, 0x81, 0x82, 0x83]).force_cp.is_none(), "un binario no se fuerza");
    }

    #[test]
    fn reconstruir_entrega_la_oferta_y_cierra_su_alerta() {
        let oferta = crate::reconstruct_ui::Rebuild {
            bytes: vec![1],
            cells: (2, 2),
            candidates: 9,
            name: None,
            replaces: false,
        };
        let mut alerta = alerta_de(&JPEG);
        alerta.rebuild = Some(oferta.clone());
        let mut res = ImportAlertRes::default();
        res.show(vec![alerta.for_list()]);
        let ctx = egui::Context::default();
        let mut t = Vec::new();
        for _ in 0..3 {
            t = frame(&ctx, &mut res, vec![]);
        }
        assert!(t.iter().any(|x| x.contains(REBUILD_LABEL)), "{t:?}");
        res.rebuild(0);
        assert!(!res.is_open());
        assert_eq!(res.take_rebuild(), Some(oferta));
        assert_eq!(res.take_rebuild(), None, "se entrega una sola vez");
    }

    #[test]
    fn lo_que_si_abrio_no_dice_que_no_se_puede_abrir() {
        let mut alerta = alerta_de(&JPEG);
        alerta.opened = true;
        let mut res = ImportAlertRes::default();
        res.show(vec![alerta]);
        let ctx = egui::Context::default();
        let mut t = Vec::new();
        for _ in 0..3 {
            t = frame(&ctx, &mut res, vec![]);
        }
        assert!(t.iter().any(|x| x.contains(TITLE_PARTIAL)), "{t:?}");
        assert!(!t.iter().any(|x| x.contains(TITLE)), "{t:?}");
    }

    #[test]
    fn la_alerta_de_la_lista_no_arrastra_los_bytes() {
        let a = alerta_de(b"hola mundo, esto no es un patron").for_list();
        assert!(a.force_cp.is_none());
    }

    #[test]
    fn abrir_igualmente_deja_los_bytes_y_quita_la_alerta() {
        let mut res = ImportAlertRes::default();
        res.show(vec![alerta_de(b"hola mundo, esto no es un patron")]);
        assert!(res.is_open());
        res.open_anyway(0);
        assert!(!res.is_open());
        assert_eq!(res.take_forced().as_deref(), Some(&b"hola mundo, esto no es un patron"[..]));
        assert_eq!(res.take_forced(), None, "se entrega una sola vez");
    }

    #[test]
    fn mostrar_sin_alertas_no_abre_nada_y_con_varias_las_acumula() {
        let mut res = ImportAlertRes::default();
        res.show(Vec::new());
        assert!(!res.is_open());
        res.show(vec![alerta_de(&JPEG)]);
        res.show(vec![alerta_de(&JPEG), alerta_de(b"  \n")]);
        assert_eq!(res.alerts().len(), 3);
        res.dismiss();
        assert!(!res.is_open());
    }

    // ---- Humo headless del pintado ----

    #[test]
    fn el_dialogo_enseña_titulo_tipo_motivo_y_entendido() {
        let mut res = ImportAlertRes::default();
        res.show(vec![alerta_de(&JPEG).with_file("foto.jpg")]);
        let ctx = egui::Context::default();
        let mut t = Vec::new();
        for _ in 0..3 {
            t = frame(&ctx, &mut res, vec![]);
        }
        for esperado in [TITLE, "foto.jpg", "JPG", "Motivo", "Qué hacer", OK_LABEL] {
            assert!(t.iter().any(|x| x.contains(esperado)), "falta «{esperado}» en {t:?}");
        }
        assert!(!t.iter().any(|x| x.contains(FORCE_LABEL)), "un JPG no se abre como .cp");
    }

    #[test]
    fn el_texto_no_reconocido_ofrece_el_boton_de_abrir_igualmente() {
        let mut res = ImportAlertRes::default();
        res.show(vec![alerta_de(b"hola mundo, esto no es un patron")]);
        let ctx = egui::Context::default();
        let mut t = Vec::new();
        for _ in 0..3 {
            t = frame(&ctx, &mut res, vec![]);
        }
        assert!(t.iter().any(|x| x.contains(FORCE_LABEL)), "{t:?}");
    }

    #[test]
    fn con_varios_archivos_es_un_solo_dialogo_con_todos() {
        let mut res = ImportAlertRes::default();
        res.show(vec![
            alerta_de(&JPEG).with_file("a.jpg"),
            alerta_de(b"  \n").with_file("vacio.txt"),
        ]);
        let ctx = egui::Context::default();
        let mut t = Vec::new();
        for _ in 0..6 {
            t = frame(&ctx, &mut res, vec![]);
        }
        assert_eq!(t.iter().filter(|x| x.contains(TITLE_MANY)).count(), 1, "{t:?}");
        for f in ["a.jpg", "vacio.txt"] {
            assert!(t.iter().any(|x| x.contains(f)), "falta {f}");
        }
    }

    /// «Entendido» tiene el foco al abrir: Intro cierra el diálogo.
    #[test]
    fn entendido_tiene_el_foco_e_intro_cierra() {
        let mut res = ImportAlertRes::default();
        res.show(vec![alerta_de(&JPEG)]);
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, &mut res, vec![]);
        }
        assert!(ctx.memory(|m| m.focused().is_some()), "algo tiene el foco");
        frame(&ctx, &mut res, vec![tecla(egui::Key::Enter)]);
        assert!(!res.is_open(), "Intro sobre «Entendido» cierra");
    }

    #[test]
    fn escape_cierra_el_dialogo() {
        let mut res = ImportAlertRes::default();
        res.show(vec![alerta_de(&JPEG)]);
        let ctx = egui::Context::default();
        for _ in 0..3 {
            frame(&ctx, &mut res, vec![]);
        }
        assert!(res.is_open());
        frame(&ctx, &mut res, vec![tecla(egui::Key::Escape)]);
        assert!(!res.is_open());
    }

    /// Ningún texto del diálogo es más ancho que el contenido máximo (legible a 800 px).
    #[test]
    fn el_dialogo_cabe_en_800_px() {
        let mut res = ImportAlertRes::default();
        res.show(vec![alerta_de(&JPEG).with_file("un-nombre-de-archivo-bastante-largo.jpg")]);
        let ctx = egui::Context::default();
        let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
        let mut ancho_max = 0.0f32;
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect: Some(pantalla), ..Default::default() };
            let full = ctx.run(input, |ctx| paint_alert(ctx, &mut res));
            fn walk(s: &egui::Shape, m: &mut f32) {
                match s {
                    egui::Shape::Text(t) => *m = m.max(t.galley.size().x),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, m)),
                    _ => {}
                }
            }
            ancho_max = 0.0;
            full.shapes.iter().for_each(|s| walk(&s.shape, &mut ancho_max));
        }
        assert!(ancho_max <= MAX_WIDTH + 1.0, "texto de {ancho_max} px");
    }
}
