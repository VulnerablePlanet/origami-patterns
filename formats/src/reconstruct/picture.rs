//! Los formatos de imagen que no lee el importador de rejilla: JPEG y WebP.

use crate::raster_import::Image;

/// Tope de píxeles: una captura enorme cabe, y un archivo malicioso no agota la memoria.
const MAX_AREA: usize = 40_000_000;

fn fits(width: usize, height: usize) -> Option<()> {
    (width > 0 && height > 0 && width.checked_mul(height)? <= MAX_AREA).then_some(())
}

fn opaque(width: usize, height: usize, rgb: &[u8]) -> Option<Image> {
    (rgb.len() == 3 * width * height).then(|| Image {
        width,
        height,
        rgba: rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
    })
}

pub(super) fn jpeg(bytes: &[u8]) -> Option<Image> {
    use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    decoder.decode_headers().ok()?;
    let (width, height) = decoder.dimensions()?;
    fits(width, height)?;
    opaque(width, height, &decoder.decode().ok()?)
}

pub(super) fn webp(bytes: &[u8]) -> Option<Image> {
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    let (width, height) = (width as usize, height as usize);
    fits(width, height)?;
    let mut data = vec![0; decoder.output_buffer_size()?];
    decoder.read_image(&mut data).ok()?;
    if !decoder.has_alpha() {
        return opaque(width, height, &data);
    }
    // Lo transparente es papel.
    let over_white = |c: u8, a: u8| (u32::from(c) * u32::from(a) / 255) as u8 + (255 - a);
    let rgb: Vec<u8> = (data.chunks_exact(4))
        .flat_map(|p| [over_white(p[0], p[3]), over_white(p[1], p[3]), over_white(p[2], p[3])])
        .collect();
    opaque(width, height, &rgb)
}
