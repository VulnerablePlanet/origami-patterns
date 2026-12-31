//! «Reconstruir»: cuando una imagen de un patrón no se puede leer con el importador, se ofrece
//! calcularlo como BORRADOR (`formats::reconstruct`).
//!
//! * La oferta sale si la imagen tiene tinta que leer ([`Rebuild::probe`]). Con rejilla o sin ella
//!   lo decide el lector; si al final no distingue líneas, se dice y no se abre nada.
//! * El cálculo no bloquea la ventana: se avanza a trozos de [`FRAME_BUDGET_MS`] por fotograma,
//!   igual en escritorio y web, con una ventana modal que muestra el progreso y deja cancelar.
//! * Cancelar no deja nada a medias: hasta el final no se toca ningún documento.

use bevy::prelude::*;
use bevy_egui::egui;
use bevy_egui::EguiContexts;
use formats::reconstruct::{
    image_from_file, ReconstructError, ReconstructJob, ReconstructStatus, Reconstruction,
};

pub const TITLE: &str = "Reconstruyendo el patrón";
pub const CANCEL: &str = "Cancelar";
/// Tiempo de cálculo por fotograma (ms), como el de «Montes y valles».
pub const FRAME_BUDGET_MS: f64 = 12.0;
/// Hasta aquí se midió cuánto tarda (`banco_imagenes_test`); por encima no se promete.
const MEASURED_CELLS: u32 = 60;

/// Una imagen que se puede reconstruir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rebuild {
    pub bytes: Vec<u8>,
    /// Los cuadros de su rejilla, si parece tenerla.
    pub cells: Option<(u32, u32)>,
    /// Nombre del archivo, si se conoce.
    pub name: Option<String>,
    /// Entró por «Importar» del editor: el borrador sustituye al documento abierto, como ese
    /// import. Si no, crea un proyecto nuevo.
    pub replaces: bool,
}

impl Rebuild {
    /// La oferta para `bytes`, o `None` si no es una imagen con algo dibujado.
    pub fn probe(bytes: &[u8]) -> Option<Rebuild> {
        let cells = Self::job(bytes)?.cells();
        Some(Rebuild { bytes: bytes.to_vec(), cells, name: None, replaces: false })
    }

    fn job(bytes: &[u8]) -> Option<ReconstructJob> {
        ReconstructJob::new(image_from_file(bytes)?, Default::default()).ok()
    }

    /// Lo que se le dice al usuario antes de empezar.
    pub fn summary(&self) -> String {
        let Some((nx, ny)) = self.cells else {
            return "No parece tener rejilla: se siguen las líneas una a una. Suele tardar menos \
                    de un minuto."
                .to_string();
        };
        let tiempo = if nx.max(ny) <= MEASURED_CELLS {
            "Suele tardar menos de un minuto."
        } else {
            "Con una rejilla tan fina puede tardar más de un minuto."
        };
        format!("Rejilla de {nx} × {ny} cuadros. {tiempo}")
    }
}

struct Running {
    job: ReconstructJob,
    offer: Rebuild,
    status: ReconstructStatus,
}

pub type Outcome = Result<Reconstruction, ReconstructError>;

/// El cálculo en marcha y su resultado sin recoger.
#[derive(Resource, Default)]
pub struct ReconstructRes {
    running: Option<Running>,
    finished: Option<(Rebuild, Outcome)>,
}

impl ReconstructRes {
    pub fn start(&mut self, offer: Rebuild) {
        let Some(job) = Rebuild::job(&offer.bytes) else { return };
        let status = ReconstructStatus::Reading { done: 0, total: 1 };
        self.running = Some(Running { job, offer, status });
    }

    /// Hay un cálculo en marcha (la ventana es modal mientras tanto).
    pub fn is_open(&self) -> bool {
        self.running.is_some()
    }

    pub fn cancel(&mut self) {
        self.running = None;
    }

