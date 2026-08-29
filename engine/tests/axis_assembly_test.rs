//! POR QUÉ FALLA EL ENSAMBLADO de moléculas adyacentes — medido, no supuesto.
//!
//! # La afirmación que este archivo REFUTA
//!
//! Hasta ahora el plan, la memoria y el propio comentario de
//! `design::crease_pattern_from_tree` decían que el hueco era **la ASIGNACIÓN
//! M/V de los ejes** entre moléculas adyacentes: que los lados interiores de
//! cada polígono activo se descartan y que ponerles montaña o valle «a ojo» da
//! un patrón que no pliega. Lo segundo es cierto. Lo primero, la CAUSA, es
//! falso, y estos tests lo demuestran.
//!
//! Medición exhaustiva sobre la estrella de 5 puntas (papel 2×2):
//!
//! | Qué se probó | Resultado |
//! |---|---|
//! | Un M/V por eje interior (2⁸ = 256) | 0 válidas, mínimo 6 violaciones |
//! | Un M/V por SEGMENTO axial (2¹⁴ = 16 384) | 0 válidas, mínimo 6 violaciones |
//! | Ídem tras espejar las bisagras (2¹⁴) | 0 válidas, mínimo 6 violaciones |
//!
//! Ninguna asignación funciona porque **el problema no es de color, es de
//! GRADO**: el ensamblado deja seis vértices interiores de grado 3, y un
//! vértice interior de grado impar no pliega plano NUNCA — Maekawa exige
//! |M − V| = 2 con M + V = 3, o sea 2.5 montañas. No hay nada que elegir ahí:
//! falta una crease, no falta pintarla.
//!
//! # Qué falta, exactamente
//!
//! Cada uno de esos seis vértices está sobre un eje interior y tiene sus dos
//! tramos axiales colineales MÁS UNA sola bisagra, la de la molécula de un
//! lado. La molécula del otro lado no emitió la suya. La bisagra es una recta
//! que ATRAVIESA el papel y el ensamblado se queda con media: sobre la recta
//! x + y = 1 existen los tramos (0,1)–(0.29,0.71), (0.5,0.5)–(0.71,0.29) y
//! (0.71,0.29)–(1,0), y falta justo (0.29,0.71)–(0.5,0.5).
//!
//! # Y por qué espejar NO es la solución (medido, para no repetirlo)
//!
//! El reflejo de la bisagra que falta cae EXACTAMENTE sobre un vértice que ya
//! existe en la molécula vecina — los seis, sin excepción. Tienta rematarlo
//! así. Pero al añadir las seis mitades los grados 3 se cierran y la paridad se
//! TRASLADA: esos seis vecinos pasan de grado 4 a grado 5, y el patrón sigue
//! sin plegar (otra vez 0 de 16 384). El defecto no se quita añadiendo aristas:
//! las dos moléculas que comparten un eje producen estructuras INCOMPATIBLES
//! sobre ese eje, y la incompatibilidad es aguas arriba de la asignación.

use engine::cp::{CreaseAssignment, CreasePattern};
use engine::design::{active_polygons, with_boundary_stubs};
use engine::molecule::universal_molecule;
use engine::packing::{packing_search, SearchOptions, SquarePaper};
use engine::planar::{self, Segment, SegmentAssignment};
use engine::tree::{Tree, TreeEdge};
use nalgebra::Point2;

/// Un eje interior, por sus dos extremos. Con nombre porque aparece en firmas
/// y en declaraciones, y el par desnudo no dice qué es.
type Axis = (Point2<f64>, Point2<f64>);

const PAPER: f64 = 2.0;
const TOL: f64 = 1e-6;

fn star(legs: usize, leg: f64) -> Tree {
    let edges: Vec<TreeEdge> = (0..legs).map(|i| TreeEdge::new(legs, i, leg)).collect();
    Tree::new(legs + 1, &edges).expect("estrella valida")
}

/// Grado PLEGABLE de un vértice: `Border` y `Flat` no son pliegues y no cuentan
/// ni para Maekawa ni para la paridad.
fn fold_degree(cp: &CreasePattern, v: usize) -> usize {
    cp.creases
        .iter()
        .filter(|c| {
            (c.v0 == v || c.v1 == v)
                && !matches!(c.assignment, CreaseAssignment::Border | CreaseAssignment::Flat)
        })
        .count()
}

