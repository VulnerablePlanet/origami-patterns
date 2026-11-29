//! Triangulación de celdas del overlay (cambio `estado-plano-con-capas`, tarea 2A.2).
//!
//! Lo que se exige de `triangulate_cell`:
//! * CONFORME: el borde de la triangulación es EXACTAMENTE el borde de la celda (todos sus
//!   puntos, también los colineales), sin T-junctions: cada arista no dirigida aparece una
//!   vez si es del borde y dos si es interior;
//! * sin triángulos de área 0 y todos antihorarios;
//! * el área total es la de la celda (a la tolerancia de los puntos casi colineales);
//! * determinista y sin pánico, también con celdas astilla, espolones y agujeros.

use engine::flat_figure::triangulate::{triangulate_cell, TriangulationError};
use engine::flat_layers::math::Pt;
use std::collections::BTreeMap;

const EPS: f64 = 1e-9;

fn area2(p: &[Pt], t: [usize; 3]) -> f64 {
    let (a, b, c) = (p[t[0]], p[t[1]], p[t[2]]);
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn polygon_area2(p: &[Pt], cycle: &[usize]) -> f64 {
    let mut s = 0.0;
    for i in 0..cycle.len() {
        let (a, b) = (p[cycle[i]], p[cycle[(i + 1) % cycle.len()]]);
        s += a[0] * b[1] - b[0] * a[1];
    }
    s
}

/// Conteo de aristas no dirigidas de los triángulos.
fn edge_counts(tris: &[[usize; 3]]) -> BTreeMap<(usize, usize), usize> {
    let mut m = BTreeMap::new();
    for t in tris {
        for i in 0..3 {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            *m.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    m
}

/// Aristas del borde esperado: las del ciclo con multiplicidad IMPAR (un espolón se recorre
/// dos veces y no es borde).
fn expected_boundary(cycle: &[usize]) -> Vec<(usize, usize)> {
    let mut m: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for i in 0..cycle.len() {
        let (a, b) = (cycle[i], cycle[(i + 1) % cycle.len()]);
        if a != b {
            *m.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    }
    m.into_iter().filter(|(_, n)| n % 2 == 1).map(|(e, _)| e).collect()
}

/// Comprueba conformidad, orientación y área; devuelve las áreas de los triángulos.
fn check(p: &[Pt], cycle: &[usize], tris: &[[usize; 3]], area_tol: f64) {
    for t in tris {
        assert!(area2(p, *t) > 0.0, "triángulo {t:?} de área <= 0 o con orientación negativa");
    }
    let counts = edge_counts(tris);
    let boundary: Vec<(usize, usize)> =
        counts.iter().filter(|(_, &n)| n == 1).map(|(&e, _)| e).collect();
    assert!(counts.values().all(|&n| n == 1 || n == 2), "arista no manifold: {counts:?}");
    assert_eq!(boundary, expected_boundary(cycle), "el borde de la malla no es el de la celda");
    let total: f64 = tris.iter().map(|t| area2(p, *t)).sum();
    let want = polygon_area2(p, cycle).abs();
    assert!((total - want).abs() <= area_tol, "área {total} contra {want}");
}

fn tri_ok(p: &[Pt], cycle: &[usize]) -> Vec<[usize; 3]> {
    let t = triangulate_cell(p, cycle, EPS).expect("triangula");
    check(p, cycle, &t, 1e-9);
    t
}

#[test]
fn un_cuadrado_da_dos_triangulos() {
    let p = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let t = tri_ok(&p, &[0, 1, 2, 3]);
    assert_eq!(t.len(), 2);
}

#[test]
fn el_sentido_del_recorrido_no_importa() {
    let p = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let t = tri_ok(&p, &[3, 2, 1, 0]);
    assert_eq!(t.len(), 2);
}

#[test]
fn los_puntos_colineales_de_los_lados_son_vertices_de_la_malla() {
    // Cuadrado con 2 puntos en la base, 1 a la derecha y 3 arriba.
    let p = [
        [0.0, 0.0],
        [1.0, 0.0],
        [2.0, 0.0],
        [3.0, 0.0],
        [3.0, 1.5],
        [3.0, 3.0],
        [2.0, 3.0],
        [1.5, 3.0],
        [1.0, 3.0],
        [0.0, 3.0],
        [0.0, 1.0],
    ];
    let cycle: Vec<usize> = (0..p.len()).collect();
    let t = tri_ok(&p, &cycle);
    // Sin T-junctions: cada punto del borde participa en alguna arista de borde (comprobado
    // por `expected_boundary`), y no hay triángulos de área 0 (comprobado en `check`).
    assert!(t.len() >= 2);
    for i in 0..p.len() {
        assert!(t.iter().any(|tri| tri.contains(&i)), "el punto {i} no está en la malla");
    }
}

#[test]
fn un_triangulo_con_los_tres_lados_subdivididos_es_conforme() {
    let p = [
        [0.0, 0.0],
        [1.0, 0.0],
        [2.0, 0.0],
        [3.0, 0.0],
        [2.0, 1.0],
        [1.0, 2.0],
        [0.0, 3.0],
        [0.0, 2.0],
        [0.0, 1.0],
    ];
    let cycle: Vec<usize> = (0..p.len()).collect();
    tri_ok(&p, &cycle);
}

#[test]
fn una_celda_concava_en_l_es_conforme() {
    let p = [
        [0.0, 0.0],
        [2.0, 0.0],
        [4.0, 0.0],
        [4.0, 1.0],
        [2.0, 1.0],
        [2.0, 2.0],
        [2.0, 4.0],
        [0.0, 4.0],
        [0.0, 2.0],
    ];
    let cycle: Vec<usize> = (0..p.len()).collect();
    let t = tri_ok(&p, &cycle);
    assert!(t.len() >= 4);
}

#[test]
fn un_espolon_dentro_de_la_celda_no_aparece_en_la_malla() {
    // Cuadrado con un segmento colgante (de 1 a un punto interior 4) recorrido dos veces.
    let p = [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0], [1.0, 1.0]];
    let t = tri_ok(&p, &[0, 1, 4, 1, 2, 3]);
    assert!(!t.iter().any(|tri| tri.contains(&4)), "el espolón no debe entrar en la malla");
}

#[test]
fn una_celda_pellizcada_en_un_vertice_se_parte_en_dos_lobulos() {
    // Dos cuadrados unidos por un vértice (figura de ocho) recorridos como una sola celda.
    let p = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [2.0, 1.0], [2.0, 2.0], [1.0, 2.0], [0.0, 1.0]];
    // Lóbulo A: 0,1,2,6 ; lóbulo B: 2,3,4,5 (comparten el punto 2).
    let t = tri_ok(&p, &[0, 1, 2, 3, 4, 5, 2, 6]);
    assert_eq!(t.len(), 4);
}

#[test]
fn una_celda_con_agujero_unido_por_puente_es_un_error_no_una_malla_inventada() {
    // Cuadrado exterior CCW; agujero interior recorrido en sentido opuesto, unido por un puente.
    let p = [
        [0.0, 0.0],
        [4.0, 0.0],
        [4.0, 4.0],
        [0.0, 4.0],
        [1.0, 1.0],
        [1.0, 3.0],
        [3.0, 3.0],
        [3.0, 1.0],
    ];
    // 0 -> 1 -> 2 -> 3 -> (puente 0->4) agujero CW 4,5,6,7 -> (puente 4->0) ...
    let r = triangulate_cell(&p, &[0, 1, 2, 3, 0, 4, 5, 6, 7, 4], EPS);
    assert_eq!(r, Err(TriangulationError::HoleInCell));
}

#[test]
fn las_celdas_astilla_no_entran_en_panico() {
    // Todos los puntos casi colineales (dentro de eps): sin área, sin triángulos.
    let p = [[0.0, 0.0], [1.0, 1e-12], [2.0, 0.0], [1.0, -1e-12]];
    let t = triangulate_cell(&p, &[0, 1, 2, 3], EPS).expect("no es un error");
    assert!(t.is_empty());
    // Una astilla de ancho > eps: triangula y es conforme.
    let q = [[0.0, 0.0], [1.0, 0.0], [2.0, 1e-6], [1.0, 1e-6]];
    let t = triangulate_cell(&q, &[0, 1, 2, 3], 1e-9).expect("astilla");
    assert!(!t.is_empty());
    for tri in &t {
        assert!(area2(&q, *tri) > 0.0);
    }
    // Entradas malas: error o vacío, nunca pánico.
    assert_eq!(triangulate_cell(&q, &[0, 1, 9], 1e-9), Err(TriangulationError::BadIndex));
    assert!(triangulate_cell(&q, &[], 1e-9).expect("vacío").is_empty());
    assert!(triangulate_cell(&q, &[0, 1], 1e-9).expect("dos puntos").is_empty());
    let nan = [[f64::NAN, 0.0], [1.0, 0.0], [0.0, 1.0]];
    let _ = triangulate_cell(&nan, &[0, 1, 2], 1e-9);
}

/// GARANTIZA: un triángulo FINO, de altura del orden del `eps` del overlay, es una celda y se
/// cubre entera; no es una astilla. Es la celda de la grulla que se perdía (base ~5,2e-3,
/// altura ~1,1e-3): el `eps` del overlay sale 3,2e-4, 6,4e-4 o 1,3e-3 según la NUMERACIÓN del
/// patrón, y con los dos últimos la celda se descartaba y dejaba un agujero en las 18 caras de su
/// pila (31 caras de la figura con menos área de la que tienen).
#[test]
fn un_triangulo_fino_del_orden_de_eps_es_una_celda_y_se_cubre() {
    let p = [[0.0, 0.0], [5.2e-3, 0.0], [2.6e-3, 1.1e-3]];
    for eps in [3.2e-4, 6.4e-4, 1.29e-3] {
        let t = triangulate_cell(&p, &[0, 1, 2], eps).expect("triangula");
        assert!(!t.is_empty(), "eps {eps}: la celda fina se descarto");
        check(&p, &[0, 1, 2], &t, 1e-15);
    }
    // con un punto colineal en la base (el que deja una celda vecina) sigue cubierta y conforme
    let q = [[0.0, 0.0], [2.0e-3, 0.0], [5.2e-3, 0.0], [2.6e-3, 1.1e-3]];
    for eps in [3.2e-4, 6.4e-4, 1.29e-3] {
        let t = triangulate_cell(&q, &[0, 1, 2, 3], eps).expect("triangula");
        assert!(!t.is_empty(), "eps {eps}: la celda fina se descarto");
        check(&q, &[0, 1, 2, 3], &t, 1e-15);
    }
}

/// LCG determinista (sin dependencias).
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }
}

