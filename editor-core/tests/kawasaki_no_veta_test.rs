//! Kawasaki dejó de VETAR (Fase 6.2).
//!
//! El síntoma: dibujar dos líneas que forman un ángulo y terminan en mitad del
//! papel devolvía «Kawasaki violado» y no dejaba plegar. La objeción del
//! usuario era correcta y tiene nombre técnico: Kawasaki es la condición de
//! APLANADO de un vértice, y el origami complejo la viola constantemente
//! —justo por eso el ADR-0001 ya había degradado a Maekawa y a la
//! plano-plegabilidad local a `Warning`—. Kawasaki se había quedado atrás por
//! inercia, no por argumento.
//!
//! Estos tests fijan las DOS mitades del arreglo:
//!  1. violar Kawasaki no impide plegar (contraejemplo medido), y
//!  2. cuando de verdad no se puede plegar, el informe dice el motivo REAL.

use editor_core::document::EditorDocument;
use engine::planar::SegmentAssignment;
use engine::bar_hinge::{bar_hinge_solve, BarHingeConfig};
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::validate::{validate_crease_pattern, StageStatus, ValidationConfig};
use nalgebra::Point2;
use std::f64::consts::PI;

/// Vértice interior de grado 4 en el centro de un cuadrado [0,2]², con un rayo
/// desviado `desvio` grados para romper Kawasaki a propósito.
fn vertice_grado4(desvio: f64) -> CreasePattern {
    let angs = [45.0 + desvio, 135.0, 225.0, 315.0];
    let mut vertices = vec![Vertex { position: Point2::new(1.0, 1.0), is_boundary: false }];
    let mut creases = Vec::new();
    for (k, a) in angs.iter().enumerate() {
        let r = a.to_radians();
        // Rayo hasta el borde del cuadrado.
        let t = (1.0f64 / r.cos().abs()).min(1.0 / r.sin().abs());
        vertices.push(Vertex {
            position: Point2::new(1.0 + t * r.cos(), 1.0 + t * r.sin()),
            is_boundary: true,
        });
        let monte = k != 1;
        creases.push(Crease {
            v0: 0,
            v1: k + 1,
            assignment: if monte { CreaseAssignment::Mountain } else { CreaseAssignment::Valley },
            target_fold_angle: if monte { -PI / 2.0 } else { PI / 2.0 },
        });
    }
    for k in 0..4 {
        creases.push(Crease {
            v0: k + 1,
            v1: (k + 1) % 4 + 1,
            assignment: CreaseAssignment::Border,
            target_fold_angle: 0.0,
        });
    }
    let faces = (0..4).map(|k| Face { vertices: vec![0, k + 1, (k + 1) % 4 + 1] }).collect();
    CreasePattern { vertices, creases, faces }
}

/// GARANTIZA el contraejemplo que tumbó el veto: un vértice que VIOLA Kawasaki
/// pliega igual, con trayectoria rígida de 1 GDL y sin estirar el papel.
///
/// Medido sobre este mismo generador (física incluida, hasta el 100 % del
/// indicador):
///
/// ```text
///   desvío   Kawasaki   rígido         física: fuera_plano / deformación
///        0   cumple     PLIEGA dof=1   1.052 / 0.01 %
///        5   VIOLA      PLIEGA dof=1   1.330 / 0.00 %
///       15   VIOLA      PLIEGA dof=1   1.404 / 0.00 %
///       30   VIOLA      PLIEGA dof=1   1.411 / 0.00 %
/// ```
///
/// La deformación BAJA al violar Kawasaki. Vetarlo no protegía de nada.
#[test]
fn violating_kawasaki_still_folds_rigidly_and_validates() {
    for desvio in [5.0, 15.0, 30.0] {
        let cp = vertice_grado4(desvio);
        assert!(
            engine::kawasaki::kawasaki_check(&cp, 1e-9).is_err(),
            "desvío {desvio}°: la fixture debe VIOLAR Kawasaki, si no no prueba nada"
        );

        let t = bar_hinge_solve(&cp, &BarHingeConfig::default())
            .unwrap_or_else(|e| panic!("desvío {desvio}°: debería plegar rígido y dio {e}"));
        assert_eq!(t.dof, 1, "desvío {desvio}°");

        let report = validate_crease_pattern(&cp, &ValidationConfig::default());
        assert_eq!(report.kawasaki, StageStatus::Warning, "desvío {desvio}°: aviso, no fallo");
        assert!(report.is_valid, "desvío {desvio}°: viola Kawasaki y AUN ASÍ es válido");
        assert_eq!(report.rigid_dof, Some(1), "desvío {desvio}°");
    }
}

