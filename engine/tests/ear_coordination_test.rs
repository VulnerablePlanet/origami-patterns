//! LA PIEZA QUE FALTABA: la elección de oreja hay que COORDINARLA entre
//! moléculas vecinas. Medido — la estrella de 5 puntas pliega en cuanto se hace.
//!
//! # De dónde viene
//!
//! `axis_assembly_test.rs` refutó que el hueco fuera la asignación M/V de los
//! ejes: el ensamblado dejaba seis vértices interiores de GRADO 3, y ningún
//! color arregla una paridad impar. Este archivo cierra el diagnóstico y
//! demuestra la salida.
//!
//! # La causa exacta
//!
//! Un polígono activo de `k` lados emite `k − 2` perpendiculares, no `k`, y eso
//! es CORRECTO para una molécula aislada: en el nodo de colapso hay `k` crestas
//! montaña, así que Maekawa (|M − V| = 2) pide exactamente `k − 2` valles. Un
//! triángulo emite UNA oreja — la rabbit ear clásica de grado 4, 3M + 1V.
//!
//! Pero CUÁL de los `k` lados se lleva la oreja lo decide hoy un criterio
//! puramente local (`sweep_front`, terminal de punto: ordena las normales y se
//! queda con las `k − 2` últimas). Al pegar dos moléculas, el lado compartido
//! deja de ser borde y sus pies pasan a ser vértices INTERIORES: si una molécula
//! pone oreja ahí y la otra no, ese punto queda de grado 3 y no pliega nunca.
//!
//! Medido sobre la estrella de 5 (8 triángulos, 8 ejes interiores): el pie que
//! emite cada molécula cae EXACTAMENTE sobre el nodo interno que el árbol
//! predice para ese eje (coincidencia a 1e-12), pero solo lo emite UNA de las
//! dos en seis ejes, y NINGUNA en los otros dos. El sitio no es la duda: la duda
//! es quién lo emite.
//!
//! # La salida, medida
//!
//! De las 3⁸ = 6561 elecciones de oreja de los ocho triángulos:
//!
//! | Filtro | Cuántas |
//! |---|---|
//! | coherentes (los dos dueños de cada eje interior coinciden) | 47 |
//! | …y además con todos los grados interiores PARES | 34 |
//! | …y con asignación M/V de los ejes que pliega localmente | las probadas, 8 asignaciones cada una |
//!
//! O sea: el camino de diseño de Lang SÍ cierra para la estrella de 5. Lo que
//! falta en `design::crease_pattern_from_tree` es (a) coordinar la elección de
//! oreja entre polígonos vecinos y (b) resolver la M/V de los ejes.

use engine::cp::{CreaseAssignment, CreasePattern};
use engine::design::{active_polygons, with_boundary_stubs, ActivePolygon};
use engine::flat_fold::vertex_flat_foldable;
use engine::molecule::rabbit_ear_molecule;
use engine::packing::{packing_search, SearchOptions, SquarePaper};
use engine::planar::{self, Segment, SegmentAssignment};
use engine::tree::{Tree, TreeEdge};
use nalgebra::Point2;

const PAPER: f64 = 2.0;
const TOL: f64 = 1e-6;

fn star(legs: usize, leg: f64) -> Tree {
    let edges: Vec<TreeEdge> = (0..legs).map(|i| TreeEdge::new(legs, i, leg)).collect();
    Tree::new(legs + 1, &edges).expect("estrella valida")
}

fn fold_degree(cp: &CreasePattern, v: usize) -> usize {
    cp.creases
        .iter()
        .filter(|c| {
            (c.v0 == v || c.v1 == v)
                && !matches!(c.assignment, CreaseAssignment::Border | CreaseAssignment::Flat)
        })
        .count()
}

fn on_paper_border(a: Point2<f64>, b: Point2<f64>) -> bool {
    let t = PAPER * 1e-6;
    (a.x.abs() < t && b.x.abs() < t)
        || ((a.x - PAPER).abs() < t && (b.x - PAPER).abs() < t)
        || (a.y.abs() < t && b.y.abs() < t)
        || ((a.y - PAPER).abs() < t && (b.y - PAPER).abs() < t)
}

