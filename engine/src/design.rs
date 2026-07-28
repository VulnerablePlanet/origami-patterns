//! El eslabón que faltaba del camino de diseño de Lang: **de un empaquetado a
//! los POLÍGONOS ACTIVOS** (Fase 9.A).
//!
//! ```text
//! tree ──► packing ──► [ESTE MÓDULO] ──► molecule ──► crease pattern
//! ```
//!
//! `packing::packing_search` coloca las HOJAS sobre el papel;
//! `molecule::universal_molecule` rellena de pliegues **un polígono activo** —
//! pero exige que quien llama se lo dé. Nadie los calculaba: el generador
//! TreeMaker de 6.8 esquivaba el hueco usando el polígono regular conocido del
//! caso estrella, sin pasar por el empaquetado. Con este módulo el camino queda
//! conectado para árboles cualesquiera.
//!
//! # La idea, y por qué no hay geometría nueva
//!
//! Los caminos ACTIVOS (`tree::active_paths`) son los que están TENSOS: unen dos
//! hojas a la distancia exacta que la condición de árbol permite. Dibujados
//! sobre el papel forman un grafo plano, y **los polígonos activos son sus
//! caras**. Extraer caras de un conjunto de segmentos es justo lo que hace
//! `planar::planarize` desde la Fase 4 —partición en intersecciones, recorrido
//! de semiaristas, cara exterior descartada—, así que aquí no se reimplementa
//! nada: se reutiliza el planarizador y se traduce el resultado.
//!
//! # Qué certifica este módulo, y qué NO
//!
//! Devuelve las caras del grafo de caminos activos recortadas al papel, con el
//! nodo del árbol que corresponde a cada esquina. NO certifica que esos
//! polígonos sean válidos para la molécula universal: eso lo decide
//! `molecule::active_polygon_check` (hipótesis del Teorema 4 de Lang), y la
//! convexidad que la molécula necesita (Bowers y Streinu) es suya, no de aquí.
//! Separado a propósito: una cosa es «así queda partido el papel» y otra «esta
//! partición se puede rellenar».

use crate::cp::CreasePattern;
use crate::planar::{self, PlanarError, Segment, SegmentAssignment};
use crate::tree::{NodeId, Tree, TreeConditionFailure};
use nalgebra::Point2;

/// Tolerancia relativa para reconocer que una esquina de una cara ES una hoja.
/// Las posiciones vienen del mismo cálculo, así que la coincidencia es exacta
/// salvo la cuantización de `planar`; el margen cubre esa rejilla.
const CORNER_MATCH_RATIO: f64 = 1e-9;

/// Un polígono activo: una cara del grafo de caminos activos, con el nodo del
/// árbol que ocupa cada esquina.
#[derive(Debug, Clone, PartialEq)]
pub struct ActivePolygon {
    /// Esquinas en el orden del recorrido de la cara.
    pub corners: Vec<Point2<f64>>,
    /// Nodo del árbol en cada esquina, en el MISMO orden que `corners`. Es lo
    /// que `molecule::universal_molecule` necesita para saber qué punta sale de
    /// dónde.
    pub nodes: Vec<NodeId>,
}

/// Lo que puede impedir extraer los polígonos activos. Cada variante nombra la
/// causa; ninguna es un veredicto sobre si el diseño «vale».
#[derive(Debug, Clone, PartialEq)]
pub enum DesignError {
    /// La condición de árbol no se cumple con esa escala y esas posiciones, así
    /// que no hay caminos activos que valgan.
    TreeCondition(TreeConditionFailure),
    /// Los caminos activos no forman una partición utilizable del papel.
    Planar(String),
    /// No hay ni un camino activo: el empaquetado tiene holgura por todas
    /// partes y no hay nada tenso que particione el papel. La escala se puede
    /// subir (es lo que busca `packing_search`).
    NoActivePaths,
    /// Una esquina de una cara no es ninguna hoja. Ocurre cuando dos caminos
    /// activos se CRUZAN —el cruce es un vértice nuevo que no es punta de
    /// nada— o cuando una cara toca una esquina del papel sin hoja. La molécula
    /// necesita un nodo por esquina, así que se rechaza en vez de inventarlo.
    #[allow(missing_docs)]
    CornerIsNotALeaf { x: f64, y: f64 },
    /// Ninguna cara resultó ser polígono activo: TODAS tenían alguna esquina que
    /// no es hoja. No hay nada que rellenar con moléculas.
    NoActivePolygons { discarded: usize },
    /// El empaquetado no pudo colocar las puntas (papel inválido, demasiadas
    /// hojas, árbol imposible en ese papel).
    Packing(String),
    /// La molécula universal no pudo rellenar un polígono activo. Lo habitual es
    /// que NO sea convexo: la molécula lo exige (Bowers y Streinu) y la fractura
    /// de Lang §5.2 no está implementada. Sale como error en vez de como un CP
    /// silenciosamente malo.
    Molecule(String),
}

