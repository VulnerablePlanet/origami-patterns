//! Patrones en rejilla con solución conocida.
//!
//! Se doblan como una hoja de verdad: cada doblez simple atraviesa TODAS las capas, así que el
//! resultado pliega plano por construcción y el monte/valle de cada tramo sale de si la capa que
//! se dobla está boca arriba o boca abajo. No son diseños de nadie.

use engine::cp::{CreaseAssignment, CreasePattern};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pliegue {
    pub kind: CreaseAssignment,
    pub a: (f64, f64),
    pub b: (f64, f64),
}

/// Un patrón cuadrado de `lado` celdas: coordenadas en celdas, `y` hacia arriba, sin contorno.
#[derive(Debug, Clone)]
pub struct Patron {
    pub lado: u32,
    pub pliegues: Vec<Pliegue>,
}

impl Patron {
    /// El mismo patrón con la `y` al revés.
    pub fn volteado(&self) -> Patron {
        let v = |p: (f64, f64)| (p.0, self.lado as f64 - p.1);
        let pliegues =
            self.pliegues.iter().map(|p| Pliegue { kind: p.kind, a: v(p.a), b: v(p.b) }).collect();
        Patron { lado: self.lado, pliegues }
    }

    /// Lo que leyó el importador, llevado a celdas por la caja de sus vértices (el papel).
    pub fn de_importado(cp: &CreasePattern, lado: u32) -> Patron {
        let min = |f: fn(f64, f64) -> f64, v: fn(&(f64, f64)) -> f64, ini| {
            cp.vertices.iter().map(|p| v(&(p.position.x, p.position.y))).fold(ini, f)
        };
        let x0 = min(f64::min, |p| p.0, f64::INFINITY);
        let y0 = min(f64::min, |p| p.1, f64::INFINITY);
        let ancho = min(f64::max, |p| p.0, f64::NEG_INFINITY) - x0;
        let alto = min(f64::max, |p| p.1, f64::NEG_INFINITY) - y0;
        let en_celdas = |v: usize| {
            let p = cp.vertices[v].position;
            ((p.x - x0) / ancho * lado as f64, (p.y - y0) / alto * lado as f64)
        };
        let pliegues = cp
            .creases
            .iter()
            .filter(|c| c.assignment.is_fold())
            .map(|c| Pliegue { kind: c.assignment, a: en_celdas(c.v0), b: en_celdas(c.v1) })
            .collect();
        Patron { lado, pliegues }
    }
}

type P = (f64, f64);

/// Un trozo de papel (convexo) y dónde está ahora: `plegado = m · papel + t`.
#[derive(Clone)]
struct Cara {
    poligono: Vec<P>,
    m: [[f64; 2]; 2],
    t: P,
}

impl Cara {
    fn plegado(&self, p: P) -> P {
        (
            self.m[0][0] * p.0 + self.m[0][1] * p.1 + self.t.0,
            self.m[1][0] * p.0 + self.m[1][1] * p.1 + self.t.1,
        )
    }

    /// La misma cara tras reflejar lo plegado en la recta `n · x = c`.
    fn reflejada(&self, n: P, c: f64) -> ([[f64; 2]; 2], P) {
        let k = 2.0 / (n.0 * n.0 + n.1 * n.1);
        let r = [[1.0 - k * n.0 * n.0, -k * n.0 * n.1], [-k * n.0 * n.1, 1.0 - k * n.1 * n.1]];
        let fila = |i: usize, j: usize| r[i][0] * self.m[0][j] + r[i][1] * self.m[1][j];
        let m = [[fila(0, 0), fila(0, 1)], [fila(1, 0), fila(1, 1)]];
        let t = (
            r[0][0] * self.t.0 + r[0][1] * self.t.1 + k * c * n.0,
            r[1][0] * self.t.0 + r[1][1] * self.t.1 + k * c * n.1,
        );
        (m, t)
    }
}

