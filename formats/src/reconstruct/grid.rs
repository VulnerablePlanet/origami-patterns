//! Dónde está el papel y en cuántas celdas se divide.

use super::evidence::{Ink, INK};
use super::ReconstructError;

/// Máximo de celdas a lo ancho: por encima, una celda no llega a verse.
const MAX_CELLS: u32 = 200;
/// Parte del peso de los picos que debe caer sobre la rejilla.
const EXPLAINED: f64 = 0.9;

pub(super) struct Grid {
    /// Centro del borde izquierdo y del inferior del papel, en píxeles.
    pub left: f64,
    pub bottom: f64,
    /// Lado de una celda, en píxeles.
    pub step: f64,
    pub nx: u32,
    pub ny: u32,
}

impl Grid {
    /// La misma rejilla con celdas de la mitad de lado.
    pub fn halved(&self) -> Grid {
        Grid { step: self.step / 2.0, nx: 2 * self.nx, ny: 2 * self.ny, ..*self }
    }

    pub fn detect(ink: &Ink, cells: Option<u32>) -> Result<Grid, ReconstructError> {
        let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0, usize::MAX, 0);
        for y in 0..ink.height {
            for x in 0..ink.width {
                if ink.at(x, y) > INK {
                    (x0, x1) = (x0.min(x), x1.max(x));
                    (y0, y1) = (y0.min(y), y1.max(y));
                }
            }
        }
        if x0 == usize::MAX || x1 - x0 < 16 || y1 - y0 < 16 {
            return Err(ReconstructError::Empty);
        }
        // Cuánta tinta hay en cada columna y en cada fila del papel.
        let columnas: Vec<f64> =
            (x0..=x1).map(|x| (y0..=y1).map(|y| ink.at(x, y) as f64).sum()).collect();
        let filas: Vec<f64> =
            (y0..=y1).map(|y| (x0..=x1).map(|x| ink.at(x, y) as f64).sum()).collect();
        let (left, right) = borders(&columnas);
        let (top, bottom) = borders(&filas);
        let (ancho, alto) = (right - left, bottom - top);

        let nx = match cells {
            Some(n) if n > 0 => n,
            _ => {
                // Las rectas dan las columnas y las filas; las de 45 grados también caen en
                // la rejilla y son lo único que hay en algunos patrones.
                let mut picos: Vec<Peak> = Vec::new();
                for (perfil, primero, ultimo, vertical) in
                    [(&columnas, left, right, false), (&filas, top, bottom, true)]
                {
                    let dentro = (primero as usize + 3)..(ultimo as usize).saturating_sub(2);
                    picos.extend(peaks(perfil, dentro, 3).into_iter().map(|(i, peso)| Peak {
                        offset: i - primero,
                        peso,
                        vertical,
                    }));
                }
                let (izq, sup) = (x0 as f64 + left, y0 as f64 + top);
                for signo in [1.0, -1.0] {
                    let (perfil, cero) = diagonal(ink, (x0, x1, y0, y1), (izq, sup), signo);
                    let dentro = 4..perfil.len().saturating_sub(4);
                    picos.extend(peaks(&perfil, dentro, 4).into_iter().map(|(i, peso)| Peak {
                        offset: i - cero,
                        peso,
                        vertical: false,
                    }));
                }
                divisions(&picos, ancho, alto).ok_or(ReconstructError::NoGrid)?
            }
        };
        let step = ancho / nx as f64;
        let ny = (alto / step).round().max(1.0) as u32;
        Ok(Grid { left: x0 as f64 + left, bottom: y0 as f64 + bottom, step, nx, ny })
    }
}

