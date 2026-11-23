//! Tests de `engine::flat_layers::math` (lote F1-A, tarea 1A.2).
//!
//! `atan2` aparece aquí SOLO como oráculo: el módulo no puede usarlo (I7).

use engine::flat_layers::math::{
    bounding_box, min_line_length, order_pair, pair_key, polygon_area2, pseudo_angle, sort_faces,
    unpair_key, Pt,
};

/// Generador congruencial determinista (sin dependencias).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 11
    }
    /// Uniforme en [-1, 1).
    fn unit(&mut self) -> f64 {
        (self.next() as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
    }
}

/// Ángulo de referencia en [0, 2π) (oráculo).
fn atan2_angle(dx: f64, dy: f64) -> f64 {
    let a = dy.atan2(dx);
    if a < 0.0 {
        a + 2.0 * std::f64::consts::PI
    } else {
        a
    }
}

#[test]
fn el_pseudo_angulo_ordena_como_atan2_en_cien_mil_direcciones() {
    let mut rng = Lcg(0x5EED_0001);
    let mut dirs: Vec<(f64, f64)> = Vec::new();
    for _ in 0..100_000 {
        let (x, y) = (rng.unit(), rng.unit());
        if x == 0.0 && y == 0.0 {
            continue;
        }
        dirs.push((x, y));
    }
    let mut by_ref: Vec<usize> = (0..dirs.len()).collect();
    by_ref.sort_by(|&i, &j| {
        atan2_angle(dirs[i].0, dirs[i].1).total_cmp(&atan2_angle(dirs[j].0, dirs[j].1))
    });
    // Mismo orden cíclico: recorrer en el orden del oráculo da un pseudo-ángulo no
    // decreciente, salvo empates numéricos (diferencias de atan2 < 1e-12).
    let mut inversions = 0usize;
    for w in by_ref.windows(2) {
        let (a, b) = (w[0], w[1]);
        let gap = atan2_angle(dirs[b].0, dirs[b].1) - atan2_angle(dirs[a].0, dirs[a].1);
        let pa = pseudo_angle(dirs[a].0, dirs[a].1);
        let pb = pseudo_angle(dirs[b].0, dirs[b].1);
        if pb < pa && gap > 1e-12 {
            inversions += 1;
        }
    }
    assert_eq!(inversions, 0, "el pseudo-ángulo no es monótono respecto de atan2");
}

#[test]
fn el_pseudo_angulo_en_los_ejes_y_su_rango() {
    assert_eq!(pseudo_angle(1.0, 0.0), 0.0);
    assert_eq!(pseudo_angle(0.0, 1.0), 1.0);
    assert_eq!(pseudo_angle(-1.0, 0.0), 2.0);
    assert_eq!(pseudo_angle(0.0, -1.0), 3.0);
    assert_eq!(pseudo_angle(0.0, 0.0), 0.0);
    // Invariante a la escala positiva (es una función de la dirección).
    assert_eq!(pseudo_angle(3.0, 3.0), pseudo_angle(1.0, 1.0));
    let mut rng = Lcg(7);
    for _ in 0..10_000 {
        let p = pseudo_angle(rng.unit(), rng.unit());
        assert!((0.0..=4.0).contains(&p), "fuera de rango: {p}");
    }
    // Un hilo por debajo del eje +x: a lo sumo 4 (redondea).
    assert!(pseudo_angle(1.0, -1e-300) <= 4.0);
}

#[test]
fn la_longitud_minima_y_el_area_y_la_caja() {
    let lines: Vec<[Pt; 2]> =
        vec![[[0.0, 0.0], [3.0, 4.0]], [[1.0, 1.0], [1.0, 3.0]], [[0.0, 0.0], [10.0, 0.0]]];
    assert_eq!(min_line_length(&lines), 2.0);
    assert!(min_line_length(&[]).is_infinite());
    // Cuadrado unidad antihorario: 2·área = 2.
    let sq: Vec<Pt> = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    assert_eq!(polygon_area2(&sq), 2.0);
    let rev: Vec<Pt> = sq.iter().rev().copied().collect();
    assert_eq!(polygon_area2(&rev), -2.0);
    let (lo, hi) = bounding_box(&[[1.0, 5.0], [-2.0, 3.0], [4.0, -1.0]]);
    assert_eq!((lo, hi), ([-2.0, -1.0], [4.0, 5.0]));
}

#[test]
fn las_caras_se_ordenan_por_area_decreciente_y_estable() {
    let v: Vec<Pt> = vec![
        [0.0, 0.0],
        [4.0, 0.0],
        [4.0, 4.0],
        [0.0, 4.0], // cuadrado grande: 0..3
        [10.0, 0.0],
        [11.0, 0.0],
        [11.0, 1.0],
        [10.0, 1.0], // cuadrado chico: 4..7
        [20.0, 0.0],
        [21.0, 0.0],
        [21.0, 1.0],
        [20.0, 1.0], // chico idéntico en área: 8..11
        [30.0, 0.0],
        [30.0, 5.0],
        [35.0, 5.0], // horario (área negativa): 12..14
    ];
    let mut fv = vec![vec![4, 5, 6, 7], vec![12, 13, 14], vec![0, 1, 2, 3], vec![8, 9, 10, 11]];
    sort_faces(&mut fv, &v);
    assert_eq!(fv, vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7], vec![8, 9, 10, 11], vec![12, 13, 14]]);
}

#[test]
fn las_claves_de_pares_se_ordenan_numericamente() {
    assert_eq!(order_pair(9, 10), (9, 10));
    assert_eq!(order_pair(10, 9), (9, 10));
    // Como cadenas "10" < "9"; como números no: es la desviación 2 del módulo.
    assert!(pair_key(9, 100) < pair_key(10, 11));
    assert_eq!(pair_key(7, 3), pair_key(3, 7));
    assert_eq!(unpair_key(pair_key(70_000, 5)), (5, 70_000));
    let mut rng = Lcg(99);
    for _ in 0..1000 {
        let (a, b) = ((rng.next() % 1_000_000) as u32, (rng.next() % 1_000_000) as u32);
        let k = pair_key(a, b);
        assert_eq!(unpair_key(k), order_pair(a, b));
    }
}