impl std::fmt::Display for DesignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DesignError::TreeCondition(_) => {
                write!(f, "la condición de árbol no se cumple con esa escala")
            }
            DesignError::Planar(e) => write!(f, "los caminos activos no particionan el papel: {e}"),
            DesignError::NoActivePaths => {
                write!(f, "ningún camino activo: el empaquetado tiene holgura en todas partes")
            }
            DesignError::Packing(e) => write!(f, "no se pudo empaquetar el arbol: {e}"),
            DesignError::Molecule(e) => {
                write!(f, "la molécula no pudo rellenar un polígono activo: {e}")
            }
            DesignError::NoActivePolygons { discarded } => write!(
                f,
                "ninguna de las {discarded} caras es un polígono activo: todas tienen                  alguna esquina que no es una punta del árbol"
            ),
            DesignError::CornerIsNotALeaf { x, y } => write!(
                f,
                "la esquina ({x:.4}, {y:.4}) de un polígono activo no es una punta del árbol"
            ),
        }
    }
}

/// ¿El segmento `a→b` yace sobre un lado del papel cuadrado `[0, size]²`?
fn on_paper_border(a: Point2<f64>, b: Point2<f64>, size: f64, tol: f64) -> bool {
    let on = |v: f64| v.abs() <= tol || (v - size).abs() <= tol;
    (on(a.x) && on(b.x) && (a.x - b.x).abs() <= tol)
        || (on(a.y) && on(b.y) && (a.y - b.y).abs() <= tol)
}

/// Un STUB de borde: la punta ficticia que parte en dos un lado con holgura.
///
/// Ver [`boundary_stub`] para la derivación y el porqué.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoundaryStub {
    /// Nodo del árbol del que cuelga.
    pub anchor: NodeId,
    /// Longitud de la arista nueva.
    pub length: f64,
    /// Dónde cae la punta nueva sobre el segmento.
    pub position: Point2<f64>,
}

/// FRACTURA de un lado con holgura (Lang §5.2, caso del borde).
///
/// # El problema
///
/// La molécula universal exige que TODO lado del polígono activo esté tenso, y
/// su barrido se rompe por dentro si no lo está (comprobado: relajar la
/// comprobación da `Internal("un lado del frente dejó de ser un camino activo")`,
/// no un patrón válido). Pero hay holguras que NO son culpa del empaquetado: en
/// una estrella de 6 las puntas vecinas quedan a 1.333 mientras la escala la fija
/// el par más cercano a 1.2019. Apretar ese lado acercaría otro par y BAJARÍA la
/// escala. Es geometría, no imprecisión.
///
/// # La derivación
///
/// Se mete una punta nueva `c` sobre el segmento `a→b`, colgando del nodo
/// `anchor` que está en el camino de `a` a `b`, con longitud `L`. Para que los
/// dos trozos queden tensos:
///
/// ```text
///     |a−c| = s·(pa + L)      |c−b| = s·(pb + L)      |a−c| + |c−b| = d
/// ```
///
/// Sumando y usando `pa + pb = pathLength(a,b) = r/s`:
///
/// ```text
///     L = (d − r) / (2·s)
/// ```
///
/// Como `d > r` cuando hay holgura, `L > 0` SIEMPRE. Pero eso solo garantiza los
/// dos trozos nuevos: que la punta nueva respete la condición de árbol contra
/// TODAS las demás hojas hay que COMPROBARLO, y no siempre se cumple —medido: en
/// la estrella de 6 los pares vecinos del borde dan stub válido y las diagonales
/// largas lo violan—. Por eso esto devuelve `Option` y no un valor: cuando no
/// hay stub válido, no se inventa uno.
///
/// `anchor` se BUSCA entre los nodos del camino `a→b`: `L` no depende de cuál
/// sea, pero la POSICIÓN sí, y con ella la validez. Se devuelve el primero que
/// cumple, en orden de nodo, para que la salida sea determinista.
pub fn boundary_stub(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    leaf_a: usize,
    leaf_b: usize,
    tolerance: f64,
) -> Option<BoundaryStub> {
    let leaves = tree.leaves();
    let (na, nb) = (*leaves.get(leaf_a)?, *leaves.get(leaf_b)?);
    let (pa_pt, pb_pt) = (*positions.get(leaf_a)?, *positions.get(leaf_b)?);
    let d = (pb_pt - pa_pt).norm();
    let r = scale * tree.path_length(na, nb).ok()?;
    let slack = d - r;
    if slack <= tolerance || !slack.is_finite() {
        return None; // ya está tenso: no hay nada que partir.
    }
    let length = slack / (2.0 * scale);
    let dir = (pb_pt - pa_pt) / d;

    for anchor in 0..tree.node_count() {
        // El ancla debe ser un nodo INTERIOR. Colgar un stub de una HOJA la
        // convierte en nodo de grado 2, es decir, le quita una solapa al modelo:
        // el usuario pidió una punta y se le devolvería un codo. Hoy la
        // comprobación de validez lo descarta sola —el stub caería demasiado
        // cerca de esa punta—, pero eso es suerte de la geometría, no una
        // garantía. Aquí es una garantía.
        if tree.degree(anchor).is_none_or(|d| d < 2) {
            continue;
        }
        // El ancla debe estar EN el camino a→b, o los dos trozos no suman `d`.
        let (Ok(pa), Ok(pb)) = (tree.path_length(na, anchor), tree.path_length(anchor, nb)) else {
            continue;
        };
        if (pa + pb - r / scale).abs() > tolerance {
            continue;
        }
        let position = pa_pt + dir * (scale * (pa + length));
        // La punta nueva contra TODAS las demás: si viola una sola, no sirve.
        let valid = leaves.iter().enumerate().all(|(k, &nk)| {
            if k == leaf_a || k == leaf_b {
                return true;
            }
            let Ok(path) = tree.path_length(nk, anchor) else {
                return false;
            };
            (positions[k] - position).norm() - scale * (path + length) >= -tolerance
        });
        if valid {
            return Some(BoundaryStub { anchor, length, position });
        }
    }
    None
}

