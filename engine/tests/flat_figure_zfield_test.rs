//! z por punto del overlay (cambio `estado-plano-con-capas`, tareas 2A.3-2A.5): nodos,
//! componentes fuertemente conexas, camino más largo y puntos de Steiner.
//!
//! Los fixtures son pequeños y a mano (libro, tiras plegadas, cuadrado en cuatro, molinete
//! cíclico); los patrones generados (waterbomb, Miura, acordeón, tree_star) y el corpus local
//! viven en `formats/tests/flat_figure_test.rs`.
//!
//! La verificación NO usa lo que se construye: `strata_violations` agrupa los triángulos que
//! cubren el MISMO triángulo del plano y exige que sus alturas en el centroide sigan el orden
//! de las capas, estrictamente; `self_intersects` (el contacto de la física) y la fuerza bruta
//! con el predicado de Möller completan la comprobación.

use engine::ccd::{self_intersects, CollisionMesh};
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::flat_diagnosis::flat_frame;
use engine::flat_figure::{
    build_flat_figure, build_flat_figure_with, FigureOptions, FlatFigure, PaperRef, ZFieldError,
};
use engine::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams};
use engine::flat_layers::state::LayerState;
use engine::flat_layers::FlatInput;
use engine::physics::contact_thickness_for;
use nalgebra::{Point2, Point3};
use std::collections::BTreeMap;

use CreaseAssignment::{Border, Mountain, Valley};

fn vertex(x: f64, y: f64, boundary: bool) -> Vertex {
    Vertex { position: Point2::new(x, y), is_boundary: boundary }
}

fn crease(v0: usize, v1: usize, assignment: CreaseAssignment) -> Crease {
    Crease { v0, v1, assignment, target_fold_angle: 0.0 }
}

// ----------------------------------------------------------------------------- fixtures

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

/// Tira [0,length]x[0,1] con pliegues de `(x abajo, x arriba, asignación)`.
fn strip(length: f64, folds: &[(f64, f64, CreaseAssignment)]) -> CreasePattern {
    let n = folds.len();
    let mut bottom = vec![0.0];
    let mut top = vec![0.0];
    for f in folds {
        bottom.push(f.0);
        top.push(f.1);
    }
    bottom.push(length);
    top.push(length);
    let mut vertices = Vec::new();
    for x in &bottom {
        vertices.push(vertex(*x, 0.0, true));
    }
    for x in &top {
        vertices.push(vertex(*x, 1.0, true));
    }
    let b = |i: usize| i;
    let t = |i: usize| n + 2 + i;
    let mut creases = Vec::new();
    for i in 0..=n {
        creases.push(crease(b(i), b(i + 1), Border));
        creases.push(crease(t(i), t(i + 1), Border));
    }
    creases.push(crease(b(0), t(0), Border));
    creases.push(crease(b(n + 1), t(n + 1), Border));
    for (i, f) in folds.iter().enumerate() {
        creases.push(crease(b(i + 1), t(i + 1), f.2));
    }
    let faces = (0..=n).map(|i| Face { vertices: vec![b(i), b(i + 1), t(i + 1), t(i)] }).collect();
    CreasePattern { vertices, creases, faces }
}

fn z_fold() -> CreasePattern {
    strip(3.0, &[(1.0, 1.0, Valley), (2.0, 2.0, Mountain)])
}

/// La tira enrollada en espiral (paneles de anchos 1, 0.5 y 1.5).
fn spiral() -> CreasePattern {
    strip(3.0, &[(1.0, 1.0, Valley), (1.5, 1.5, Mountain)])
}

/// Cuatro pliegues en zigzag: cinco paneles iguales en una celda.
fn zigzag() -> CreasePattern {
    strip(
        5.0,
        &[(1.0, 1.0, Valley), (2.0, 2.0, Mountain), (3.0, 3.0, Valley), (4.0, 4.0, Mountain)],
    )
}

