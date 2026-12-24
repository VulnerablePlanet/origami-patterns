//! La imagen de referencia del ÁRBOL: una foto o un dibujo debajo del esqueleto, para calcarlo a
//! mano o para que el modelo del chat lo proponga y el usuario lo corrija encima.
//!
//! Vive solo en memoria, mientras el proyecto está abierto. Al modelo se le manda la MISMA imagen
//! que se ve (enderezada, reducida y sin los datos de la cámara), así que sus coordenadas caen
//! donde deben. Solo escritorio: el chat y los diálogos de archivo no existen en la web.

use std::sync::Arc;

use bevy_egui::egui;
use editor_core::tree_sketch::TreeSketch;
use nalgebra::Point2;

use crate::icons;
use crate::tree_view::EditorTreeRes;

pub const AVAILABLE: bool = cfg!(not(target_arch = "wasm32"));

/// Lado mayor, en píxeles, con el que se queda la imagen: de sobra para reconocer una figura.
#[cfg(not(target_arch = "wasm32"))]
const MAX_PIXELS: usize = 1280;
/// Lado mayor en el árbol si aún no hay esqueleto al que ajustarla.
const DEFAULT_SIDE: f64 = 12.0;
const SIDE_RANGE: std::ops::RangeInclusive<f64> = 1.0..=500.0;

/// Lo que se puede pedir con la imagen y no puede hacer la vista del árbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureAsk {
    /// Elegir un archivo.
    Load,
    /// Dejar en el chat la imagen y el encargo, sin enviarlos.
    Propose,
}

/// Una imagen ya leída, en RGB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

pub struct Picture {
    pub name: String,
    /// Dónde está, en unidades del árbol.
    pub center: Point2<f64>,
    /// Su lado mayor.
    pub side: f64,
    pub opacity: f32,
    pub visible: bool,
    aspect: f64,
    texture: egui::TextureHandle,
    png: Arc<[u8]>,
}

impl Picture {
    /// Encima del esqueleto que haya o, sin él, en el centro.
    pub fn new(
        ctx: &egui::Context,
        name: String,
        pixels: Pixels,
        sketch: &TreeSketch,
    ) -> Result<Picture, String> {
        let image = egui::ColorImage::from_rgb([pixels.width, pixels.height], &pixels.rgb);
        let texture = ctx.load_texture("imagen de referencia", image, Default::default());
        let (center, side) = place(sketch);
        Ok(Picture {
            name,
            center,
            side,
            opacity: 0.6,
            visible: true,
            aspect: pixels.width as f64 / pixels.height as f64,
            texture,
            png: encode(&pixels)?.into(),
        })
    }

    /// Ancho y alto en unidades del árbol.
    pub fn size(&self) -> [f64; 2] {
        if self.aspect >= 1.0 {
            [self.side, self.side / self.aspect]
        } else {
            [self.side * self.aspect, self.side]
        }
    }

    /// Arriba a la izquierda y abajo a la derecha (la `y` del árbol crece hacia arriba).
    pub fn corners(&self) -> [Point2<f64>; 2] {
        let [w, h] = self.size().map(|v| v / 2.0);
        [
            Point2::new(self.center.x - w, self.center.y + h),
            Point2::new(self.center.x + w, self.center.y - h),
        ]
    }

    pub fn paint(&self, painter: &egui::Painter, [from, to]: [egui::Pos2; 2]) {
        let whole = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        let tint = egui::Color32::WHITE.gamma_multiply(self.opacity);
        painter.image(self.texture.id(), egui::Rect::from_two_pos(from, to), whole, tint);
    }

    pub fn png(&self) -> &[u8] {
        &self.png
    }
}

/// Centro y lado para que cubra el esqueleto que ya hay.
fn place(sketch: &TreeSketch) -> (Point2<f64>, f64) {
    let nodes = sketch.nodes();
    let bounds = nodes.iter().fold(None, |b: Option<(Point2<f64>, Point2<f64>)>, p| {
        let (lo, hi) = b.unwrap_or((*p, *p));
        Some((lo.inf(p), hi.sup(p)))
    });
    match bounds {
        Some((lo, hi)) if nodes.len() > 1 => {
            let side = 1.1 * (hi.x - lo.x).max(hi.y - lo.y);
            (nalgebra::center(&lo, &hi), side.clamp(*SIDE_RANGE.start(), *SIDE_RANGE.end()))
        }
        _ => (Point2::origin(), DEFAULT_SIDE),
    }
}

