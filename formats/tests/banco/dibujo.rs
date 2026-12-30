//! Dibuja un patrón como imagen, con los defectos que se quieran medir.

use super::patrones::Patron;
use engine::cp::CreaseAssignment;
use formats::raster_import::Image;
use tiny_skia::{Color, LineCap, Paint, PathBuilder, Pixmap, Stroke, Transform};

type Rgb = (u8, u8, u8);

#[derive(Debug, Clone, Copy)]
pub struct Estilo {
    pub px_por_celda: f32,
    pub grosor: f32,
    pub monte: Rgb,
    pub valle: Rgb,
    /// Calidad de la compresión JPEG (ida y vuelta). `None` = sin pérdidas.
    pub jpeg: Option<u8>,
}

impl Estilo {
    /// Rojo y azul puros, trazo de 2 px, sin comprimir.
    pub fn nitido(px_por_celda: f32) -> Estilo {
        Estilo { px_por_celda, grosor: 2.0, monte: (255, 0, 0), valle: (0, 0, 255), jpeg: None }
    }

    /// Como las imágenes que circulan: trazo fino y colores apagados.
    pub fn apagado(px_por_celda: f32) -> Estilo {
        Estilo {
            grosor: 1.0,
            monte: (200, 90, 90),
            valle: (90, 120, 190),
            ..Self::nitido(px_por_celda)
        }
    }
}

const MARGEN: f32 = 10.0;

pub fn dibujar(patron: &Patron, estilo: &Estilo) -> Image {
    let paso = estilo.px_por_celda;
    let lado = patron.lado as f32 * paso;
    let px = (lado + 2.0 * MARGEN).ceil() as u32;
    let mut lienzo = Pixmap::new(px, px).expect("tamaño válido");
    lienzo.fill(Color::WHITE);
    let en_px = |p: (f64, f64)| (MARGEN + p.0 as f32 * paso, MARGEN + lado - p.1 as f32 * paso);
    let mut linea = |a: (f32, f32), b: (f32, f32), color: Rgb| {
        let mut camino = PathBuilder::new();
        camino.move_to(a.0, a.1);
        camino.line_to(b.0, b.1);
        let mut pintura = Paint { anti_alias: true, ..Paint::default() };
        pintura.set_color_rgba8(color.0, color.1, color.2, 255);
        let trazo = Stroke { width: estilo.grosor, line_cap: LineCap::Round, ..Stroke::default() };
        let camino = camino.finish().expect("segmento no vacío");
        lienzo.stroke_path(&camino, &pintura, &trazo, Transform::identity(), None);
    };
    for p in &patron.pliegues {
        let color = if p.kind == CreaseAssignment::Mountain { estilo.monte } else { estilo.valle };
        linea(en_px(p.a), en_px(p.b), color);
    }
    let (i, d) = (MARGEN, MARGEN + lado);
    for (a, b) in [((i, i), (d, i)), ((d, i), (d, d)), ((d, d), (i, d)), ((i, d), (i, i))] {
        linea(a, b, (0, 0, 0));
    }
    // El fondo es opaco: los bytes premultiplicados son los mismos que sin premultiplicar.
    let mut rgba = lienzo.data().to_vec();
    if let Some(calidad) = estilo.jpeg {
        rgba = ida_y_vuelta_jpeg(&rgba, px as u16, calidad);
    }
    Image { width: px as usize, height: px as usize, rgba }
}

fn ida_y_vuelta_jpeg(rgba: &[u8], lado: u16, calidad: u8) -> Vec<u8> {
    let mut jpeg = Vec::new();
    jpeg_encoder::Encoder::new(&mut jpeg, calidad)
        .encode(rgba, lado, lado, jpeg_encoder::ColorType::Rgba)
        .expect("codifica a JPEG");
    let rgb = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(jpeg))
        .decode()
        .expect("decodifica el JPEG recién hecho");
    rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect()
}
