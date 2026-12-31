//! Dibuja un patrón como imagen, con los defectos que se quieran medir.

use super::patrones::{caja, Patron};
use engine::cp::CreaseAssignment;
use formats::raster_import::Image;
use formats::reconstruct::image_from_file;
use tiny_skia::{
    Color, FillRule, LineCap, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform,
};

type Rgb = (u8, u8, u8);

#[derive(Debug, Clone, Copy)]
pub struct Estilo {
    pub px_por_celda: f32,
    pub grosor: f32,
    pub monte: Rgb,
    pub valle: Rgb,
    /// Calidad de la compresión JPEG (ida y vuelta). `None` = sin pérdidas.
    pub jpeg: Option<u8>,
    /// Color de la hoja; el de la página es siempre blanco.
    pub hoja: Rgb,
    /// Raya y hueco de los valles, en píxeles. `None` = línea continua.
    pub rayas: Option<(f32, f32)>,
}

impl Estilo {
    /// Rojo y azul puros, trazo de 2 px, sin comprimir.
    pub fn nitido(px_por_celda: f32) -> Estilo {
        Estilo {
            px_por_celda,
            grosor: 2.0,
            monte: (255, 0, 0),
            valle: (0, 0, 255),
            jpeg: None,
            hoja: (255, 255, 255),
            rayas: None,
        }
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
    let (ancho, alto) = caja(&patron.papel);
    let (ancho, alto) = (ancho as f32 * paso, alto as f32 * paso);
    let px = [ancho, alto].map(|l| (l + 2.0 * MARGEN).ceil() as u32);
    let mut lienzo = Pixmap::new(px[0], px[1]).expect("tamaño válido");
    lienzo.fill(Color::WHITE);
    let en_px = |p: (f64, f64)| (MARGEN + p.0 as f32 * paso, MARGEN + alto - p.1 as f32 * paso);
    if estilo.hoja != (255, 255, 255) {
        let mut camino = PathBuilder::new();
        for (i, &p) in patron.papel.iter().enumerate() {
            let (x, y) = en_px(p);
            if i == 0 {
                camino.move_to(x, y);
            } else {
                camino.line_to(x, y);
            }
        }
        camino.close();
        let mut pintura = Paint { anti_alias: true, ..Paint::default() };
        pintura.set_color_rgba8(estilo.hoja.0, estilo.hoja.1, estilo.hoja.2, 255);
        let camino = camino.finish().expect("papel con área");
        let regla = FillRule::Winding;
        lienzo.fill_path(&camino, &pintura, regla, Transform::identity(), None);
    }
    let mut linea = |a: (f32, f32), b: (f32, f32), color: Rgb, rayas: Option<(f32, f32)>| {
        let mut camino = PathBuilder::new();
        camino.move_to(a.0, a.1);
        camino.line_to(b.0, b.1);
        let mut pintura = Paint { anti_alias: true, ..Paint::default() };
        pintura.set_color_rgba8(color.0, color.1, color.2, 255);
        let dash = rayas.and_then(|(raya, hueco)| StrokeDash::new(vec![raya, hueco], 0.0));
        let line_cap = if dash.is_some() { LineCap::Butt } else { LineCap::Round };
        let trazo = Stroke { width: estilo.grosor, line_cap, dash, ..Stroke::default() };
        let camino = camino.finish().expect("segmento no vacío");
        lienzo.stroke_path(&camino, &pintura, &trazo, Transform::identity(), None);
    };
    for p in &patron.pliegues {
        let (color, rayas) = match p.kind {
            CreaseAssignment::Mountain => (estilo.monte, None),
            _ => (estilo.valle, estilo.rayas),
        };
        linea(en_px(p.a), en_px(p.b), color, rayas);
    }
    for (i, &a) in patron.papel.iter().enumerate() {
        let b = patron.papel[(i + 1) % patron.papel.len()];
        linea(en_px(a), en_px(b), (0, 0, 0), None);
    }
    // El fondo es opaco: los bytes premultiplicados son los mismos que sin premultiplicar.
    let [width, height] = px.map(|l| l as usize);
    let imagen = Image { width, height, rgba: lienzo.data().to_vec() };
    match estilo.jpeg {
        Some(calidad) => image_from_file(&jpeg(&imagen, calidad)).expect("un JPEG recién hecho"),
        None => imagen,
    }
}

/// El archivo JPEG de una imagen.
pub fn jpeg(imagen: &Image, calidad: u8) -> Vec<u8> {
    let mut jpeg = Vec::new();
    let [ancho, alto] = [imagen.width, imagen.height].map(|l| l as u16);
    jpeg_encoder::Encoder::new(&mut jpeg, calidad)
        .encode(&imagen.rgba, ancho, alto, jpeg_encoder::ColorType::Rgba)
        .expect("codifica a JPEG");
    jpeg
}
