//! Export del patrón a PNG, en el mismo convenio visual que el PDF y el SVG
//! (ver [`crate::style`]).
//!
//! Es el formato para compartir y pegar: un foro, un mensaje, una miniatura.
//! Para imprimir está el PDF, que es vectorial y no pierde nada al ampliarse.
//!
//! ## Por qué aquí sí se usa una dependencia
//!
//! El PDF se escribe a mano porque un CP son segmentos rectos y eso son cuatro
//! operadores de un formato que controlamos entero. Rasterizar es otra cosa:
//! dibujar líneas con antialiasing decente es trabajo algorítmico real, y una
//! implementación casera se vería mal justo donde importa — los pliegues finos
//! y las diagonales, que es casi todo el patrón. `tiny-skia` es Rust puro (no
//! enlaza C), condición innegociable porque el cliente compila a WASM.

use crate::style::{stroke_for, ExportProfile, Stroke, BASE_WIDTH};
use editor_core::document::{EditorDocument, ElementKind};
use tiny_skia::{
    Color, LineCap, Paint, PathBuilder, Pixmap, Stroke as SkStroke, StrokeDash, Transform,
};

/// Qué puede salir mal al rasterizar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RasterError {
    /// Dimensiones nulas o mayores de lo que cabe en memoria.
    BadSize { width: u32, height: u32 },
    /// El codificador PNG falló al serializar el buffer.
    Encode(String),
    /// El PNG no se pudo decodificar (corrupto, truncado o de un tipo no soportado).
    Decode(String),
}

impl std::fmt::Display for RasterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RasterError::BadSize { width, height } => {
                write!(f, "tamaño de imagen inválido: {width}x{height}")
            }
            RasterError::Encode(e) => write!(f, "no se pudo codificar el PNG: {e}"),
            RasterError::Decode(e) => write!(f, "no se pudo decodificar el PNG: {e}"),
        }
    }
}

impl std::error::Error for RasterError {}

/// Cómo se rasteriza.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RasterOptions {
    /// Ancho de la imagen en píxeles. El alto sale de la proporción del papel:
    /// un papel cuadrado da una imagen cuadrada.
    pub width_px: u32,
    /// Margen alrededor del papel, como fracción del lado mayor de la imagen.
    pub margin_ratio: f64,
    pub profile: ExportProfile,
    /// Fondo. `None` deja el PNG con transparencia (útil para componer sobre
    /// otra cosa); por defecto va BLANCO, porque el perfil de impresión es todo
    /// negro y sobre un fondo oscuro sería ilegible.
    pub background: Option<(u8, u8, u8)>,
}

impl Default for RasterOptions {
    fn default() -> Self {
        RasterOptions {
            width_px: 2048,
            margin_ratio: 0.04,
            profile: ExportProfile::Color,
            background: Some((255, 255, 255)),
        }
    }
}

/// PNG decodificado a RGBA de 8 bits: `(ancho, alto, píxeles)` en filas de arriba
/// abajo, 4 bytes por píxel y alfa NO premultiplicado (el que guarda el PNG).
pub fn decode_png_rgba8(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), RasterError> {
    let fail = |e: png::DecodingError| RasterError::Decode(e.to_string());
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    // Paleta y escala de grises se EXPANDEN a RGB(A) y los 16 bits se bajan a 8:
    // lo que sale de `to_png` ya es RGBA8, pero un PNG ajeno puede ser cualquiera.
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(fail)?;
    // El tope de la miniatura/exports propios; por encima es un fallo de entrada
    // (y `output_buffer_size` ya rechaza lo que desborda `usize`).
    let (w, h) = reader.info().size();
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return Err(RasterError::BadSize { width: w, height: h });
    }
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| RasterError::Decode("tamaño de búfer desconocido".into()))?;
    let mut buf = vec![0u8; size];
    let frame = reader.next_frame(&mut buf).map_err(fail)?;
    let pixels = &buf[..frame.buffer_size()];
    let rgba = match frame.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => {
            pixels.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect()
        }
        png::ColorType::GrayscaleAlpha => {
            pixels.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect()
        }
        png::ColorType::Grayscale => {
            pixels.chunks_exact(1).flat_map(|p| [p[0], p[0], p[0], 255]).collect()
        }
        other => return Err(RasterError::Decode(format!("tipo de color no soportado: {other:?}"))),
    };
    Ok((frame.width, frame.height, rgba))
}

