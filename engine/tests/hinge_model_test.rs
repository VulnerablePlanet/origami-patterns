//! EL CIMIENTO de sustituir el modelo de bisagras: el incentro de grado 6 es
//! válido, y el de grado 4 que usamos hoy es otro patrón distinto.
//!
//! # Qué se está decidiendo aquí
//!
//! Hasta ahora cada molécula emitía `k − 2` perpendiculares desde su nodo de
//! colapso y un 2-factor repartía qué lado se llevaba cada una. La investigación
//! (`research/Propagacion de hinge creases…`) dictamina que ese modelo se
//! sustituye ENTERO: toda hinge crease es una línea de DEPTH CONSTANTE que se
//! ancla en cada branch node del árbol métrico y se propaga perpendicular al
//! camino axial, reflejándose en las crestas.
//!
//! Regla, verbatim — Lang & Demaine, «Facet Ordering and Crease Assignment in
//! Uniaxial Bases», *Origami⁴* (A K Peters, 2006), pp. 195–196:
//!
//! > "we can identify vertices along the axial creases that correspond to the
//! > branch nodes along the tree, and then by propagating hinge creases out from
//! > them (and reflecting the hinge creases when they hit ridge creases), we can
//! > construct all of the hinge creases in the crease pattern."
//!
//! Aplicada a un triángulo, esa regla da un incentro de GRADO 6 (tres crestas a
//! las esquinas más tres bisagras a los pies del incírculo), no el de grado 4
//! (tres crestas más UNA oreja) que este proyecto emite.
//!
//! # Por qué este archivo existía antes de tocar nada
//!
//! Porque el grado 6 CONTRADECÍA código que funciona, y el informe afirmaba
//! `|M − V| = 2` sin mostrar la asignación. Con tres crestas montaña y tres
//! bisagras valle la cuenta da 0, que viola Maekawa — objeción razonable y, como
//! demuestra este test, EQUIVOCADA: hay otras asignaciones, y el decisor de
//! `flat_fold` encuentra 18 en un triángulo escaleno y 30 en el equilátero.
//!
//! La lección de método está en el orden: primero se midió, después se reescribe.

use engine::flat_fold::count_flat_foldable_assignments;
use nalgebra::Point2;

const TOL: f64 = 1e-9;

/// Incentro por la fórmula estándar: media de los vértices ponderada por el lado
/// OPUESTO. Es el mismo punto que usa `molecule::incenter`, calculado aquí de
/// forma independiente para que el test no herede un error del módulo.
fn incenter(a: Point2<f64>, b: Point2<f64>, c: Point2<f64>) -> Point2<f64> {
    let (la, lb, lc) = ((c - b).norm(), (a - c).norm(), (b - a).norm());
    Point2::from((a.coords * la + b.coords * lb + c.coords * lc) / (la + lb + lc))
}

/// Pie de la perpendicular de `p` a la recta `a→b`. En un triángulo, el pie
/// desde el incentro ES el punto de tangencia del incírculo.
fn foot(p: Point2<f64>, a: Point2<f64>, b: Point2<f64>) -> Point2<f64> {
    let d = b - a;
    a + d * ((p - a).dot(&d) / d.norm_squared())
}

/// Sectores alrededor de `i` en orden angular, para los rayos dados.
fn sectors(i: Point2<f64>, rays: &[Point2<f64>]) -> Vec<f64> {
    let mut angles: Vec<f64> = rays.iter().map(|p| (p - i).y.atan2((p - i).x)).collect();
    angles.sort_by(f64::total_cmp);
    let n = angles.len();
    (0..n)
        .map(|k| {
            let d = angles[(k + 1) % n] - angles[k];
            if d < 0.0 {
                d + std::f64::consts::TAU
            } else {
                d
            }
        })
        .collect()
}