/// La parte del polígono convexo con `lado(p) * signo >= 0`.
fn recortar(poligono: &[P], lado: impl Fn(P) -> f64, signo: f64) -> Vec<P> {
    let mut out = Vec::new();
    for (i, &a) in poligono.iter().enumerate() {
        let b = poligono[(i + 1) % poligono.len()];
        let (sa, sb) = (lado(a) * signo, lado(b) * signo);
        if sa >= 0.0 {
            out.push(a);
        }
        if sa * sb < 0.0 {
            let f = sa / (sa - sb);
            out.push((a.0 + f * (b.0 - a.0), a.1 + f * (b.1 - a.1)));
        }
    }
    out
}

/// Máximo de trozos: por encima, las líneas quedan demasiado juntas para parecer un patrón.
const MAX_CARAS: usize = 400;

/// Dobla una hoja de `lado × lado` celdas `dobleces` veces por líneas rectas o a 45 grados.
pub fn plegar_hoja(lado: u32, dobleces: usize, semilla: u64) -> Patron {
    let mut estado = semilla.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut azar = move |n: u64| {
        estado ^= estado << 13;
        estado ^= estado >> 7;
        estado ^= estado << 17;
        estado % n
    };
    let l = lado as f64;
    let mut caras = vec![Cara {
        poligono: vec![(0.0, 0.0), (l, 0.0), (l, l), (0.0, l)],
        m: [[1.0, 0.0], [0.0, 1.0]],
        t: (0.0, 0.0),
    }];
    let mut pliegues = Vec::new();
    let mut hechos = 0;
    for _ in 0..dobleces * 50 {
        if hechos == dobleces {
            break;
        }
        // Las diagonales solo en `x ± y` par: así todo cruce cae en un nudo entero.
        let (n, paso): (P, i64) = match azar(4) {
            0 => ((1.0, 0.0), 1),
            1 => ((0.0, 1.0), 1),
            2 => ((1.0, 1.0), 2),
            _ => ((1.0, -1.0), 2),
        };
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for cara in &caras {
            for &p in &cara.poligono {
                let q = cara.plegado(p);
                let v = n.0 * q.0 + n.1 * q.1;
                (lo, hi) = (lo.min(v), hi.max(v));
            }
        }
        let primero = (lo as i64).div_euclid(paso) + 1;
        let ultimo = (hi as i64 - 1).div_euclid(paso);
        if ultimo < primero {
            continue;
        }
        let c = ((primero + azar((ultimo - primero + 1) as u64) as i64) * paso) as f64;
        // Se mueve el lado más corto, para que la figura no se salga de sí misma.
        let signo = if hi - c <= c - lo { 1.0 } else { -1.0 };

        let mut nuevas = Vec::new();
        let mut cortes = Vec::new();
        for cara in &caras {
            let lado_de = |p: P| {
                let q = cara.plegado(p);
                n.0 * q.0 + n.1 * q.1 - c
            };
            let fija = recortar(&cara.poligono, lado_de, -signo);
            let movida = recortar(&cara.poligono, lado_de, signo);
            let area = |v: &[P]| v.len() >= 3 && v.iter().any(|&p| lado_de(p) != 0.0);
            if area(&fija) && area(&movida) {
                let corte: Vec<P> = fija.iter().copied().filter(|&p| lado_de(p) == 0.0).collect();
                if let [a, b] = corte[..] {
                    let boca_arriba =
                        cara.m[0][0] * cara.m[1][1] - cara.m[0][1] * cara.m[1][0] > 0.0;
                    let kind = if boca_arriba {
                        CreaseAssignment::Valley
                    } else {
                        CreaseAssignment::Mountain
                    };
                    cortes.push(Pliegue { kind, a, b });
                }
            }
            if area(&fija) {
                nuevas.push(Cara { poligono: fija, m: cara.m, t: cara.t });
            }
            if area(&movida) {
                let (m, t) = cara.reflejada(n, c);
                nuevas.push(Cara { poligono: movida, m, t });
            }
        }
        if cortes.is_empty() || nuevas.len() > MAX_CARAS {
            continue;
        }
        caras = nuevas;
        pliegues.extend(cortes);
        hechos += 1;
    }
    Patron { lado, pliegues }
}