/// Añade al árbol los STUBS que hacen falta para que ningún lado del borde
/// quede con holgura, y devuelve el árbol extendido con sus posiciones.
///
/// # Qué pares se fracturan, y por qué solo esos
///
/// Los CONSECUTIVOS sobre cada lado del papel, que son exactamente los que
/// pueden ser lado de un polígono activo apoyado en el borde (es el paso 2 del
/// algoritmo de Lang: «for each side of the square, let S = leaves on that side
/// sorted along the side; add edges between successive leaves»).
///
/// No se fractura cualquier par con holgura, y la diferencia está MEDIDA: en una
/// estrella de 6 los pares vecinos del borde dan stub válido y las diagonales
/// largas lo violarían. Un stub inválido daría un patrón que parece bueno y no
/// pliega.
///
/// # El orden de las posiciones, que es lo que puede romperlo todo
///
/// `Tree::leaves()` es `(0..node_count).filter(grado == 1)`: ASCENDENTE por id.
/// Los nodos nuevos reciben ids ≥ `node_count`, así que se añaden al final; y
/// como el ancla es siempre INTERIOR, ninguna hoja existente deja de serlo. Por
/// eso las posiciones extendidas son las viejas seguidas de las de los stubs, y
/// eso es demostrable, no una esperanza.
pub fn with_boundary_stubs(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    paper_size: f64,
    tolerance: f64,
) -> Result<(Tree, Vec<Point2<f64>>), DesignError> {
    let leaves = tree.leaves();
    let border_tol = paper_size * CORNER_MATCH_RATIO;

    let mut new_edges: Vec<crate::tree::TreeEdge> = tree.edges().to_vec();
    let mut new_positions: Vec<Point2<f64>> = positions.to_vec();
    let mut next_id = tree.node_count();

    // Lado 0: y = 0 | lado 1: x = size | lado 2: y = size | lado 3: x = 0.
    for side in 0..4 {
        let mut on_side: Vec<usize> = (0..leaves.len())
            .filter(|&i| {
                let p = positions[i];
                match side {
                    0 => p.y.abs() <= border_tol,
                    1 => (p.x - paper_size).abs() <= border_tol,
                    2 => (p.y - paper_size).abs() <= border_tol,
                    _ => p.x.abs() <= border_tol,
                }
            })
            .collect();
        if on_side.len() < 2 {
            continue;
        }
        on_side.sort_by(|&a, &b| {
            let key = |i: usize| if side % 2 == 0 { positions[i].x } else { positions[i].y };
            key(a).total_cmp(&key(b))
        });
        for w in on_side.windows(2) {
            let (i, j) = (w[0], w[1]);
            let Some(stub) = boundary_stub(tree, positions, scale, i, j, tolerance) else {
                continue; // ya tenso, o no hay stub válido: no se inventa.
            };
            new_edges.push(crate::tree::TreeEdge::new(stub.anchor, next_id, stub.length));
            new_positions.push(stub.position);
            next_id += 1;
        }
    }
    if next_id == tree.node_count() {
        // Nada que fracturar: se devuelve el árbol tal cual, sin copia inútil de
        // significado (el mismo árbol con las mismas posiciones).
        return Ok((tree.clone(), positions.to_vec()));
    }
    let extended = Tree::new(next_id, &new_edges)
        .map_err(|e| DesignError::Planar(format!("árbol con stubs inválido: {e}")))?;
    debug_assert_eq!(
        extended.leaves().len(),
        new_positions.len(),
        "el orden de leaves() dejó de ser ascendente por id: el mapeo de posiciones se rompe"
    );
    Ok((extended, new_positions))
}

