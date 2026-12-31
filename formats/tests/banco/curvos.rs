//! Patrones con pliegues curvos, en celdas.

use super::patrones::{cuadrado, poligono, Patron, Pliegue};
use engine::cp::CreaseAssignment::{self, Mountain, Valley};
use std::f64::consts::TAU;

type P = (f64, f64);

/// Una curva de `n` tramos por los puntos `f(0)…f(1)`.
fn curva(kind: CreaseAssignment, n: usize, f: impl Fn(f64) -> P) -> Vec<Pliegue> {
    let p: Vec<P> = (0..=n).map(|k| f(k as f64 / n as f64)).collect();
    p.windows(2).map(|w| Pliegue { kind, a: w[0], b: w[1] }).collect()
}

fn ovalo(kind: CreaseAssignment, centro: P, radios: P, giro: f64) -> Vec<Pliegue> {
    let (s, c) = giro.to_radians().sin_cos();
    curva(kind, 96, move |t| {
        let (x, y) = (radios.0 * (TAU * t).cos(), radios.1 * (TAU * t).sin());
        (centro.0 + x * c - y * s, centro.1 + x * s + y * c)
    })
}

fn recta(kind: CreaseAssignment, a: P, b: P) -> Vec<Pliegue> {
    vec![Pliegue { kind, a, b }]
}

/// Nombre y patrón. Los hay en hoja cuadrada, rectangular y redonda.
pub fn curvos() -> Vec<(&'static str, Patron)> {
    let hoja = |papel: Vec<P>, pliegues: Vec<Vec<Pliegue>>| Patron {
        lado: 32,
        papel,
        pliegues: pliegues.concat(),
    };
    let apaisada = || vec![(0.0, 0.0), (32.0, 0.0), (32.0, 20.0), (0.0, 20.0)];
    let c = (16.0, 10.0);
    // Ocho radios desde el centro hasta el borde de una hoja cuadrada de 32.
    let radios = (0..8).map(|k| {
        let a = TAU * (f64::from(k) + 0.3) / 8.0;
        let r = 16.0 / a.cos().abs().max(a.sin().abs());
        let kind = if k % 2 == 0 { Mountain } else { Valley };
        recta(kind, (16.0, 16.0), (16.0 + r * a.cos(), 16.0 + r * a.sin()))
    });
    vec![
        ("un óvalo", hoja(apaisada(), vec![ovalo(Mountain, c, (11.0, 6.0), 0.0)])),
        (
            "óvalos concéntricos",
            hoja(
                apaisada(),
                vec![
                    ovalo(Mountain, c, (13.0, 8.0), 0.0),
                    ovalo(Valley, c, (9.75, 6.0), 0.0),
                    ovalo(Mountain, c, (6.5, 4.0), 0.0),
                    ovalo(Valley, c, (3.25, 2.0), 0.0),
                ],
            ),
        ),
        (
            "óvalo con cruz",
            hoja(
                apaisada(),
                vec![
                    ovalo(Valley, c, (11.0, 6.0), 0.0),
                    recta(Mountain, (0.0, 10.0), (32.0, 10.0)),
                    recta(Mountain, (16.0, 0.0), (16.0, 20.0)),
                ],
            ),
        ),
        (
            "óvalo girado",
            hoja(cuadrado(32), vec![ovalo(Mountain, (15.0, 17.0), (12.0, 6.0), 30.0)]),
        ),
        (
            "círculos concéntricos",
            hoja(
                poligono(96, 32.0),
                (1..5)
                    .map(|k| {
                        let r = 3.0 * f64::from(k);
                        let kind = if k % 2 == 0 { Mountain } else { Valley };
                        ovalo(kind, (16.0, 16.0), (r, r), 0.0)
                    })
                    .collect(),
            ),
        ),
        (
            "círculo y radios",
            hoja(
                cuadrado(32),
                std::iter::once(ovalo(Mountain, (16.0, 16.0), (8.0, 8.0), 0.0))
                    .chain(radios)
                    .collect(),
            ),
        ),
        (
            "arcos de lado a lado",
            hoja(
                apaisada(),
                vec![
                    curva(Mountain, 60, |t| (32.0 * t, 5.0 + 12.0 * t * (1.0 - t))),
                    curva(Valley, 60, |t| (32.0 * t, 12.0 + 12.0 * t * (1.0 - t))),
                ],
            ),
        ),
        (
            "ola",
            hoja(
                apaisada(),
                vec![curva(Mountain, 80, |t| (32.0 * t, 10.0 + 5.0 * (TAU * t).sin()))],
            ),
        ),
    ]
}