/// Límite de tamaño: 16384² son ~1 GB de RGBA. Por encima no es un export, es
/// un fallo de entrada, y vale más un error claro que un intento de reservar
/// toda la memoria del proceso.
const MAX_SIDE: u32 = 16_384;

/// PNG del documento (solo capas VISIBLES, mismo criterio que SVG y PDF).
pub fn to_png(document: &EditorDocument, options: &RasterOptions) -> Result<Vec<u8>, RasterError> {
    let (pw, ph) = document.paper_extent();
    let (pw, ph) = (if pw > 0.0 { pw } else { 1.0 }, if ph > 0.0 { ph } else { 1.0 });

    let width = options.width_px;
    // El alto conserva la proporción del papel; nunca menos de un píxel.
    let height = ((width as f64) * ph / pw).round().max(1.0) as u32;
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err(RasterError::BadSize { width, height });
    }

    let mut pixmap = Pixmap::new(width, height).ok_or(RasterError::BadSize { width, height })?;
    if let Some((r, g, b)) = options.background {
        pixmap.fill(Color::from_rgba8(r, g, b, 255));
    }

    let margin = options.margin_ratio * width.max(height) as f64;
    let avail_w = (width as f64 - 2.0 * margin).max(1.0);
    let avail_h = (height as f64 - 2.0 * margin).max(1.0);
    let s = (avail_w / pw).min(avail_h / ph);
    let ox = (width as f64 - pw * s) / 2.0;
    let oy = (height as f64 - ph * s) / 2.0;

    // El eje `y` del documento crece hacia ARRIBA y el de una imagen hacia
    // ABAJO: aquí sí hace falta el volteo (el PDF no lo necesita, su origen
    // está abajo a la izquierda igual que el del documento).
    let map = |p: (f64, f64)| -> (f32, f32) {
        ((ox + p.0 * s) as f32, (height as f64 - (oy + p.1 * s)) as f32)
    };

    let paper = document.paper_size();
    let base_w = paper * BASE_WIDTH * s;

    let mut draw = |stroke: Stroke, path: tiny_skia::Path| {
        let st = options.profile.style(stroke);
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        paint.set_color_rgba8(st.rgb.0, st.rgb.1, st.rgb.2, 255);

        let sk = SkStroke {
            width: (base_w * st.width_factor).max(0.1) as f32,
            line_cap: LineCap::Round,
            dash: st.dash.and_then(|(on, off)| {
                StrokeDash::new(vec![(on * paper * s) as f32, (off * paper * s) as f32], 0.0)
            }),
            ..SkStroke::default()
        };
        pixmap.stroke_path(&path, &paint, &sk, Transform::identity(), None);
    };

    // Mismo orden que el PDF: las auxiliares al fondo y las montañas arriba, de
    // modo que un pliegue nunca queda tapado por una línea de construcción.
    let order = [Stroke::Auxiliary, Stroke::Border, Stroke::Valley, Stroke::Mountain];
    for target in order {
        let mut pb = PathBuilder::new();
        let mut any = false;

        // El contorno del papel va con el trazo de borde.
        if target == Stroke::Border {
            let outline = document.paper_outline();
            if outline.len() >= 2 {
                let first = map(outline[0]);
                pb.move_to(first.0, first.1);
                for p in &outline[1..] {
                    let q = map(*p);
                    pb.line_to(q.0, q.1);
                }
                pb.close();
                any = true;
            }
        }

        for e in document.elements() {
            if !document.element_visible(e) {
                continue;
            }
            let stroke = match e.kind {
                ElementKind::Crease { assignment, .. } => stroke_for(assignment),
                ElementKind::Reference { .. } => Stroke::Auxiliary,
            };
            if stroke != target {
                continue;
            }
            let (p1, p2) = e.kind.endpoints();
            let (a, b) = (map(p1), map(p2));
            pb.move_to(a.0, a.1);
            pb.line_to(b.0, b.1);
            any = true;
        }

        if any {
            if let Some(path) = pb.finish() {
                draw(target, path);
            }
        }
    }

    pixmap.encode_png().map_err(|e| RasterError::Encode(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::planar::SegmentAssignment;

    fn doc() -> EditorDocument {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_crease((0.0, 2.0), (2.0, 0.0), SegmentAssignment::Valley).unwrap().unwrap();
        d.add_reference((0.0, 1.0), (2.0, 1.0)).unwrap().unwrap();
        d
    }

    /// Decodifica la cabecera PNG: firma, y ancho/alto del chunk IHDR.
    fn png_size(bytes: &[u8]) -> (u32, u32) {
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "firma PNG");
        assert_eq!(&bytes[12..16], b"IHDR", "el primer chunk es IHDR");
        let w = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        let h = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
        (w, h)
    }

    /// GARANTIZA que sale un PNG valido con el tamano pedido, y que un papel
    /// cuadrado da una imagen cuadrada (la proporcion se conserva).
    #[test]
    fn emits_a_valid_png_preserving_the_paper_aspect() {
        let opts = RasterOptions { width_px: 512, ..RasterOptions::default() };
        let bytes = to_png(&doc(), &opts).expect("png");
        assert_eq!(png_size(&bytes), (512, 512), "papel cuadrado -> imagen cuadrada");
        assert!(bytes.ends_with(b"IEND\xae\x42\x60\x82"), "el PNG cierra con IEND");
    }

    /// GARANTIZA que un papel RECTANGULAR no se estira: el alto sale de la
    /// proporcion, no de un valor fijo.
    #[test]
    fn rectangular_paper_gives_a_rectangular_image() {
        let d = EditorDocument::with_rect_paper(4.0, 2.0, 8).unwrap();
        let bytes =
            to_png(&d, &RasterOptions { width_px: 400, ..RasterOptions::default() }).expect("png");
        assert_eq!(png_size(&bytes), (400, 200), "proporcion 2:1 conservada");
    }

    /// GARANTIZA que el rasterizador DIBUJA de verdad: con fondo blanco, una
    /// imagen con pliegues tiene pixeles no blancos. Un PNG en blanco pasaria
    /// todos los tests de cabecera y seria un export roto.
    #[test]
    fn the_pattern_is_actually_drawn_not_a_blank_canvas() {
        let opts = RasterOptions { width_px: 256, ..RasterOptions::default() };
        let bytes = to_png(&doc(), &opts).expect("png");

        // Se re-decodifica con el propio tiny-skia para mirar los pixeles.
        let pm = Pixmap::decode_png(&bytes).expect("decodificar");
        let painted = pm
            .pixels()
            .iter()
            .filter(|p| p.red() != 255 || p.green() != 255 || p.blue() != 255)
            .count();
        assert!(painted > 200, "solo {painted} pixeles pintados: el patron no se dibujo");

        // Y con papel vacio debe haber MENOS pintura que con pliegues: la
        // diferencia prueba que lo que se pinta son los pliegues, no el marco.
        let empty = EditorDocument::new(2.0, 8).unwrap();
        let b2 = to_png(&empty, &opts).expect("png");
        let pm2 = Pixmap::decode_png(&b2).expect("decodificar");
        let painted2 = pm2
            .pixels()
            .iter()
            .filter(|p| p.red() != 255 || p.green() != 255 || p.blue() != 255)
            .count();
        assert!(painted > painted2, "los pliegues deben anadir pintura sobre el contorno solo");
    }

    /// GARANTIZA que el perfil de color pinta el ROJO de ORIPA en la montana:
    /// se busca un pixel claramente rojizo en la imagen.
    #[test]
    fn color_profile_paints_the_oripa_red() {
        let opts = RasterOptions {
            width_px: 256,
            profile: ExportProfile::Color,
            ..RasterOptions::default()
        };
        let bytes = to_png(&doc(), &opts).expect("png");
        let pm = Pixmap::decode_png(&bytes).expect("decodificar");
        let reddish =
            pm.pixels().iter().any(|p| p.red() > 150 && p.green() < 110 && p.blue() < 110);
        assert!(reddish, "no hay ningun pixel rojo: la montana no se pinto en color");
    }

    /// GARANTIZA que el perfil de impresion no pinta NINGUN color: cada pixel
    /// es gris puro (R=G=B). Si algo sale coloreado, el patron impreso en B/N
    /// pierde la distincion montana/valle.
    #[test]
    fn print_profile_paints_only_grays() {
        let opts = RasterOptions {
            width_px: 256,
            profile: ExportProfile::Print,
            ..RasterOptions::default()
        };
        let bytes = to_png(&doc(), &opts).expect("png");
        let pm = Pixmap::decode_png(&bytes).expect("decodificar");
        for p in pm.pixels() {
            assert!(
                p.red() == p.green() && p.green() == p.blue(),
                "pixel coloreado en el perfil de impresion: {:?}",
                (p.red(), p.green(), p.blue())
            );
        }
    }

    /// GARANTIZA que una capa oculta NO se rasteriza, mismo criterio que SVG y
    /// PDF: el export refleja lo que se VE.
    #[test]
    fn hidden_layers_are_not_rasterized() {
        let opts = RasterOptions {
            width_px: 256,
            profile: ExportProfile::Color,
            ..RasterOptions::default()
        };
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        let hidden = d.add_layer("Oculta");
        d.set_active_layer(hidden).unwrap();
        d.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.set_layer_visible(hidden, false).unwrap();

        let pm = Pixmap::decode_png(&to_png(&d, &opts).expect("png")).expect("decodificar");
        let reddish =
            pm.pixels().iter().any(|p| p.red() > 150 && p.green() < 110 && p.blue() < 110);
        assert!(!reddish, "la montana de la capa oculta se rasterizo igualmente");
    }

    /// GARANTIZA que un tamano imposible da un error TIPADO y no un panico ni
    /// un intento de reservar toda la memoria del proceso.
    #[test]
    fn impossible_sizes_are_a_typed_error() {
        let d = doc();
        assert!(matches!(
            to_png(&d, &RasterOptions { width_px: 0, ..RasterOptions::default() }),
            Err(RasterError::BadSize { .. })
        ));
        assert!(matches!(
            to_png(&d, &RasterOptions { width_px: MAX_SIDE + 1, ..RasterOptions::default() }),
            Err(RasterError::BadSize { .. })
        ));
    }

    /// GARANTIZA la vuelta de `to_png`: mismas dimensiones y píxeles RGBA reales
    /// (fondo blanco opaco en la esquina; tinta de pliegue en el centro).
    #[test]
    fn decode_png_rgba8_round_trips_to_png() {
        let opts = RasterOptions { width_px: 128, ..RasterOptions::default() };
        let png = to_png(&doc(), &opts).expect("png");
        let (w, h, rgba) = decode_png_rgba8(&png).expect("decodifica");
        assert_eq!((w, h), png_size(&png));
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        assert_eq!(&rgba[..4], &[255, 255, 255, 255], "esquina: papel blanco opaco");
        let centro = ((h / 2 * w + w / 2) * 4) as usize;
        assert_ne!(
            &rgba[centro..centro + 3],
            &[255, 255, 255],
            "el cruce de diagonales lleva tinta"
        );
    }

    /// El fondo transparente sobrevive a la decodificación: el alfa NO se pierde.
    #[test]
    fn decode_png_rgba8_keeps_alpha() {
        let opts = RasterOptions { width_px: 64, background: None, ..RasterOptions::default() };
        let (_, _, rgba) = decode_png_rgba8(&to_png(&doc(), &opts).unwrap()).unwrap();
        assert_eq!(rgba[3], 0, "esquina transparente");
    }

    /// GARANTIZA que un PNG roto devuelve error TIPADO, nunca `panic`: vacío,
    /// basura, truncado a media imagen y con los datos corrompidos.
    #[test]
    fn decode_png_rgba8_rejects_corrupt_input_without_panic() {
        let png =
            to_png(&doc(), &RasterOptions { width_px: 64, ..RasterOptions::default() }).unwrap();
        assert!(matches!(decode_png_rgba8(&[]), Err(RasterError::Decode(_))));
        assert!(matches!(decode_png_rgba8(b"no soy un png"), Err(RasterError::Decode(_))));
        assert!(matches!(decode_png_rgba8(&png[..png.len() / 2]), Err(RasterError::Decode(_))));
        let mut roto = png.clone();
        let n = roto.len();
        for b in &mut roto[n / 2..n - 12] {
            *b ^= 0xA5;
        }
        assert!(matches!(decode_png_rgba8(&roto), Err(RasterError::Decode(_))));
        // Cabecera válida con dimensiones absurdas: error, no reservar memoria.
        let mut gigante = png[..33].to_vec();
        gigante[16..20].copy_from_slice(&u32::MAX.to_be_bytes());
        gigante[20..24].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(matches!(decode_png_rgba8(&gigante), Err(RasterError::Decode(_))));
    }

    /// GARANTIZA que se puede pedir fondo TRANSPARENTE (para componer la imagen
    /// sobre otra cosa) y que entonces las esquinas quedan a alfa cero.
    #[test]
    fn transparent_background_is_available() {
        let opts = RasterOptions { width_px: 128, background: None, ..RasterOptions::default() };
        let pm = Pixmap::decode_png(&to_png(&doc(), &opts).expect("png")).expect("decodificar");
        assert_eq!(pm.pixels()[0].alpha(), 0, "la esquina debe quedar transparente");
    }
}
