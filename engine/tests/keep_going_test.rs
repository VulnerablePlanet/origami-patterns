//! El gancho de cancelación del solver rígido (`keep_going`): se consulta ANTES de cada pieza
//! cara, y si dice `false` el cálculo se abandona rápido con `None`.
//!
//! Es lo que permite al botón «Cancelar» del cliente soltar la CPU en cuanto acaba la pieza en
//! curso, en vez de esperar los minutos que tarda un patrón grande. Las firmas de siempre
//! (`bar_hinge_solve`, `validate_and_solve`) delegan con un gancho que siempre dice `true`.

use engine::bar_hinge::{bar_hinge_solve, bar_hinge_solve_with, BarHingeConfig};
use engine::cp::CreasePattern;
use engine::validate::{validate_and_solve, validate_and_solve_with, ValidationConfig};
use std::cell::Cell;

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");
const NON_RIGID: &str = include_str!("fixtures/non_rigid.json");

fn miura() -> CreasePattern {
    CreasePattern::from_json_str(MIURA_3X3).unwrap()
}

/// Lo que identifica una respuesta: veredicto, GDL y los bits de cada fotograma.
fn huella(
    r: &Result<engine::bar_hinge::FoldTrajectory, engine::bar_hinge::RigidFoldError>,
) -> String {
    match r {
        Ok(t) => format!(
            "Ok dof={} {:?}",
            t.dof,
            t.frames
                .iter()
                .map(|f| f.state.fold_angles.iter().map(|a| a.to_bits()).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        ),
        Err(e) => format!("Err {e}"),
    }
}

#[test]
fn bar_hinge_solve_with_keep_going_falso_devuelve_none() {
    let cp = miura();
    assert!(bar_hinge_solve_with(&cp, &BarHingeConfig::default(), &|| false).is_none());
    // Y un patrón que no pliega también: cancelar manda sobre el error.
    let no_rigido = CreasePattern::from_json_str(NON_RIGID).unwrap();
    assert!(bar_hinge_solve_with(&no_rigido, &BarHingeConfig::default(), &|| false).is_none());
}

#[test]
fn con_keep_going_verdadero_da_exactamente_lo_de_siempre() {
    for json in [MIURA_3X3, NON_RIGID] {
        let cp = CreasePattern::from_json_str(json).unwrap();
        let config = BarHingeConfig::default();
        let con_gancho = bar_hinge_solve_with(&cp, &config, &|| true).expect("no se cancela");
        assert_eq!(huella(&con_gancho), huella(&bar_hinge_solve(&cp, &config)));
    }
}

#[test]
fn se_consulta_en_cada_paso_de_la_continuacion() {
    let cp = miura();
    let config = BarHingeConfig::default();
    let llamadas = Cell::new(0usize);
    let r = bar_hinge_solve_with(&cp, &config, &|| {
        llamadas.set(llamadas.get() + 1);
        true
    })
    .unwrap();
    let frames = r.expect("el Miura pliega").frames.len();
    assert!(llamadas.get() >= frames - 1, "{} consultas para {frames} fotogramas", llamadas.get());
    // Camino hacia atrás (el plegado declarado del Miura cierra): cada paso suma al menos una.
    let (n100, _) = consultas_con_pasos(&cp, 100);
    let (n10, _) = consultas_con_pasos(&cp, 10);
    assert!(n100 - n10 >= 90, "{n100} consultas con 100 pasos y {n10} con 10");
}

#[test]
fn cancelar_en_cualquier_consulta_devuelve_none_sin_entrar_en_panico() {
    let cp = miura();
    let config = BarHingeConfig::default();
    let total = Cell::new(0usize);
    bar_hinge_solve_with(&cp, &config, &|| {
        total.set(total.get() + 1);
        true
    })
    .unwrap()
    .unwrap();
    let total = total.get();
    assert!(total > 100);
    // Se corta en la consulta n (sin tocar las de antes): siempre None, y rápido.
    for n in (0..total).step_by((total / 40).max(1)).chain([total - 1]) {
        let vistas = Cell::new(0usize);
        let r = bar_hinge_solve_with(&cp, &config, &|| {
            vistas.set(vistas.get() + 1);
            vistas.get() <= n
        });
        assert!(r.is_none(), "cancelado en la consulta {n} de {total}");
        // Tras decir `false` no se sigue trabajando mucho: a lo sumo unas pocas consultas más.
        assert!(vistas.get() <= n + 8, "{} consultas tras cancelar en la {n}", vistas.get());
    }
}

#[test]
fn validate_and_solve_with_keep_going_falso_devuelve_none() {
    let cp = miura();
    assert!(validate_and_solve_with(&cp, &ValidationConfig::default(), &|| false).is_none());
    let normal = validate_and_solve_with(&cp, &ValidationConfig::default(), &|| true).unwrap();
    let hoy = validate_and_solve(&cp, &ValidationConfig::default());
    assert_eq!(format!("{:?}", normal.report), format!("{:?}", hoy.report));
}

#[test]
fn la_validacion_consulta_en_cada_fotograma_de_moller() {
    let cp = miura();
    let config = ValidationConfig::default();
    let cuenta = |f: &dyn Fn(&Cell<usize>) -> bool| {
        let n = Cell::new(0usize);
        f(&n);
        n.get()
    };
    let solo_solver = cuenta(&|n| {
        bar_hinge_solve_with(&cp, &config.bar_hinge, &|| {
            n.set(n.get() + 1);
            true
        })
        .is_some()
    });
    let con_moller = cuenta(&|n| {
        validate_and_solve_with(&cp, &config, &|| {
            n.set(n.get() + 1);
            true
        })
        .is_some()
    });
    let frames = bar_hinge_solve(&cp, &config.bar_hinge).unwrap().frames.len();
    assert!(
        con_moller >= solo_solver + frames,
        "{con_moller} consultas con Möller y {solo_solver} sin él, para {frames} fotogramas"
    );
    // Cancelar justo durante Möller (tras todas las del solver) también da None.
    let n = Cell::new(0usize);
    let r = validate_and_solve_with(&cp, &config, &|| {
        n.set(n.get() + 1);
        n.get() <= solo_solver + 3
    });
    assert!(r.is_none());
}

/// Cuántas veces consulta el gancho una resolución completa de `cp` con `pasos` pasos de
/// continuación, y cuántos fotogramas dio.
fn consultas_con_pasos(cp: &CreasePattern, pasos: usize) -> (usize, Option<Result<usize, String>>) {
    let n = Cell::new(0usize);
    let config = BarHingeConfig { continuation_steps: pasos, ..BarHingeConfig::default() };
    let r = bar_hinge_solve_with(cp, &config, &|| {
        n.set(n.get() + 1);
        true
    })
    .map(|r| r.map(|t| t.frames.len()).map_err(|e| e.to_string()));
    (n.get(), r)
}

fn consultas(cp: &CreasePattern) -> (usize, Option<Result<usize, String>>) {
    consultas_con_pasos(cp, BarHingeConfig::default().continuation_steps)
}

#[test]
fn se_consulta_en_cada_paso_de_la_continuacion_hacia_delante() {
    // Sin objetivos (todos 0) el «plegado declarado» es el plano: `backward_trajectory` no tiene de
    // dónde partir y el solver recorre el camino de ida, la continuación de siempre.
    let mut cp = miura();
    for c in cp.creases.iter_mut() {
        c.target_fold_angle = 0.0;
    }
    let (n, r) = consultas(&cp);
    let frames = r.expect("no se cancela").expect("el Miura pliega por la continuación de ida");
    assert_eq!(frames, 101);
    // Cada paso de continuación añade al menos UNA consulta: pasar de 10 a 100 pasos suma ≥ 90
    // (las del resto del solver —semilla, rama— no dependen de los pasos).
    let (n10, _) = consultas_con_pasos(&cp, 10);
    assert!(n - n10 >= 90, "{n} consultas con 100 pasos y {n10} con 10");
    // Cancelar en mitad de la continuación da None.
    let vistas = Cell::new(0usize);
    let r = bar_hinge_solve_with(&cp, &BarHingeConfig::default(), &|| {
        vistas.set(vistas.get() + 1);
        vistas.get() <= n / 2
    });
    assert!(r.is_none());
}

/// Un vértice de grado 6 con sectores desiguales: 6 pliegues y 3 ecuaciones, o sea varios GDL, y
/// sin rectas que se crucen (la puerta de `multi_dof_trajectory`).
fn vertice_de_grado_6() -> CreasePattern {
    use engine::cp::{Crease, CreaseAssignment, Face, Vertex};
    let angulos = [0.0_f64, 55.0, 115.0, 175.0, 235.0, 300.0];
    let mut vertices =
        vec![Vertex { position: nalgebra::Point2::new(0.0, 0.0), is_boundary: false }];
    for a in angulos {
        let r = a.to_radians();
        vertices
            .push(Vertex { position: nalgebra::Point2::new(r.cos(), r.sin()), is_boundary: true });
    }
    let mut creases = Vec::new();
    for i in 0..6 {
        let asignacion =
            if i % 2 == 0 { CreaseAssignment::Mountain } else { CreaseAssignment::Valley };
        let objetivo = if i % 2 == 0 { -1.0 } else { 1.0 };
        creases.push(Crease {
            v0: 0,
            v1: i + 1,
            assignment: asignacion,
            target_fold_angle: objetivo,
        });
    }
    for i in 0..6 {
        creases.push(Crease {
            v0: i + 1,
            v1: (i + 1) % 6 + 1,
            assignment: CreaseAssignment::Border,
            target_fold_angle: 0.0,
        });
    }
    let faces = (0..6).map(|i| Face { vertices: vec![0, i + 1, (i + 1) % 6 + 1] }).collect();
    CreasePattern { vertices, creases, faces }
}

#[test]
fn se_consulta_en_cada_paso_de_varios_gdl() {
    let cp = vertice_de_grado_6();
    let (n, r) = consultas(&cp);
    let r = r.expect("no se cancela");
    // Sea cual sea el veredicto, el recorrido de varios GDL consulta en cada iteración.
    assert!(n > 100, "{n} consultas (veredicto {r:?})");
    let vistas = Cell::new(0usize);
    let cortado = bar_hinge_solve_with(&cp, &BarHingeConfig::default(), &|| {
        vistas.set(vistas.get() + 1);
        vistas.get() <= n / 2
    });
    assert!(cortado.is_none(), "cancelado a mitad ({n} consultas)");
}
