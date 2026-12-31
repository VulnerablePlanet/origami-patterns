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

/// Un patrón de `lado` celdas a lo ancho: coordenadas en celdas, `y` hacia arriba.
#[derive(Debug, Clone)]
pub struct Patron {
    pub lado: u32,
    /// El contorno; su caja empieza en el origen.
    pub papel: Vec<(f64, f64)>,
    pub pliegues: Vec<Pliegue>,
}

pub fn cuadrado(lado: u32) -> Vec<(f64, f64)> {
    let l = lado as f64;
    vec![(0.0, 0.0), (l, 0.0), (l, l), (0.0, l)]
}

impl Patron {
    /// El mismo patrón con la `y` al revés.
    pub fn volteado(&self) -> Patron {
        let alto = caja(&self.papel).1;
        let v = |p: (f64, f64)| (p.0, alto - p.1);
        let pliegues =
            self.pliegues.iter().map(|p| Pliegue { kind: p.kind, a: v(p.a), b: v(p.b) }).collect();
        let papel = self.papel.iter().map(|&p| v(p)).collect();
        Patron { lado: self.lado, papel, pliegues }
    }

    /// Lo que leyó el importador, llevado a la caja del papel de `referencia`.
    pub fn de_lectura(cp: &CreasePattern, referencia: &Patron) -> Patron {
        let (ancho, alto) = caja(&referencia.papel);
        let mut leido = Patron::de_importado(cp, referencia.lado);
        let l = referencia.lado as f64;
        for p in leido.pliegues.iter_mut().flat_map(|p| [&mut p.a, &mut p.b]) {
            *p = (p.0 / l * ancho, p.1 / l * alto);
        }
        leido.papel = referencia.papel.clone();
        leido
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
        Patron { lado, papel: cuadrado(lado), pliegues }
    }
}

