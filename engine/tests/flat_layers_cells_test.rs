//! Tests de las celdas de `engine::flat_layers` (lote F1-A, tarea 1A.5): cara <-> celda.
//!
//! Propiedad central: las celdas PARTICIONAN el área. Para cada cara `f`, la suma de las
//! áreas de las celdas que la cubren (`FC[f]`) es el área de la cara plegada; y, por
//! capas, Σ_celdas |CF[c]|·área(c) = Σ_caras área(f).

use engine::box_pleating::{accordion_strip, pleat_clause, pleat_crossover, pleat_split};
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::flat_diagnosis::flat_frame;
use engine::flat_layers::math::{polygon_area2, Pt};
use engine::flat_layers::overlay::{cells_faces, OverlayError};
use engine::flat_layers::{build_overlay, FlatInput, OverlayGraph};
use nalgebra::Point2;

use CreaseAssignment::{Border, Mountain, Valley};

fn vertex(x: f64, y: f64, boundary: bool) -> Vertex {
    Vertex { position: Point2::new(x, y), is_boundary: boundary }
}

fn crease(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
    Crease { v0, v1, assignment, target_fold_angle: 0.0 }
}

/// Cuadrado 2x2 plegado en cuatro por las rectas x=1 e y=1 (3 montañas y 1 valle en el
/// centro): cuatro capas sobre el cuadrado unidad.
fn quarter_fold() -> CreasePattern {
    // Rejilla 3x3: v = 3*j + i.
    let mut vertices = Vec::new();
    for j in 0..3 {
        for i in 0..3 {
            let boundary = i == 0 || i == 2 || j == 0 || j == 2;
            vertices.push(vertex(i as f64, j as f64, boundary));
        }
    }
    let id = |i: usize, j: usize| 3 * j + i;
    let mut creases = Vec::new();
    for j in 0..3 {
        for i in 0..2 {
            let on_border = j == 0 || j == 2;
            let a = if on_border {
                Border
            } else if i == 0 {
                Mountain // (0,1)-(1,1)
            } else {
                Valley // (1,1)-(2,1)
            };
            creases.push(crease(id(i, j), id(i + 1, j), a));
        }
    }
    for i in 0..3 {
        for j in 0..2 {
            let on_border = i == 0 || i == 2;
            let a = if on_border { Border } else { Mountain }; // (1,0)-(1,1) y (1,1)-(1,2)
            creases.push(crease(id(i, j), id(i, j + 1), a));
        }
    }
    let faces = vec![
        Face { vertices: vec![id(0, 0), id(1, 0), id(1, 1), id(0, 1)] },
        Face { vertices: vec![id(1, 0), id(2, 0), id(2, 1), id(1, 1)] },
        Face { vertices: vec![id(1, 1), id(2, 1), id(2, 2), id(1, 2)] },
        Face { vertices: vec![id(0, 1), id(1, 1), id(1, 2), id(0, 2)] },
    ];
    CreasePattern { vertices, creases, faces }
}

/// Libro: cuadrado unidad con un valle vertical en x = 0.5 (dos caras, dos capas).
fn book() -> CreasePattern {
    let vertices = vec![
        vertex(0.0, 0.0, true),
        vertex(0.5, 0.0, true),
        vertex(1.0, 0.0, true),
        vertex(1.0, 1.0, true),
        vertex(0.5, 1.0, true),
        vertex(0.0, 1.0, true),
    ];
    let creases = vec![
        crease(0, 1, Border),
        crease(1, 2, Border),
        crease(2, 3, Border),
        crease(3, 4, Border),
        crease(4, 5, Border),
        crease(5, 0, Border),
        crease(1, 4, Valley),
    ];
    let faces = vec![Face { vertices: vec![0, 1, 4, 5] }, Face { vertices: vec![1, 2, 3, 4] }];
    CreasePattern { vertices, creases, faces }
}

fn overlay_of(cp: &CreasePattern) -> (FlatInput, OverlayGraph) {
    let frame = flat_frame(cp, 1e-7).unwrap_or_else(|d| panic!("sin frame: {:?}", d.issues));
    let input = FlatInput::from_cp(cp, &frame);
    let graph = build_overlay(&input).unwrap_or_else(|e| panic!("sin overlay: {e:?}"));
    (input, graph)
}