/// GARANTIZA que el dibujo del usuario —dos pliegues que forman un ángulo y
/// mueren en mitad del papel— se rechaza por su motivo REAL y no por Kawasaki.
///
/// El motivo real es que ahí el papel es RÍGIDO: `bar_hinge_solve` mide 0 GDL.
/// Un vértice interior de grado 2 en ángulo no gira: el cierre del lazo
/// esférico obliga a los dos ángulos de pliegue a valer 0 salvo que los dos
/// rayos sean colineales, y entonces no hay ángulo.
///
/// Ojo con la regla, que es más fina de lo que parece. Medido:
///
/// ```text
///   grado 3 CON dos rayos colineales (sector llano)   dof 1   PLIEGA
///   grado 3 genérico (ningún sector llano)            0 GDL   rígido
///   grado 2 en ángulo (la V de este test)             0 GDL   rígido
/// ```
///
/// O sea: no es «hacen falta 4 rayos». Un pliegue que cruza RECTO el vértice y
/// sigue hasta el otro lado del papel sí da mecanismo aunque el grado sea 3.
/// Los mensajes del cliente dicen exactamente esto, porque decir «añade un
/// cuarto» a secas mandaba al usuario a hacer trabajo de más.
///
/// Que el informe lo diga
/// es la mitad del arreglo: la otra mitad es que `rigid_dof` llegue al cliente
/// para poder redactarlo, en vez del viejo «una malla densa tiene varios GDL»,
/// que en este caso decía exactamente lo contrario de lo que pasaba.
#[test]
fn the_two_line_angle_is_rejected_for_being_rigid_not_for_kawasaki() {
    let mut d = EditorDocument::new(2.0, 8).expect("papel 2×2");
    // La V del dibujo: dos brazos que nacen en el borde y se encuentran en un
    // vértice interior, en ángulo. Medido sobre este documento: UN vértice
    // interior de grado 2, Kawasaki violado, `bar_hinge_solve` = 0 GDL.
    d.add_crease((0.0, 1.0), (1.0, 1.0), SegmentAssignment::Mountain).unwrap().unwrap();
    d.add_crease((1.0, 1.0), (1.0, 0.0), SegmentAssignment::Valley).unwrap().unwrap();
    let cp = d.to_crease_pattern().expect("el dibujo planariza");
    assert!(
        engine::kawasaki::kawasaki_check(&cp, 1e-9).is_err(),
        "la fixture debe reproducir la violación de Kawasaki que veía el usuario"
    );

    let report = validate_crease_pattern(&cp, &ValidationConfig::default());
    assert_ne!(
        report.kawasaki,
        StageStatus::Failed,
        "Kawasaki ya no corta el pipeline con la config del editor"
    );
    assert_eq!(
        report.rigid_foldability,
        StageStatus::Failed,
        "este dibujo SÍ es irrealizable, pero por rigidez"
    );
    assert_eq!(
        report.rigid_dof,
        Some(0),
        "0 GDL: papel rígido. Es lo CONTRARIO de «demasiados grados de libertad»"
    );
}

/// GARANTIZA la regla fina del vértice rígido, que no es «hacen falta 4 rayos».
///
/// Se fija porque los mensajes de rechazo del cliente la citan textualmente, y
/// una regla mal citada en un mensaje de error manda al usuario a hacer trabajo
/// inútil. Un vértice de grado 3 con dos de sus rayos COLINEALES —el caso de un
/// pliegue recto que cruza el papel y otro que nace de él— tiene 1 GDL y pliega.
#[test]
fn a_straight_crease_through_the_vertex_gives_a_mechanism_even_at_degree_three() {
    let recto_con_rama = {
        let mut d = EditorDocument::new(2.0, 8).expect("papel 2×2");
        d.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_crease((1.0, 1.0), (1.0, 2.0), SegmentAssignment::Valley).unwrap().unwrap();
        d.to_crease_pattern().expect("planariza")
    };
    let tres_genericos = {
        let mut d = EditorDocument::new(2.0, 8).expect("papel 2×2");
        d.add_crease((1.0, 1.0), (0.0, 0.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_crease((1.0, 1.0), (2.0, 0.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_crease((1.0, 1.0), (1.0, 2.0), SegmentAssignment::Valley).unwrap().unwrap();
        d.to_crease_pattern().expect("planariza")
    };

    let t = bar_hinge_solve(&recto_con_rama, &BarHingeConfig::default())
        .expect("el pliegue recto que cruza el vértice SÍ da mecanismo");
    assert_eq!(t.dof, 1, "grado 3 con sector llano: 1 GDL");

    let report = validate_crease_pattern(&tres_genericos, &ValidationConfig::default());
    assert_eq!(report.rigid_dof, Some(0), "grado 3 sin sector llano: rígido");
}
