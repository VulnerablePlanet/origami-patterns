//! Verificación de la figura final como función de biblioteca (cambio
//! `estado-plano-con-capas`, tareas 2B.1-2B.3): `verify_strata`, `figure_self_intersects`,
//! `certify_figure` y los errores tipados `Pinch` / `ZInfeasible`; y los escenarios de box
//! pleating y de pliegues paralelos apilados.
//!
//! La verificación se prueba por MUTACIÓN: se construye una figura válida y se rompe a mano
//! (alturas invertidas, un nodo hundido bajo las capas inferiores, un pellizco falso), y la
//! función tiene que verlo.

use engine::box_pleating::{accordion_strip, pleat_clause, pleat_crossover, pleat_split};
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::flat_figure::{
    build_flat_figure, certify_figure, figure_self_intersects, paper_thickness, verify_strata,
    FlatFigure, PaperRef, StrataViolationKind, ZFieldError, ZNote,
};
use engine::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams};
use engine::flat_layers::state::LayerState;
use nalgebra::Point2;

use CreaseAssignment::{Border, Mountain, Valley};

fn vertex(x: f64, y: f64) -> Vertex {
    Vertex { position: Point2::new(x, y), is_boundary: true }
}

fn crease(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
    Crease { v0, v1, assignment, target_fold_angle: 0.0 }
}

/// Tira [0,length]x[0,1] con pliegues verticales `(x, asignación)`.
fn strip(length: f64, folds: &[(f64, CreaseAssignment)]) -> CreasePattern {
    let n = folds.len();
    let mut xs = vec![0.0];
    xs.extend(folds.iter().map(|f| f.0));
    xs.push(length);
    let mut vertices: Vec<Vertex> = xs.iter().map(|&x| vertex(x, 0.0)).collect();
    vertices.extend(xs.iter().map(|&x| vertex(x, 1.0)));
    let (b, t) = (|i: usize| i, |i: usize| n + 2 + i);
    let mut creases = Vec::new();
    for i in 0..=n {
        creases.push(crease(b(i), b(i + 1), Border));
        creases.push(crease(t(i), t(i + 1), Border));
    }
    creases.push(crease(b(0), t(0), Border));
    creases.push(crease(b(n + 1), t(n + 1), Border));
    for (i, f) in folds.iter().enumerate() {
        creases.push(crease(b(i + 1), t(i + 1), f.1));
    }
    let faces = (0..=n).map(|i| Face { vertices: vec![b(i), b(i + 1), t(i + 1), t(i)] }).collect();
    CreasePattern { vertices, creases, faces }
}

/// Cinco paneles iguales: cuatro pliegues PARALELOS en zigzag, todos apilados sobre [0,1].
fn zigzag() -> CreasePattern {
    strip(5.0, &[(1.0, Valley), (2.0, Mountain), (3.0, Valley), (4.0, Mountain)])
}

fn z_fold() -> CreasePattern {
    strip(3.0, &[(1.0, Valley), (2.0, Mountain)])
}

struct Case {
    fig: FlatFigure,
    state: LayerState,
}

fn case_of(cp: &CreasePattern) -> Case {
    let solved = match solve_flat_layers(cp, &LayerParams::default()) {
        Ok(FlatLayers::Solved(s)) => s,
        other => panic!("debia resolverse: {:?}", other.map(|_| ())),
    };
    let fig = build_flat_figure(solved.input(), solved.graph(), &solved.state, paper_thickness(cp))
        .expect("figura");
    Case { fig, state: solved.state.clone() }
}

fn gadgets() -> Vec<(&'static str, CreasePattern)> {
    vec![
        ("acordeon", accordion_strip(&[2, 1, 3], 2, 0.5).expect("acordeon").0),
        ("crossover", pleat_crossover([2, 1, 3], [2, 1, 3], 0.5).expect("crossover").0),
        ("split", pleat_split(1, 0.5).expect("split").0),
        ("clause", pleat_clause(1, 1.0).expect("clause").0),
    ]
}

// ------------------------------------------------------------------------ 2B.1 verificación