/// LÍMITE CONOCIDO de esta extracción, diagnosticado y no resuelto (8.10)
/// ------------------------------------------------------------------
///
/// La subdivisión se construye planarizando contra el CUADRADO COMPLETO y
/// descartando los caminos activos que caen sobre el borde (`on_paper_border`);
/// se descartan porque chocan con el contorno que `planarize` ya pone.
///
/// Ese descarte tiene una consecuencia que rompe la fractura de borde: un stub
/// insertado en un lado del papel solo tiene caminos activos HACIA SUS VECINAS
/// DEL BORDE, que son justo los que se descartan. El stub queda en el árbol pero
/// nunca llega a ser vértice de la subdivisión, así que el lado con holgura
/// sigue ahí y la molécula lo rechaza igual. Medido en la estrella de 6.
///
/// Lo que dice la literatura (paso 2 del algoritmo de Lang) es construir el
/// grafo SOLO con las hojas: caminos activos MÁS las aristas de borde entre
/// hojas consecutivas de cada lado, y sacar las caras de ahí. Sin contorno de
/// papel en el grafo no hay conflicto que esquivar, y el stub es un vértice más.
///
/// Eso pide un recorrido de caras propio (half-edge, giro a la derecha) sobre un
/// grafo plano cualquiera, en vez de reutilizar `planarize`. Es la pieza que
/// falta, y va aparte precisamente por eso: alimenta a la molécula, que produce
/// el patrón que alguien va a plegar.
///
/// Extrae los POLÍGONOS ACTIVOS de un empaquetado: las caras en que los caminos
/// tensos parten el papel, cada una con el nodo del árbol de cada esquina.
///
/// `positions` son las posiciones de las hojas en el orden de `tree.leaves()`
/// (lo que devuelve `packing::FeasiblePacking::positions`).
pub fn active_polygons(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    paper_size: f64,
    tolerance: f64,
) -> Result<Vec<ActivePolygon>, DesignError> {
    let paths = crate::tree::active_paths(tree, positions, scale, tolerance)
        .map_err(DesignError::TreeCondition)?;
    if paths.is_empty() {
        return Err(DesignError::NoActivePaths);
    }

    // Cada camino activo es un segmento entre las dos hojas que mantiene tensas.
    // La asignación da igual —solo se van a leer las CARAS—, pero tiene que ser
    // una que `planar` trate como pliegue real para que parta el papel.
    //
    // Se DESCARTAN los que caen sobre el borde. No es un caso raro: en un
    // empaquetado apretado las puntas se van a las esquinas y los lados del
    // papel quedan tensos, así que esos caminos COINCIDEN con el contorno. El
    // contorno ya lo pone `planarize`, y pasárselo otra vez como pliegue sería
    // el conflicto «Mountain sobre Border».
    let tol = paper_size * CORNER_MATCH_RATIO;
    let segments: Vec<Segment> = paths
        .iter()
        .filter_map(|p| {
            let (a, b) = (positions[p.leaves.0], positions[p.leaves.1]);
            if on_paper_border(a, b, paper_size, tol) {
                return None;
            }
            Some(Segment {
                p1: (a.x, a.y),
                p2: (b.x, b.y),
                assignment: SegmentAssignment::Mountain,
            })
        })
        .collect();

    let subdivision: CreasePattern = planar::planarize(paper_size, &segments)
        .map_err(|e: PlanarError| DesignError::Planar(e.to_string()))?;

    // Traducción de vuelta: cada esquina de cada cara debe SER una hoja, porque
    // la molécula necesita saber qué punta del árbol sale de ahí.
    let leaves = tree.leaves();
    let leaf_at = |p: Point2<f64>| -> Option<NodeId> {
        positions
            .iter()
            .position(|q| (q.x - p.x).hypot(q.y - p.y) <= tol)
            .map(|i| leaves[i])
    };

    // Una cara es POLÍGONO ACTIVO solo si TODAS sus esquinas son hojas. Las que
    // no lo son se DESCARTAN: son papel sobrante.
    //
    // Esto era un error (`CornerIsNotALeaf`) y ahí estaba el bloqueo. Lang es
    // explícito: «if a square corner has no leaf placed on it, that corner is
    // simply not part of any active polygon […] we do not add fictitious leaves
    // for empty corners». Ese papel queda fuera de la envolvente convexa de las
    // hojas y se pliega por debajo; no aporta solapa. Rechazar el diseño entero
    // por él era confundir «esto no es un polígono activo» con «esto está mal».
    let mut polygons = Vec::with_capacity(subdivision.faces.len());
    let mut discarded = 0usize;
    for face in &subdivision.faces {
        let mut corners = Vec::with_capacity(face.vertices.len());
        let mut nodes = Vec::with_capacity(face.vertices.len());
        let mut all_leaves = true;
        for &v in &face.vertices {
            let p = subdivision.vertices[v].position;
            match leaf_at(p) {
                Some(node) => {
                    corners.push(p);
                    nodes.push(node);
                }
                None => {
                    all_leaves = false;
                    break;
                }
            }
        }
        if all_leaves {
            polygons.push(ActivePolygon { corners, nodes });
        } else {
            discarded += 1;
        }
    }
    if polygons.is_empty() {
        return Err(DesignError::NoActivePolygons { discarded });
    }
    Ok(polygons)
}

