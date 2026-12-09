//! 3.2 del cambio `interpretar-y-asignar-pliegues`: un tramo «sin plegar»
//! (`SegmentAssignment::Unfolded` → `CreaseAssignment::Flat`) NO es un
//! pliegue para el modelo barra-bisagra rígido.
//!
//! Se mide con un cuadrado de lado 1: valle en x = ½ y un tramo «sin plegar»
//! que lo cruza (horizontal y = ½, o diagonal). Las cotas son COTAS (no
//! huellas de trayectoria): la física no es portable bit a bit entre
//! plataformas.

use engine::bar_hinge::{bar_hinge_solve, BarHingeConfig};
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::planar::{planarize, Segment, SegmentAssignment};
use nalgebra::Point3;

/// Tolerancia del diedro de un tramo «sin plegar» (la de la tarea).
const FLAT_TOL: f64 = 1e-6;

fn cuadrado(sin_plegar: ((f64, f64), (f64, f64))) -> CreasePattern {
    let segs = [
        Segment::valley((0.5, 0.0), (0.5, 1.0)),
        Segment { p1: sin_plegar.0, p2: sin_plegar.1, assignment: SegmentAssignment::Unfolded },
    ];
    planarize(1.0, &segs).expect("planariza")
}

fn indices(cp: &CreasePattern, a: CreaseAssignment) -> Vec<usize> {
    (0..cp.creases.len()).filter(|&i| cp.creases[i].assignment == a).collect()
}

fn vertice_en(cp: &CreasePattern, x: f64, y: f64) -> usize {
    (0..cp.vertices.len())
        .find(|&v| {
            let p = cp.vertices[v].position;
            (p.x - x).abs() < 1e-9 && (p.y - y).abs() < 1e-9
        })
        .unwrap_or_else(|| panic!("no hay vértice en ({x}, {y})"))
}

/// Resuelve por el camino RÍGIDO y comprueba, en TODA la trayectoria, que los
/// tramos `Flat` no giran y que las longitudes de barra se conservan; la mitad
/// izquierda (x ≤ ½) debe quedar plana. Devuelve (|θ| máx Flat, |θ| máx valle).
fn mide(cp: &CreasePattern, n_flat: usize, n_valle: usize) -> (f64, f64) {
    let flats = indices(cp, CreaseAssignment::Flat);
    let valles = indices(cp, CreaseAssignment::Valley);
    assert_eq!(flats.len(), n_flat, "tramos Flat tras el cruce");
    assert_eq!(valles.len(), n_valle, "tramos de valle tras el cruce");

    // Caras conectadas: el solver no devuelve DisconnectedFaces, y un tramo
    // Flat no añade grados de libertad.
    let traj = bar_hinge_solve(cp, &BarHingeConfig::default())
        .expect("el 3D con un tramo sin plegar se resuelve por el camino RÍGIDO");
    assert_eq!(traj.dof, 1, "un tramo sin plegar no añade grados de libertad");
    assert!(traj.frames.len() >= 2);

    let (mut max_flat, mut max_valle) = (0.0f64, 0.0f64);
    for fr in &traj.frames {
        for &i in &flats {
            max_flat = max_flat.max(fr.state.fold_angles[i].abs());
        }
        for &i in &valles {
            max_valle = max_valle.max(fr.state.fold_angles[i].abs());
        }
        for c in &cp.creases {
            let l2 = (cp.vertices[c.v0].position - cp.vertices[c.v1].position).norm();
            let l3 = (fr.positions[c.v0] - fr.positions[c.v1]).norm();
            assert!((l2 - l3).abs() < 1e-9, "arista {}-{} cambia de longitud", c.v0, c.v1);
        }
    }
    eprintln!("medida 3.2: |theta| max Flat = {max_flat:e}, |theta| max valle = {max_valle:.4}");

    // La mitad izquierda es UN sólido rígido plano: todos sus vértices
    // (incluidos los que caen sobre el tramo Flat) son coplanares al final.
    let fin: &Vec<Point3<f64>> = &traj.frames.last().expect("hay fotogramas").positions;
    let (a, b, c) = (vertice_en(cp, 0.0, 0.0), vertice_en(cp, 0.0, 1.0), vertice_en(cp, 0.5, 0.0));
    for v in (0..cp.vertices.len()).filter(|&v| cp.vertices[v].position.x <= 0.5 + 1e-9) {
        let vol = (fin[b] - fin[a]).cross(&(fin[c] - fin[a])).dot(&(fin[v] - fin[a]));
        assert!(vol.abs() < 1e-9, "la mitad izquierda no es plana: volumen {vol:e}");
    }
    (max_flat, max_valle)
}

#[test]
fn flat_en_bar_hinge_diedro_cero() {
    // Horizontal: cruza el valle en (½, ½) y se parte en 2 tramos Flat.
    let cp = cuadrado(((0.0, 0.5), (1.0, 0.5)));
    let (flat, valle) = mide(&cp, 2, 2);
    assert!(flat <= FLAT_TOL, "el diedro de un tramo sin plegar debe ser 0: {flat:e}");
    assert!(valle > 1.0, "el valle SÍ pliega (si no, la prueba no mide nada): {valle}");
}

/// Con una DIAGONAL, el vértice de cruce tiene cuatro sectores desiguales
/// (45°/135°): si el modelo contara el tramo Flat como pliegue, ese vértice
/// pasaría a tener grado de pliegue 4 y cambiaría el mecanismo.
#[test]
fn flat_diagonal_en_bar_hinge_diedro_cero() {
    let cp = cuadrado(((0.0, 0.0), (1.0, 1.0)));
    let (flat, valle) = mide(&cp, 2, 2);
    assert!(flat <= FLAT_TOL, "el diedro de un tramo sin plegar debe ser 0: {flat:e}");
    assert!(valle > 1.0, "el valle SÍ pliega: {valle}");
}