#[test]
fn una_figura_valida_pasa_las_tres_comprobaciones() {
    for (name, cp) in [("Z", z_fold()), ("zigzag", zigzag())] {
        let c = case_of(&cp);
        assert!(verify_strata(&c.fig, &c.state).is_empty(), "{name}: estratos");
        assert!(!figure_self_intersects(&c.fig), "{name}: autointersecta");
        assert_eq!(certify_figure(&c.fig, &c.state), Ok(()), "{name}");
    }
}

#[test]
fn invertir_las_alturas_viola_los_estratos_y_se_ve() {
    // Mutación: la figura al revés (k -> kmax - k) conserva los nodos y pone cada capa donde
    // no toca. Cada pareja de caras apiladas queda al revés.
    let c = case_of(&z_fold());
    let kmax = c.fig.nodes.iter().map(|n| n.k).max().unwrap();
    assert!(kmax >= 1);
    let mut bad = c.fig.clone();
    for n in &mut bad.nodes {
        n.k = kmax - n.k;
    }
    let v = verify_strata(&bad, &c.state);
    assert!(!v.is_empty(), "la figura invertida debia violar los estratos");
    assert!(v.iter().all(|x| x.kind == StrataViolationKind::NotAbove));
    assert!(v.iter().all(|x| x.faces[0] != x.faces[1]));
}

#[test]
fn aplastar_las_capas_a_la_misma_altura_viola_los_estratos() {
    // Mutación: todas las alturas a 0 = capas coplanares y solapadas (lo que evitan el escalón
    // de k y el Steiner).
    let c = case_of(&zigzag());
    let mut flat = c.fig.clone();
    for n in &mut flat.nodes {
        n.k = 0;
    }
    assert!(!verify_strata(&flat, &c.state).is_empty());
}

#[test]
fn un_estado_que_no_ordena_el_par_se_marca_unordered() {
    // El estado de OTRO patrón (menos caras) no sabe ordenar las caras de esta figura.
    let big = case_of(&zigzag());
    let small = case_of(&strip(2.0, &[(1.0, Valley)]));
    let v = verify_strata(&big.fig, &small.state);
    assert!(v.iter().any(|x| x.kind == StrataViolationKind::Unordered), "{v:?}");
}

#[test]
fn hundir_un_nodo_bajo_las_capas_de_abajo_atraviesa_la_malla() {
    // Mutación: un nodo de la capa más alta cae al suelo: su triángulo cruza las capas de abajo.
    let c = case_of(&zigzag());
    let top = c.fig.nodes.iter().map(|n| n.k).max().unwrap();
    assert!(top >= 2);
    let mut bad = c.fig.clone();
    let victim = bad.nodes.iter().position(|n| n.k == top).expect("nodo alto");
    bad.nodes[victim].k = 0;
    assert!(figure_self_intersects(&bad) || !verify_strata(&bad, &c.state).is_empty());
    assert!(certify_figure(&bad, &c.state).is_err());
}

#[test]
fn sin_pellizco_que_lo_explique_la_violacion_es_zinfeasible() {
    let c = case_of(&zigzag());
    let mut bad = c.fig.clone();
    for n in &mut bad.nodes {
        n.k = 0;
    }
    assert!(bad.notes.is_empty());
    assert!(matches!(certify_figure(&bad, &c.state), Err(ZFieldError::ZInfeasible(_))));
}

#[test]
fn con_un_pellizco_interior_la_violacion_es_pinch_con_el_punto_y_las_caras() {
    let c = case_of(&zigzag());
    let mut bad = c.fig.clone();
    for n in &mut bad.nodes {
        n.k = 0;
    }
    // Un aviso de contacto interior que NO es el que explica la violación y otro que sí: el
    // error nombra el que toca caras de la pareja violada.
    bad.notes.push(ZNote::InteriorContact { point: 0, faces: vec![97, 98] });
    let violating = verify_strata(&bad, &c.state)[0].faces[0] as usize;
    bad.notes.push(ZNote::InteriorContact { point: 1, faces: vec![violating, 99] });
    match certify_figure(&bad, &c.state) {
        Err(ZFieldError::Pinch { point, faces }) => {
            assert_eq!(point, 1);
            assert_eq!(faces, vec![violating, 99]);
        }
        other => panic!("debia ser Pinch: {other:?}"),
    }
}

