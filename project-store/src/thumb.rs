//! Miniatura del proyecto (`thumb.png`): caché reconstruible, nunca crítica.
//!
//! Tope de la spec (PS-SIZE-2): ≤ 256 px de lado y ≤ 64 KiB. Medido en el peor
//! caso (900 pliegues) a 256 px salen 92 KB, así que si pasa del tope se cae a
//! 128 px (42 KB). Si ni así cabe, NO hay miniatura: guardar el proyecto jamás
//! depende de ella.

use editor_core::document::EditorDocument;
use formats::raster::{to_png, RasterOptions};

/// Lado de la miniatura normal.
pub const THUMB_SIDE: u32 = 256;
/// Lado al que se cae si la normal pasa del tope de bytes.
pub const THUMB_FALLBACK_SIDE: u32 = 128;
/// Tope por defecto: 64 KiB.
pub const THUMB_MAX_BYTES: usize = 64 * 1024;

/// Qué hace `save` con la miniatura. El autosave usa `Skip` (150 ms en debug
/// serían demasiado cada 20 s); salir del proyecto, crear e importar usan
/// `Regenerate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThumbPolicy {
    Skip,
    Regenerate { max_bytes: usize },
}

impl ThumbPolicy {
    pub fn regenerate() -> Self {
        ThumbPolicy::Regenerate { max_bytes: THUMB_MAX_BYTES }
    }
}

/// Miniatura decodificada, lista para subir a una textura.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumb {
    pub width: u32,
    pub height: u32,
    /// RGBA de 8 bits, 4 bytes por píxel, de arriba abajo.
    pub rgba: Vec<u8>,
}

/// PNG de la miniatura, o `None` si no cabe en `max_bytes` ni a 128 px (o si
/// no se pudo rasterizar). Un documento vacío da el papel con su contorno.
pub fn render_png(document: &EditorDocument, max_bytes: usize) -> Option<Vec<u8>> {
    for side in [THUMB_SIDE, THUMB_FALLBACK_SIDE] {
        let options = RasterOptions { width_px: side, ..RasterOptions::default() };
        if let Ok(png) = to_png(document, &options) {
            if png.len() <= max_bytes {
                return Some(png);
            }
        }
    }
    None
}
