//! Extracción de CARAS de un grafo plano recto **que ya viene dado**: vértices
//! con posición y aristas entre ellos. Sin contorno de papel, sin partir nada en
//! las intersecciones.
//!
//! # Por qué existe esto teniendo `planar::planarize`
//!
//! `planarize` resuelve otro problema, y la diferencia no es de estilo. Recibe
//! SEGMENTOS sueltos, los parte en sus cruces, AÑADE el contorno del papel y
//! devuelve un `CreasePattern`. Es lo que hace falta cuando alguien dibuja
//! pliegues en el editor.
//!
//! El paso 4 del algoritmo de Lang pide justo lo contrario (ver
//! `research/Active Polygons and Paths.md`): «build planar graph G with
//! vertices = leaves, edges = active paths ∪ boundary edges; find all polygonal
//! faces of G». El grafo son SOLO LAS HOJAS. El contorno del papel no está en
//! él —Lang es explícito en que el papel fuera de la envolvente de las hojas no
//! pertenece a ningún polígono activo y se pliega por debajo—, y los cruces no
//! se parten porque **no puede haberlos**: Lang demuestra que los caminos
//! activos solo se tocan en nodos terminales, así que un cruce no es un vértice
//! nuevo, es la PRUEBA de que el empaquetado no es una solución válida.
//!
//! Meter esas dos reglas dentro de `planarize` habría sido un parámetro
//! booleano que cambia lo que la función significa. Aquí son el contrato.
//!
//! # Qué certifica y qué no
//!
//! Certifica que las caras devueltas son los ciclos acotados del grafo, en
//! orden CCW, con la cara exterior descartada. NO dice nada sobre si esas caras
//! son polígonos activos válidos: la convexidad estricta y la tensión de cada
//! lado las juzga `molecule::active_polygon_check`, y no son asunto de este
//! módulo. Una cara con una esquina de 180° —lo que produce un stub de borde—
//! sale de aquí como cara perfectamente legítima; que la molécula la rechace es
//! una decisión suya, tomada con su criterio.

use nalgebra::Point2;
use std::collections::{HashMap, HashSet};

/// Umbral del determinante normalizado —o sea, `|sin θ|`— bajo el cual dos
/// aristas se consideran paralelas y no se busca corte entre ellas. Mismo
/// criterio y mismo valor que `planar::PARALLEL_SIN_EPS` y `molecule::TURN_SIN_EPS`:
/// por debajo de ese ángulo la intersección está tan mal condicionada que
/// afirmar dónde cae no significa nada.
const PARALLEL_SIN_EPS: f64 = 1e-12;

