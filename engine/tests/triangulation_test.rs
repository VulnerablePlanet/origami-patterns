//! La triangulación de las caras NO deja triángulos planos.
//!
//! Medido con el GenericMan16 de la comunidad (patrón en rejilla de 32): la
//! malla de la física tenía triángulos de ÁREA CERO. Las caras de un patrón en
//! rejilla tienen vértices en mitad de sus lados (donde acaba una línea vecina),
//! y el abanico desde el primer vértice une tres puntos alineados. Un triángulo
//! plano no tiene normal: el integrador proponía saltos de 34 unidades con el
//! plegado a cero y la CCD rechazaba TODOS los pasos, así que el papel no se
//! movía ni con la rueda ni con la barra. El waterbomb, sin vértices así,
//! plegaba bien por el mismo camino.

use engine::ccd::collision_mesh;
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::physics::{Material, PhysicsParams, PhysicsSession};
use nalgebra::Point2;

fn v(x: f64, y: f64, borde: bool) -> Vertex {
    Vertex { position: Point2::new(x, y), is_boundary: borde }
}

fn c(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
    let target_fold_angle = match assignment {
        CreaseAssignment::Mountain => -0.99 * std::f64::consts::PI,
        CreaseAssignment::Valley => 0.99 * std::f64::consts::PI,
        _ => 0.0,
    };
    Crease { v0, v1, assignment, target_fold_angle }
}

/// Papel 2×2: valle vertical completo en x = 1 y una montaña que llega SOLO
/// hasta el centro (de (0,1) a (1,1)). La cara derecha queda con el vértice
/// (1,1) en mitad de su lado izquierdo: el abanico desde (1,0) da el triángulo
/// plano (1,0)-(1,2)-(1,1).
fn t_junction() -> CreasePattern {
    use CreaseAssignment::{Border, Mountain, Valley};
    let vertices = vec![
        v(0.0, 0.0, true),  // 0
        v(1.0, 0.0, true),  // 1
        v(2.0, 0.0, true),  // 2
        v(2.0, 2.0, true),  // 3
        v(1.0, 2.0, true),  // 4
        v(0.0, 2.0, true),  // 5
        v(0.0, 1.0, true),  // 6
        v(1.0, 1.0, false), // 7 (el centro)
    ];
    let creases = vec![
        c(0, 1, Border),
        c(1, 2, Border),
        c(2, 3, Border),
        c(3, 4, Border),
        c(4, 5, Border),
        c(5, 6, Border),
        c(6, 0, Border),
        c(1, 7, Valley),
        c(7, 4, Valley),
        c(6, 7, Mountain),
    ];
    let faces = vec![
        Face { vertices: vec![0, 1, 7, 6] },
        Face { vertices: vec![6, 7, 4, 5] },
        Face { vertices: vec![1, 2, 3, 4, 7] },
    ];
    CreasePattern { vertices, creases, faces }
}

fn area_con_signo(cp: &CreasePattern, t: [usize; 3]) -> f64 {
    let (a, b, c) =
        (cp.vertices[t[0]].position, cp.vertices[t[1]].position, cp.vertices[t[2]].position);
    0.5 * ((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y))
}

fn area_poligono(cp: &CreasePattern, vs: &[usize]) -> f64 {
    let n = vs.len();
    0.5 * (0..n)
        .map(|k| {
            let (a, b) = (cp.vertices[vs[k]].position, cp.vertices[vs[(k + 1) % n]].position);
            a.x * b.y - b.x * a.y
        })
        .sum::<f64>()
}

/// GARANTIZA: sin vértices alineados, la triangulación es EXACTAMENTE el
/// abanico de siempre. Los patrones que ya funcionaban no cambian ni un bit —y
/// los tests de afinado de la física son sensibles al último decimal.
#[test]
fn without_collinear_vertices_it_is_the_same_fan() {
    let cp = t_junction();
    assert_eq!(cp.triangulate_face(&[0, 1, 7, 6]), vec![[0, 1, 7], [0, 7, 6]]);
}

/// GARANTIZA: con vértices alineados en un lado, NINGÚN triángulo es plano;
/// los triángulos cubren la cara exactamente (suman su área), usan todos sus
/// vértices y conservan su sentido de giro (las bisagras lo usan para el signo
/// del pliegue).
#[test]
fn collinear_vertices_never_make_a_flat_triangle() {
    let cp = t_junction();
    for cara in [vec![1, 2, 3, 4, 7], vec![7, 1, 2, 3, 4], vec![4, 7, 1, 2, 3]] {
        let tris = cp.triangulate_face(&cara);
        let total = area_poligono(&cp, &cara);
        assert_eq!(tris.len(), cara.len() - 2, "una cara de n lados da n-2 triángulos");
        let mut suma = 0.0;
        for &t in &tris {
            let a = area_con_signo(&cp, t);
            assert!(a.abs() > 1e-9, "triángulo plano {t:?} en la cara {cara:?}");
            assert_eq!(a.signum(), total.signum(), "{t:?} invierte el sentido de giro");
            suma += a;
        }
        assert!((suma - total).abs() < 1e-9, "cubren la cara: {suma} frente a {total}");
        for &vtx in &cara {
            assert!(tris.iter().any(|t| t.contains(&vtx)), "el vértice {vtx} se queda fuera");
        }
    }
}