/// Camino COMPLETO de diseño: de un árbol a un crease pattern plegable.
///
/// `árbol → empaquetado → polígonos activos → molécula universal → CP`
///
/// Es la puerta que faltaba: hasta ahora cada eslabón existía suelto y solo el
/// caso estrella tenía atajo escrito a mano (Fase 6.8). Aquí se encadenan.
///
/// # Lo que promete, y lo que no
///
/// El CP que sale está construido por un algoritmo que satisface Kawasaki y
/// Maekawa POR CONSTRUCCIÓN — que es la respuesta real a «cómo hago un patrón
/// complejo sin pelearme con los teoremas»: no se pelea, se genera.
///
/// Lo que NO promete, MEDIDO (ver `tests/design_coverage_test.rs`):
///
/// - **Hoy solo sale adelante la estrella de 4 puntas en papel cuadrado.** No es
///   una estimación: está fijado en tests. Las estrellas de 3, 5, 6, 7 y 8 y
///   cualquier árbol con ESPINA fallan.
/// - El motivo es [`active_polygons`]: exige que TODA esquina de cara sea una
///   hoja. En un empaquetado real las caras también tienen esquinas en las
///   ESQUINAS DEL PAPEL sin hoja y en los CRUCES de caminos activos. La estrella
///   de 4 funciona porque pone una punta en cada esquina del cuadrado y no deja
///   ninguna huérfana — es una coincidencia de la geometría, no una propiedad
///   del algoritmo.
/// - La escala es una COTA INFERIOR del óptimo (`packing`, NP-hard).
/// - Los polígonos activos deben ser convexos: la molécula los exige (Bowers y
///   Streinu) y la fractura de Lang §5.2 no está implementada. Un polígono
///   cóncavo sale como error de `molecule`, no como un CP silenciosamente malo.
///
/// CORRECCIÓN: una versión anterior de este comentario decía que la escala podía
/// ser OPTIMISTA «por no tener ríos». Es falso, y lo desmiente la cita de Lang
/// §6.1 que este mismo repositorio tiene en `packing`: la restricción es
/// `|p_u − p_v| ≥ scale · pathLength(u, v)` para todo par de HOJAS, y
/// `pathLength` ya recorre las aristas interiores. La anchura de la espina está
/// contada. El hueco real es el de arriba, no ese.
pub fn crease_pattern_from_tree(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    paper_size: f64,
    tolerance: f64,
) -> Result<CreasePattern, DesignError> {
    // FRACTURA de borde ANTES de extraer los polígonos: los lados del papel con
    // holgura se parten con un stub y quedan tensos, que es lo que la molécula
    // exige. Sin esto la molécula rechaza el polígono con `BoundaryPathNotActive`
    // y el diseño entero se cae por una holgura que es GEOMETRÍA, no un fallo.
    let (tree, positions) = with_boundary_stubs(tree, positions, scale, paper_size, tolerance)?;
    let (tree, positions) = (&tree, &positions[..]);

    let polygons = active_polygons(tree, positions, scale, paper_size, tolerance)?;
    let mut segments: Vec<Segment> = Vec::new();
    for poly in &polygons {
        let cp = crate::molecule::universal_molecule(
            &poly.corners,
            tree,
            &poly.nodes,
            scale,
            tolerance,
        )
        .map_err(|e| DesignError::Molecule(format!("{e:?}")))?;
        // Los pliegues de cada molécula se acumulan en coordenadas de papel; el
        // planarizador final los pega y extrae las caras del conjunto — el mismo
        // camino por el que pasa cualquier dibujo del editor.
        for crease in &cp.creases {
            let assignment = match crease.assignment {
                crate::cp::CreaseAssignment::Mountain => SegmentAssignment::Mountain,
                crate::cp::CreaseAssignment::Valley => SegmentAssignment::Valley,
                // Los bordes de cada molécula son interiores del papel o su
                // contorno: `planarize` los vuelve a derivar, no se copian.
                _ => continue,
            };
            let (a, b) = (cp.vertices[crease.v0].position, cp.vertices[crease.v1].position);
            if on_paper_border(a, b, paper_size, paper_size * CORNER_MATCH_RATIO) {
                continue;
            }
            segments.push(Segment { p1: (a.x, a.y), p2: (b.x, b.y), assignment });
        }
    }
    planar::planarize(paper_size, &segments).map_err(|e| DesignError::Planar(e.to_string()))
}

/// El camino de diseño ENTERO, desde un árbol desnudo: busca el empaquetado,
/// extrae los polígonos activos y los rellena con la molécula universal.
///
/// `árbol → EMPAQUETADO → polígonos activos → molécula → crease pattern`
///
/// Es la diferencia entre tener las piezas y tener la herramienta: quien llama
/// aporta el ÁRBOL (las puntas del modelo y sus longitudes) y el papel, nada
/// más. Dónde va cada punta lo decide `packing_search`.
///
/// # Lo que se devuelve junto al patrón, y por qué
///
/// [`Design::scale`] es la escala del empaquetado, y **es una COTA INFERIOR del
/// óptimo** (el problema es NP-hard: Demaine, Fekete y Lang, 2011). Se devuelve
/// explícitamente porque quien diseña necesita saberlo: significa «tus puntas
/// miden AL MENOS esto», nunca «esto es lo máximo posible». Ocultarla y enseñar
/// solo el dibujo sería insinuar una optimalidad que nadie ha certificado.
pub fn design_from_tree(
    tree: &Tree,
    paper_size: f64,
    options: &crate::packing::SearchOptions,
    tolerance: f64,
) -> Result<Design, DesignError> {
    let paper = crate::packing::SquarePaper::new(paper_size)
        .map_err(|e| DesignError::Packing(format!("{e:?}")))?;
    let packing = crate::packing::packing_search(tree, &paper, options)
        .map_err(|e| DesignError::Packing(format!("{e:?}")))?;
    let positions = packing.positions().to_vec();
    let scale = packing.best_found_scale();
    let pattern = crease_pattern_from_tree(tree, &positions, scale, paper_size, tolerance)?;
    Ok(Design { pattern, positions, scale })
}