/// Ancho y alto de un contorno que empieza en el origen.
pub fn caja(papel: &[(f64, f64)]) -> (f64, f64) {
    papel.iter().fold((0.0, 0.0), |c: (f64, f64), p| (c.0.max(p.0), c.1.max(p.1)))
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

/// Números al azar repetibles.
struct Azar(u64);

impl Azar {
    fn new(semilla: u64) -> Azar {
        Azar(semilla.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn hasta(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }

    fn fraccion(&mut self) -> f64 {
        self.hasta(1 << 30) as f64 / (1u64 << 30) as f64
    }
}

/// Hasta dónde llega lo plegado en la dirección `n`.
fn extension(caras: &[Cara], n: P) -> (f64, f64) {
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for cara in caras {
        for &p in &cara.poligono {
            let q = cara.plegado(p);
            let v = n.0 * q.0 + n.1 * q.1;
            (lo, hi) = (lo.min(v), hi.max(v));
        }
    }
    (lo, hi)
}

/// Dobla `papel` (convexo) por las rectas `n · x = c` que va proponiendo `recta`. Descarta un
/// doblez que deje dos vértices a menos de `hueco`: en un dibujo no se distinguirían.
fn plegar(
    lado: u32,
    papel: Vec<P>,
    dobleces: usize,
    hueco: f64,
    mut recta: impl FnMut(&[Cara]) -> Option<(P, f64)>,
) -> Patron {
    let mut caras =
        vec![Cara { poligono: papel.clone(), m: [[1.0, 0.0], [0.0, 1.0]], t: (0.0, 0.0) }];
    let mut pliegues: Vec<Pliegue> = Vec::new();
    // Las esquinas de verdad; las de un papel redondo casi no doblan y no se notan.
    let mut nudos: Vec<P> = (0..papel.len())
        .filter(|&i| {
            let [a, b, c] = [papel.len() - 1, 0, 1].map(|k| papel[(i + k) % papel.len()]);
            let (u, v) = ((b.0 - a.0, b.1 - a.1), (c.0 - b.0, c.1 - b.1));
            (u.0 * v.1 - u.1 * v.0).abs() > 0.2 * u.0.hypot(u.1) * v.0.hypot(v.1)
        })
        .map(|i| papel[i])
        .collect();
    let mut hechos = 0;
    for _ in 0..dobleces * 50 {
        if hechos == dobleces {
            break;
        }
        let Some((n, c)) = recta(&caras) else { continue };
        let (lo, hi) = extension(&caras, n);
        // Se mueve el lado más corto, para que la figura no se salga de sí misma.
        let signo = if hi - c <= c - lo { 1.0 } else { -1.0 };

        let mut nuevas = Vec::new();
        let mut cortes = Vec::new();
        for cara in &caras {
            let lado_de = |p: P| {
                let q = cara.plegado(p);
                let d = n.0 * q.0 + n.1 * q.1 - c;
                if d.abs() < 1e-9 {
                    0.0
                } else {
                    d
                }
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
        if hueco > 0.0 {
            let d = |a: P, b: P| (a.0 - b.0).hypot(a.1 - b.1);
            let mut todos = nudos.clone();
            let mut junto = false;
            for p in cortes.iter().flat_map(|c| [c.a, c.b]) {
                junto |= todos.iter().any(|&q| (1e-6..hueco).contains(&d(p, q)));
                todos.push(p);
            }
            // Ni un vértice pegado a un pliegue que no es suyo.
            let roza = |c: &Pliegue, p: P| {
                let l = d(c.a, c.b);
                (1e-6..hueco / 2.0).contains(&(d(c.a, p) + d(p, c.b) - l))
                    && d(c.a, p) > 1e-6
                    && d(c.b, p) > 1e-6
            };
            junto |= cortes.iter().chain(&pliegues).any(|c| todos.iter().any(|&p| roza(c, p)));
            if junto {
                continue;
            }
            nudos = todos;
        }
        caras = nuevas;
        pliegues.extend(cortes);
        hechos += 1;
    }
    Patron { lado, papel, pliegues }
}

/// Dobla una hoja de `lado × lado` celdas `dobleces` veces por líneas rectas o a 45 grados.
pub fn plegar_hoja(lado: u32, dobleces: usize, semilla: u64) -> Patron {
    let mut azar = Azar::new(semilla);
    plegar(lado, cuadrado(lado), dobleces, 0.0, |caras| {
        // Las diagonales solo en `x ± y` par: así todo cruce cae en un nudo entero.
        let (n, paso): (P, i64) = match azar.hasta(4) {
            0 => ((1.0, 0.0), 1),
            1 => ((0.0, 1.0), 1),
            2 => ((1.0, 1.0), 2),
            _ => ((1.0, -1.0), 2),
        };
        let (lo, hi) = extension(caras, n);
        let primero = (lo as i64).div_euclid(paso) + 1;
        let ultimo = (hi as i64 - 1).div_euclid(paso);
        if ultimo < primero {
            return None;
        }
        let c = ((primero + azar.hasta((ultimo - primero + 1) as u64) as i64) * paso) as f64;
        Some((n, c))
    })
}

/// Dobla un papel cualquiera por ángulos múltiplos de `angulo` grados (0 = cualquiera). La mitad
/// de los dobleces pasan por un vértice que ya hay, como en los diseños de verdad.
pub fn plegar_libre(papel: Vec<P>, angulo: f64, dobleces: usize, semilla: u64) -> Patron {
    let mut azar = Azar::new(semilla);
    let lado = caja(&papel).0.round() as u32;
    plegar(lado, papel, dobleces, lado as f64 / 32.0, |caras| {
        let a = if angulo > 0.0 {
            angulo * azar.hasta((180.0 / angulo) as u64) as f64
        } else {
            180.0 * azar.fraccion()
        };
        let n = (a.to_radians().cos(), a.to_radians().sin());
        let (lo, hi) = extension(caras, n);
        let por_un_vertice = azar.hasta(2) == 0;
        let c = if por_un_vertice {
            let cara = &caras[azar.hasta(caras.len() as u64) as usize];
            let p = cara.poligono[azar.hasta(cara.poligono.len() as u64) as usize];
            let q = cara.plegado(p);
            n.0 * q.0 + n.1 * q.1
        } else {
            lo + (0.2 + 0.6 * azar.fraccion()) * (hi - lo)
        };
        Some((n, c))
    })
}

/// Una hoja doblada como un paraguas: `2^mitades` radios y los `radios` de los anillos, de fuera
/// adentro. De lejos los anillos parecen círculos, pero son polígonos con un vértice en cada radio,
/// y pliega plano.
pub fn paraguas(papel: Vec<P>, mitades: u32, radios: &[f64]) -> Patron {
    let (ancho, alto) = caja(&papel);
    let centro = (ancho / 2.0, alto / 2.0);
    let (mut hechos, mut eje_final) = (0, None);
    plegar(ancho.round() as u32, papel, mitades as usize + radios.len(), 0.0, |caras| {
        let q = caras[0].plegado(centro);
        // La bisectriz de lo doblado hasta ahora: la primera vez, toda la vuelta.
        let puntas: Vec<P> = caras
            .iter()
            .flat_map(|c| c.poligono.iter().map(|&p| c.plegado(p)))
            .map(|p| (p.0 - q.0, p.1 - q.1))
            .filter(|p| p.0.hypot(p.1) > 1e-6)
            .collect();
        let suma = puntas.iter().fold((0.0, 0.0), |s, p| {
            let r = p.0.hypot(p.1);
            (s.0 + p.0 / r, s.1 + p.1 / r)
        });
        let eje = if hechos == 0 { 0.0 } else { suma.1.atan2(suma.0) };
        let abertura = puntas.iter().map(|p| {
            let a = p.1.atan2(p.0) - eje;
            a.sin().atan2(a.cos())
        });
        let (lo, hi) = abertura.fold((0.0f64, 0.0f64), |(lo, hi), a| (lo.min(a), hi.max(a)));
        let mut medio = if hechos == 0 { 0.0 } else { eje + (lo + hi) / 2.0 };
        if hechos >= mitades {
            // Lo que asoma al doblar un anillo no tuerce los siguientes.
            medio = *eje_final.get_or_insert(medio);
        }
        let (s, c) = medio.sin_cos();
        let (n, d) = match radios.get((hechos as usize).wrapping_sub(mitades as usize)) {
            Some(r) => ((c, s), *r),
            None => ((-s, c), 0.0),
        };
        hechos += 1;
        Some((n, n.0 * q.0 + n.1 * q.1 + d))
    })
}

/// Un polígono regular de `lados` lados y `ancho` de caja, con la caja en el origen.
pub fn poligono(lados: usize, ancho: f64) -> Vec<P> {
    let puntos: Vec<P> = (0..lados)
        .map(|k| {
            let a = std::f64::consts::TAU * (k as f64 + 0.5) / lados as f64;
            (a.sin(), -a.cos())
        })
        .collect();
    let x0 = puntos.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let y0 = puntos.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let x1 = puntos.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    let k = ancho / (x1 - x0);
    puntos.into_iter().map(|p| ((p.0 - x0) * k, (p.1 - y0) * k)).collect()
}