#[test]
fn un_aviso_de_pellizco_en_una_figura_correcta_no_la_rechaza() {
    // El aviso es información: solo si ADEMÁS penetra hay Pinch.
    let c = case_of(&z_fold());
    let mut ok = c.fig.clone();
    ok.notes.push(ZNote::InteriorContact { point: 0, faces: vec![0, 1] });
    assert_eq!(certify_figure(&ok, &c.state), Ok(()));
}

// ------------------------------------------------------------------ 2B.3 box pleating, apilados

#[test]
fn los_gadgets_de_box_pleating_dan_figura_certificada_con_z_dentro_de_ply_por_grosor() {
    for (name, cp) in gadgets() {
        let c = case_of(&cp);
        assert_eq!(certify_figure(&c.fig, &c.state), Ok(()), "{name}");
        assert!(!c.fig.triangles.is_empty(), "{name}");
        let ply = f64::from(c.fig.stats.max_faces_at_point);
        for v in 0..cp.vertices.len() {
            let z = c.fig.vertex_z(v).unwrap_or_else(|| panic!("{name}: vertice {v} sin z"));
            assert!(z >= 0.0 && z <= ply * c.fig.thickness, "{name}: z {z} fuera de ply·grosor");
        }
        // (x, y) EXACTOS: cada vértice cae a menos que el eps del overlay de su posición plana.
        assert!(c.fig.stats.max_vertex_offset <= c.fig.stats.overlay_eps, "{name}");
    }
}

#[test]
fn pliegues_paralelos_apilados_quedan_separados_al_menos_un_grosor() {
    // Zigzag de cinco paneles iguales: los vértices de la fila de abajo caen, plegados, en
    // x = 0, 1, 0, 1, 0, 1 del mismo segmento. Los que caen en el MISMO sitio (0, 2, 4 y 1, 3,
    // 5) son pliegues paralelos apilados: distintos nodos, a una distancia z >= grosor.
    let cp = zigzag();
    let c = case_of(&cp);
    let th = c.fig.thickness;
    for group in [[0usize, 2, 4], [1, 3, 5]] {
        let mut zs: Vec<f64> = group.iter().map(|&v| c.fig.vertex_z(v).expect("z")).collect();
        zs.sort_by(|a, b| a.total_cmp(b));
        for w in zs.windows(2) {
            assert!(w[1] - w[0] >= th * (1.0 - 1e-12), "separacion {} < grosor {th}", w[1] - w[0]);
        }
    }
    // Y dos pliegues de la misma capa que NO se apilan (x = 0 y x = 1 de un papel de dos
    // paneles) comparten altura base: el apilado es el que separa, no el grosor por sí mismo.
    let two = case_of(&strip(2.0, &[(1.0, Valley)]));
    let (z0, z1) = (two.fig.vertex_z(0).unwrap(), two.fig.vertex_z(1).unwrap());
    assert!((z0 - z1).abs() <= two.fig.thickness, "{z0} vs {z1}");
}

#[test]
fn un_vertice_compartido_por_dos_caras_de_un_gadget_tiene_una_sola_z() {
    for (name, cp) in gadgets() {
        let c = case_of(&cp);
        // vertex_z es única por vértice (un nodo por vértice) y todo triángulo que lo usa lo
        // referencia con ese nodo: no hay dos alturas para el mismo vértice.
        for v in 0..cp.vertices.len() {
            let node = c.fig.vertex_node(v).unwrap_or_else(|| panic!("{name}: sin nodo {v}"));
            let users: Vec<_> = c
                .fig
                .triangles
                .iter()
                .flat_map(|t| t.nodes)
                .filter(|&n| c.fig.nodes[n as usize].paper == PaperRef::Vertex(v))
                .collect();
            assert!(users.iter().all(|&n| n == node), "{name}: vertice {v} con dos nodos");
        }
    }
}