/// Motivos por los que un grafo no admite extracción de caras.
///
/// Cada variante nombra la CAUSA y localiza al culpable por su índice EN LA
/// ENTRADA, mismo criterio que `planar`, `skeleton` y `molecule`. Varias de
/// ellas no son fallos de este módulo sino DIAGNÓSTICOS sobre el grafo que le
/// dieron: `EdgesCross` significa que el empaquetado no es una solución válida
/// de Lang, y `DanglingVertex` que una hoja no llega a ser esquina de nada.
#[derive(Debug, Clone, PartialEq)]
pub enum FaceError {
    /// Menos de 3 vértices: no hay ciclo posible.
    TooFewVertices(usize),
    /// Menos de 3 aristas DISTINTAS: tampoco hay ciclo posible, por muchos
    /// vértices que haya. Va aparte de [`FaceError::TooFewVertices`] porque la
    /// causa que quien llama puede arreglar es otra — en el grafo de Lang
    /// significa que casi nada quedó tenso.
    TooFewEdges(usize),
    /// Una arista referencia un vértice que no existe.
    UnknownVertex(usize),
    /// Una arista une un vértice consigo mismo.
    SelfLoop(usize),
    /// Un vértice tiene coordenadas no finitas.
    NonFiniteVertex(usize),
    /// Dos vértices ocupan la misma posición dentro de la tolerancia. El orden
    /// angular alrededor de ellos no está definido, así que el recorrido de
    /// caras no significaría nada.
    DuplicateVertex { a: usize, b: usize },
    /// Un vértice sin ninguna arista. En el grafo de Lang es una hoja que no
    /// tiene ni un camino activo: no puede ser esquina de ningún polígono, y su
    /// punta no saldría de ninguna parte.
    IsolatedVertex(usize),
    /// Un vértice con una sola arista. Esa arista no separa dos caras, cuelga
    /// dentro de una; la hoja tampoco llega a ser esquina de un polígono.
    DanglingVertex(usize),
    /// El grafo tiene más de una componente conexa. Cada componente tendría su
    /// propia cara exterior y podría estar anidada dentro de una cara de otra;
    /// decidir eso pide un test de inclusión que este módulo no hace, así que
    /// se dice en vez de adivinar.
    Disconnected,
    /// Dos aristas se cruzan fuera de sus extremos. Por el Teorema de Lang los
    /// caminos activos no pueden cruzarse: esto delata un empaquetado inválido.
    EdgesCross { edge_a: usize, edge_b: usize, x: f64, y: f64 },
    /// Un vértice cae DENTRO de una arista de la que no es extremo. El grafo no
    /// es plano tal cual está escrito: el recorrido angular pasaría de largo
    /// por ese vértice y devolvería una cara que no existe.
    VertexOnEdge { vertex: usize, edge: usize },
    /// Una cara acotada repite un vértice. Ocurre con un PUENTE colgando dentro
    /// de una cara: la recorre por los dos lados. No es un polígono.
    NonSimpleFace { vertex: usize },
    /// Un invariante del recorrido no se cumplió. Nunca debería ocurrir; si
    /// ocurre, preferimos el ruido a una cara inventada.
    Internal(&'static str),
}

impl std::fmt::Display for FaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FaceError::TooFewVertices(n) => {
                write!(f, "hacen falta al menos 3 vértices para que haya una cara, hay {n}")
            }
            FaceError::TooFewEdges(n) => {
                write!(
                    f,
                    "hacen falta al menos 3 aristas distintas para que haya una cara, hay {n}"
                )
            }
            FaceError::UnknownVertex(v) => {
                write!(f, "una arista referencia el vértice {v}, que no existe")
            }
            FaceError::SelfLoop(v) => write!(f, "el vértice {v} tiene una arista consigo mismo"),
            FaceError::NonFiniteVertex(v) => {
                write!(f, "el vértice {v} tiene coordenadas no finitas")
            }
            FaceError::DuplicateVertex { a, b } => {
                write!(f, "los vértices {a} y {b} ocupan la misma posición")
            }
            FaceError::IsolatedVertex(v) => {
                write!(f, "el vértice {v} no tiene ninguna arista: no es esquina de ninguna cara")
            }
            FaceError::DanglingVertex(v) => {
                write!(f, "el vértice {v} tiene una sola arista: cuelga dentro de una cara")
            }
            FaceError::Disconnected => write!(f, "el grafo tiene más de una componente conexa"),
            FaceError::EdgesCross { edge_a, edge_b, x, y } => write!(
                f,
                "las aristas {edge_a} y {edge_b} se cruzan en ({x:.4}, {y:.4}): los caminos \
                 activos solo pueden tocarse en nodos terminales"
            ),
            FaceError::VertexOnEdge { vertex, edge } => {
                write!(f, "el vértice {vertex} cae dentro de la arista {edge} sin ser extremo suyo")
            }
            FaceError::NonSimpleFace { vertex } => {
                write!(f, "una cara acotada repite el vértice {vertex}: hay un puente colgando")
            }
            FaceError::Internal(m) => write!(f, "invariante roto del recorrido de caras: {m}"),
        }
    }
}

impl std::error::Error for FaceError {}