#[test]
fn poligonos_estrellados_con_colineales_son_conformes_y_deterministas() {
    let mut rng = Lcg(7);
    for case in 0..300 {
        // Polígono estrellado alrededor del origen: ángulos crecientes, radios aleatorios; y
        // a veces se inserta un punto en el punto medio de un lado (colineal exacto en f64
        // salvo redondeo, dentro de eps).
        let n = 3 + (rng.next() * 9.0) as usize;
        let mut pts: Vec<Pt> = Vec::new();
        let mut angs: Vec<f64> = (0..n).map(|_| rng.next()).collect();
        angs.sort_by(|a, b| a.total_cmp(b));
        for (i, a) in angs.iter().enumerate() {
            let t = (i as f64 + a) / n as f64 * 4.0;
            // dirección sin trigonometría: punto del perímetro de un cuadrado.
            let (x, y) = square_dir(t);
            let r = 0.4 + 0.6 * rng.next();
            pts.push([x * r, y * r]);
        }
        let mut cycle: Vec<usize> = Vec::new();
        for i in 0..n {
            cycle.push(i);
            if rng.next() < 0.4 {
                let (a, b) = (pts[i], pts[(i + 1) % n]);
                pts.push([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
                cycle.push(pts.len() - 1);
            }
        }
        if polygon_area2(&pts, &cycle).abs() < 1e-6 {
            continue;
        }
        // Un polígono estrellado de ángulos crecientes es simple; con el punto medio añadido
        // sigue siéndolo.
        let t1 = triangulate_cell(&pts, &cycle, EPS)
            .unwrap_or_else(|e| panic!("caso {case}: {e:?}\n{pts:?}\n{cycle:?}"));
        check(&pts, &cycle, &t1, 1e-9);
        let t2 = triangulate_cell(&pts, &cycle, EPS).expect("otra vez");
        assert_eq!(t1, t2, "caso {case}: no determinista");
    }
}

/// Punto del perímetro del cuadrado [-1,1]^2 para `t` en [0, 4): sin trigonometría.
fn square_dir(t: f64) -> (f64, f64) {
    let t = t.rem_euclid(4.0);
    if t < 1.0 {
        (1.0, -1.0 + 2.0 * t)
    } else if t < 2.0 {
        (1.0 - 2.0 * (t - 1.0), 1.0)
    } else if t < 3.0 {
        (-1.0, 1.0 - 2.0 * (t - 2.0))
    } else {
        (-1.0 + 2.0 * (t - 3.0), -1.0)
    }
}

#[test]
fn una_oreja_que_queda_colineal_tras_un_recorte_se_reparte_sin_triangulos_de_area_cero() {
    // Celda real (instagram/295): al cortar p8 el vértice 1 queda entre 0 y 2 sobre una recta
    // y la oreja (0, 1, 2) tenía área ~1e-17: Möller la trata como coplanar entre capas.
    let p = [
        [0.5000000000000001, 0.2783121635129695],
        [0.5089745962155605, 0.2834936490538912],
        [0.5535254037844397, 0.30921506979639896],
        [0.49999999999999967, 0.4019237886466881],
        [0.5000000000000002, 0.2886751345948128],
        [0.5179491924311205, 0.2679491924311258],
    ];
    let cycle = [5, 1, 2, 3, 4, 0];
    let t = triangulate_cell(&p, &cycle, 0.0075).expect("triangula");
    for tri in &t {
        let (a, b, c) = (p[tri[0]], p[tri[1]], p[tri[2]]);
        let a2 = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        assert!(a2 > 1e-6, "triangulo casi degenerado {tri:?}: {a2}");
    }
    let counts = edge_counts(&t);
    let boundary: Vec<(usize, usize)> =
        counts.iter().filter(|(_, &n)| n == 1).map(|(&e, _)| e).collect();
    assert_eq!(boundary, expected_boundary(&cycle));
}

#[test]
fn un_vertice_exactamente_sobre_la_diagonal_de_una_oreja_no_deja_triangulos_degenerados() {
    // Celda real (instagram/267): p12 esta sobre la diagonal p11-p15; cortar primero la oreja
    // (p11, p0, p15) dejaba un poligono que se toca a si mismo.
    let p = [
        [0.5, 0.20710678118657255],
        [0.49999999999999967, 0.3786796564403766],
        [0.4696699141100914, 0.36611652351683577],
        [0.4644660940672642, 0.3786796564403778],
        [0.43933982822018064, 0.3535533905932939],
    ];
    let cycle = [0, 1, 2, 3, 4];
    let t = triangulate_cell(&p, &cycle, 0.0075).expect("triangula");
    for tri in &t {
        assert!(area2(&p, *tri) > 1e-6, "triangulo casi degenerado {tri:?}");
    }
    check(&p, &cycle, &t, 1e-6);
}