fn face_area2(input: &FlatInput, f: usize) -> f64 {
    let poly: Vec<Pt> = input.faces[f].iter().map(|&v| input.positions[v]).collect();
    polygon_area2(&poly).abs()
}

fn cell_area2(g: &OverlayGraph, c: usize) -> f64 {
    let poly: Vec<Pt> = g.cells_points[c].iter().map(|&p| g.points[p]).collect();
    polygon_area2(&poly).abs()
}

/// Las celdas particionan el área de cada cara y, sumando capas, el área total.
fn assert_partition(name: &str, input: &FlatInput, g: &OverlayGraph) {
    let mut layered = 0.0;
    let mut faces_total = 0.0;
    for f in 0..input.faces.len() {
        let a = face_area2(input, f);
        faces_total += a;
        let covered: f64 = g.faces_cells[f].iter().map(|&c| cell_area2(g, c)).sum();
        assert!(
            (covered - a).abs() <= 1e-9 * a.max(1e-12),
            "{name}: la cara {f} tiene área {a} y sus celdas suman {covered}"
        );
    }
    for c in 0..g.cells_points.len() {
        layered += g.cells_faces[c].len() as f64 * cell_area2(g, c);
    }
    assert!(
        (layered - faces_total).abs() <= 1e-9 * faces_total.max(1e-12),
        "{name}: Σ capas·área {layered} != Σ áreas de cara {faces_total}"
    );
}

#[test]
fn el_libro_son_dos_capas_sobre_una_celda() {
    let (input, g) = overlay_of(&book());
    assert_eq!(g.cells_points.len(), 1);
    assert_eq!(g.points.len(), 4);
    assert_eq!(g.cells_faces, vec![vec![0, 1]]);
    assert_eq!(g.faces_cells, vec![vec![0], vec![0]]);
    assert_partition("libro", &input, &g);
}

#[test]
fn el_cuadrado_plegado_en_cuatro_tiene_cuatro_capas_sobre_una_celda() {
    let (input, g) = overlay_of(&quarter_fold());
    assert_eq!(g.points.len(), 4);
    assert_eq!(g.segments_points.len(), 4);
    assert_eq!(g.cells_points.len(), 1);
    assert_eq!(g.cells_faces, vec![vec![0, 1, 2, 3]]);
    for f in 0..4 {
        assert_eq!(g.faces_cells[f], vec![0]);
    }
    assert_partition("cuadrado en cuatro", &input, &g);
}

#[test]
fn las_celdas_particionan_el_area_en_los_gadgets_de_box_pleating() {
    let (acc, _) = accordion_strip(&[2, 1, 3], 2, 0.5).expect("construye");
    let (cross, _) = pleat_crossover([2, 1, 3], [2, 1, 3], 0.5).expect("construye");
    let (split, _) = pleat_split(1, 0.5).expect("construye");
    let (clause, _) = pleat_clause(1, 1.0).expect("construye");
    for (name, cp) in
        [("acordeón", acc), ("crossover", cross), ("split", split), ("clause", clause)]
    {
        let (input, g) = overlay_of(&cp);
        assert!(!g.cells_points.is_empty(), "{name}: sin celdas");
        // Toda cara cubre al menos una celda y toda celda alcanzada tiene caras.
        for f in 0..input.faces.len() {
            assert!(!g.faces_cells[f].is_empty(), "{name}: la cara {f} no cubre ninguna celda");
        }
        assert_partition(name, &input, &g);
    }
}

#[test]
fn el_overlay_es_determinista_bit_a_bit() {
    let cp = quarter_fold();
    let (_, a) = overlay_of(&cp);
    let (_, b) = overlay_of(&cp);
    assert_eq!(a, b);
    assert_eq!(format!("{a:?}"), format!("{b:?}"));
    let (acc, _) = accordion_strip(&[2, 1, 3], 2, 0.5).expect("construye");
    let (_, c) = overlay_of(&acc);
    let (_, d) = overlay_of(&acc);
    assert_eq!(c, d);
}