/// Extrae las caras ACOTADAS del grafo plano recto `(vertices, edges)`.
///
/// Cada cara sale como la lista de índices de vértice de su contorno en orden
/// **CCW** (interior a la izquierda), que es justo la orientación que
/// `molecule::universal_molecule` exige. La cara exterior se descarta.
///
/// Las aristas DUPLICADAS se deduplican en silencio, y no es una concesión: en
/// el grafo de Lang, dos hojas consecutivas sobre un lado del papel a distancia
/// exacta generan la misma arista dos veces —una como camino activo y otra como
/// arista de borde— y son la misma arista, no un error de quien llama.
///
/// `tolerance` es ABSOLUTA y en las unidades de `vertices`, misma convención
/// que `tree::tree_condition_check` y `molecule::active_polygon_check`.
///
/// # Determinismo
///
/// Misma entrada → misma salida, y permutar el orden de las aristas no la
/// cambia: cada ciclo se rota para empezar en su vértice de índice mínimo y la
/// lista se ordena lexicográficamente.
///
/// # Garantías
///
/// Sin panic para NINGUNA entrada.
pub fn planar_faces(
    vertices: &[Point2<f64>],
    edges: &[(usize, usize)],
    tolerance: f64,
) -> Result<Vec<Vec<usize>>, FaceError> {
    let nv = vertices.len();
    if nv < 3 {
        return Err(FaceError::TooFewVertices(nv));
    }
    for (i, p) in vertices.iter().enumerate() {
        if !p.x.is_finite() || !p.y.is_finite() {
            return Err(FaceError::NonFiniteVertex(i));
        }
    }
    let tol = if tolerance.is_finite() && tolerance > 0.0 { tolerance } else { 0.0 };
    for a in 0..nv {
        for b in (a + 1)..nv {
            if (vertices[a] - vertices[b]).norm() <= tol {
                return Err(FaceError::DuplicateVertex { a, b });
            }
        }
    }

    // --- 1. Aristas canónicas y sin duplicados.
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    let mut edge_list: Vec<(usize, usize)> = Vec::with_capacity(edges.len());
    for &(u, v) in edges {
        if u >= nv {
            return Err(FaceError::UnknownVertex(u));
        }
        if v >= nv {
            return Err(FaceError::UnknownVertex(v));
        }
        if u == v {
            return Err(FaceError::SelfLoop(u));
        }
        let key = (u.min(v), u.max(v));
        if seen.insert(key) {
            edge_list.push(key);
        }
    }
    // El orden de las aristas de entrada no debe filtrarse a la salida.
    edge_list.sort_unstable();
    if edge_list.len() < 3 {
        return Err(FaceError::TooFewEdges(edge_list.len()));
    }

    // --- 2. Planaridad del dibujo: ni vértices dentro de aristas ni cruces.
    // Es lo que separa este módulo de `planarize`: allí un cruce se PARTE, aquí
    // se DENUNCIA, porque en el grafo de Lang no puede existir.
    for (ei, &(a, b)) in edge_list.iter().enumerate() {
        let (pa, pb) = (vertices[a], vertices[b]);
        for (vi, p) in vertices.iter().enumerate() {
            if vi == a || vi == b {
                continue;
            }
            if point_segment_distance(*p, pa, pb) <= tol {
                return Err(FaceError::VertexOnEdge { vertex: vi, edge: ei });
            }
        }
    }
    for (ei, &(a, b)) in edge_list.iter().enumerate() {
        for (ej, &(c, d)) in edge_list.iter().enumerate().skip(ei + 1) {
            // Aristas que comparten vértice no pueden cruzarse propiamente; si
            // se solapasen por ser colineales, el bucle anterior ya lo habría
            // cazado (un extremo caería dentro de la otra).
            if a == c || a == d || b == c || b == d {
                continue;
            }
            if let Some(p) =
                proper_intersection(vertices[a], vertices[b], vertices[c], vertices[d], tol)
            {
                return Err(FaceError::EdgesCross { edge_a: ei, edge_b: ej, x: p.x, y: p.y });
            }
        }
    }

    // --- 3. Adyacencia, grados y conectividad.
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nv];
    for &(u, v) in &edge_list {
        adj[u].push(v);
        adj[v].push(u);
    }
    for (v, ns) in adj.iter().enumerate() {
        match ns.len() {
            0 => return Err(FaceError::IsolatedVertex(v)),
            1 => return Err(FaceError::DanglingVertex(v)),
            _ => {}
        }
    }
    let mut reached = 1usize;
    let mut visited_v = vec![false; nv];
    visited_v[0] = true;
    let mut stack = vec![0usize];
    while let Some(v) = stack.pop() {
        for &w in &adj[v] {
            if !visited_v[w] {
                visited_v[w] = true;
                reached += 1;
                stack.push(w);
            }
        }
    }
    if reached < nv {
        return Err(FaceError::Disconnected);
    }

    // --- 4. Orden angular CCW de los vecinos de cada vértice. El desempate por
    // índice hace la ordenación total incluso ante ángulos iguales — que aquí
    // no pueden darse, porque dos vecinos con el mismo ángulo significarían dos
    // aristas colineales solapadas y el paso 2 las ha descartado.
    let mut order: Vec<Vec<usize>> = Vec::with_capacity(nv);
    for (v, ns) in adj.iter().enumerate() {
        let mut sorted = ns.clone();
        sorted.sort_by(|&x, &y| {
            let ax = angle_of(vertices[v], vertices[x]);
            let ay = angle_of(vertices[v], vertices[y]);
            ax.total_cmp(&ay).then(x.cmp(&y))
        });
        order.push(sorted);
    }
    let mut pos_in_order: HashMap<(usize, usize), usize> = HashMap::new();
    for (v, ns) in order.iter().enumerate() {
        for (i, &u) in ns.iter().enumerate() {
            pos_in_order.insert((v, u), i);
        }
    }

    // --- 5. Recorrido de semiaristas con la regla «anterior en orden CCW»: al
    // llegar a `v` desde `u`, la siguiente semiarista sale por el vecino
    // inmediatamente ANTERIOR a `u` en el orden angular CCW alrededor de `v`.
    // Con esa regla cada cara acotada se recorre CCW y la exterior —única,
    // porque el grafo es conexo— en horario, y se distingue por el signo del
    // área. Es la misma regla que `planar`, y a propósito: dos recorridos con
    // convenios distintos en el mismo repositorio serían dos verdades.
    let total_half = 2 * edge_list.len();
    let mut visited: HashSet<(usize, usize)> = HashSet::with_capacity(total_half);
    let mut faces: Vec<Vec<usize>> = Vec::new();
    let mut outer_count = 0usize;
    for &(a, b) in &edge_list {
        for start in [(a, b), (b, a)] {
            if visited.contains(&start) {
                continue;
            }
            let mut cycle: Vec<usize> = Vec::new();
            let mut cur = start;
            loop {
                visited.insert(cur);
                cycle.push(cur.0);
                let (u, v) = cur;
                let Some(&k) = pos_in_order.get(&(v, u)) else {
                    return Err(FaceError::Internal("semiarista sin posición angular"));
                };
                let m = order[v].len();
                cur = (v, order[v][(k + m - 1) % m]);
                if cur == start {
                    break;
                }
                if cycle.len() > total_half {
                    return Err(FaceError::Internal("el recorrido de caras no cerró"));
                }
            }
            if signed_area2(&cycle, vertices) < 0.0 {
                outer_count += 1;
                continue;
            }
            let mut seen_v: HashSet<usize> = HashSet::with_capacity(cycle.len());
            for &v in &cycle {
                if !seen_v.insert(v) {
                    return Err(FaceError::NonSimpleFace { vertex: v });
                }
            }
            if cycle.len() < 3 {
                return Err(FaceError::Internal("cara acotada con menos de 3 vértices"));
            }
            faces.push(canonical_cycle(cycle));
        }
    }
    if outer_count != 1 {
        return Err(FaceError::Internal("se esperaba exactamente una cara exterior"));
    }
    faces.sort();
    Ok(faces)
}