    /// Avanza mientras `keep_going` diga que queda tiempo (al menos un paso).
    pub fn advance(&mut self, mut keep_going: impl FnMut() -> bool) {
        let Some(running) = self.running.as_mut() else { return };
        loop {
            // Leer un tramo cuesta poco; una unidad del motor puede costar milisegundos.
            let unidades = match running.status {
                ReconstructStatus::Reading { .. } => 64,
                _ => 1,
            };
            running.status = running.job.step(unidades);
            if running.status == ReconstructStatus::Done || !keep_going() {
                break;
            }
        }
        if running.status == ReconstructStatus::Done {
            let Running { job, offer, .. } = self.running.take().expect("en marcha");
            self.finished = Some((offer, job.into_outcome()));
        }
    }

    /// El resultado, una sola vez y solo para su destino (ver [`Rebuild::replaces`]).
    pub fn take_finished(&mut self, replaces: bool) -> Option<(Rebuild, Outcome)> {
        self.finished.take_if(|(offer, _)| offer.replaces == replaces)
    }
}

/// La ventana modal del cálculo.
pub fn paint_progress(ctx: &egui::Context, res: &mut ReconstructRes) {
    let Some(running) = res.running.as_ref() else { return };
    let (summary, status) = (running.offer.summary(), running.status);
    let mut cancel = false;
    egui::Modal::new(egui::Id::new("reconstruct")).show(ctx, |ui| {
        ui.set_max_width(crate::import_alert::MAX_WIDTH);
        ui.heading(TITLE);
        ui.add(egui::Label::new(summary).wrap());
        ui.add_space(6.0);
        match status {
            ReconstructStatus::Reading { done, total } => {
                let parte = done as f32 / total.max(1) as f32;
                ui.add(egui::ProgressBar::new(parte).text("Leyendo las líneas"));
            }
            _ => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Buscando montes y valles…");
                });
            }
        }
        ui.add_space(8.0);
        cancel = ui.button(CANCEL).clicked();
    });
    if cancel {
        res.cancel();
    }
}

/// Recoge la oferta aceptada en la alerta y avanza el cálculo, en cualquier pantalla.
pub fn drive_reconstruct(
    mut alerts: ResMut<crate::import_alert::ImportAlertRes>,
    mut res: ResMut<ReconstructRes>,
) {
    if let Some(offer) = alerts.take_rebuild() {
        res.start(offer);
    }
    if !res.is_open() {
        return;
    }
    let started = bevy::platform::time::Instant::now();
    res.advance(|| started.elapsed().as_secs_f64() * 1e3 < FRAME_BUDGET_MS);
}

pub fn reconstruct_window(mut contexts: EguiContexts, mut res: ResMut<ReconstructRes>) -> Result {
    let ctx = contexts.ctx_mut()?;
    paint_progress(ctx, &mut res);
    Ok(())
}

/// Un PNG exportado por el editor con un pliegue que muere en el aire: el importador lo abre,
/// pero así no pliega.
#[cfg(test)]
pub(crate) fn patron_colgante_para_tests() -> Vec<u8> {
    use engine::planar::SegmentAssignment::{Mountain, Valley};
    let mut doc = editor_core::document::EditorDocument::new(1.0, 4).unwrap();
    // Líneas enteras en cada cuarto (con montes y valles que no cuadran) y una que muere antes.
    for k in [0.25, 0.5, 0.75] {
        doc.add_crease((k, 0.0), (k, 1.0), Mountain).unwrap();
        doc.add_crease((0.0, k), (1.0, k), Valley).unwrap();
    }
    doc.add_crease((0.0, 0.0), (0.25, 0.25), Valley).unwrap();
    let opciones = formats::raster::RasterOptions { width_px: 400, ..Default::default() };
    formats::raster::to_png(&doc, &opciones).unwrap()
}

/// Una cruz de tinta pálida de 1 px: el importador de rejilla no la ve.
#[cfg(test)]
pub(crate) fn cruz_palida_para_tests() -> Vec<u8> {
    let (rojo, azul) = ([230, 180, 180], [180, 180, 230]);
    let lado = 101usize;
    let mut rgb = vec![255u8; lado * lado * 3];
    let mut punto = |x: usize, y: usize, c: [u8; 3]| {
        rgb[(y * lado + x) * 3..][..3].copy_from_slice(&c);
    };
    for i in 10..=90 {
        for (x, y) in [(i, 10), (i, 90), (10, i), (90, i)] {
            punto(x, y, [0, 0, 0]);
        }
    }
    for i in 11..90 {
        punto(50, i, rojo); // vertical entera
        punto(i, 50, if i < 50 { rojo } else { azul });
    }
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, lado as u32, lado as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&rgb).unwrap();
    png
}

