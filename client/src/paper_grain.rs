//! Acabado de papel (cambio `color-y-sombreado-3d`, «Textura de papel»): un grano fino y una fibra
//! sutil, generados EN CÓDIGO (sin archivos binarios ni dependencias) como una textura pequeña que
//! se repite sobre la hoja.
//!
//! Es ILUSTRATIVO y deliberadamente tenue: solo aclara la luminosidad hacia abajo unos pocos
//! puntos (nunca oscurece más de ~9 %), de modo que el papel natural gana carácter sin cambiar de
//! color. Los modos de capas no la usan: sus colores son los de la leyenda.
//!
//! Las coordenadas de textura salen del PAPEL SIN PLEGAR (no de la posición en pantalla): el grano
//! viaja con la hoja al plegarse, como el de un papel de verdad.

use engine::fold_track::FoldTrack;

/// Lado (píxeles) de la textura, que se repite.
pub const GRAIN_SIZE: u32 = 128;
/// Cuántas veces se repite la textura a lo largo de la diagonal del papel.
pub const TILES_PER_DIAGONAL: f32 = 6.0;
/// Valor más oscuro que puede tener un píxel (255 = blanco).
pub const GRAIN_FLOOR: u8 = 232;

/// Hash de una celda de la retícula (determinista, sin dependencias).
fn hash(x: u32, y: u32, seed: u32) -> f32 {
    let mut h =
        x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Ruido de valor REPETIBLE: retícula de `cx × cy` celdas sobre el cuadrado unidad, con
/// interpolación suave; `u`, `v` en `[0, 1)`.
fn value_noise(u: f32, v: f32, cx: u32, cy: u32, seed: u32) -> f32 {
    let (x, y) = (u * cx as f32, v * cy as f32);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (smooth(fx), smooth(fy));
    let at = |dx: u32, dy: u32| hash((x0 as u32 + dx) % cx, (y0 as u32 + dy) % cy, seed);
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * sx;
    let bottom = at(0, 1) + (at(1, 1) - at(0, 1)) * sx;
    top + (bottom - top) * sy
}

/// Píxeles RGBA8 (sRGB) de una textura de `size × size`: grano fino (ruido por píxel y de celda
/// pequeña) más fibras alargadas en una dirección. Determinista por `seed`, repetible (los bordes
/// opuestos encajan) y siempre entre [`GRAIN_FLOOR`] y 255, con alfa 255.
pub fn paper_grain(size: u32, seed: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    let span = (255 - GRAIN_FLOOR) as f32;
    for y in 0..size {
        for x in 0..size {
            let (u, v) = (x as f32 / size as f32, y as f32 / size as f32);
            // Grano: ruido por píxel y de celda pequeña. Fibras: celdas muy alargadas en x.
            let pixel = hash(x, y, seed ^ 0xA5A5);
            let fine = value_noise(u, v, 32, 32, seed ^ 0x1111);
            let fibre = value_noise(u, v, 4, 48, seed ^ 0x2222);
            let darkness = 0.35 * pixel + 0.30 * fine + 0.35 * fibre;
            let level =
                (255.0 - darkness * span).round().clamp(f32::from(GRAIN_FLOOR), 255.0) as u8;
            data.extend_from_slice(&[level, level, level, 255]);
        }
    }
    data
}

/// Coordenadas de textura de cada vértice de la malla de la pista (tres por triángulo, en el
/// orden de `triangles`): la posición del nodo en el papel sin plegar, en unidades de «una
/// repetición de la textura». No cambian con la barra: se calculan una vez por pista.
pub fn grain_uvs(track: &FoldTrack, triangles: &[[usize; 3]]) -> Vec<[f32; 2]> {
    let tile = (track.diagonal as f32 / TILES_PER_DIAGONAL).max(f32::MIN_POSITIVE);
    triangles
        .iter()
        .flat_map(|tri| tri.iter())
        .map(|&node| {
            let [x, y] = track.paper.get(node).copied().unwrap_or([0.0, 0.0]);
            [x / tile, y / tile]
        })
        .collect()
}

/// La textura como imagen de Bevy, con muestreo que se repite y filtrado lineal.
pub fn paper_grain_image() -> bevy::image::Image {
    use bevy::asset::RenderAssetUsages;
    use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    let mut image = bevy::image::Image::new(
        Extent3d { width: GRAIN_SIZE, height: GRAIN_SIZE, depth_or_array_layers: 1 },
        TextureDimension::D2,
        paper_grain(GRAIN_SIZE, 0x00FA_9E70),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..Default::default()
    });
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(data: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [data[i], data[i + 1], data[i + 2], data[i + 3]]
    }

    /// GARANTIZA: tamaño exacto, alfa opaco, gris neutro (no tiñe), nunca más oscuro que el suelo
    /// y con variación real (no es una textura plana).
    #[test]
    fn the_grain_is_subtle_neutral_and_not_flat() {
        let data = paper_grain(GRAIN_SIZE, 7);
        assert_eq!(data.len(), (GRAIN_SIZE * GRAIN_SIZE * 4) as usize);
        let mut distinct = std::collections::BTreeSet::new();
        let mut sum = 0_u64;
        for p in data.chunks_exact(4) {
            assert_eq!(p[3], 255, "alfa opaco");
            assert!(p[0] == p[1] && p[1] == p[2], "gris neutro: no cambia el matiz del papel");
            assert!(p[0] >= GRAIN_FLOOR, "demasiado oscuro: {}", p[0]);
            distinct.insert(p[0]);
            sum += u64::from(p[0]);
        }
        assert!(distinct.len() >= 8, "casi plana: {} niveles", distinct.len());
        let mean = sum as f64 / f64::from(GRAIN_SIZE * GRAIN_SIZE);
        assert!(mean > 240.0, "el papel no debe oscurecerse: media {mean}");
    }

    /// GARANTIZA: determinista por semilla (misma entrada, mismos píxeles; otra semilla, otra
    /// textura).
    #[test]
    fn the_grain_is_deterministic_per_seed() {
        assert_eq!(paper_grain(64, 3), paper_grain(64, 3));
        assert_ne!(paper_grain(64, 3), paper_grain(64, 4));
    }

    /// GARANTIZA: se REPITE sin costura: el salto entre el último y el primer píxel de una fila o
    /// columna no es mayor que el de dos vecinos cualquiera.
    #[test]
    fn the_grain_tiles_without_a_seam() {
        let n = GRAIN_SIZE;
        let data = paper_grain(n, 11);
        let diff = |a: [u8; 4], b: [u8; 4]| f64::from(a[0].abs_diff(b[0]));
        let mean = |pairs: &dyn Fn(u32) -> (f64, f64)| {
            (0..n).map(|i| pairs(i).0 + pairs(i).1).sum::<f64>() / f64::from(2 * n)
        };
        let seam = mean(&|i| {
            (
                diff(px(&data, n, n - 1, i), px(&data, n, 0, i)),
                diff(px(&data, n, i, n - 1), px(&data, n, i, 0)),
            )
        });
        let inside = mean(&|i| {
            let j = (i + 40) % (n - 1);
            (
                diff(px(&data, n, j, i), px(&data, n, j + 1, i)),
                diff(px(&data, n, i, j), px(&data, n, i, j + 1)),
            )
        });
        assert!(seam <= inside * 1.5 + 0.5, "costura: {seam} frente a {inside} entre vecinos");
    }

    /// GARANTIZA: las coordenadas de textura salen del papel SIN plegar (viajan con la hoja), van
    /// de tres en tres por triángulo y no dependen de la barra; una repetición = diagonal / 6.
    #[test]
    fn uvs_come_from_the_flat_paper_three_per_triangle() {
        use engine::fold_track::{FoldTrack, TrackStatus};
        let track = FoldTrack {
            status: TrackStatus::Complete,
            metrics: Default::default(),
            diagonal: 6.0,
            paper: vec![[0.0, 0.0], [3.0, 0.0], [0.0, 1.5]],
            triangles: vec![[0, 1, 2]],
            tri_face: vec![0],
            frames: vec![0.0; 9],
            fold_t: vec![1.0],
            arc: vec![1.0],
            pen_offsets: vec![],
            pen_tris: vec![],
        };
        let uvs = grain_uvs(&track, &[[0, 1, 2], [2, 1, 0]]);
        assert_eq!(uvs.len(), 6);
        // diagonal 6 y 6 repeticiones: una repetición = 1 unidad del papel.
        assert_eq!(uvs[0], [0.0, 0.0]);
        assert_eq!(uvs[1], [3.0, 0.0]);
        assert_eq!(uvs[2], [0.0, 1.5]);
        assert_eq!(uvs[3], uvs[2], "el orden de los vertices es el del triangulo");
        assert!(grain_uvs(&track, &[]).is_empty());
    }
}