/// Ángulo de `from → to` en `(-π, π]`.
fn angle_of(from: Point2<f64>, to: Point2<f64>) -> f64 {
    (to.y - from.y).atan2(to.x - from.x)
}

/// Doble del área con signo de un ciclo dado por índices.
fn signed_area2(cycle: &[usize], vertices: &[Point2<f64>]) -> f64 {
    let n = cycle.len();
    let mut acc = 0.0;
    for i in 0..n {
        let p = vertices[cycle[i]];
        let q = vertices[cycle[(i + 1) % n]];
        acc += p.x * q.y - q.x * p.y;
    }
    acc
}

/// Rota el ciclo para que empiece en su vértice de índice mínimo, SIN cambiar
/// su sentido de giro. Es lo que hace la salida independiente de por qué
/// semiarista empezó el recorrido.
fn canonical_cycle(mut cycle: Vec<usize>) -> Vec<usize> {
    if let Some(k) = (0..cycle.len()).min_by_key(|&i| cycle[i]) {
        cycle.rotate_left(k);
    }
    cycle
}

/// Distancia de `p` al SEGMENTO `a→b` (no a la recta).
fn point_segment_distance(p: Point2<f64>, a: Point2<f64>, b: Point2<f64>) -> f64 {
    let ab = b - a;
    let len2 = ab.norm_squared();
    if len2 <= 0.0 {
        return (p - a).norm();
    }
    let t = ((p - a).dot(&ab) / len2).clamp(0.0, 1.0);
    (p - (a + ab * t)).norm()
}