/// El ensamblado que hoy NO se hace: las moléculas MÁS los ejes interiores.
/// Devuelve el CP y las rectas de esos ejes.
fn assemble_with_axes() -> (CreasePattern, Vec<Axis>) {
    let tree = star(5, 0.5);
    let paper = SquarePaper::new(PAPER).expect("papel valido");
    let pack = packing_search(&tree, &paper, &SearchOptions::default()).expect("empaqueta");
    let (scale, positions) = (pack.best_found_scale(), pack.positions().to_vec());
    let (ext, epos) = with_boundary_stubs(&tree, &positions, scale, PAPER, TOL).expect("stubs");
    let polys = active_polygons(&ext, &epos, scale, PAPER, TOL).expect("poligonos activos");
    assert_eq!(polys.len(), 8, "ocho triangulos");

    // Un lado compartido por DOS polígonos es un eje interior; el que solo
    // aparece una vez es borde del papel.
    let mut sides: std::collections::HashMap<(usize, usize), usize> = Default::default();
    for p in &polys {
        let n = p.nodes.len();
        for k in 0..n {
            let (a, b) = (p.nodes[k], p.nodes[(k + 1) % n]);
            *sides.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let pos_of: std::collections::HashMap<_, _> = ext
        .leaves()
        .iter()
        .copied()
        .zip(epos.iter().copied())
        .collect();
    let mut axes: Vec<Axis> = sides
        .iter()
        .filter(|(_, &n)| n == 2)
        .map(|(&(a, b), _)| (pos_of[&a], pos_of[&b]))
        .collect();
    axes.sort_by(|x, y| {
        (x.0.x, x.0.y, x.1.x, x.1.y)
            .partial_cmp(&(y.0.x, y.0.y, y.1.x, y.1.y))
            .expect("posiciones finitas")
    });
    assert_eq!(axes.len(), 8, "ocho ejes interiores");

    let mut segments: Vec<Segment> = Vec::new();
    for p in &polys {
        let cp = universal_molecule(&p.corners, &ext, &p.nodes, scale, TOL)
            .expect("la molecula acepta los ocho poligonos");
        for c in &cp.creases {
            let assignment = match c.assignment {
                CreaseAssignment::Mountain => SegmentAssignment::Mountain,
                CreaseAssignment::Valley => SegmentAssignment::Valley,
                _ => continue,
            };
            let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
            let t = PAPER * 1e-6;
            let on_paper_border = (a.x.abs() < t && b.x.abs() < t)
                || ((a.x - PAPER).abs() < t && (b.x - PAPER).abs() < t)
                || (a.y.abs() < t && b.y.abs() < t)
                || ((a.y - PAPER).abs() < t && (b.y - PAPER).abs() < t);
            if on_paper_border {
                continue;
            }
            segments.push(Segment { p1: (a.x, a.y), p2: (b.x, b.y), assignment });
        }
    }
    // El color de los ejes da igual para lo que este archivo mide (la PARIDAD
    // no depende de él); se ponen a montaña para tener un CP concreto.
    for (a, b) in &axes {
        segments.push(Segment::mountain((a.x, a.y), (b.x, b.y)));
    }
    let cp = planar::planarize(PAPER, &segments).expect("el ensamblado planariza");
    (cp, axes)
}

/// EL HALLAZGO. Poner los ejes ya no deja pliegues colgantes: el CP planariza
/// entero. Lo que queda roto es la PARIDAD, y eso ninguna asignación lo arregla.
#[test]
fn assembling_the_molecules_leaves_interior_vertices_of_odd_degree() {
    let (cp, axes) = assemble_with_axes();

    let odd: Vec<usize> = (0..cp.vertices.len())
        .filter(|&v| !cp.vertices[v].is_boundary && fold_degree(&cp, v) % 2 == 1)
        .collect();

    assert_eq!(
        odd.len(),
        6,
        "seis vertices interiores de grado impar: {:?}",
        odd.iter()
            .map(|&v| (cp.vertices[v].position, fold_degree(&cp, v)))
            .collect::<Vec<_>>()
    );

    for &v in &odd {
        assert_eq!(
            fold_degree(&cp, v),
            3,
            "el defecto de paridad es de grado 3, no otro"
        );

        // Y está SOBRE un eje interior: es el punto donde una bisagra muere al
        // llegar al eje porque la molécula vecina no emitió su mitad.
        let p = cp.vertices[v].position;
        let on_axis = axes.iter().any(|(a, b)| {
            let d = b - a;
            let n = nalgebra::Vector2::new(-d.y, d.x).normalize();
            let t = (p - a).dot(&d) / d.norm_squared();
            (p - a).dot(&n).abs() < 1e-9 && (-1e-9..=1.0 + 1e-9).contains(&t)
        });
        assert!(
            on_axis,
            "el vertice {v} en {p:?} deberia estar sobre un eje interior"
        );
    }
}

/// Maekawa dicho en voz alta sobre este caso, para que la conclusión no dependa
/// de que quien lea recuerde el teorema: con grado 3 haría falta |M − V| = 2 y
/// M + V = 3 a la vez.
///
/// Es la razón por la que la búsqueda exhaustiva de asignaciones (2⁸ por eje y
/// 2¹⁴ por segmento) devolvió CERO candidatos válidos y siempre el mismo mínimo
/// de 6 violaciones: son estos seis vértices, y son inmunes al color.
#[test]
fn no_mountain_valley_assignment_can_fix_an_odd_degree_vertex() {
    for degree in [3usize, 5, 7] {
        let feasible = (0..=degree).any(|m| (m as i64 - (degree - m) as i64).abs() == 2);
        assert!(
            !feasible,
            "grado {degree}: Maekawa no admite |M-V|=2 con grado impar"
        );
    }
}