/// GARANTIZA: una cara cóncava (la media luna entre dos óvalos) se cubre sin solapar ni salirse,
/// empiece por el vértice que empiece. El abanico salía por el hueco con triángulos del revés, y
/// la física los tomaba por papel.
#[test]
fn a_concave_face_is_covered_without_overlaps() {
    let arco = |r: f64, k: usize| {
        let a = std::f64::consts::PI * k as f64 / 12.0;
        (r * a.cos(), 0.6 * r * a.sin())
    };
    let puntos: Vec<(f64, f64)> =
        (0..=12).map(|k| arco(3.0, k)).chain((0..=12).rev().map(|k| arco(2.0, k))).collect();
    let vertices = puntos.iter().map(|&(x, y)| v(x, y, false)).collect();
    let cp = CreasePattern { vertices, creases: Vec::new(), faces: Vec::new() };
    let n = puntos.len();
    for inicio in 0..n {
        let cara: Vec<usize> = (0..n).map(|k| (inicio + k) % n).collect();
        let total = area_poligono(&cp, &cara);
        let tris = cp.triangulate_face(&cara);
        assert_eq!(tris.len(), n - 2);
        let mut suma = 0.0;
        for &t in &tris {
            let a = area_con_signo(&cp, t);
            assert!(a > 1e-9, "desde {inicio}: {t:?} plano o del revés, área {a:e}");
            suma += a;
        }
        assert!((suma - total).abs() < 1e-9, "desde {inicio}: {suma} frente a {total}");
    }
}

/// La cara real del GenericMan16 que dejaba un triángulo plano AL FINAL del
/// recorte de orejas: un trapecio con el borde superior recto, un vértice en
/// mitad de cada lado diagonal y diez vértices alineados abajo. Elegir la
/// PRIMERA oreja válida acababa con los tres puntos de una diagonal como resto.
fn trapecio_generic_man() -> (CreasePattern, Vec<usize>) {
    // Coordenadas REALES de la cara, con precisión completa (sonda sobre el
    // GenericMan16): no son EXACTAMENTE colineales, y eso importa.
    let puntos = [
        (0.0, 780.0),
        (24.343749999659998, 755.625),
        (48.6875000001, 731.25),
        (73.03124999975999, 731.25),
        (97.3750000002, 731.25),
        (121.71874999986, 731.25),
        (146.0625000003, 731.25),
        (170.40624999996, 731.25),
        (194.74999999962, 731.25),
        (219.09375000006, 731.25),
        (243.43749999972, 731.25),
        (267.78125000016, 755.625),
        (292.12499999982, 780.0),
    ];
    let vertices = puntos.iter().map(|&(x, y)| v(x, y, false)).collect();
    let cara: Vec<usize> = (0..puntos.len()).collect();
    (CreasePattern { vertices, creases: Vec::new(), faces: Vec::new() }, cara)
}

/// GARANTIZA: el recorte de orejas no deja un resto PLANO al final (la cara real
/// del GenericMan16 en la que lo dejaba).
#[test]
fn ear_clipping_does_not_leave_a_flat_remainder() {
    let (cp, cara) = trapecio_generic_man();
    let tris = cp.triangulate_face(&cara);
    let total = area_poligono(&cp, &cara);
    let mut suma = 0.0;
    // «Plano» RELATIVO al tamaño de la cara (292 de lado): un área de 1e-6 en
    // una cara así es una astilla, aunque no sea cero exacto.
    for &t in &tris {
        let a = area_con_signo(&cp, t);
        assert!(a.abs() > 1e-3, "triángulo plano {t:?}: área {a:e}");
        assert_eq!(a.signum(), total.signum(), "{t:?} invierte el sentido de giro");
        suma += a;
    }
    assert!((suma - total).abs() < 1e-6, "cubren la cara: {suma} frente a {total}");
}

/// GARANTIZA: la malla de COLISIÓN no tiene triángulos planos (es la que hacía
/// que la CCD rechazara todos los pasos).
#[test]
fn the_collision_mesh_has_no_flat_triangle() {
    let cp = t_junction();
    for &t in &collision_mesh(&cp).triangles {
        assert!(area_con_signo(&cp, t).abs() > 1e-9, "triángulo plano {t:?}");
    }
}

/// GARANTIZA, de punta a punta: el papel con una unión en T SE PLIEGA por
/// física. Es el síntoma que vio el usuario: el mando no movía nada.
#[test]
fn a_t_junction_pattern_folds_by_physics() {
    let cp = t_junction();
    let mut s =
        PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
            .unwrap();
    let plano = s.positions().to_vec();
    let mut pasos = 0;
    while !s.trajectory_is_ready() && pasos < 2000 {
        s.step();
        pasos += 1;
    }
    s.set_fold_progress(1.0);
    for _ in 0..16 {
        if s.is_settled() {
            break;
        }
        s.step();
    }
    let mov = s.positions().iter().zip(&plano).map(|(p, q)| (p - q).norm()).fold(0.0, f64::max);
    assert!(mov > 0.1, "el papel no se movió al plegar: desplazamiento máximo {mov}");
}