/// Centro de la primera y de la última línea del perfil: los bordes del papel.
fn borders(perfil: &[f64]) -> (f64, f64) {
    let centro = |desde: usize| {
        let ventana = desde.saturating_sub(1)..(desde + 2).min(perfil.len());
        let peso: f64 = ventana.clone().map(|i| perfil[i]).sum();
        ventana.map(|i| i as f64 * perfil[i]).sum::<f64>() / peso
    };
    let n = perfil.len();
    let maximo = |r: std::ops::Range<usize>| r.max_by(|&a, &b| perfil[a].total_cmp(&perfil[b]));
    let primero = maximo(0..4.min(n)).unwrap_or(0);
    let ultimo = maximo(n.saturating_sub(4)..n).unwrap_or(n - 1);
    (centro(primero), centro(ultimo))
}

/// La tinta sumada a lo largo de las diagonales `x − signo·y`, medidas desde la esquina superior
/// izquierda del papel. Devuelve el perfil y el índice que corresponde a esa esquina.
fn diagonal(
    ink: &Ink,
    (x0, x1, y0, y1): (usize, usize, usize, usize),
    (izq, sup): (f64, f64),
    signo: f64,
) -> (Vec<f64>, f64) {
    let largo = (x1 - x0) + (y1 - y0) + 4;
    let cero = if signo > 0.0 { (y1 - y0) as f64 + 2.0 } else { 2.0 };
    let mut perfil = vec![0.0; largo];
    for y in y0..=y1 {
        for x in x0..=x1 {
            // Lo que no es tinta no suma; el resto se reparte entre los dos huecos vecinos.
            let tinta = ink.at(x, y);
            if tinta <= INK {
                continue;
            }
            let d = (x as f64 - izq) - signo * (y as f64 - sup) + cero;
            let i = (d.floor().max(0.0) as usize).min(largo - 2);
            let f = (d - i as f64).clamp(0.0, 1.0);
            perfil[i] += (1.0 - f) * tinta as f64;
            perfil[i + 1] += f * tinta as f64;
        }
    }
    (perfil, cero)
}

/// Las líneas que destacan en el perfil: `(posición, cuánto sobresalen)`. Una línea que va en la
/// dirección del perfil sobresale de lo que tiene a `lado` píxeles; las que lo cruzan, apenas.
fn peaks(perfil: &[f64], dentro: std::ops::Range<usize>, lado: usize) -> Vec<(f64, f64)> {
    let sobresale = |i: usize| {
        let a = perfil[i.saturating_sub(lado)];
        let b = perfil[(i + lado).min(perfil.len() - 1)];
        perfil[i] - a.max(b)
    };
    let corte = 0.15 * dentro.clone().map(sobresale).fold(0.0, f64::max);
    dentro
        .filter(|&i| {
            sobresale(i) > corte && perfil[i] >= perfil[i - 1] && perfil[i] > perfil[i + 1]
        })
        .map(|i| {
            let base = perfil[i] - sobresale(i);
            let w = |j: usize| (perfil[j] - base).max(0.0);
            let fino = (w(i + 1) - w(i - 1)) / (w(i - 1) + w(i) + w(i + 1));
            (i as f64 + fino, sobresale(i))
        })
        .collect()
}

struct Peak {
    /// Distancia en píxeles a la esquina del papel.
    offset: f64,
    peso: f64,
    /// Se mide contra el paso vertical (las filas) y no contra el horizontal.
    vertical: bool,
}

/// El menor número de celdas cuya rejilla explica los picos.
fn divisions(picos: &[Peak], ancho: f64, alto: f64) -> Option<u32> {
    let total: f64 = picos.iter().map(|p| p.peso).sum();
    if total <= 0.0 {
        return None;
    }
    (2..=MAX_CELLS).find(|&n| {
        let paso = ancho / n as f64;
        let paso_y = alto / (alto / paso).round().max(1.0);
        let tolerancia = (paso / 4.0).min(1.0);
        let explicado: f64 = picos
            .iter()
            .filter(|pico| {
                let p = if pico.vertical { paso_y } else { paso };
                (pico.offset - (pico.offset / p).round() * p).abs() <= tolerancia
            })
            .map(|pico| pico.peso)
            .sum();
        explicado >= EXPLAINED * total
    })
}