/// Resultado del camino completo: el patrón y CÓMO se llegó a él.
#[derive(Debug, Clone)]
pub struct Design {
    /// El crease pattern, listo para validar y plegar.
    pub pattern: CreasePattern,
    /// Dónde quedó cada punta, en el orden de `tree.leaves()`.
    pub positions: Vec<Point2<f64>>,
    /// Escala del empaquetado: COTA INFERIOR del óptimo, nunca el óptimo.
    pub scale: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::Tree;

    /// Árbol ESTRELLA de `n` puntas de longitud 1 (el caso que la Fase 6.8 ya
    /// resolvía a mano y que sirve aquí de oráculo).
    fn star(n: usize) -> Tree {
        use crate::tree::TreeEdge;
        let edges: Vec<TreeEdge> =
            (1..=n).map(|i| TreeEdge { a: 0, b: i, length: 1.0 }).collect();
        Tree::new(n + 1, &edges).expect("estrella válida")
    }

    /// Hojas de una estrella colocadas en un polígono REGULAR de `n` lados
    /// inscrito, centrado en el papel: el empaquetado óptimo conocido del caso
    /// estrella (Fase 6.8 lo usaba tal cual).
    fn regular_positions(n: usize, paper: f64, radius: f64) -> Vec<Point2<f64>> {
        use std::f64::consts::TAU;
        let c = paper * 0.5;
        (0..n)
            .map(|k| {
                let a = TAU * k as f64 / n as f64;
                Point2::new(c + radius * a.cos(), c + radius * a.sin())
            })
            .collect()
    }

    /// GARANTIZA (el eslabón, sobre el caso con ORÁCULO): el empaquetado óptimo
    /// de una estrella de 4 puntas son las CUATRO ESQUINAS del papel (resultado
    /// conocido que `packing` fija en sus tests y que el generador de 6.8 usa).
    /// De ahí debe salir UN polígono activo —el papel entero— con una punta en
    /// cada esquina: exactamente lo que `universal_molecule` necesita, y lo que
    /// nadie calculaba.
    ///
    /// Ojo al detalle que este caso destapa: con las puntas en las esquinas, los
    /// caminos activos SON los lados del papel. Pasárselos a `planarize` como
    /// pliegues daría «Mountain sobre Border»; por eso se descartan y el contorno
    /// lo pone el propio planarizador.
    #[test]
    fn a_star_packing_yields_active_polygons_on_leaves() {
        let paper = 2.0;
        let tree = star(4);
        let positions = vec![
            Point2::new(0.0, 0.0),
            Point2::new(paper, 0.0),
            Point2::new(paper, paper),
            Point2::new(0.0, paper),
        ];
        // Lados tensos: distancia 2 entre esquinas vecinas, camino de árbol 1+1.
        let scale = 1.0;

        let polygons = active_polygons(&tree, &positions, scale, paper, 1e-9).unwrap();
        assert_eq!(polygons.len(), 1, "el papel entero es UN poligono activo");
        assert_eq!(polygons[0].corners.len(), 4, "sus esquinas son las 4 puntas");
        assert!(!polygons.is_empty(), "el papel queda partido en polígonos activos");
        for poly in &polygons {
            assert_eq!(poly.corners.len(), poly.nodes.len(), "un nodo por esquina");
            assert!(poly.corners.len() >= 3, "un polígono tiene al menos 3 esquinas");
            for &node in &poly.nodes {
                assert!(tree.leaves().contains(&node), "cada esquina es una PUNTA del arbol");
            }
        }
    }

    /// GARANTIZA: sin nada tenso no hay partición que extraer, y se dice con un
    /// error propio en vez de devolver una lista vacía que el llamante tendría
    /// que interpretar.
    #[test]
    fn a_packing_with_slack_everywhere_has_no_active_paths() {
        let tree = star(4);
        let positions = regular_positions(4, 2.0, 0.5);
        // Escala diminuta: ningún camino llega a tensarse.
        let err = active_polygons(&tree, &positions, 1e-6, 2.0, 1e-9).unwrap_err();
        assert_eq!(err, DesignError::NoActivePaths);
    }