/// Un triángulo de prueba: su nombre y sus tres esquinas.
type Triangle = (&'static str, Point2<f64>, Point2<f64>, Point2<f64>);

fn triangles() -> [Triangle; 3] {
    [
        ("3-4-5", Point2::new(0.0, 0.0), Point2::new(4.0, 0.0), Point2::new(0.0, 3.0)),
        (
            "equilatero",
            Point2::new(0.0, 0.0),
            Point2::new(1.0, 0.0),
            Point2::new(0.5, 0.75_f64.sqrt()),
        ),
        ("escaleno", Point2::new(0.0, 0.0), Point2::new(5.0, 0.0), Point2::new(1.2, 2.6)),
    ]
}

/// EL RESULTADO QUE AUTORIZA LA REESCRITURA: el incentro de grado 6 satisface
/// Kawasaki EXACTAMENTE y admite asignaciones válidas.
///
/// Y Kawasaki no sale por casualidad ni por el triángulo elegido: los seis
/// sectores van EMPAREJADOS. Del triángulo `A I P_c` —recto en el pie, con
/// ángulo `α/2` en `A`— sale que el sector `(A, P_c)` mide `90° − α/2`, y lo
/// mismo por el otro lado de cada esquina. Así que los sectores son
/// `90−α/2, 90−β/2, 90−β/2, 90−γ/2, 90−γ/2, 90−α/2` y la suma alterna se cancela
/// término a término. Es un teorema sobre cualquier triángulo, no una medición
/// afortunada — por eso el test lo comprueba en tres formas distintas.
#[test]
fn the_degree_six_incenter_is_flat_foldable_for_any_triangle() {
    for (name, a, b, c) in triangles() {
        let i = incenter(a, b, c);
        let (pa, pb, pc) = (foot(i, b, c), foot(i, c, a), foot(i, a, b));
        let s = sectors(i, &[a, b, c, pa, pb, pc]);

        assert_eq!(s.len(), 6, "{name}: tres crestas mas tres bisagras");
        let total: f64 = s.iter().sum();
        assert!(
            (total - std::f64::consts::TAU).abs() < 1e-12,
            "{name}: los sectores deben sumar 360 grados, suman {}",
            total.to_degrees()
        );

        let alternating: f64 = s
            .iter()
            .enumerate()
            .map(|(k, v)| if k % 2 == 0 { *v } else { -*v })
            .sum();
        assert!(
            alternating.abs() < 1e-12,
            "{name}: Kawasaki debe salir EXACTO, la suma alterna vale {alternating:e}"
        );

        // Los sectores emparejados, que es de donde sale lo anterior.
        let mut ordered: Vec<f64> = s.clone();
        ordered.sort_by(f64::total_cmp);
        for pair in ordered.chunks(2) {
            assert!(
                (pair[0] - pair[1]).abs() < 1e-12,
                "{name}: los sectores van de dos en dos: {:?}",
                ordered.iter().map(|v| v.to_degrees()).collect::<Vec<_>>()
            );
        }

        let count = count_flat_foldable_assignments(&s, TOL)
            .unwrap_or_else(|e| panic!("{name}: grado 6 esta dentro del tope: {e:?}"));
        assert!(
            count > 0,
            "{name}: el incentro de grado 6 DEBE admitir alguna asignacion. Si esto \
             falla, la regla de propagacion de Lang & Demaine no se sostiene sobre \
             un triangulo y hay que releerla antes de reescribir nada."
        );
    }
}

/// LA PIEZA QUE FALTABA para propagar por PROFUNDIDAD, verificada contra la
/// geometría real.
///
/// La bisagra es una línea de profundidad constante, y la profundidad de un punto
/// es el punto del árbol métrico al que va a parar al plegar (Lang & Demaine
/// p. 195). Sobre la frontera ya se sabía calcular —la biyección camino-axial ↔
/// árbol— pero para el INTERIOR faltaba, y sin eso la propagación se estaba
/// intentando a base de marchar un rayo y adivinar dónde rebota.
///
/// `molecule::tree_meeting_node` la da para los nodos que el barrido genera al
/// colapsar: su profundidad es el nodo del árbol donde se encuentran las hojas de
/// su grupo.
///
/// Este test comprueba que esa afirmación CUADRA CON LA GEOMETRÍA, no solo con la
/// teoría: en un triángulo activo, los tres pies de bisagra —que están sobre la
/// frontera y cuya profundidad es ese mismo nodo, por la biyección— y el incentro
/// son colineales de dos en dos con él. Es decir, los tres pies «ven» el incentro
/// por su perpendicular, que es justo lo que hace que el incentro tenga grado 6 y
/// que las tres bisagras terminen ahí.
#[test]
fn the_meeting_node_of_a_triangle_is_where_its_three_hinges_converge() {
    use engine::molecule::{path_branch_nodes_for_test, tree_meeting_node};
    use engine::tree::{Tree, TreeEdge};

    // Estrella de tres puntas: el centro es el nodo 3.
    let tree = Tree::new(
        4,
        &[
            TreeEdge::new(3, 0, 1.0),
            TreeEdge::new(3, 1, 1.0),
            TreeEdge::new(3, 2, 1.0),
        ],
    )
    .expect("arbol valido");

    let meeting = tree_meeting_node(&tree, &[0, 1, 2], 1e-9)
        .expect("tres hojas de una estrella se encuentran en su centro");
    assert_eq!(meeting, 3, "el punto de encuentro es el centro");

    // Y es el mismo nodo que la biyección de la frontera pone en cada lado: los
    // tres pies tienen esa profundidad, que es por lo que convergen.
    for (u, v) in [(0, 1), (1, 2), (2, 0)] {
        let branch = path_branch_nodes_for_test(&tree, u, v);
        assert_eq!(
            branch.len(),
            1,
            "el camino entre dos puntas de una estrella pasa por UN nodo de ramificacion"
        );
        assert_eq!(branch[0].0, meeting, "y es el mismo punto de encuentro");
        assert!(
            (branch[0].1 - 1.0).abs() < 1e-12,
            "a distancia 1.0 de la hoja, que es la longitud de su arista"
        );
    }
}

/// REFUTA una afirmación que este proyecto llegó a escribir en tres sitios: que
/// `planar` rechaza segmentos COLINEALES de asignación distinta que solo se tocan
/// en un punto.
///
/// Salió al implementar la propagación de bisagras: aparecían conflictos
/// `ConflictingOverlap` entre una bisagra y una cresta colineales, y se concluyó
/// que era un caso latente de `planar`. Se escribió así en el comentario de
/// `universal_molecule_propagated`, en un mensaje de commit y en la memoria del
/// proyecto.
///
/// Era falso. La causa real era una marcha que hacía correr bisagras POR ENCIMA
/// de crestas —un solape de verdad, no un contacto— y desapareció al arreglarla.
///
/// Este test existe para que la afirmación no vuelva: el caso mínimo es la
/// diagonal del papel partida en dos mitades de distinto color, tocándose en el
/// centro, que es exactamente la forma que se acusaba de romper.
#[test]
fn planar_accepts_collinear_creases_of_different_assignment_that_only_touch() {
    use engine::planar::{planarize, Segment};

    let partida = planarize(
        2.0,
        &[
            Segment::mountain((0.0, 0.0), (1.0, 1.0)),
            Segment::valley((1.0, 1.0), (2.0, 2.0)),
        ],
    )
    .expect("una diagonal partida en montaña y valle es un dibujo legitimo");
    assert_eq!(partida.faces.len(), 2, "la diagonal parte el papel en dos");

    // Y da lo mismo que si las dos mitades compartieran asignación: el contacto
    // no es un solape, y `planar` no lo confunde.
    let iguales = planarize(
        2.0,
        &[
            Segment::mountain((0.0, 0.0), (1.0, 1.0)),
            Segment::mountain((1.0, 1.0), (2.0, 2.0)),
        ],
    )
    .expect("dos mitades del mismo color, obviamente valido");
    assert_eq!(
        (partida.vertices.len(), partida.creases.len()),
        (iguales.vertices.len(), iguales.creases.len()),
        "el color de cada mitad no cambia la ESTRUCTURA del arreglo"
    );
}

/// Y el de grado 4 que emitimos HOY también es válido — solo que es otro patrón.
///
/// Esto es lo que hacía la sustitución no evidente: nuestro rabbit ear pliega,
/// pasa los teoremas y produce diseños para las estrellas de 4 y 5. Lo que NO
/// hace es realizar la base uniaxial del árbol pedido, porque deja sin bisagra a
/// dos de los tres branch nodes de su frontera. Un patrón que pliega no es lo
/// mismo que EL patrón del modelo.
#[test]
fn the_degree_four_ear_also_folds_which_is_why_the_error_was_invisible() {
    for (name, a, b, c) in triangles() {
        let i = incenter(a, b, c);
        for (side, p) in [
            ("BC", foot(i, b, c)),
            ("CA", foot(i, c, a)),
            ("AB", foot(i, a, b)),
        ] {
            let s = sectors(i, &[a, b, c, p]);
            assert_eq!(s.len(), 4, "{name}/{side}: tres crestas mas UNA oreja");
            let count = count_flat_foldable_assignments(&s, TOL).expect("grado 4");
            assert!(
                count > 0,
                "{name}/{side}: la oreja unica tambien pliega — por eso el modelo \
                 equivocado pasaba todos los gates"
            );
        }
    }
}
