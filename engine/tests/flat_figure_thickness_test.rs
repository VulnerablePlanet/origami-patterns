//! Grosor de la figura final (cambio `estado-plano-con-capas`, tarea 2B.2).
//!
//! La figura usa el MISMO grosor que el contacto de la física (decisión #2347-3), y la física
//! lo calcula con la longitud característica de SU modelo: la barra media de la triangulación
//! en abanico (`physics::characteristic_length`, privada). `paper_thickness` reproduce esa
//! misma barra media con el estado de reposo de la física, para que figura y contacto coincidan
//! en cualquier papel, no solo en los cuadrados.

use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::flat_figure::paper_thickness;
use engine::physics::contact_thickness_for;
use nalgebra::Point2;

fn vertex(x: f64, y: f64) -> Vertex {
    Vertex { position: Point2::new(x, y), is_boundary: true }
}

fn crease(v0: usize, v1: usize) -> Crease {
    Crease { v0, v1, assignment: CreaseAssignment::Border, target_fold_angle: 0.0 }
}

/// Un cuadrado de lado `side` con una sola cara (4 lados + 1 diagonal en el abanico).
fn square(side: f64) -> CreasePattern {
    CreasePattern {
        vertices: vec![vertex(0.0, 0.0), vertex(side, 0.0), vertex(side, side), vertex(0.0, side)],
        creases: vec![crease(0, 1), crease(1, 2), crease(2, 3), crease(3, 0)],
        faces: vec![Face { vertices: vec![0, 1, 2, 3] }],
    }
}

/// Dos paneles de ancho 1 y 3: las barras no son todas iguales, así que la barra MEDIA no es
/// el lado mayor del papel.
fn two_panels() -> CreasePattern {
    CreasePattern {
        vertices: vec![
            vertex(0.0, 0.0),
            vertex(1.0, 0.0),
            vertex(4.0, 0.0),
            vertex(4.0, 1.0),
            vertex(1.0, 1.0),
            vertex(0.0, 1.0),
        ],
        creases: vec![
            crease(0, 1),
            crease(1, 2),
            crease(2, 3),
            crease(3, 4),
            crease(4, 5),
            crease(5, 0),
            crease(1, 4),
        ],
        faces: vec![Face { vertices: vec![0, 1, 4, 5] }, Face { vertices: vec![1, 2, 3, 4] }],
    }
}

#[test]
fn el_grosor_es_el_de_la_barra_media_del_modelo_de_la_fisica() {
    // Cuadrado unidad: cuatro lados de 1 y una diagonal de sqrt(2) = cinco barras.
    let mean = (4.0 + 2.0_f64.sqrt()) / 5.0;
    let t = paper_thickness(&square(1.0));
    assert!(
        (t - contact_thickness_for(mean)).abs() <= 1e-15,
        "{t} vs {}",
        contact_thickness_for(mean)
    );
}

#[test]
fn la_barra_media_no_es_el_lado_mayor_cuando_el_papel_es_desigual() {
    // Barras: 1,3,3,1 de los dos paneles... la media es menor que el lado mayor (4).
    let cp = two_panels();
    let t = paper_thickness(&cp);
    assert!(t < contact_thickness_for(4.0), "{t}");
    assert!(t > contact_thickness_for(1.0), "{t}");
}

#[test]
fn el_grosor_escala_con_el_papel() {
    let (a, b) = (paper_thickness(&square(1.0)), paper_thickness(&square(7.0)));
    assert!((b / a - 7.0).abs() < 1e-12, "{}", b / a);
}

#[test]
fn un_patron_sin_caras_da_un_grosor_finito_y_positivo_sin_panico() {
    let empty = CreasePattern { vertices: vec![], creases: vec![], faces: vec![] };
    let t = paper_thickness(&empty);
    assert!(t.is_finite() && t > 0.0);
    // Una cara degenerada de dos vértices: la física no la admite, el grosor no entra en pánico.
    let bad = CreasePattern {
        vertices: vec![vertex(0.0, 0.0), vertex(1.0, 0.0)],
        creases: vec![],
        faces: vec![Face { vertices: vec![0, 1] }],
    };
    let t = paper_thickness(&bad);
    assert!(t.is_finite() && t > 0.0);
}