/// Punto de corte de `a→b` con `c→d` cuando se cruzan PROPIAMENTE: en el
/// interior de ambos y con giro estricto. Los toques por un extremo no cuentan
/// —los cubre [`point_segment_distance`] en el paso anterior— y los segmentos
/// paralelos tampoco.
fn proper_intersection(
    a: Point2<f64>,
    b: Point2<f64>,
    c: Point2<f64>,
    d: Point2<f64>,
    tol: f64,
) -> Option<Point2<f64>> {
    let r = b - a;
    let s = d - c;
    let denom = r.x * s.y - r.y * s.x;
    let (rn, sn) = (r.norm(), s.norm());
    if rn <= 0.0 || sn <= 0.0 {
        return None;
    }
    // El determinante normalizado es |sin θ|: por debajo de este umbral las dos
    // aristas son paralelas y afirmar dónde se cortan no significaría nada.
    if (denom / (rn * sn)).abs() <= PARALLEL_SIN_EPS {
        return None;
    }
    let ac = c - a;
    let t = (ac.x * s.y - ac.y * s.x) / denom;
    let u = (ac.x * r.y - ac.y * r.x) / denom;
    // Márgenes en el PARÁMETRO, traducidos desde la tolerancia de longitud para
    // que un roce por el extremo no cuente como cruce.
    let (mt, mu) = (tol / rn, tol / sn);
    if t > mt && t < 1.0 - mt && u > mu && u < 1.0 - mu {
        Some(a + r * t)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pts(raw: &[(f64, f64)]) -> Vec<Point2<f64>> {
        raw.iter().map(|&(x, y)| Point2::new(x, y)).collect()
    }

    /// Devuelve las caras como conjuntos de vértices, para comparar sin
    /// depender de por dónde empiece cada ciclo.
    fn as_sets(faces: &[Vec<usize>]) -> Vec<Vec<usize>> {
        let mut out: Vec<Vec<usize>> = faces
            .iter()
            .map(|f| {
                let mut v = f.clone();
                v.sort_unstable();
                v
            })
            .collect();
        out.sort();
        out
    }

    /// GARANTIZA el caso mínimo: un triángulo tiene UNA cara, y sale en CCW aunque
    /// se dé en horario. La orientación no es un detalle: `universal_molecule`
    /// rechaza de plano un polígono horario.
    #[test]
    fn a_triangle_has_one_face_and_it_comes_out_counter_clockwise() {
        // Dados en HORARIO a propósito.
        let v = pts(&[(0.0, 0.0), (0.0, 1.0), (1.0, 0.0)]);
        let faces = planar_faces(&v, &[(0, 1), (1, 2), (2, 0)], 1e-9).unwrap();
        assert_eq!(faces.len(), 1, "un triángulo es UNA cara acotada");
        assert_eq!(faces[0].len(), 3);
        assert!(
            signed_area2(&faces[0], &v) > 0.0,
            "la cara debe salir CCW sea cual sea el orden de entrada"
        );
    }

    /// GARANTIZA que una arista interior SEPARA: el cuadrado con su diagonal son
    /// dos triángulos, no un cuadrado con una raya dentro.
    #[test]
    fn a_diagonal_splits_the_square_into_two_triangles() {
        let v = pts(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
        let edges = [(0, 1), (1, 2), (2, 3), (3, 0), (0, 2)];
        let faces = planar_faces(&v, &edges, 1e-9).unwrap();
        assert_eq!(as_sets(&faces), vec![vec![0, 1, 2], vec![0, 2, 3]]);
        for f in &faces {
            assert!(signed_area2(f, &v) > 0.0, "toda cara acotada sale CCW");
        }
    }

    /// GARANTIZA **el caso que motivó este módulo**: un vértice extra en mitad de
    /// un lado —un STUB de borde— es un vértice más de la cara, con su esquina de
    /// 180°, y aquí NO es un error.
    ///
    /// Es la frontera de responsabilidad, y conviene tenerla escrita: quien
    /// decide si esa esquina vale es `molecule::active_polygon_check`, que la
    /// rechaza por convexidad no estricta (medido). Este módulo describe la
    /// partición del papel; no juzga si se puede rellenar.
    #[test]
    fn a_stub_in_the_middle_of_a_side_is_just_another_corner() {
        let v = pts(&[(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)]);
        let edges = [(0, 1), (1, 2), (2, 3), (3, 4), (4, 0)];
        let faces = planar_faces(&v, &edges, 1e-9).unwrap();
        assert_eq!(faces.len(), 1);
        assert_eq!(faces[0].len(), 5, "el stub es esquina de pleno derecho");
        assert!(signed_area2(&faces[0], &v) > 0.0);
    }

    /// GARANTIZA el caso REAL medido: la estrella de 5 puntas, con las cuatro
    /// esquinas del papel, el centro y los cuatro stubs en los puntos medios de
    /// los lados. Ocho triángulos, y ni uno con esquina de 180°, porque cada stub
    /// tiene un camino activo hacia el centro que parte su lado en dos caras.
    ///
    /// Estas posiciones no son inventadas: salen de `packing_search` para
    /// `star(5)` en papel 2.0 (escala 1.414214). Ese es el sentido de este test —
    /// que el módulo se enfrente a la geometría que de verdad le va a llegar.
    #[test]
    fn the_five_pointed_star_packing_splits_into_eight_triangles() {
        let v = pts(&[
            (1.0, 1.0), // 0: el centro
            (0.0, 0.0), // 1..4: las esquinas del papel
            (2.0, 0.0),
            (2.0, 2.0),
            (0.0, 2.0),
            (1.0, 0.0), // 5..8: los stubs, en los puntos medios
            (2.0, 1.0),
            (1.0, 2.0),
            (0.0, 1.0),
        ]);
        let edges = [
            // Radios del centro a todo lo demás.
            (0, 1),
            (0, 2),
            (0, 3),
            (0, 4),
            (0, 5),
            (0, 6),
            (0, 7),
            (0, 8),
            // El borde, partido por los stubs.
            (1, 5),
            (5, 2),
            (2, 6),
            (6, 3),
            (3, 7),
            (7, 4),
            (4, 8),
            (8, 1),
        ];
        let faces = planar_faces(&v, &edges, 1e-9).unwrap();
        assert_eq!(faces.len(), 8, "ocho triángulos: {faces:?}");
        for f in &faces {
            assert_eq!(f.len(), 3, "cada cara es un triángulo");
            assert!(signed_area2(f, &v) > 0.0);
            assert!(f.contains(&0), "todos comparten el centro");
        }
        // Y cubren el papel entero: 8 · (área 0.5) = 4 = 2².
        let area: f64 = faces.iter().map(|f| signed_area2(f, &v) * 0.5).sum();
        assert!((area - 4.0).abs() < 1e-12, "las caras cubren el papel: {area}");
    }

    /// GARANTIZA que las aristas repetidas no rompen nada. No es una comodidad:
    /// en el grafo de Lang, dos hojas consecutivas sobre un lado del papel a
    /// distancia exacta generan LA MISMA arista dos veces —una como camino
    /// activo y otra como arista de borde—, y es exactamente lo que pasa en la
    /// estrella de 4.
    #[test]
    fn a_duplicated_edge_is_the_same_edge_not_an_error() {
        let v = pts(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]);
        let plain = planar_faces(&v, &[(0, 1), (1, 2), (2, 3), (3, 0)], 1e-9).unwrap();
        let dupes =
            planar_faces(&v, &[(0, 1), (1, 0), (1, 2), (2, 3), (3, 2), (3, 0)], 1e-9).unwrap();
        assert_eq!(plain, dupes);
    }

    /// GARANTIZA el determinismo que promete el doc: permutar las aristas de
    /// entrada no cambia ni las caras ni su orden. Sin esto no hay patrón
    /// reproducible aguas abajo.
    #[test]
    fn permuting_the_input_edges_does_not_change_the_output() {
        let v = pts(&[(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0), (1.0, 1.0)]);
        let edges = vec![(0, 1), (1, 2), (2, 3), (3, 0), (0, 4), (1, 4), (2, 4), (3, 4)];
        let base = planar_faces(&v, &edges, 1e-9).unwrap();
        let mut shuffled = edges.clone();
        shuffled.reverse();
        assert_eq!(base, planar_faces(&v, &shuffled, 1e-9).unwrap());
        // Y con los extremos de cada arista al revés.
        let flipped: Vec<(usize, usize)> = edges.iter().map(|&(a, b)| (b, a)).collect();
        assert_eq!(base, planar_faces(&v, &flipped, 1e-9).unwrap());
        assert_eq!(base.len(), 4, "el cuadrado con centro son cuatro triángulos");
    }

    /// GARANTIZA que un CRUCE se denuncia en vez de partirse. Es la diferencia de
    /// contrato con `planar::planarize`, y tiene un motivo teórico: Lang demuestra
    /// que los caminos activos solo se tocan en nodos terminales, así que un cruce
    /// no es un vértice nuevo — es la prueba de que el empaquetado no vale.
    #[test]
    fn crossing_edges_are_reported_never_split() {
        let v = pts(&[(0.0, 0.0), (2.0, 2.0), (0.0, 2.0), (2.0, 0.0), (1.0, 3.0)]);
        // Las diagonales 0-1 y 2-3 se cruzan en (1,1).
        let edges = [(0, 1), (2, 3), (0, 2), (1, 3), (2, 4), (4, 1)];
        match planar_faces(&v, &edges, 1e-9) {
            Err(FaceError::EdgesCross { x, y, .. }) => {
                assert!((x - 1.0).abs() < 1e-9 && (y - 1.0).abs() < 1e-9, "cruce en ({x}, {y})");
            }
            other => panic!("esperaba EdgesCross, fue {other:?}"),
        }
    }

    /// GARANTIZA que un vértice metido DENTRO de una arista se denuncia. Sin esto
    /// el recorrido angular pasaría de largo por él y devolvería una cara que no
    /// existe — el peor fallo posible: silencioso y creíble.
    #[test]
    fn a_vertex_inside_an_edge_is_reported() {
        let v = pts(&[(0.0, 0.0), (2.0, 0.0), (1.0, 1.0), (1.0, 0.0)]);
        // El vértice 3 cae dentro de la arista 0-1, que sigue estando.
        let edges = [(0, 1), (1, 2), (2, 0), (2, 3)];
        match planar_faces(&v, &edges, 1e-9) {
            Err(FaceError::VertexOnEdge { vertex, .. }) => assert_eq!(vertex, 3),
            other => panic!("esperaba VertexOnEdge, fue {other:?}"),
        }
    }

    /// GARANTIZA que una hoja que cuelga se denuncia. En el grafo de Lang esa
    /// hoja no es esquina de ningún polígono activo: su punta no saldría de
    /// ninguna parte, y devolver caras «correctas» ocultaría un modelo mutilado.
    #[test]
    fn a_dangling_vertex_is_reported() {
        let v = pts(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (2.0, 2.0)]);
        let edges = [(0, 1), (1, 2), (2, 0), (2, 3)];
        assert_eq!(planar_faces(&v, &edges, 1e-9), Err(FaceError::DanglingVertex(3)));
    }

    /// GARANTIZA que un vértice suelto se denuncia, y con su nombre propio: no es
    /// lo mismo «cuelga de una arista» que «no tiene ninguna».
    #[test]
    fn an_isolated_vertex_is_reported() {
        let v = pts(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (5.0, 5.0)]);
        assert_eq!(
            planar_faces(&v, &[(0, 1), (1, 2), (2, 0)], 1e-9),
            Err(FaceError::IsolatedVertex(3))
        );
    }

    /// GARANTIZA que dos componentes sueltas se denuncian en vez de adivinar si
    /// una está dentro de la otra.
    #[test]
    fn a_disconnected_graph_is_reported() {
        let v =
            pts(&[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (10.0, 10.0), (11.0, 10.0), (10.0, 11.0)]);
        let edges = [(0, 1), (1, 2), (2, 0), (3, 4), (4, 5), (5, 3)];
        assert_eq!(planar_faces(&v, &edges, 1e-9), Err(FaceError::Disconnected));
    }

    /// GARANTIZA que dos vértices en el mismo sitio se denuncian: el orden
    /// angular alrededor de ellos no está definido y el recorrido no significaría
    /// nada.
    #[test]
    fn two_vertices_at_the_same_place_are_reported() {
        let v = pts(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (1.0, 1.0)]);
        assert_eq!(
            planar_faces(&v, &[(0, 1), (1, 2), (2, 0), (0, 3)], 1e-9),
            Err(FaceError::DuplicateVertex { a: 2, b: 3 })
        );
    }

    /// GARANTIZA que ninguna entrada hace panic, que es el contrato del resto del
    /// motor. Coordenadas no finitas, aristas a vértices que no existen, lazos y
    /// grafos vacíos salen todos como error con nombre.
    #[test]
    fn no_input_panics() {
        let ok = pts(&[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]);
        assert_eq!(planar_faces(&[], &[], 1e-9), Err(FaceError::TooFewVertices(0)));
        // Vértices de sobra pero aristas insuficientes: el error debe nombrar lo
        // que de verdad falta. Decir «faltan vértices» habiendo tres sería
        // mandar a quien depura en la dirección contraria.
        assert_eq!(planar_faces(&ok, &[(0, 1), (1, 2)], 1e-9), Err(FaceError::TooFewEdges(2)));
        assert_eq!(planar_faces(&ok, &[(0, 9)], 1e-9), Err(FaceError::UnknownVertex(9)));
        assert_eq!(planar_faces(&ok, &[(1, 1)], 1e-9), Err(FaceError::SelfLoop(1)));
        let nan = pts(&[(0.0, 0.0), (f64::NAN, 0.0), (0.0, 1.0)]);
        assert_eq!(planar_faces(&nan, &[(0, 1)], 1e-9), Err(FaceError::NonFiniteVertex(1)));
        let inf = pts(&[(0.0, 0.0), (1.0, 0.0), (0.0, f64::INFINITY)]);
        assert_eq!(planar_faces(&inf, &[(0, 1)], 1e-9), Err(FaceError::NonFiniteVertex(2)));
        // Tolerancias absurdas no deben romper nada.
        assert!(planar_faces(&ok, &[(0, 1), (1, 2), (2, 0)], f64::NAN).is_ok());
        assert!(planar_faces(&ok, &[(0, 1), (1, 2), (2, 0)], -1.0).is_ok());
    }
}