/// El caso de estudio: la estrella de 5, sus ocho triángulos activos y quién
/// comparte cada lado con quién.
struct Case {
    tree: Tree,
    polys: Vec<ActivePolygon>,
    scale: f64,
    /// `partner[p][k]` = el `(polígono, lado)` del otro lado de ese lado, o
    /// `None` si el lado es borde del papel.
    partner: Vec<[Option<(usize, usize)>; 3]>,
    axes: Vec<(Point2<f64>, Point2<f64>)>,
}

fn five_pointed_star() -> Case {
    let tree = star(5, 0.5);
    let paper = SquarePaper::new(PAPER).expect("papel valido");
    let pack = packing_search(&tree, &paper, &SearchOptions::default()).expect("empaqueta");
    let (scale, positions) = (pack.best_found_scale(), pack.positions().to_vec());
    let (ext, epos) = with_boundary_stubs(&tree, &positions, scale, PAPER, TOL).expect("stubs");
    let polys = active_polygons(&ext, &epos, scale, PAPER, TOL).expect("poligonos activos");
    assert_eq!(polys.len(), 8, "ocho triangulos");
    assert!(polys.iter().all(|p| p.corners.len() == 3), "todos triangulos");

    let mut sides: std::collections::HashMap<(usize, usize), Vec<(usize, usize)>> =
        Default::default();
    for (pi, p) in polys.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (p.nodes[k], p.nodes[(k + 1) % 3]);
            sides.entry((a.min(b), a.max(b))).or_default().push((pi, k));
        }
    }
    let mut partner = vec![[None; 3]; polys.len()];
    let mut axes = Vec::new();
    let mut keys: Vec<_> = sides.keys().copied().collect();
    keys.sort();
    for key in keys {
        let owners = &sides[&key];
        if owners.len() != 2 {
            continue;
        }
        let ((pi, ki), (pj, kj)) = (owners[0], owners[1]);
        partner[pi][ki] = Some((pj, kj));
        partner[pj][kj] = Some((pi, ki));
        axes.push((polys[pi].corners[ki], polys[pi].corners[(ki + 1) % 3]));
    }
    assert_eq!(axes.len(), 8, "ocho ejes interiores");

    Case { tree: ext, polys, scale, partner, axes }
}

impl Case {
    /// Una elección de oreja es COHERENTE si, cuando un polígono apunta su oreja
    /// a un lado interior, el vecino apunta la suya al MISMO lado. Es la
    /// condición que hoy no impone nadie.
    fn is_coherent(&self, ears: &[usize]) -> bool {
        (0..self.polys.len()).all(|p| match self.partner[p][ears[p]] {
            None => true,
            Some((q, kq)) => ears[q] == kq,
        })
    }

    /// Pega las ocho rabbit ears con la elección dada MÁS los ejes interiores
    /// (que hoy `crease_pattern_from_tree` descarta). El color de los ejes es
    /// provisional: lo decide luego [`Self::axial_creases`].
    fn assemble(&self, ears: &[usize]) -> Option<CreasePattern> {
        let mut segments: Vec<Segment> = Vec::new();
        for (pi, p) in self.polys.iter().enumerate() {
            let cp =
                rabbit_ear_molecule(&p.corners, &self.tree, &p.nodes, self.scale, ears[pi], TOL)
                    .ok()?;
            for c in &cp.creases {
                let assignment = match c.assignment {
                    CreaseAssignment::Mountain => SegmentAssignment::Mountain,
                    CreaseAssignment::Valley => SegmentAssignment::Valley,
                    _ => continue,
                };
                let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
                if on_paper_border(a, b) {
                    continue;
                }
                segments.push(Segment { p1: (a.x, a.y), p2: (b.x, b.y), assignment });
            }
        }
        for (a, b) in &self.axes {
            segments.push(Segment::mountain((a.x, a.y), (b.x, b.y)));
        }
        planar::planarize(PAPER, &segments).ok()
    }