#[test]
fn sin_segmento_de_borde_es_un_error_no_un_panico() {
    // Todos los segmentos tienen dos celdas: no hay por dónde empezar el recorrido.
    let p: Vec<Pt> = vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
    let sp = vec![[0usize, 1]];
    let se = vec![vec![0usize]];
    let cp = vec![vec![0usize, 1, 2], vec![0, 2, 1]];
    let sc = vec![vec![0usize, 1]];
    let ef = vec![vec![0usize]];
    assert_eq!(cells_faces(&ef, 1, &p, &sp, &se, &cp, &sc), Err(OverlayError::NoBorderSegment));
}

#[test]
fn una_entrada_con_indices_fuera_de_rango_no_entra_en_panico() {
    let input = FlatInput {
        positions: vec![[0.0, 0.0], [1.0, 0.0]],
        edges: vec![[0, 5]],
        faces: vec![vec![0, 1, 7]],
    };
    assert_eq!(build_overlay(&input), Err(OverlayError::BadIndex));
}

// ================================================================================ 1E.4

use engine::flat_layers::OverlayBuilder;

/// Los fixtures del módulo (cuadrado en cuatro, libro y los cuatro gadgets de box pleating).
fn all_inputs() -> Vec<(&'static str, FlatInput)> {
    let (acc, _) = accordion_strip(&[2, 1, 3], 2, 0.5).expect("construye");
    let (cross, _) = pleat_crossover([2, 1, 3], [2, 1, 3], 0.5).expect("construye");
    let (split, _) = pleat_split(1, 0.5).expect("construye");
    let (clause, _) = pleat_clause(1, 1.0).expect("construye");
    let mut out = Vec::new();
    for (name, cp) in [
        ("cuadrado en cuatro", quarter_fold()),
        ("libro", book()),
        ("acordeón", acc),
        ("crossover", cross),
        ("split", split),
        ("clause", clause),
    ] {
        out.push((name, overlay_of(&cp).0));
    }
    out
}

#[test]
fn el_overlay_troceado_da_exactamente_el_grafo_de_una_vez_y_en_varias_unidades() {
    for (name, input) in all_inputs() {
        let whole = build_overlay(&input).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let mut b = OverlayBuilder::new(&input).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let mut units = 0usize;
        let sliced = loop {
            units += 1;
            assert!(units < 1000, "{name}: el troceo no termina");
            if let Some(g) = b.step().unwrap_or_else(|e| panic!("{name}: {e:?}")) {
                break g;
            }
        };
        assert_eq!(sliced, whole, "{name}: el troceado difiere de build_overlay");
        // Al menos un intento de eps, el grafo de celdas y las caras por celda.
        assert!(units >= 3, "{name}: el overlay debía tener varias unidades, tuvo {units}");
        // Terminado: más pasos son un error tipado, no un pánico ni otro grafo.
        assert_eq!(b.step(), Err(OverlayError::Finished), "{name}");
    }
}

#[test]
fn el_overlay_troceado_falla_antes_de_empezar_con_entradas_malas_y_no_entra_en_panico() {
    let bad = FlatInput {
        positions: vec![[0.0, 0.0], [1.0, 0.0]],
        edges: vec![[0, 5]],
        faces: vec![vec![0, 1]],
    };
    assert!(matches!(OverlayBuilder::new(&bad), Err(OverlayError::BadIndex)));
    let empty = FlatInput { positions: vec![], edges: vec![], faces: vec![] };
    assert!(matches!(OverlayBuilder::new(&empty), Err(OverlayError::Empty)));
    let nan = FlatInput {
        positions: vec![[0.0, 0.0], [f64::NAN, 1.0]],
        edges: vec![[0, 1]],
        faces: vec![],
    };
    assert!(matches!(OverlayBuilder::new(&nan), Err(OverlayError::NonFinite)));
    // Un extremo suelto no tiene grafo estable: el error sale en algún paso, nunca un pánico.
    let loose =
        FlatInput { positions: vec![[0.0, 0.0], [1.0, 1.0]], edges: vec![[0, 1]], faces: vec![] };
    let mut b = OverlayBuilder::new(&loose).expect("la entrada es válida");
    let mut r = None;
    for _ in 0..1000 {
        match b.step() {
            Ok(None) => {}
            other => {
                r = Some(other);
                break;
            }
        }
    }
    assert_eq!(r, Some(Err(OverlayError::Unstable)));
}