/// El apartado del panel.
pub fn section(ui: &mut egui::Ui, state: &mut EditorTreeRes) -> Option<PictureAsk> {
    let mut ask = None;
    if state.loading_picture.is_some() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Abriendo la imagen…");
        });
        return None;
    }
    let Some(picture) = &mut state.picture else {
        if ui.button(icons::with_text(icons::IMAGE, "Poner una imagen…")).clicked() {
            ask = Some(PictureAsk::Load);
        }
        ui.weak("Una foto o un dibujo de la figura, para sacar de ahí el esqueleto.");
        return ask;
    };
    ui.add(egui::Label::new(&picture.name).truncate());
    if ui
        .add(icons::primary(ui, icons::GENERATE, "Proponer el esqueleto"))
        .on_hover_text("Abre el chat con la imagen lista. No se manda hasta que pulses Enviar")
        .clicked()
    {
        ask = Some(PictureAsk::Propose);
    }
    ui.weak("Lo dibuja el modelo de tu chat y tú lo corriges aquí. O cálcalo a mano.");
    let opacity = egui::Slider::new(&mut picture.opacity, 0.1..=1.0)
        .custom_formatter(|v, _| format!("{:.0} %", v * 100.0));
    ui.add(opacity.text("Opacidad"));
    ui.horizontal(|ui| {
        ui.label("Tamaño");
        let side = egui::DragValue::new(&mut picture.side).speed(0.1).range(SIDE_RANGE);
        ui.add(side.max_decimals(1));
    });
    let mut remove = false;
    ui.horizontal(|ui| {
        let (icon, label) = if picture.visible {
            (icons::VISIBLE, "Ocultar la imagen")
        } else {
            (icons::HIDDEN, "Mostrar la imagen")
        };
        if icons::button(ui, icon, label, false).clicked() {
            picture.visible = !picture.visible;
        }
        if ui.button("Cambiar…").clicked() {
            ask = Some(PictureAsk::Load);
        }
        remove = ui.button("Quitar").clicked();
    });
    if remove {
        state.picture = None;
    }
    ask
}