#[cfg(test)]
mod tests {
    use super::cruz_palida_para_tests as cruz_palida;
    use super::*;

    #[test]
    fn se_ofrece_solo_si_hay_algo_dibujado() {
        let oferta = Rebuild::probe(&cruz_palida()).expect("hay rejilla");
        assert_eq!(oferta.cells, Some((2, 2)));
        assert!(oferta.summary().contains("2 × 2"), "{}", oferta.summary());
        assert!(Rebuild::probe(b"esto no es una imagen").is_none());
    }

    #[test]
    fn la_estimacion_solo_promete_lo_medido() {
        let chica =
            Rebuild { bytes: Vec::new(), cells: Some((48, 48)), name: None, replaces: false };
        let grande = Rebuild { cells: Some((96, 96)), ..chica.clone() };
        assert!(chica.summary().contains("menos de un minuto"));
        assert!(grande.summary().contains("más de un minuto"));
        let libre = Rebuild { cells: None, ..chica };
        assert!(libre.summary().contains("No parece tener rejilla"));
    }

    #[test]
    fn avanza_por_trozos_hasta_entregar_el_patron() {
        let mut res = ReconstructRes::default();
        res.start(Rebuild::probe(&cruz_palida()).unwrap());
        assert!(res.is_open());
        let mut fotogramas = 0;
        while res.is_open() {
            res.advance(|| false); // un solo paso por fotograma
            fotogramas += 1;
            assert!(fotogramas < 10_000, "no termina");
        }
        assert!(fotogramas > 1, "no se troceó");
        let (_, out) = res.take_finished(false).expect("hay resultado");
        assert_eq!(out.expect("se lee").folds, Some(true));
        assert!(res.take_finished(false).is_none(), "se entrega una vez");
    }

    /// Lo que no entró por «Importar» del editor no puede pisar el documento abierto.
    #[test]
    fn el_resultado_solo_se_entrega_a_su_destino() {
        for replaces in [true, false] {
            let mut res = ReconstructRes::default();
            let mut oferta = Rebuild::probe(&cruz_palida()).unwrap();
            oferta.replaces = replaces;
            res.start(oferta);
            while res.is_open() {
                res.advance(|| true);
            }
            assert!(res.take_finished(!replaces).is_none(), "destino equivocado");
            assert!(res.take_finished(replaces).is_some(), "su destino");
        }
    }

    #[test]
    fn cancelar_no_entrega_nada() {
        let mut res = ReconstructRes::default();
        res.start(Rebuild::probe(&cruz_palida()).unwrap());
        res.advance(|| false);
        res.cancel();
        assert!(!res.is_open());
        res.advance(|| true);
        assert!(res.take_finished(false).is_none());
    }

    #[test]
    fn la_ventana_dice_que_hace_y_deja_cancelar() {
        let mut res = ReconstructRes::default();
        res.start(Rebuild::probe(&cruz_palida()).unwrap());
        let ctx = egui::Context::default();
        let mut vistos = Vec::new();
        for _ in 0..3 {
            let pantalla = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
            let input = egui::RawInput { screen_rect: Some(pantalla), ..Default::default() };
            let full = ctx.run(input, |ctx| paint_progress(ctx, &mut res));
            fn walk(s: &egui::Shape, out: &mut Vec<String>) {
                match s {
                    egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                    _ => {}
                }
            }
            vistos.clear();
            full.shapes.iter().for_each(|s| walk(&s.shape, &mut vistos));
        }
        for esperado in [TITLE, CANCEL, "2 × 2"] {
            assert!(vistos.iter().any(|t| t.contains(esperado)), "falta {esperado}: {vistos:?}");
        }
    }
}