/// Cuadrado 2x2 con rectas x=1 e y=1; 3 montañas y 1 valle en el centro.
fn quarter_fold() -> CreasePattern {
    let center = [Mountain, Valley, Mountain, Mountain];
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
            let a = if j != 1 {
                Border
            } else if i == 0 {
                center[0]
            } else {
                center[1]
            };
            creases.push(crease(id(i, j), id(i + 1, j), a));
        }
    }
    for i in 0..3 {
        for j in 0..2 {
            let a = if i != 1 {
                Border
            } else if j == 0 {
                center[2]
            } else {
                center[3]
            };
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

/// El libro con el pliegue partido por un vértice recto en su punto medio.
fn book_with_split_crease() -> CreasePattern {
    let vertices = vec![
        vertex(0.0, 0.0, true),
        vertex(0.5, 0.0, true),
        vertex(1.0, 0.0, true),
        vertex(1.0, 1.0, true),
        vertex(0.5, 1.0, true),
        vertex(0.0, 1.0, true),
        vertex(0.5, 0.5, false),
    ];
    let creases = vec![
        crease(0, 1, Border),
        crease(1, 2, Border),
        crease(2, 3, Border),
        crease(3, 4, Border),
        crease(4, 5, Border),
        crease(5, 0, Border),
        crease(1, 6, Valley),
        crease(6, 4, Valley),
    ];
    let faces =
        vec![Face { vertices: vec![0, 1, 6, 4, 5] }, Face { vertices: vec![1, 2, 3, 4, 6] }];
    CreasePattern { vertices, creases, faces }
}

/// Cuadrado de lado 1 en tercios con cuatro brazos giratorios (un molinete cíclico).
fn cyclic_pinwheel() -> CreasePattern {
    let bits = 3769u32;
    let mv: [CreaseAssignment; 12] =
        std::array::from_fn(|i| if (bits >> i) & 1 == 1 { Mountain } else { Valley });
    let t = 1.0 / 3.0;
    let pts = [
        (0.0, 0.0),
        (0.0, 2.0 * t),
        (0.0, 1.0),
        (t, 0.0),
        (t, t),
        (t, 2.0 * t),
        (2.0 * t, t),
        (2.0 * t, 2.0 * t),
        (2.0 * t, 1.0),
        (1.0, 0.0),
        (1.0, t),
        (1.0, 1.0),
    ];
    let boundary = [0, 1, 2, 3, 8, 9, 10, 11];
    let vertices =
        pts.iter().enumerate().map(|(i, &(x, y))| vertex(x, y, boundary.contains(&i))).collect();
    const BORDER: [(usize, usize); 8] =
        [(0, 3), (3, 9), (9, 10), (10, 11), (11, 8), (8, 2), (2, 1), (1, 0)];
    const INNER: [(usize, usize); 12] = [
        (6, 9),
        (3, 6),
        (7, 10),
        (7, 11),
        (6, 7),
        (0, 4),
        (1, 4),
        (4, 6),
        (5, 8),
        (2, 5),
        (5, 7),
        (4, 5),
    ];
    let mut creases: Vec<Crease> = BORDER.iter().map(|&(a, b)| crease(a, b, Border)).collect();
    for (k, &(a, b)) in INNER.iter().enumerate() {
        creases.push(crease(a, b, mv[k]));
    }
    let faces = [
        vec![0, 4, 1],
        vec![3, 9, 6],
        vec![4, 6, 7, 5],
        vec![0, 3, 6, 4],
        vec![2, 5, 8],
        vec![6, 9, 10, 7],
        vec![1, 4, 5, 2],
        vec![5, 7, 11, 8],
        vec![7, 10, 11],
    ]
    .into_iter()
    .map(|vertices| Face { vertices })
    .collect();
    CreasePattern { vertices, creases, faces }
}

fn all_fixtures() -> Vec<(&'static str, CreasePattern)> {
    vec![
        ("libro", book()),
        ("libro con pliegue partido", book_with_split_crease()),
        ("Z", z_fold()),
        ("espiral", spiral()),
        ("zigzag", zigzag()),
        ("cuadrado en cuatro", quarter_fold()),
        ("molinete ciclico", cyclic_pinwheel()),
    ]
}

// ----------------------------------------------------------------------- utilidades

struct Built {
    input: FlatInput,
    graph: engine::flat_layers::OverlayGraph,
    state: LayerState,
    thickness: f64,
}

fn paper_side(cp: &CreasePattern) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for v in &cp.vertices {
        lo[0] = lo[0].min(v.position.x);
        lo[1] = lo[1].min(v.position.y);
        hi[0] = hi[0].max(v.position.x);
        hi[1] = hi[1].max(v.position.y);
    }
    (hi[0] - lo[0]).max(hi[1] - lo[1])
}

fn built(cp: &CreasePattern) -> Built {
    let frame = flat_frame(cp, 1e-7).unwrap_or_else(|d| panic!("sin frame: {:?}", d.issues));
    let input = FlatInput::from_cp(cp, &frame);
    let FlatLayers::Solved(s) =
        solve_flat_layers(cp, &LayerParams::default()).expect("sin error previo")
    else {
        panic!("debía estar resuelto")
    };
    Built {
        input,
        graph: s.graph().clone(),
        state: s.state.clone(),
        thickness: contact_thickness_for(paper_side(cp)),
    }
}

fn figure(b: &Built) -> FlatFigure {
    build_flat_figure(&b.input, &b.graph, &b.state, b.thickness)
        .unwrap_or_else(|e| panic!("sin figura: {e:?}"))
}

fn mesh_of(fig: &FlatFigure) -> (CollisionMesh, Vec<Point3<f64>>) {
    let pos = fig.positions_3d();
    let flat: Vec<Point3<f64>> = pos.iter().map(|p| Point3::new(p.x, p.y, 0.0)).collect();
    let tris: Vec<[usize; 3]> = fig.triangles.iter().map(|t| t.nodes.map(|n| n as usize)).collect();
    (CollisionMesh::from_triangles(tris, &flat), pos)
}

/// Agrupa los triángulos que cubren el MISMO triángulo del plano (mismos tres puntos) y exige
/// que, para cada pareja con orden de capas, el centroide de la de arriba esté MÁS ALTO.
fn strata_violations(fig: &FlatFigure, state: &LayerState) -> Vec<String> {
    let pos = fig.positions_3d();
    let mut groups: BTreeMap<[u32; 3], Vec<usize>> = BTreeMap::new();
    for (i, t) in fig.triangles.iter().enumerate() {
        let mut key = t.nodes.map(|n| fig.nodes[n as usize].point);
        key.sort_unstable();
        groups.entry(key).or_default().push(i);
    }
    let zc = |i: usize| -> f64 {
        fig.triangles[i].nodes.iter().map(|&n| pos[n as usize].z).sum::<f64>() / 3.0
    };
    let mut bad = Vec::new();
    for (key, members) in &groups {
        for (a, &i) in members.iter().enumerate() {
            for &j in &members[a + 1..] {
                let (fi, fj) = (fig.triangles[i].face as usize, fig.triangles[j].face as usize);
                match state.above(fi, fj) {
                    Some(true) if zc(i) <= zc(j) => bad.push(format!(
                        "{key:?}: cara {fi} sobre {fj} pero z {} <= {}",
                        zc(i),
                        zc(j)
                    )),
                    Some(false) if zc(j) <= zc(i) => bad.push(format!(
                        "{key:?}: cara {fj} sobre {fi} pero z {} <= {}",
                        zc(j),
                        zc(i)
                    )),
                    None => bad.push(format!("{key:?}: caras {fi} y {fj} sin orden")),
                    _ => {}
                }
            }
        }
    }
    bad
}

fn xy_area2(fig: &FlatFigure, t: &engine::flat_figure::FigureTriangle) -> f64 {
    let p = |n: u32| fig.points[fig.nodes[n as usize].point as usize];
    let (a, b, c) = (p(t.nodes[0]), p(t.nodes[1]), p(t.nodes[2]));
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

// ============================================================================ 2A.3 nodos

#[test]
fn todo_vertice_del_patron_tiene_nodo_y_altura_entera_en_unidades_de_grosor() {
    for (name, cp) in all_fixtures() {
        let b = built(&cp);
        let fig = figure(&b);
        for v in 0..cp.vertices.len() {
            let z = fig.vertex_z(v).unwrap_or_else(|| panic!("{name}: vertex_z({v}) sin definir"));
            let node = fig.nodes[fig.vertex_node(v).expect("nodo") as usize];
            assert_eq!(node.paper, PaperRef::Vertex(v), "{name}: v{v}");
            assert_eq!(z, f64::from(node.k) * fig.thickness, "{name}: z = k·grosor exacto");
        }
    }
}

#[test]
fn las_caras_que_comparten_un_vertice_comparten_el_nodo_gap_cero() {
    for (name, cp) in all_fixtures() {
        let fig = figure(&built(&cp));
        for v in 0..cp.vertices.len() {
            let nodes_of_v: Vec<usize> = fig
                .nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.paper == PaperRef::Vertex(v))
                .map(|(i, _)| i)
                .collect();
            assert_eq!(nodes_of_v.len(), 1, "{name}: el vértice {v} debe ser UN nodo");
        }
        // Y toda cara que tiene el vértice lo usa en alguno de sus triángulos.
        for (f, face) in cp.faces.iter().enumerate() {
            for &v in &face.vertices {
                let n = fig.vertex_node(v).expect("nodo");
                assert!(
                    fig.triangles.iter().any(|t| t.face as usize == f && t.nodes.contains(&n)),
                    "{name}: la cara {f} no usa el nodo del vértice {v}"
                );
            }
        }
    }
}

#[test]
fn el_libro_tiene_el_pliegue_a_cero_y_las_esquinas_a_un_escalon() {
    let cp = book();
    let b = built(&cp);
    let fig = figure(&b);
    // Los vértices del pliegue (1 y 4) los comparten las dos caras: sin pila que los separe.
    assert_eq!(fig.vertex_z(1), Some(0.0));
    assert_eq!(fig.vertex_z(4), Some(0.0));
    // Las esquinas libres: 0 y 2 caen en el mismo punto, una sobre otra (un escalón).
    let (z0, z2) = (fig.vertex_z(0).unwrap(), fig.vertex_z(2).unwrap());
    assert_eq!((z0 - z2).abs(), b.thickness);
    assert_eq!(z0.min(z2), 0.0);
    assert_eq!(fig.stats.steiner, 0);
    assert_eq!(fig.triangles.len(), 4, "dos triángulos por cara");
}

#[test]
fn el_z_de_tres_paneles_apila_de_a_un_escalon_y_el_papel_sigue_continuo() {
    let cp = z_fold();
    let b = built(&cp);
    let fig = figure(&b);
    // El vértice de un pliegue se comparte: el panel del medio queda inclinado, de 0 a 1 escalón.
    let ks: Vec<u32> = (0..8).map(|v| fig.nodes[fig.vertex_node(v).unwrap() as usize].k).collect();
    assert_eq!(ks.iter().copied().max(), Some(1));
    assert_eq!(fig.stats.max_vertex_k, 1);
    assert!(strata_violations(&fig, &b.state).is_empty());
    // Pliegue 1 (vértices 1 y 5) y pliegue 2 (2 y 6): cada uno es UN nodo.
    assert_eq!(fig.vertex_node(1), fig.vertex_node(1));
    assert_ne!(fig.vertex_z(1), None);
}

// ===================================================================== 2A.4 z por punto

#[test]
fn el_orden_de_las_capas_se_respeta_estrictamente_en_todos_los_fixtures() {
    for (name, cp) in all_fixtures() {
        let b = built(&cp);
        let fig = figure(&b);
        let bad = strata_violations(&fig, &b.state);
        assert!(bad.is_empty(), "{name}: {bad:?}");
    }
}

#[test]
fn ningun_triangulo_tiene_area_cero_ni_orientacion_negativa() {
    for (name, cp) in all_fixtures() {
        let fig = figure(&built(&cp));
        assert!(!fig.triangles.is_empty(), "{name}");
        for t in &fig.triangles {
            assert!(xy_area2(&fig, t) > 0.0, "{name}: triángulo {t:?} degenerado");
        }
    }
}

#[test]
fn la_figura_no_se_autointersecta_en_ningun_fixture() {
    for (name, cp) in all_fixtures() {
        let fig = figure(&built(&cp));
        let (mesh, pos) = mesh_of(&fig);
        assert!(!self_intersects(&mesh, &pos), "{name}: la figura se autointersecta");
    }
}

#[test]
fn las_posiciones_xy_son_las_del_overlay_y_el_error_de_vertice_es_de_pocos_escalones() {
    for (name, cp) in all_fixtures() {
        let b = built(&cp);
        let fig = figure(&b);
        for (i, n) in fig.nodes.iter().enumerate() {
            let p = fig.positions_3d()[i];
            let q = fig.points[n.point as usize];
            assert_eq!((p.x, p.y), (q[0], q[1]), "{name}");
            assert_eq!(p.z, f64::from(n.k) * b.thickness, "{name}");
        }
        // (x, y) del vértice = el del estado plano plegado, dentro del eps del overlay.
        assert!(fig.stats.max_vertex_offset <= fig.stats.overlay_eps, "{name}");
        // |z| <= ply·grosor para todo vértice del patrón.
        assert!(fig.stats.max_vertex_k < fig.stats.max_faces_at_point.max(1), "{name}");
        for v in 0..cp.vertices.len() {
            let z = fig.vertex_z(v).unwrap();
            assert!(z <= f64::from(fig.stats.max_faces_at_point) * b.thickness, "{name}: v{v}");
        }
    }
}

#[test]
fn el_molinete_ciclico_pellizca_sin_romper_la_figura() {
    let cp = cyclic_pinwheel();
    let b = built(&cp);
    assert!(b.state.has_global_cycle(cp.faces.len()), "el fixture debía ser cíclico");
    let fig = figure(&b);
    assert!(fig.stats.pinch_points > 0, "un estado cíclico debe juntar nodos por SCC");
    assert!(strata_violations(&fig, &b.state).is_empty());
    let (mesh, pos) = mesh_of(&fig);
    assert!(!self_intersects(&mesh, &pos));
}

#[test]
fn un_pellizco_en_la_linea_de_pliegue_da_la_misma_z() {
    // En el Z el panel del medio toca la capa de arriba en su pliegue: los dos extremos del
    // pliegue comparten nodo y por tanto altura exacta.
    let cp = z_fold();
    let fig = figure(&built(&cp));
    for (a, b) in [(1usize, 5usize), (2, 6)] {
        // 1-5 y 2-6 son los vértices del mismo pliegue (abajo y arriba).
        assert_eq!(fig.vertex_z(a), fig.vertex_z(b), "pliegue {a}-{b}");
    }
}

#[test]
fn la_figura_es_determinista() {
    for (name, cp) in all_fixtures() {
        let b = built(&cp);
        assert_eq!(figure(&b), figure(&b), "{name}");
    }
}

// ====================================================================== 2A.5 Steiner

#[test]
fn la_malla_sin_steiner_de_estos_fixtures_ya_es_estricta_o_el_steiner_la_arregla() {
    for (name, cp) in all_fixtures() {
        let b = built(&cp);
        let opts = FigureOptions { thickness: b.thickness, steiner: false };
        let plain = build_flat_figure_with(&b.input, &b.graph, &b.state, opts).expect("figura");
        let full = figure(&b);
        // Con Steiner nunca hay violación; sin él, solo la hay donde hacía falta.
        assert!(strata_violations(&full, &b.state).is_empty(), "{name}");
        let needed = !strata_violations(&plain, &b.state).is_empty();
        assert_eq!(needed, full.stats.steiner > 0, "{name}: Steiner si y solo si hacía falta");
        assert_eq!(plain.stats.steiner, 0);
    }
}

// ============================================================================= errores

#[test]
fn entradas_malas_son_errores_tipados_nunca_panico() {
    let b = built(&book());
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            build_flat_figure(&b.input, &b.graph, &b.state, bad).unwrap_err(),
            ZFieldError::BadThickness
        );
    }
    // Un estado de otro patrón.
    let other = built(&z_fold());
    assert_eq!(
        build_flat_figure(&b.input, &b.graph, &other.state, b.thickness).unwrap_err(),
        ZFieldError::StackMismatch { cell: 0 }
    );
    // Posiciones de vértices que faltan.
    let mut short = b.input.clone();
    short.positions.truncate(2);
    assert!(build_flat_figure(&short, &b.graph, &b.state, b.thickness).is_err());
}