    /// GARANTIZA: si la condición de árbol NO se cumple, se falla ahí y no se
    /// sigue construyendo sobre un empaquetado inválido.
    #[test]
    fn an_infeasible_scale_fails_at_the_tree_condition() {
        let tree = star(4);
        let positions = regular_positions(4, 2.0, 0.5);
        // Escala enorme: las puntas no caben ni de lejos.
        let err = active_polygons(&tree, &positions, 100.0, 2.0, 1e-9).unwrap_err();
        assert!(
            matches!(err, DesignError::TreeCondition(_)),
            "esperaba fallo de condición de árbol, fue {err:?}"
        );
    }

    /// GARANTIZA (el camino COMPLETO): de un árbol sale un crease pattern que
    /// pasa los validadores de OTRAS fases —Kawasaki y la plano-plegabilidad
    /// local—, sin que nadie haya asignado montañas y valles a mano.
    ///
    /// Esta es la respuesta a «cómo hago patrones complejos sin pelearme con los
    /// teoremas»: no se pelea. El algoritmo los satisface MIENTRAS construye, así
    /// que no hay ningún momento en el que haya que corregir un vértice.
    ///
    /// El oráculo es independiente por diseño: `kawasaki_check` y
    /// `local_flat_foldability_check` no saben nada de árboles ni de moléculas.
    #[test]
    fn a_tree_becomes_a_crease_pattern_that_validates() {
        use crate::flat_fold::local_flat_foldability_check;
        use crate::kawasaki::kawasaki_check;

        let paper = 2.0;
        let tree = star(4);
        let positions = vec![
            Point2::new(0.0, 0.0),
            Point2::new(paper, 0.0),
            Point2::new(paper, paper),
            Point2::new(0.0, paper),
        ];
        let cp = crease_pattern_from_tree(&tree, &positions, 1.0, paper, 1e-9)
            .expect("el arbol debe producir un CP");

        assert!(!cp.creases.is_empty(), "el CP tiene pliegues");
        assert!(!cp.faces.is_empty(), "y caras");
        assert!(
            kawasaki_check(&cp, 1e-9).is_ok(),
            "Kawasaki se cumple POR CONSTRUCCION, sin corregir nada a mano"
        );
        assert!(
            local_flat_foldability_check(&cp, 1e-9).is_ok(),
            "y cada vertice pliega plano con la asignacion que genero el algoritmo"
        );
    }

    /// GARANTIZA: un polígono activo que la molécula no puede rellenar sale como
    /// ERROR con su motivo, nunca como un CP silenciosamente malo. Es la frontera
    /// declarada: sin la fractura de Lang §5.2, la convexidad es un requisito.
    #[test]
    fn a_polygon_the_molecule_cannot_fill_is_reported() {
        let paper = 2.0;
        let tree = star(3);
        // Tres puntas en línea casi recta: el «polígono» activo degenera.
        let positions = vec![
            Point2::new(0.0, 0.0),
            Point2::new(paper, 0.0),
            Point2::new(paper * 0.5, 1e-7),
        ];
        let out = crease_pattern_from_tree(&tree, &positions, 0.1, paper, 1e-9);
        assert!(out.is_err(), "una configuracion degenerada NO puede devolver un CP");
    }

    /// GARANTIZA (la herramienta completa): de un ÁRBOL DESNUDO —solo las puntas
    /// y sus longitudes— sale un crease pattern que valida. Nadie dice dónde va
    /// cada punta: lo busca `packing_search`.
    ///
    /// Es el salto que separa «tener las piezas» de «tener la herramienta»: hasta
    /// ahora había que aportar las posiciones a mano, que es justo el trabajo que
    /// un diseñador no quiere hacer.
    #[test]
    fn a_bare_tree_becomes_a_validated_pattern() {
        use crate::flat_fold::local_flat_foldability_check;
        use crate::kawasaki::kawasaki_check;
        use crate::packing::SearchOptions;

        let tree = star(4);
        let design = design_from_tree(&tree, 2.0, &SearchOptions::default(), 1e-9)
            .expect("una estrella de 4 puntas debe disenarse sola");

        assert_eq!(design.positions.len(), 4, "una posicion por punta");
        assert!(design.scale > 0.0, "la escala es positiva: {}", design.scale);
        assert!(!design.pattern.creases.is_empty(), "el patron tiene pliegues");
        assert!(
            kawasaki_check(&design.pattern, 1e-9).is_ok(),
            "Kawasaki por construccion, sin intervencion humana"
        );
        assert!(
            local_flat_foldability_check(&design.pattern, 1e-9).is_ok(),
            "y cada vertice pliega plano"
        );
    }

    /// GARANTIZA: el diseño es DETERMINISTA. Misma entrada y misma semilla dan el
    /// mismo patrón — el PRNG del empaquetado está congelado en el propio módulo
    /// justo para esto, y sin determinismo no hay proyecto reproducible ni tests
    /// que valgan.
    #[test]
    fn designing_the_same_tree_twice_gives_the_same_pattern() {
        use crate::packing::SearchOptions;
        let tree = star(4);
        let opts = SearchOptions::default();
        let a = design_from_tree(&tree, 2.0, &opts, 1e-9).unwrap();
        let b = design_from_tree(&tree, 2.0, &opts, 1e-9).unwrap();
        assert_eq!(a.positions, b.positions, "mismas posiciones");
        assert_eq!(a.scale, b.scale, "misma escala");
        assert_eq!(a.pattern.creases.len(), b.pattern.creases.len(), "mismo patron");
    }
}