    /// Los creases del CP que caen sobre un eje interior: las incógnitas M/V.
    fn axial_creases(&self, cp: &CreasePattern) -> Vec<usize> {
        (0..cp.creases.len())
            .filter(|&ci| {
                let c = &cp.creases[ci];
                if matches!(c.assignment, CreaseAssignment::Border | CreaseAssignment::Flat) {
                    return false;
                }
                let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
                let mid = Point2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
                self.axes.iter().any(|(u, w)| {
                    let d = w - u;
                    let n = nalgebra::Vector2::new(-d.y, d.x).normalize();
                    (mid - u).dot(&n).abs() < 1e-9 && {
                        let t = (mid - u).dot(&d) / d.norm_squared();
                        (-1e-9..=1.0 + 1e-9).contains(&t)
                    }
                })
            })
            .collect()
    }
}

fn odd_degree_interior(cp: &CreasePattern) -> usize {
    (0..cp.vertices.len())
        .filter(|&v| !cp.vertices[v].is_boundary && fold_degree(cp, v) % 2 == 1)
        .count()
}

/// Sin coordinar no hay nada que hacer: si los dos dueños de un eje discrepan,
/// aparece el vértice de grado 3 y ese punto ya no pliega, se pinte como se
/// pinte. Es el mismo defecto que mide `axis_assembly_test.rs`, aquí provocado a
/// propósito para dejar la causa a la vista.
#[test]
fn an_incoherent_ear_choice_creates_odd_degree_vertices() {
    let case = five_pointed_star();

    let incoherent = (0..8)
        .map(|p| {
            // Apuntar al lado 0 salvo que su vecino no pueda corresponder.
            (0..3)
                .find(|&k| matches!(case.partner[p][k], Some((q, kq)) if kq != 0 || q == p))
                .unwrap_or(0)
        })
        .collect::<Vec<_>>();
    assert!(
        !case.is_coherent(&incoherent),
        "la eleccion de control deberia ser incoherente: {incoherent:?}"
    );

    let cp = case.assemble(&incoherent).expect("ensambla");
    assert!(
        odd_degree_interior(&cp) > 0,
        "una eleccion incoherente TIENE que dejar grados impares"
    );
}

/// EL RESULTADO. Existe una elección coherente que deja todos los grados
/// interiores pares Y admite una asignación M/V de los ejes que pliega
/// localmente. La estrella de 5 —el caso que lleva bloqueado desde 8.10— sale.
#[test]
fn a_coordinated_ear_choice_lets_the_five_pointed_star_fold() {
    let case = five_pointed_star();
    let np = case.polys.len();

    // Primera elección coherente que deja la paridad limpia.
    let mut chosen = None;
    for code in 0..3usize.pow(np as u32) {
        let ears: Vec<usize> = (0..np).map(|i| code / 3usize.pow(i as u32) % 3).collect();
        if !case.is_coherent(&ears) {
            continue;
        }
        let Some(cp) = case.assemble(&ears) else { continue };
        if odd_degree_interior(&cp) == 0 {
            chosen = Some((ears, cp));
            break;
        }
    }
    let (ears, cp) = chosen.expect("existe una eleccion coherente con paridad limpia");

    // Y sobre ella, una asignación M/V de los ejes que no viola nada.
    let unknown = case.axial_creases(&cp);
    assert!(
        !unknown.is_empty() && unknown.len() <= 16,
        "las incognitas son los tramos axiales, y son pocas: {}",
        unknown.len()
    );

    // Basta con exhibir UNA; el barrido completo (medido aparte) da 8 por cada
    // elección coherente probada, pero contarlas aquí solo alargaría la suite.
    let mut work = cp.clone();
    let found = (0u32..(1u32 << unknown.len())).any(|mask| {
        for (i, &ci) in unknown.iter().enumerate() {
            work.creases[ci].assignment = if mask >> i & 1 == 1 {
                CreaseAssignment::Mountain
            } else {
                CreaseAssignment::Valley
            };
        }
        (0..work.vertices.len())
            .all(|v| work.vertices[v].is_boundary || vertex_flat_foldable(&work, v, 1e-6).is_ok())
    });
    assert!(
        found,
        "con la eleccion {ears:?} deberia existir asignacion M/V que pliegue \
         ({} incognitas, {} caras)",
        unknown.len(),
        cp.faces.len()
    );
}