#[cfg(target_arch = "wasm32")]
fn encode(_: &Pixels) -> Result<Vec<u8>, String> {
    Err("la imagen de referencia solo está en la aplicación de escritorio".into())
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use std::io::Cursor;
    use std::path::Path;
    use std::sync::{mpsc, Mutex};

    use bevy::prelude::*;
    use bevy::winit::EventLoopProxyWrapper;
    use bevy_egui::EguiContexts;

    use crate::chat::ChatRes;
    use crate::editor_ui::EditorDocumentRes;
    use crate::ui::ChatStatusRes;

    /// Más grande no es una foto: es un despiste, y se lleva la memoria.
    const MAX_BYTES: u64 = 64 * 1024 * 1024;
    const MAX_AREA: usize = 120_000_000;
    const UNREADABLE: &str = "no se puede leer; prueba a guardarla otra vez como PNG o JPG";

    struct Loaded {
        job: u64,
        name: String,
        pixels: Result<Pixels, String>,
    }

    /// Lee y prepara las imágenes en otro hilo.
    #[derive(Resource)]
    pub struct PictureLoader {
        tx: mpsc::Sender<Loaded>,
        rx: Mutex<mpsc::Receiver<Loaded>>,
        last: u64,
    }

    impl Default for PictureLoader {
        fn default() -> Self {
            let (tx, rx) = mpsc::channel();
            PictureLoader { tx, rx: Mutex::new(rx), last: 0 }
        }
    }

    impl PictureLoader {
        fn open(&mut self, path: &Path, wake: impl Fn() + Send + 'static) -> u64 {
            self.last += 1;
            let (job, tx, path) = (self.last, self.tx.clone(), path.to_path_buf());
            std::thread::spawn(move || {
                let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let _ = tx.send(Loaded { job, name, pixels: read(&path) });
                wake();
            });
            job
        }
    }

    /// Hace lo que se ha pedido con la imagen y recoge la que ya se haya leído.
    pub fn picture_tasks(
        mut contexts: EguiContexts,
        mut loader: ResMut<PictureLoader>,
        mut state: ResMut<EditorTreeRes>,
        document: Res<EditorDocumentRes>,
        chat: Option<ResMut<ChatRes>>,
        status: Option<ResMut<ChatStatusRes>>,
        proxy: Option<Res<EventLoopProxyWrapper>>,
    ) -> Result {
        let done: Vec<Loaded> =
            loader.rx.lock().map(|rx| rx.try_iter().collect()).unwrap_or_default();
        for loaded in done {
            // La de otro proyecto, o la que se pidió antes que esta, ya no interesa.
            if state.loading_picture != Some(loaded.job) {
                continue;
            }
            state.loading_picture = None;
            let ctx = contexts.ctx_mut()?;
            let made = loaded.pixels.and_then(|pixels| {
                Picture::new(ctx, loaded.name.clone(), pixels, document.0.tree())
            });
            match made {
                Ok(picture) => {
                    state.picture = Some(picture);
                    state.last_error = None;
                    state.show_all();
                }
                Err(why) => state.last_error = Some(format!("{}: {why}.", loaded.name)),
            }
        }
        match state.picture_ask {
            None => return Ok(()),
            Some(PictureAsk::Load) => {
                let picked = rfd::FileDialog::new()
                    .add_filter("imágenes", &["png", "jpg", "jpeg", "webp"])
                    .pick_file();
                if let Some(path) = picked {
                    let wake = crate::agents::waker(proxy.as_deref());
                    state.loading_picture = Some(loader.open(&path, wake));
                }
            }
            Some(PictureAsk::Propose) => {
                if let (Some(mut chat), Some(mut status), Some(picture)) =
                    (chat, status, &state.picture)
                {
                    chat.ask_with_picture(picture.png());
                    status.open = true;
                }
            }
        }
        state.picture_ask = None;
        Ok(())
    }

    fn read(path: &Path) -> Result<Pixels, String> {
        let size = std::fs::metadata(path).map_err(|e| format!("no se puede abrir ({e})"))?.len();
        if size > MAX_BYTES {
            return Err("pasa de 64 MB".into());
        }
        decode(&std::fs::read(path).map_err(|e| format!("no se puede abrir ({e})"))?)
    }

    /// Enderezada, sobre blanco y reducida.
    pub fn decode(bytes: &[u8]) -> Result<Pixels, String> {
        let pixels = if bytes.starts_with(b"\x89PNG") {
            png_pixels(bytes)?
        } else if bytes.starts_with(&[0xff, 0xd8]) {
            jpeg_pixels(bytes)?
        } else if bytes.starts_with(b"RIFF") {
            webp_pixels(bytes)?
        } else {
            return Err("tiene que ser una imagen PNG, JPG o WebP".into());
        };
        if pixels.width == 0 || pixels.height == 0 {
            return Err(UNREADABLE.into());
        }
        Ok(shrink(pixels))
    }

    fn check(width: usize, height: usize) -> Result<(), String> {
        match width.checked_mul(height) {
            Some(area) if area <= MAX_AREA => Ok(()),
            _ => Err("tiene demasiados píxeles".into()),
        }
    }

    fn png_pixels(bytes: &[u8]) -> Result<Pixels, String> {
        let bad = |_| UNREADABLE.to_string();
        let limits = png::Limits { bytes: 4 * MAX_AREA };
        let mut decoder = png::Decoder::new_with_limits(Cursor::new(bytes), limits);
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().map_err(bad)?;
        let (width, height) = (reader.info().width as usize, reader.info().height as usize);
        check(width, height)?;
        let mut data = vec![0; reader.output_buffer_size().ok_or(UNREADABLE)?];
        let frame = reader.next_frame(&mut data).map_err(bad)?;
        data.truncate(frame.buffer_size());
        let rgb = match frame.color_type {
            png::ColorType::Rgb => data,
            png::ColorType::Rgba => data.chunks_exact(4).flat_map(over_white).collect(),
            png::ColorType::Grayscale => data.iter().flat_map(|&v| [v; 3]).collect(),
            png::ColorType::GrayscaleAlpha => {
                data.chunks_exact(2).flat_map(|p| over_white(&[p[0], p[0], p[0], p[1]])).collect()
            }
            png::ColorType::Indexed => return Err(UNREADABLE.into()),
        };
        Ok(Pixels { width, height, rgb })
    }

    fn jpeg_pixels(bytes: &[u8]) -> Result<Pixels, String> {
        use zune_core::bytestream::ZCursor;
        use zune_core::colorspace::ColorSpace;
        use zune_core::options::DecoderOptions;
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
        decoder.decode_headers().map_err(|_| UNREADABLE)?;
        let (width, height) = decoder.dimensions().ok_or(UNREADABLE)?;
        check(width, height)?;
        let turn = decoder.exif().and_then(|e| orientation(e)).unwrap_or(1);
        let rgb = decoder.decode().map_err(|_| UNREADABLE)?;
        if rgb.len() != 3 * width * height {
            return Err(UNREADABLE.into());
        }
        Ok(upright(Pixels { width, height, rgb }, turn))
    }

    fn webp_pixels(bytes: &[u8]) -> Result<Pixels, String> {
        let bad = |_| UNREADABLE.to_string();
        let mut decoder = image_webp::WebPDecoder::new(Cursor::new(bytes)).map_err(bad)?;
        let (width, height) = decoder.dimensions();
        let (width, height) = (width as usize, height as usize);
        check(width, height)?;
        let mut data = vec![0; decoder.output_buffer_size().ok_or(UNREADABLE)?];
        decoder.read_image(&mut data).map_err(bad)?;
        let rgb = if decoder.has_alpha() {
            data.chunks_exact(4).flat_map(over_white).collect()
        } else {
            data
        };
        Ok(Pixels { width, height, rgb })
    }

    fn over_white(p: &[u8]) -> [u8; 3] {
        let a = u32::from(p[3]);
        [p[0], p[1], p[2]].map(|c| ((u32::from(c) * a + 255 * (255 - a)) / 255) as u8)
    }

    /// Cómo sujetaba la cámara quien hizo la foto (etiqueta EXIF 0x0112, de 1 a 8).
    fn orientation(exif: &[u8]) -> Option<u16> {
        let tiff = exif.strip_prefix(b"Exif\0\0").unwrap_or(exif);
        let little = tiff.starts_with(b"II");
        let short = |at: usize| {
            let b: [u8; 2] = tiff.get(at..at + 2)?.try_into().ok()?;
            Some(if little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
        };
        let long = |at: usize| {
            let b: [u8; 4] = tiff.get(at..at + 4)?.try_into().ok()?;
            Some(if little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
        };
        let start = long(4)? as usize;
        (0..usize::from(short(start)?))
            .map(|i| start + 2 + 12 * i)
            .find(|&at| short(at) == Some(0x0112))
            .and_then(|at| short(at + 8))
            .filter(|v| (1..=8).contains(v))
    }

    fn upright(from: Pixels, turn: u16) -> Pixels {
        if turn == 1 {
            return from;
        }
        let (w, h) = (from.width, from.height);
        let (width, height) = if turn >= 5 { (h, w) } else { (w, h) };
        let mut rgb = Vec::with_capacity(from.rgb.len());
        for y in 0..height {
            for x in 0..width {
                let (sx, sy) = match turn {
                    2 => (w - 1 - x, y),
                    3 => (w - 1 - x, h - 1 - y),
                    4 => (x, h - 1 - y),
                    5 => (y, x),
                    6 => (y, h - 1 - x),
                    7 => (w - 1 - y, h - 1 - x),
                    _ => (w - 1 - y, x),
                };
                let at = 3 * (sy * w + sx);
                rgb.extend_from_slice(&from.rgb[at..at + 3]);
            }
        }
        Pixels { width, height, rgb }
    }

    /// Cada píxel nuevo es la media de los que sustituye.
    fn shrink(from: Pixels) -> Pixels {
        let longest = from.width.max(from.height);
        if longest <= MAX_PIXELS {
            return from;
        }
        let scaled = |n: usize| (n * MAX_PIXELS / longest).max(1);
        let (width, height) = (scaled(from.width), scaled(from.height));
        let mut rgb = Vec::with_capacity(3 * width * height);
        for y in 0..height {
            let rows = y * from.height / height..((y + 1) * from.height).div_ceil(height);
            for x in 0..width {
                let columns = x * from.width / width..((x + 1) * from.width).div_ceil(width);
                let mut sum = [0_usize; 3];
                for row in rows.clone() {
                    let line = 3 * row * from.width;
                    let run = &from.rgb[line + 3 * columns.start..line + 3 * columns.end];
                    for p in run.chunks_exact(3) {
                        (0..3).for_each(|k| sum[k] += usize::from(p[k]));
                    }
                }
                let count = rows.len() * columns.len();
                rgb.extend(sum.map(|v| (v / count) as u8));
            }
        }
        Pixels { width, height, rgb }
    }

    pub(super) fn encode(pixels: &Pixels) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, pixels.width as u32, pixels.height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .and_then(|mut writer| writer.write_image_data(&pixels.rgb))
            .map_err(|e| format!("no se ha podido preparar ({e})"))?;
        Ok(out)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use bevy::ecs::system::RunSystemOnce;

        fn pixels(width: usize, height: usize) -> Pixels {
            let rgb = (0..width * height).flat_map(|i| [i as u8, 0, 7]).collect();
            Pixels { width, height, rgb }
        }

        /// GARANTIZA que lo que se manda al modelo es lo mismo que se ve, y que lo transparente
        /// sale blanco y no negro.
        #[test]
        fn a_png_is_read_back_the_same_and_transparency_is_white() {
            let p = pixels(5, 3);
            assert_eq!(decode(&encode(&p).unwrap()).unwrap(), p);
            assert_eq!(over_white(&[10, 20, 30, 0]), [255; 3]);
            assert_eq!(over_white(&[10, 20, 30, 255]), [10, 20, 30]);
            assert!(decode(b"GIF89a").unwrap_err().contains("PNG, JPG o WebP"));
            for broken in [&b"\x89PNG\r\n\x1a\n"[..], &[0xff, 0xd8, 0xff], b"RIFFxxxxWEBP"] {
                assert!(decode(broken).is_err());
            }
        }

        /// GARANTIZA que una foto grande se reduce sin deformarse.
        #[test]
        fn a_large_picture_is_reduced_keeping_its_shape() {
            let small = shrink(Pixels { width: 2560, height: 1000, rgb: vec![9; 3 * 2_560_000] });
            assert_eq!((small.width, small.height), (1280, 500));
            assert!(small.rgb.len() == 3 * 1280 * 500 && small.rgb.iter().all(|&v| v == 9));
        }

        /// GARANTIZA que una foto hecha con el móvil de lado sale derecha.
        #[test]
        fn a_sideways_photo_is_turned_upright() {
            let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0".to_vec();
            exif.extend([0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0]);
            assert_eq!(orientation(&exif), Some(6));
            assert_eq!(orientation(b"Exif\0\0II*\0\xff\xff\xff\xff"), None);
            // 0 1 2   girada a la derecha:  3 0
            // 3 4 5                         4 1
            //                               5 2
            let up = upright(pixels(3, 2), 6);
            let first: Vec<u8> = up.rgb.chunks(3).map(|p| p[0]).collect();
            assert_eq!((up.width, up.height, first), (2, 3, vec![3, 0, 4, 1, 5, 2]));
        }

        fn world(ask: PictureAsk) -> World {
            let mut w = World::new();
            w.spawn((bevy_egui::EguiContext::default(), bevy_egui::PrimaryEguiContext));
            w.init_resource::<bevy_egui::EguiUserTextures>();
            w.init_resource::<PictureLoader>();
            w.init_resource::<EditorDocumentRes>();
            w.init_resource::<ChatRes>();
            w.init_resource::<ChatStatusRes>();
            let ctx = egui::Context::default();
            let sketch = TreeSketch::new();
            let picture = Picture::new(&ctx, "zorro.jpg".into(), pixels(4, 2), &sketch).unwrap();
            w.init_resource::<EditorTreeRes>();
            let mut state = w.resource_mut::<EditorTreeRes>();
            (state.picture, state.picture_ask) = (Some(picture), Some(ask));
            w
        }

        fn run(w: &mut World) {
            let done: Result = w.run_system_once(picture_tasks).unwrap();
            done.unwrap();
        }

        /// GARANTIZA que «Proponer» abre el chat SIN mandar nada.
        #[test]
        fn proposing_prepares_the_message_and_sends_nothing() {
            let mut w = world(PictureAsk::Propose);
            run(&mut w);
            assert!(w.resource::<ChatStatusRes>().open);
            assert_eq!(w.resource::<EditorTreeRes>().picture_ask, None);
            let chat = w.resource::<ChatRes>();
            assert!(chat.view.is_empty() && !chat.view.busy());
        }

        /// GARANTIZA que una lectura que termina con otro proyecto abierto se tira.
        #[test]
        fn a_picture_for_another_project_is_dropped() {
            let mut w = world(PictureAsk::Propose);
            w.insert_resource(EditorTreeRes::default());
            let send = |w: &mut World, job| {
                let tx = w.resource::<PictureLoader>().tx.clone();
                tx.send(Loaded { job, name: "a.png".into(), pixels: Ok(pixels(4, 2)) }).unwrap();
                run(w);
            };
            send(&mut w, 1);
            assert!(w.resource::<EditorTreeRes>().picture.is_none());
            w.resource_mut::<EditorTreeRes>().loading_picture = Some(2);
            send(&mut w, 2);
            let state = w.resource::<EditorTreeRes>();
            assert!(state.loading_picture.is_none());
            assert_eq!(state.picture.as_ref().unwrap().size(), [12.0, 6.0]);
        }
    }
}