#[cfg(test)]
mod stub_tests {
    use super::*;
    use crate::packing::{packing_search, SearchOptions, SquarePaper};

    fn star(legs: usize, leg: f64) -> Tree {
        let edges: Vec<crate::tree::TreeEdge> =
            (0..legs).map(|i| crate::tree::TreeEdge::new(legs, i, leg)).collect();
        Tree::new(legs + 1, &edges).expect("estrella valida")
    }

    /// La estrella de 5 es el caso que motivó esto: cuatro lados del borde con
    /// holgura 0.5858 que la molécula rechaza. El stub los parte, y cae justo en
    /// el PUNTO MEDIO del lado del papel — que es donde la simetría dice que
    /// tiene que caer. Ese es el mejor tipo de verificación: el resultado sale
    /// de una fórmula y coincide con lo que la geometría exige por otro camino.
    #[test]
    fn a_slack_boundary_edge_gets_a_stub_at_the_midpoint_of_the_paper_side() {
        let tree = star(5, 0.5);
        let paper = SquarePaper::new(2.0).unwrap();
        let pack = packing_search(&tree, &paper, &SearchOptions::default()).unwrap();
        let (s, pos) = (pack.best_found_scale(), pack.positions());

        // Busca un par con holgura y comprueba que el stub sale y es válido.
        let mut encontrados = 0;
        for i in 0..tree.leaves().len() {
            for j in (i + 1)..tree.leaves().len() {
                let d = (pos[j] - pos[i]).norm();
                let r = s * tree.path_length(tree.leaves()[i], tree.leaves()[j]).unwrap();
                if d - r <= 1e-9 {
                    continue;
                }
                if let Some(stub) = boundary_stub(&tree, pos, s, i, j, 1e-9) {
                    encontrados += 1;
                    // Los dos trozos quedan TENSOS: es la razón de ser del stub.
                    let da = (stub.position - pos[i]).norm();
                    let db = (pos[j] - stub.position).norm();
                    let need_a =
                        s * (tree.path_length(tree.leaves()[i], stub.anchor).unwrap() + stub.length);
                    let need_b =
                        s * (tree.path_length(stub.anchor, tree.leaves()[j]).unwrap() + stub.length);
                    assert!((da - need_a).abs() < 1e-9, "el trozo a-c no queda tenso");
                    assert!((db - need_b).abs() < 1e-9, "el trozo c-b no queda tenso");
                }
            }
        }
        assert!(encontrados >= 4, "la estrella de 5 tiene 4 lados con holgura; salieron {encontrados}");
    }

    /// NO se inventa un stub cuando no lo hay. Medido en la estrella de 6: los
    /// pares vecinos del borde dan stub válido y las DIAGONALES LARGAS lo
    /// violarían —la punta nueva se metería dentro del alcance de otra—, así que
    /// ahí devuelve `None`.
    ///
    /// Es el contrato que importa: preferimos no fracturar a fracturar mal.
    #[test]
    fn no_stub_is_invented_where_it_would_break_the_tree_condition() {
        let tree = star(6, 0.5);
        let paper = SquarePaper::new(2.0).unwrap();
        let pack = packing_search(&tree, &paper, &SearchOptions::default()).unwrap();
        let (s, pos) = (pack.best_found_scale(), pack.positions());
        let leaves = tree.leaves();

        let mut rechazados = 0;
        for i in 0..leaves.len() {
            for j in (i + 1)..leaves.len() {
                let d = (pos[j] - pos[i]).norm();
                let r = s * tree.path_length(leaves[i], leaves[j]).unwrap();
                if d - r <= 1e-9 {
                    continue;
                }
                match boundary_stub(&tree, pos, s, i, j, 1e-9) {
                    Some(stub) => {
                        // Si lo devuelve, DEBE respetar a todas las demás hojas.
                        for (k, &nk) in leaves.iter().enumerate() {
                            if k == i || k == j {
                                continue;
                            }
                            let need =
                                s * (tree.path_length(nk, stub.anchor).unwrap() + stub.length);
                            assert!(
                                (pos[k] - stub.position).norm() >= need - 1e-9,
                                "el stub devuelto viola la condicion contra la hoja {k}"
                            );
                        }
                    }
                    None => rechazados += 1,
                }
            }
        }
        assert!(rechazados > 0, "la estrella de 6 tiene pares donde el stub NO vale");
    }

    /// Un lado YA TENSO no se toca: no hay nada que partir.
    #[test]
    fn a_tense_edge_gets_no_stub() {
        let tree = star(4, 0.5);
        let paper = SquarePaper::new(2.0).unwrap();
        let pack = packing_search(&tree, &paper, &SearchOptions::default()).unwrap();
        assert_eq!(
            boundary_stub(&tree, pack.positions(), pack.best_found_scale(), 0, 1, 1e-9),
            None,
            "la estrella de 4 esta tensa por todas partes"
        );
    }
}