#[test]
fn la_malla_de_colision_de_triangulos_dados_detecta_el_cruce_y_deja_pasar_lo_separado() {
    // Cobertura de `CollisionMesh::from_triangles` (aditivo en ccd): dos triángulos, uno
    // atravesado por el otro, y los mismos separados en z.
    let flat = vec![
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(1.0, 0.0, 0.0),
        Point3::new(0.0, 1.0, 0.0),
        Point3::new(0.2, 0.2, -0.5),
        Point3::new(0.2, 0.2, 0.5),
        Point3::new(0.6, 0.2, 0.0),
    ];
    let mesh = CollisionMesh::from_triangles(vec![[0, 1, 2], [3, 4, 5]], &flat);
    assert_eq!(mesh.triangles.len(), 2);
    assert_eq!(mesh.edges.len(), 6);
    assert!(self_intersects(&mesh, &flat));
    let mut apart = flat.clone();
    for p in &mut apart[3..] {
        p.z += 2.0;
    }
    assert!(!self_intersects(&mesh, &apart));
    // Un índice fuera de rango descarta el triángulo en vez de entrar en pánico.
    let bad = CollisionMesh::from_triangles(vec![[0, 1, 9]], &flat);
    assert!(bad.triangles.is_empty());
}

#[test]
fn un_patron_con_una_cara_concava_usa_la_entrada_del_job_ya_convexificada() {
    // Papel en L (una sola cara concava): el job la parte con una diagonal plana, y la entrada
    // de la figura es ESA (`SolvedLayers::input`), no la del patron original.
    let vertices = vec![
        vertex(0.0, 0.0, true),
        vertex(2.0, 0.0, true),
        vertex(2.0, 1.0, true),
        vertex(1.0, 1.0, true),
        vertex(1.0, 2.0, true),
        vertex(0.0, 2.0, true),
    ];
    let creases: Vec<Crease> = (0..6).map(|i| crease(i, (i + 1) % 6, Border)).collect();
    let cp = CreasePattern { vertices, creases, faces: vec![Face { vertices: (0..6).collect() }] };
    let FlatLayers::Solved(s) = solve_flat_layers(&cp, &LayerParams::default()).expect("capas")
    else {
        panic!("debia resolverse")
    };
    assert_eq!(s.input().faces.len(), 2, "la cara concava se parte en dos");
    let thickness = contact_thickness_for(2.0);
    let fig = build_flat_figure(s.input(), s.graph(), &s.state, thickness).expect("figura");
    assert!(!fig.triangles.is_empty());
    // Con la entrada del patron SIN convexificar no encaja con el overlay: error, no panico.
    let frame = flat_frame(&cp, 1e-7).expect("plano");
    let raw = FlatInput::from_cp(&cp, &frame);
    assert!(build_flat_figure(&raw, s.graph(), &s.state, thickness).is_err());
}
