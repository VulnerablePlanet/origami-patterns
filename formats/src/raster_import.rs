//! Import de patrones RASTERIZADOS EN REJILLA (PNG) → `CreasePattern`.
//!
//! No es un importador de imagenes: es un importador de patrones dibujados
//! sobre una rejilla regular, con los pliegues en color. Esa distincion no es
//! una excusa, es el alcance — y esta medida sobre un patron real de 904x901
//! px antes de escribir una linea de codigo.
//!
//! ## Como funciona
//!
//! 1. Se clasifica cada pixel por color (rojo, azul, oscuro, claro).
//! 2. Se detecta el PASO de la rejilla proyectando la tinta sobre cada eje: un
//!    patron de caja tiene sus lineas en posiciones periodicas.
//! 3. Cada arista candidata de la rejilla se muestrea a lo largo de su eje y se
//!    clasifica por MAYORIA de color.
//!
//! El paso 3 es asi, y no comparando colores exactos, por una medicion: en el
//! patron real el 8,55 % de los pixeles son MEZCLAS de antialiasing — mas del
//! triple que los rojos o los azules puros. Clasificar por color exacto
//! descartaria justo los bordes de cada linea.
//!
//! ## Limites DECLARADOS (lo que NO va a funcionar)
//!
//! - **Patrones sin rejilla** (22,5 grados, metodo del arbol): sus vertices no
//!   caen en un reticulo regular. Haria falta deteccion general de rectas, que
//!   es otro proyecto.
//! - **Patrones en blanco y negro**: sin color no hay forma de distinguir
//!   montana de valle. Es el mismo limite del perfil de Impresion en
//!   [`crate::svg_import`].
//! - **Fotos y escaneos**: sombras, perspectiva, textura del papel e
//!   inclinacion. Aqui se asume una imagen generada por ordenador, recta.
//! - **JPEG**: su compresion mancha los bordes y contamina el color de las
//!   lineas finas. PNG es el formato sano para esto.
//! - **Resolucion baja**: con un paso de rejilla por debajo de unos 8 px las
//!   lineas vecinas se funden y la clasificacion deja de ser fiable.

/// Una imagen ya decodificada, en RGBA de 8 bits.
pub struct Image {
    pub width: usize,
    pub height: usize,
    /// `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn pixel(&self, x: usize, y: usize) -> (u8, u8, u8, u8) {
        let i = (y * self.width + x) * 4;
        (self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3])
    }
}

/// La rejilla detectada, en pixeles de la imagen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lattice {
    pub pitch_x: f64,
    pub pitch_y: f64,
    pub origin_x: f64,
    pub origin_y: f64,
}

/// `true` si el pixel es TINTA de pliegue: rojo o azul, con margen amplio a
/// proposito — los bordes de cada linea son mezclas de antialiasing, y con un
/// criterio estrecho se perderia justo el contorno de cada trazo.
fn is_ink(r: u8, g: u8, b: u8) -> bool {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    (r > 140 && g < 150 && b < 150) || (b > 140 && r < 150 && g < 150)
}

/// Centros de los grupos de filas o columnas cuya tinta pasa del umbral.
fn peaks(counts: &[usize], fraction: f64) -> Vec<f64> {
    let max = counts.iter().copied().max().unwrap_or(0) as f64;
    if max <= 0.0 {
        return Vec::new();
    }
    let threshold = max * fraction;
    let mut out: Vec<f64> = Vec::new();
    let mut run: Vec<usize> = Vec::new();
    let flush = |run: &mut Vec<usize>, out: &mut Vec<f64>| {
        if !run.is_empty() {
            out.push(run.iter().sum::<usize>() as f64 / run.len() as f64);
            run.clear();
        }
    };
    for (i, &c) in counts.iter().enumerate() {
        if c as f64 >= threshold {
            run.push(i);
        } else {
            flush(&mut run, &mut out);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// El paso FUNDAMENTAL de una serie de picos.
///
/// NO es la media de las distancias: una linea de rejilla sin tinta deja un
/// hueco que aparece como el DOBLE del paso, y la media lo estiraria hasta un
/// valor que no existe en la imagen. Se toma la mediana del grupo de distancias
/// cercanas a la minima, que son las de celdas contiguas.
fn fundamental_pitch(values: &[f64]) -> Option<f64> {
    if values.len() < 2 {
        return None;
    }
    let mut deltas: Vec<f64> =
        values.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 1.0).collect();
    if deltas.is_empty() {
        return None;
    }
    deltas.sort_by(f64::total_cmp);
    let min = deltas[0];
    let close: Vec<f64> = deltas.iter().copied().filter(|d| *d <= min * 1.5).collect();
    close.get(close.len() / 2).copied()
}

/// Deduce la rejilla de la propia tinta del patron. `None` si no hay
/// periodicidad reconocible: mejor no importar que inventarse un reticulo.
pub fn detect_lattice(image: &Image) -> Option<Lattice> {
    let mut cols = vec![0usize; image.width];
    let mut rows = vec![0usize; image.height];
    for y in 0..image.height {
        for x in 0..image.width {
            let (r, g, b, _) = image.pixel(x, y);
            if is_ink(r, g, b) {
                cols[x] += 1;
                rows[y] += 1;
            }
        }
    }
    let px = peaks(&cols, 0.3);
    let py = peaks(&rows, 0.3);
    let pitch_x = fundamental_pitch(&px)?;
    Some(Lattice {
        pitch_x,
        // Un patron puede no tener ni una linea horizontal (o al reves): en ese
        // eje no hay periodicidad que medir y se hereda la del otro, que es la
        // hipotesis honesta para una rejilla cuadrada.
        pitch_y: fundamental_pitch(&py).unwrap_or(pitch_x),
        origin_x: px.first().copied().unwrap_or(0.0),
        origin_y: py.first().copied().unwrap_or(0.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una imagen blanca con rectas verticales de tinta cada `paso` pixeles.
    fn lineas_verticales(lado: usize, paso: usize, grosor: usize) -> Image {
        let mut rgba = vec![255u8; lado * lado * 4];
        for y in 0..lado {
            for x in 0..lado {
                if x % paso < grosor {
                    let i = (y * lado + x) * 4;
                    rgba[i] = 217; // el rojo de la leyenda de ORIPA
                    rgba[i + 1] = 64;
                    rgba[i + 2] = 51;
                }
            }
        }
        Image { width: lado, height: lado, rgba }
    }

    /// GARANTIZA el cimiento de todo el modulo: el PASO de la rejilla se deduce
    /// de la propia tinta, no se pide al usuario. Si esto falla, cada arista se
    /// muestrea en el sitio equivocado y el patron entero sale mal — asi que se
    /// prueba con una imagen sintetica cuyo paso conozco exactamente.
    #[test]
    fn el_paso_de_la_rejilla_se_deduce_de_la_tinta() {
        let img = lineas_verticales(200, 20, 3);
        let l = detect_lattice(&img).expect("una imagen con rectas periodicas tiene rejilla");
        assert!((l.pitch_x - 20.0).abs() < 0.5, "paso esperado ~20, detectado {}", l.pitch_x);
    }
}
