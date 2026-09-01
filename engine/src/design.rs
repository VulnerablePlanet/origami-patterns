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
use crate::planar::{self, Segment, SegmentAssignment};
use crate::tree::{NodeId, Tree, TreeConditionFailure};
use nalgebra::{Point2, Vector2};
use std::cmp::Ordering;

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
    /// Un polígono activo no convexo que la fractura de Lang (§5.2) no supo
    /// partir: ninguna hoja del polígono da un stub válido dentro del papel.
    NoFractureForReflexVertex { x: f64, y: f64 },
    /// La condición de árbol no se cumple con esa escala y esas posiciones, así
    /// que no hay caminos activos que valgan.
    TreeCondition(TreeConditionFailure),
    /// Los caminos activos no forman una partición utilizable del papel.
    Planar(String),
    /// No hay ni un camino activo: el empaquetado tiene holgura por todas
    /// partes y no hay nada tenso que particione el papel. La escala se puede
    /// subir (es lo que busca `packing_search`).
    NoActivePaths,
    /// El grafo de hojas no encierra ninguna región. No hay nada que rellenar
    /// con moléculas.
    NoActivePolygons,
    /// El grafo de caminos activos no admite extracción de caras. La causa la
    /// nombra [`crate::faces::FaceError`], y varias de ellas son diagnósticos
    /// sobre el EMPAQUETADO, no sobre este módulo: `EdgesCross` significa que la
    /// solución no es válida en el sentido de Lang (los caminos activos no
    /// pueden cruzarse) y `DanglingVertex`, que una punta no llega a ser esquina
    /// de ningún polígono.
    Faces(crate::faces::FaceError),
    /// El empaquetado no pudo colocar las puntas (papel inválido, demasiadas
    /// hojas, árbol imposible en ese papel).
    Packing(String),
    /// La molécula universal no pudo rellenar un polígono activo. Lo habitual es
    /// que NO sea convexo: la molécula lo exige (Bowers y Streinu) y la fractura
    /// de Lang §5.2 no está implementada. Sale como error en vez de como un CP
    /// silenciosamente malo.
    Molecule(String),
    /// No existe ninguna elección de orejas COHERENTE: no se puede repartir las
    /// perpendiculares de forma que los dos dueños de cada camino activo
    /// interior coincidan. Cada polígono debe dejar exactamente DOS de sus lados
    /// sin oreja (Maekawa: `k` crestas montaña admiten `k − 2` valles), así que
    /// la elección es un 2-factor del grafo de adyacencia de polígonos, y no
    /// todo grafo lo tiene.
    NoCoherentEarChoice,
    /// Los tramos axiales cuya montaña/valle hay que decidir son más de los que
    /// el barrido exhaustivo admite. El tope está declarado en
    /// [`MAX_AXIAL_UNKNOWNS`] por la misma doctrina que
    /// `layer_order::MAX_FACES_EXACT`: colgarse no es «nunca falla».
    TooManyAxialUnknowns { count: usize, limit: usize },
    /// Ninguna asignación de los ejes hace que el patrón pliegue localmente, con
    /// ninguna de las elecciones de oreja probadas.
    NoFoldableAxialAssignment,
    /// El ensamblado dejó un vértice interior de grado IMPAR. No es que no se
    /// haya encontrado asignación: es que no PUEDE existir, porque Maekawa exige
    /// |M − V| = 2 y con grado impar esa cuenta no cierra. Va aparte de
    /// [`DesignError::NoFoldableAxialAssignment`] a propósito — decir «no
    /// encontré color» cuando lo que falta es una crease manda a buscar donde no
    /// hay nada, y eso ya costó una sesión entera en la Fase 8.12.
    OddDegreeVertex { x: f64, y: f64, degree: usize },
}

impl std::fmt::Display for DesignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DesignError::TreeCondition(_) => {
                write!(f, "la condición de árbol no se cumple con esa escala")
            }
            DesignError::NoFractureForReflexVertex { x, y } => write!(
                f,
                "el vertice reflejo en ({x}, {y}) no se pudo fracturar: ninguna combinacion                  de cuatro vertices del poligono sobre ninguna arista del arbol da un stub                  valido. Newton tiene que converger a un punto DENTRO del papel, con la                  distancia de anclaje dentro de su arista, con los dos signos de dm                  representados entre las cuatro ecuaciones (ODS A.7) y sin violar la condicion                  de arbol con el resto de hojas. Medido en la estrella de 7: su segundo                  vertice reflejo esta a 2e-4 del borde del papel y su poligono es un                  cuadrilatero, donde solo hay UNA combinacion de cuatro vertices posible"
            ),
            DesignError::Planar(e) => write!(f, "los caminos activos no particionan el papel: {e}"),
            DesignError::NoActivePaths => {
                write!(f, "ningún camino activo: el empaquetado tiene holgura en todas partes")
            }
            DesignError::Packing(e) => write!(f, "no se pudo empaquetar el arbol: {e}"),
            DesignError::Molecule(e) => {
                write!(f, "la molécula no pudo rellenar un polígono activo: {e}")
            }
            DesignError::NoActivePolygons => {
                write!(f, "el grafo de caminos activos no encierra ninguna región del papel")
            }
            DesignError::NoCoherentEarChoice => write!(
                f,
                "las regiones del papel no se pueden repartir los pliegues de bisagra: cada \
                 una necesita dejar exactamente dos de sus lados sin bisagra y las vecinas \
                 tienen que coincidir en los lados que comparten"
            ),
            DesignError::TooManyAxialUnknowns { count, limit } => write!(
                f,
                "hay {count} tramos por decidir sobre los tramos tensos y el máximo que se \
                 explora es {limit}: el modelo es demasiado complejo para resolverlo de un tirón"
            ),
            DesignError::NoFoldableAxialAssignment => write!(
                f,
                "no se encontró forma de plegar los tramos tensos que junte las regiones sin \
                 romper los teoremas en algún vértice"
            ),
            DesignError::OddDegreeVertex { x, y, degree } => write!(
                f,
                "en ({x:.4}, {y:.4}) se juntan {degree} pliegues, y un número impar de pliegues \
                 no puede cerrarse nunca: ahí FALTA un pliegue, no es cuestión de cambiar \
                 montañas por valles"
            ),
            // Este `Display` cruza una FRONTERA: el cliente lo enseña tal cual a
            // quien acaba de dibujar un muñeco de palos. `FaceError` habla de
            // vértices y aristas —el vocabulario correcto DENTRO de `faces`— y
            // «el vértice 1 cuelga» no señala nada que esa persona pueda ver en
            // pantalla. Así que se traduce a lo que significa para el modelo, y
            // el mensaje técnico se conserva entre paréntesis para quien depura.
            // Traducir sin perder es lo que separa un mensaje útil de uno que
            // esconde la causa.
            DesignError::Faces(e) => {
                let sentido = match e {
                    crate::faces::FaceError::IsolatedVertex(_)
                    | crate::faces::FaceError::DanglingVertex(_) => {
                        "el empaquetado dejó una punta que no llega a tocar a las demás, así \
                         que no es esquina de ninguna región del papel y su solapa no saldría \
                         de ningún sitio"
                    }
                    crate::faces::FaceError::TooFewEdges(_)
                    | crate::faces::FaceError::TooFewVertices(_) => {
                        "las puntas quedaron demasiado sueltas: no hay tramos tensos \
                         suficientes para partir el papel en regiones"
                    }
                    crate::faces::FaceError::EdgesCross { .. } => {
                        "dos tramos tensos se cruzan, y eso no puede pasar en una colocación \
                         válida: el empaquetado no vale"
                    }
                    crate::faces::FaceError::Disconnected => {
                        "las puntas quedaron en dos grupos que no se tocan: el papel no queda \
                         partido en regiones encadenadas"
                    }
                    _ => "las regiones del papel no se pudieron delimitar",
                };
                write!(f, "{sentido} ({e})")
            }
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

/// El stub de borde cuando NINGÚN nodo sirve de ancla, con el ancla DENTRO de
/// una arista.
///
/// # Por qué hace falta, y qué estaba de más en la versión de solo nodos
///
/// [`boundary_stub`] obliga al ancla a estar EN el camino `a → b`. Con esa
/// restricción `pa + pb = pathLength(a,b) = r/s`, y al sumar las dos condiciones
/// de tensión la longitud sale FORZADA:
///
/// ```text
///     L = (d − r) / (2·s)
/// ```
///
/// Ese `L` no depende del ancla, así que si colisiona con alguna hoja, no hay
/// nada que hacer: todos los nodos del camino dan lo mismo. Y colisiona de
/// verdad — medido en la estrella de 6 puntas, cuyo lado derecho del papel mide
/// 2.0 y exige 1.2019: el stub sale en `(2, 1.0)` con `L = 0.3320`, y la hoja
/// interior de `(1.3333, 1.0)` está a 0.6667 cuando la condición de árbol pide
/// 1.0. Ningún nodo lo salva.
///
/// **La restricción sobraba.** Los dos trozos suman `d` porque la punta nueva
/// está SOBRE el segmento `a→b`, no por dónde se ancle. Sin exigir que el ancla
/// esté en el camino, la suma de las dos condiciones da
///
/// ```text
///     L = (d/s − d(m,a) − d(m,b)) / 2
/// ```
///
/// y ahora `L` SÍ depende del ancla: alejarla del camino lo hace más pequeño, que
/// es justo lo que hace falta para dejar de invadir a la hoja vecina. En la
/// estrella de 6, con el ancla a distancia `t` dentro de la arista que va al
/// centro desde esa hoja, la posición del stub sale la misma pero la distancia
/// exigida baja a `s·(0.832 − 2t)`: con `t ≥ 0.1387` la condición se cumple.
///
/// # Cómo se elige el punto, sin búsqueda numérica
///
/// Queda un grado de libertad (`u`, la distancia al extremo de la arista). La
/// región factible de `u` está limitada por las condiciones de árbol contra las
/// demás hojas, y cada una es una CUADRÁTICA en `u` —la posición y `L` son
/// lineales en `u`, y la condición compara una distancia con `s·(d(m,k) + L)`—.
/// Así que los candidatos son las RAÍCES de esas cuadráticas más los extremos de
/// la arista: donde la restricción se hace tangente. Es un conjunto finito y
/// exacto, la misma doctrina que [`tighten_free_leaves`]; nada de bisección.
fn boundary_stub_in_edge(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    leaf_a: usize,
    leaf_b: usize,
    tolerance: f64,
) -> Option<CornerStub> {
    let leaves = tree.leaves();
    let (na, nb) = (*leaves.get(leaf_a)?, *leaves.get(leaf_b)?);
    let (pa_pt, pb_pt) = (*positions.get(leaf_a)?, *positions.get(leaf_b)?);
    let d = (pb_pt - pa_pt).norm();
    let r = scale * tree.path_length(na, nb).ok()?;
    if d - r <= tolerance || !(d.is_finite() && scale > 0.0) {
        return None; // ya está tenso
    }
    let dir = (pb_pt - pa_pt) / d;

    for e in tree.edges() {
        let (p, q, len) = (e.a, e.b, e.length);
        if len <= tolerance {
            continue;
        }
        // Distancia de un nodo al ancla, como función AFÍN de `u`: (base, signo).
        let affine = |n: NodeId| -> Option<(f64, f64)> {
            let (Ok(dp), Ok(dq)) = (tree.path_length(p, n), tree.path_length(q, n)) else {
                return None;
            };
            Some(if on_side_of(tree, n, p, q, len, tolerance) {
                (dp, 1.0) // u + dp
            } else {
                (len + dq, -1.0) // (len − u) + dq
            })
        };
        let (ba, sa) = affine(na)?;
        let (bb, sb) = affine(nb)?;
        // L(u) = (d/s − da − db)/2, afín en u.
        let (l0, l1) = ((d / scale - ba - bb) / 2.0, -(sa + sb) / 2.0);
        // La punta cae a s·(da + L) de `a` sobre el segmento: también afín.
        let (t0, t1) = (scale * (ba + l0), scale * (sa + l1));

        // Candidatos EXACTOS: extremos de la arista y raíces de cada condición.
        let mut candidates: Vec<f64> = vec![0.0, len];
        for &nk in leaves.iter() {
            let Some((bk, sk)) = affine(nk) else { continue };
            let k = leaves.iter().position(|x| *x == nk)?;
            // |p_k − c(u)|² = s²·(d(m,k) + L)²  →  cuadrática en u.
            let w = positions[k] - pa_pt;
            // c(u) − p_k = (t0 + t1·u)·dir − w
            let (cx0, cx1) = (t0 * dir.x - w.x, t1 * dir.x);
            let (cy0, cy1) = (t0 * dir.y - w.y, t1 * dir.y);
            let (rr0, rr1) = (scale * (bk + l0), scale * (sk + l1));
            let a2 = cx1 * cx1 + cy1 * cy1 - rr1 * rr1;
            let a1 = 2.0 * (cx0 * cx1 + cy0 * cy1 - rr0 * rr1);
            let a0 = cx0 * cx0 + cy0 * cy0 - rr0 * rr0;
            if a2.abs() <= f64::EPSILON {
                if a1.abs() > f64::EPSILON {
                    candidates.push(-a0 / a1);
                }
                continue;
            }
            let disc = a1 * a1 - 4.0 * a2 * a0;
            if disc < 0.0 {
                continue;
            }
            let root = disc.sqrt();
            candidates.push((-a1 + root) / (2.0 * a2));
            candidates.push((-a1 - root) / (2.0 * a2));
        }
        candidates.retain(|u| u.is_finite() && *u >= -tolerance && *u <= len + tolerance);
        candidates.sort_by(f64::total_cmp);

        for u in candidates {
            let u = u.clamp(0.0, len);
            let length = l0 + l1 * u;
            if !length.is_finite() || length <= tolerance {
                continue;
            }
            let along = t0 + t1 * u;
            if !(along > tolerance && along < d - tolerance) {
                continue; // la punta tiene que caer DENTRO del segmento
            }
            let position = pa_pt + dir * along;
            let valid = leaves.iter().enumerate().all(|(k, &nk)| {
                if k == leaf_a || k == leaf_b {
                    return true;
                }
                let Some((bk, sk)) = affine(nk) else { return false };
                (positions[k] - position).norm() - scale * (bk + sk * u + length) >= -tolerance
            });
            if valid {
                return Some(CornerStub {
                    edge: (p, q),
                    offset: u,
                    length,
                    position,
                });
            }
        }
    }
    None
}

/// Un stub plantado en una ESQUINA del papel, con su ancla DENTRO de una arista.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CornerStub {
    /// La arista del árbol que hay que partir, por sus dos extremos.
    pub edge: (NodeId, NodeId),
    /// Distancia desde `edge.0` a la que se inserta el nodo interior nuevo.
    pub offset: f64,
    /// Longitud del stub, desde ese nodo hasta la esquina.
    pub length: f64,
    /// La esquina del papel. Es un dato de entrada, no un resultado.
    pub position: Point2<f64>,
}

/// ¿Está el nodo `n` del lado de `p` al quitar la arista `p—q` de longitud `len`?
///
/// En un árbol, quitar una arista lo parte en dos. Si `n` cuelga del lado de `p`,
/// su camino a `q` pasa por la arista, luego `d(n,q) = d(n,p) + len`. Es una
/// caracterización EXACTA, no un criterio de cercanía.
fn on_side_of(tree: &Tree, n: NodeId, p: NodeId, q: NodeId, len: f64, tolerance: f64) -> bool {
    let (Ok(dp), Ok(dq)) = (tree.path_length(n, p), tree.path_length(n, q)) else {
        return false;
    };
    (dq - dp - len).abs() <= tolerance
}

/// Un stub que ocupa una ESQUINA del papel, para que la esquina deje de ser
/// tierra de nadie.
///
/// # El problema que resuelve, medido
///
/// [`active_polygons`] une hojas consecutivas de un MISMO lado del papel y nunca
/// da la vuelta a una esquina — no puede: el grafo es de segmentos RECTOS y una
/// arista que doble la esquina no es un segmento. Así que una esquina sin hoja
/// no es vértice de nada, y la región que la rodea se queda fuera de todo
/// polígono activo. Medido en `tests/paper_coverage_test.rs`: la estrella de 7
/// deja tres de sus cuatro esquinas huérfanas y solo cubre 2.644 de 4.
///
/// La estrella de 5 se libraba por una coincidencia, la misma que salvaba a la
/// de 4: pone una punta en cada esquina.
///
/// # Por qué el ancla va DENTRO de una arista, y no en un nodo
///
/// Aquí está la diferencia con [`boundary_stub`]. Allí la punta nueva se coloca
/// donde haga falta sobre un segmento —la posición es la incógnita— y basta con
/// un nodo del árbol como ancla. Aquí la posición está DADA: es la esquina. Los
/// dos lados que nacen de ella tienen que ser caminos activos, o sea dos
/// ecuaciones:
///
/// ```text
///     |C − a| = s·(d(ancla, a) + L)      |C − b| = s·(d(ancla, b) + L)
/// ```
///
/// Con el ancla obligada a ser un nodo, la única incógnita sería `L` y el sistema
/// quedaría SOBREDETERMINADO: dos ecuaciones para una incógnita, sin solución
/// salvo casualidad. Dejando que el ancla sea un punto CUALQUIERA de una arista
/// aparece la segunda incógnita —a qué distancia `u` del extremo— y el sistema se
/// cierra. Es la misma cuenta de grados de libertad con la que Lang justifica su
/// fractura (§5.2), reducida de cuatro a dos.
///
/// Restando las dos ecuaciones desaparece `L`:
///
/// ```text
///     d(ancla, a) − d(ancla, b) = (|C − a| − |C − b|) / s
/// ```
///
/// y el lado izquierdo es lineal en `u` con pendiente ±2 cuando `a` y `b` quedan
/// a lados distintos de la arista (y constante cuando quedan al mismo lado, que
/// es el caso sin solución). De ahí sale `u`, y de cualquiera de las dos
/// ecuaciones, `L`.
///
/// # Lo que se comprueba antes de devolver nada
///
/// Que `L > 0`, que `u` cae DENTRO de la arista, y que la punta nueva respeta la
/// condición de árbol contra TODAS las demás hojas. Si algo falla, devuelve
/// `None`: no se inventa un stub, por la misma razón que en [`boundary_stub`] —
/// uno inválido daría un patrón que parece bueno y no pliega.
///
/// Partir una arista NO cambia ninguna distancia entre las hojas que ya había:
/// los dos trozos suman la longitud original. El árbol extendido sigue diciendo
/// del modelo lo mismo que el original, con una punta más.
pub fn corner_stub(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    corner: Point2<f64>,
    leaf_a: usize,
    leaf_b: usize,
    tolerance: f64,
) -> Option<CornerStub> {
    let leaves = tree.leaves();
    let (na, nb) = (*leaves.get(leaf_a)?, *leaves.get(leaf_b)?);
    let (ga, gb) = (
        (corner - positions.get(leaf_a)?.coords).coords.norm(),
        (corner - positions.get(leaf_b)?.coords).coords.norm(),
    );
    if !(ga.is_finite() && gb.is_finite() && scale > 0.0) {
        return None;
    }
    if ga <= tolerance || gb <= tolerance {
        return None; // la esquina YA la ocupa una hoja: no hay nada que plantar.
    }
    let delta = (ga - gb) / scale;

    for e in tree.edges() {
        let (p, q, len) = (e.a, e.b, e.length);
        let (Ok(dpa), Ok(dqa), Ok(dpb), Ok(dqb)) = (
            tree.path_length(p, na),
            tree.path_length(q, na),
            tree.path_length(p, nb),
            tree.path_length(q, nb),
        ) else {
            continue;
        };
        let a_con_p = on_side_of(tree, na, p, q, len, tolerance);
        let b_con_p = on_side_of(tree, nb, p, q, len, tolerance);
        // Con las dos hojas del MISMO lado la diferencia no depende de `u`: la
        // ecuación o se cumple por casualidad o no tiene solución. No se fuerza.
        if a_con_p == b_con_p {
            continue;
        }
        // `a` del lado de `p`  ⇒  d(ancla,a) = u + dpa  y  d(ancla,b) = (len−u) + dqb.
        // Diferencia = 2u + dpa − len − dqb.
        let u = if a_con_p {
            (delta - dpa + len + dqb) / 2.0
        } else {
            // Simétrico: diferencia = len − 2u + dqa − dpb.
            (len + dqa - dpb - delta) / 2.0
        };
        if !u.is_finite() || u <= tolerance || u >= len - tolerance {
            continue; // fuera de la arista, o pegado a un extremo (eso es un nodo).
        }
        let at = |n: NodeId| -> Option<f64> {
            let (Ok(dp), Ok(dq)) = (tree.path_length(p, n), tree.path_length(q, n)) else {
                return None;
            };
            Some(if on_side_of(tree, n, p, q, len, tolerance) {
                u + dp
            } else {
                (len - u) + dq
            })
        };
        let length = ga / scale - at(na)?;
        if !length.is_finite() || length <= tolerance {
            continue;
        }
        // Y contra TODAS las demás hojas: si viola una sola, este stub no sirve.
        let valid = leaves.iter().enumerate().all(|(k, &nk)| {
            if k == leaf_a || k == leaf_b {
                return true;
            }
            match at(nk) {
                Some(d) => {
                    (positions[k] - corner).norm() - scale * (d + length) >= -tolerance
                }
                None => false,
            }
        });
        if valid {
            return Some(CornerStub {
                edge: (p, q),
                offset: u,
                length,
                position: corner,
            });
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
    let border_tol = paper_size * CORNER_MATCH_RATIO;

    let mut new_edges: Vec<crate::tree::TreeEdge> = tree.edges().to_vec();
    let mut new_positions: Vec<Point2<f64>> = positions.to_vec();
    let mut next_id = tree.node_count();

    // Los mismos pares que `active_polygons` va a convertir en aristas de
    // borde, por el mismo helper: partir un par que luego no es arista sería
    // fracturar para nada.
    for on_side in leaves_on_each_side(positions, paper_size, border_tol) {
        for w in on_side.windows(2) {
            let (i, j) = (w[0], w[1]);
            // Primero el ancla en un NODO, que es el caso simple y no toca la
            // estructura del árbol. Si ninguno sirve, el ancla se mete DENTRO de
            // una arista: ahí la longitud del stub deja de estar forzada y baja,
            // que es lo único que salva a un lado cuya punta forzada invadiría a
            // una hoja vecina. Ver `boundary_stub_in_edge`.
            if let Some(stub) = boundary_stub(tree, positions, scale, i, j, tolerance) {
                new_edges.push(crate::tree::TreeEdge::new(stub.anchor, next_id, stub.length));
                new_positions.push(stub.position);
                next_id += 1;
                continue;
            }
            let Some(stub) = boundary_stub_in_edge(tree, positions, scale, i, j, tolerance) else {
                continue; // ya tenso, o no hay stub válido: no se inventa.
            };
            let (p, q) = stub.edge;
            let Some(at) = new_edges
                .iter()
                .position(|e| (e.a, e.b) == (p, q) || (e.a, e.b) == (q, p))
            else {
                continue; // otro stub ya partió esa arista; se deja estar
            };
            let len = new_edges[at].length;
            new_edges.swap_remove(at);
            let middle = next_id;
            next_id += 1;
            new_edges.push(crate::tree::TreeEdge::new(p, middle, stub.offset));
            new_edges.push(crate::tree::TreeEdge::new(middle, q, len - stub.offset));
            new_edges.push(crate::tree::TreeEdge::new(middle, next_id, stub.length));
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

/// Hojas que caen sobre cada lado del papel, ORDENADAS a lo largo del lado.
///
/// Lado 0: `y = 0` · lado 1: `x = size` · lado 2: `y = size` · lado 3: `x = 0`.
///
/// Una sola fuente de verdad a propósito: [`with_boundary_stubs`] fractura los
/// pares CONSECUTIVOS de cada lado y [`active_polygons`] pone una arista de
/// borde entre esos mismos pares. Si cada uno decidiese por su cuenta qué es
/// «consecutivo», un stub podría partir un par que luego no es arista, y la
/// fractura no serviría de nada — que es exactamente el fallo del que venimos.
///
/// Una hoja en una ESQUINA del papel está en dos lados, y debe estarlo: es
/// extremo de la arista de borde de ambos.
fn leaves_on_each_side(
    positions: &[Point2<f64>],
    paper_size: f64,
    tol: f64,
) -> [Vec<usize>; 4] {
    std::array::from_fn(|side| {
        let mut on: Vec<usize> = (0..positions.len())
            .filter(|&i| {
                let p = positions[i];
                match side {
                    0 => p.y.abs() <= tol,
                    1 => (p.x - paper_size).abs() <= tol,
                    2 => (p.y - paper_size).abs() <= tol,
                    _ => p.x.abs() <= tol,
                }
            })
            .collect();
        on.sort_by(|&a, &b| {
            let key = |i: usize| if side % 2 == 0 { positions[i].x } else { positions[i].y };
            key(a).total_cmp(&key(b))
        });
        on
    })
}

/// El stub de esquina cuando la segunda tensión NO puede ser la otra vecina de
/// borde: se busca contra CUALQUIER hoja.
///
/// # Cuándo hace falta, y por qué no es un parche
///
/// [`corner_stub`] tensa la esquina contra sus dos vecinas a lo largo del borde.
/// Eso falla en dos casos reales:
///
/// - Un LADO ENTERO del papel se queda sin hojas. Entonces la segunda vecina de
///   la esquina sería la hoja de la OTRA esquina del mismo lado, que tampoco
///   existe todavía: la dependencia es circular.
/// - Las dos vecinas existen pero el sistema no tiene solución.
///
/// La clave para salir es darse cuenta de que **el lado vacío no tiene por qué
/// quedar tenso aquí**: [`with_boundary_stubs`] corre DESPUÉS y parte con un stub
/// cualquier tramo de borde con holgura. Lo que la esquina necesita no es tensar
/// contra la vecina que falta, sino tensar contra ALGO — y un camino activo entre
/// dos hojas es igual de legítimo si va por el interior del papel que si va por
/// el borde.
///
/// Así que el sistema sigue siendo el mismo, dos ecuaciones y dos incógnitas: la
/// primera tensión contra la vecina de borde que sí existe, y la segunda contra
/// la primera hoja que dé un stub válido, en orden de índice para que la salida
/// sea determinista.
///
/// MEDIDO, y es lo que descartó el camino anterior: se intentó resolver las dos
/// esquinas de un lado vacío A LA VEZ, imponiendo que las dos puntas colgaran del
/// MISMO nodo para cerrar el sistema. Con esa condición la ecuación queda
/// `d(m,a) + d(m,b) = (|C1−a| + |C2−b| − |C1−C2|) / s`, y en la estrella de 7 el
/// lado derecho vale **−0.637**. Un lado izquierdo que es suma de distancias no
/// puede ser negativo: la condición canónica que se había elegido excluía
/// justamente el caso que pretendía resolver.
fn corner_stub_any(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    corner: Point2<f64>,
    leaf_a: usize,
    tolerance: f64,
) -> Option<CornerStub> {
    (0..tree.leaves().len())
        .filter(|&b| b != leaf_a)
        .find_map(|b| corner_stub(tree, positions, scale, corner, leaf_a, b, tolerance))
}

/// Planta un stub en cada ESQUINA del papel que no tenga ya una hoja, y
/// devuelve el árbol extendido con sus posiciones.
///
/// # Por qué antes de [`with_boundary_stubs`], y no después
///
/// Un stub de esquina cambia QUIÉNES son las hojas consecutivas de cada lado, y
/// esos pares son justo lo que [`with_boundary_stubs`] fractura. Al revés, los
/// stubs de borde se colocarían entre pares que la esquina va a dejar de tener
/// al lado, y se estaría fracturando para nada.
///
/// # El orden de los ids, que es lo que puede romperlo todo
///
/// `Tree::leaves()` es ascendente por id y `positions[k]` corresponde a
/// `leaves()[k]`. Cada esquina añade DOS nodos: el interior que parte la arista
/// —que no es hoja y no aporta posición— y la punta nueva. Como los ids nuevos
/// van al final y ninguna hoja existente deja de serlo (partir una arista no
/// cambia el grado de sus extremos), las posiciones extendidas son las viejas
/// seguidas de las de las esquinas, en el orden en que se plantaron.
pub fn with_corner_stubs(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    paper_size: f64,
    tolerance: f64,
) -> Result<(Tree, Vec<Point2<f64>>), DesignError> {
    let border_tol = paper_size * CORNER_MATCH_RATIO;
    let sides = leaves_on_each_side(positions, paper_size, border_tol);

    // Cada esquina, con las dos hojas que la flanquean a lo largo del borde.
    // Lado 0: y=0 ordenado por x · 1: x=size por y · 2: y=size por x · 3: x=0 por y.
    let corners: [(Point2<f64>, Option<usize>, Option<usize>); 4] = [
        (Point2::new(0.0, 0.0), sides[3].first().copied(), sides[0].first().copied()),
        (Point2::new(paper_size, 0.0), sides[0].last().copied(), sides[1].first().copied()),
        (Point2::new(paper_size, paper_size), sides[1].last().copied(), sides[2].last().copied()),
        (Point2::new(0.0, paper_size), sides[2].first().copied(), sides[3].last().copied()),
    ];

    let mut edges: Vec<crate::tree::TreeEdge> = tree.edges().to_vec();
    let mut new_positions: Vec<Point2<f64>> = positions.to_vec();
    let mut next_id = tree.node_count();
    let mut planted = 0usize;

    for (corner, a, b) in corners {
        // La vecina de borde: la que hay: si un lado está vacío, solo habrá una.
        let Some(first) = a.or(b) else { continue };
        // El stub se busca sobre el árbol ORIGINAL a propósito: las distancias
        // entre hojas no cambian al partir aristas, así que un stub válido lo
        // sigue siendo, y así el resultado no depende del orden de las esquinas.
        //
        // Con las DOS vecinas de borde se intenta primero el caso limpio; si no
        // sale —o si un lado está vacío y solo hay una—, la segunda tensión se
        // busca contra CUALQUIER hoja. Ver `corner_stub_any`.
        let second = b.filter(|&b| b != first);
        let stub = second
            // 1. El caso limpio: tensa contra sus DOS vecinas de borde.
            .and_then(|s| corner_stub(tree, positions, scale, corner, first, s, tolerance))
            // 2. Contra una vecina de borde y CUALQUIER otra hoja. Se prueban las
            //    dos vecinas porque la ecuación no es simétrica: cuál sea la
            //    primera tensión cambia qué anclas resuelven el sistema, y una
            //    puede salir donde la otra no. Medido en el árbol con espina.
            .or_else(|| corner_stub_any(tree, positions, scale, corner, first, tolerance))
            .or_else(|| {
                second.and_then(|s| {
                    corner_stub_any(tree, positions, scale, corner, s, tolerance)
                })
            });
        let Some(stub) = stub else {
            continue; // no hay stub válido: no se inventa uno.
        };
        // Partir la arista: fuera la original, dentro los dos trozos y la punta.
        let (p, q) = stub.edge;
        let Some(pos) = edges
            .iter()
            .position(|e| (e.a, e.b) == (p, q) || (e.a, e.b) == (q, p))
        else {
            continue; // otra esquina ya partió esta arista; se deja para la próxima vuelta
        };
        let len = edges[pos].length;
        edges.swap_remove(pos);
        let middle = next_id;
        next_id += 1;
        edges.push(crate::tree::TreeEdge::new(p, middle, stub.offset));
        edges.push(crate::tree::TreeEdge::new(middle, q, len - stub.offset));
        edges.push(crate::tree::TreeEdge::new(middle, next_id, stub.length));
        new_positions.push(stub.position);
        next_id += 1;
        planted += 1;
    }

    if planted == 0 {
        return Ok((tree.clone(), positions.to_vec()));
    }
    let extended = Tree::new(next_id, &edges)
        .map_err(|e| DesignError::Planar(format!("árbol con esquinas inválido: {e}")))?;
    debug_assert_eq!(
        extended.leaves().len(),
        new_positions.len(),
        "el orden de leaves() dejó de ser ascendente: el mapeo de posiciones se rompe"
    );
    Ok((extended, new_positions))
}

/// Cuántas hojas se asientan antes de rendirse. Cada movimiento tensa al menos
/// un par nuevo, así que el proceso avanza; el tope está para que un caso
/// patológico falle con nombre en vez de colgarse — doctrina de
/// `packing::MAX_LEAVES` y `layer_order::MAX_FACES_EXACT`.
pub const MAX_TIGHTENING_MOVES: usize = 64;

/// Grado de cada hoja en el MISMO grafo que construye [`active_polygons`]:
/// caminos activos más aristas de borde entre hojas consecutivas de cada lado.
///
/// Una hoja de grado < 2 no puede ser esquina de ningún polígono, y eso es lo
/// que `faces::planar_faces` denuncia después como `DanglingVertex` o
/// `IsolatedVertex`. Se calcula aquí para poder ARREGLARLO antes, no solo para
/// nombrarlo cuando ya es tarde.
fn leaf_graph_degrees(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    paper_size: f64,
    tolerance: f64,
) -> Vec<usize> {
    let n = positions.len();
    let lengths = tree.leaf_path_lengths();
    let mut edges: std::collections::BTreeSet<(usize, usize)> = Default::default();
    for i in 0..n {
        for j in (i + 1)..n {
            let Some(l) = lengths.get(i, j) else { continue };
            // MISMO predicado que `tree::active_paths`: activo ⟺ |holgura| ≤ tol,
            // con holgura = distancia en el papel − escala · longitud del camino.
            let slack = (positions[j] - positions[i]).norm() - scale * l;
            if slack.abs() <= tolerance {
                edges.insert((i, j));
            }
        }
    }
    let tol = paper_size * CORNER_MATCH_RATIO;
    for side in leaves_on_each_side(positions, paper_size, tol) {
        for w in side.windows(2) {
            edges.insert((w[0].min(w[1]), w[0].max(w[1])));
        }
    }
    let mut degrees = vec![0usize; n];
    for &(a, b) in &edges {
        degrees[a] += 1;
        degrees[b] += 1;
    }
    degrees
}

/// ¿Puede la hoja `i` estar en `p` sin romper nada?
fn position_is_feasible(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    paper_size: f64,
    tolerance: f64,
    i: usize,
    p: Point2<f64>,
) -> bool {
    if !p.x.is_finite() || !p.y.is_finite() {
        return false;
    }
    if p.x < -tolerance || p.y < -tolerance || p.x > paper_size + tolerance || p.y > paper_size + tolerance
    {
        return false;
    }
    let lengths = tree.leaf_path_lengths();
    (0..positions.len()).all(|j| {
        if j == i {
            return true;
        }
        match lengths.get(i, j) {
            // La condición de árbol, y con el MISMO signo que `tree::evaluate`:
            // una holgura por debajo de −tolerance es una violación.
            Some(l) => (positions[j] - p).norm() - scale * l >= -tolerance,
            None => false,
        }
    })
}

/// Cortes de dos circunferencias, si los hay.
fn circle_circle(
    c1: Point2<f64>,
    r1: f64,
    c2: Point2<f64>,
    r2: f64,
) -> Vec<Point2<f64>> {
    let d = (c2 - c1).norm();
    if !d.is_finite() || d <= 0.0 || d > r1 + r2 || d < (r1 - r2).abs() {
        return Vec::new();
    }
    let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
    let h2 = r1 * r1 - a * a;
    let h = if h2 > 0.0 { h2.sqrt() } else { 0.0 };
    let u = (c2 - c1) / d;
    let base = c1 + u * a;
    if h == 0.0 {
        return vec![base];
    }
    let perp = Vector2::new(-u.y, u.x);
    vec![base + perp * h, base - perp * h]
}

/// Cortes de una circunferencia con las cuatro rectas del papel, recortados al
/// lado correspondiente.
fn circle_paper_sides(c: Point2<f64>, r: f64, paper_size: f64) -> Vec<Point2<f64>> {
    let mut out = Vec::new();
    for (vertical, value) in [(false, 0.0), (false, paper_size), (true, 0.0), (true, paper_size)] {
        let (fixed, centre) = if vertical { (value - c.x, c.y) } else { (value - c.y, c.x) };
        let disc = r * r - fixed * fixed;
        if disc < 0.0 {
            continue;
        }
        let root = disc.sqrt();
        for delta in [root, -root] {
            let other = centre + delta;
            if other < 0.0 || other > paper_size {
                continue;
            }
            out.push(if vertical {
                Point2::new(value, other)
            } else {
                Point2::new(other, value)
            });
        }
    }
    out
}

/// Asienta las hojas SUELTAS: las mueve hasta que cada una es esquina de algún
/// polígono activo, sin bajar la escala.
///
/// # Por qué hace falta, medido
///
/// `packing_search` maximiza la ESCALA, y la escala solo la fijan los pares más
/// apretados. Las demás hojas se quedan donde cayeron, con holgura, y eso es
/// óptimo para su función objetivo y a la vez inservible para el diseño: una
/// hoja con menos de dos aristas no es esquina de ningún polígono activo, así
/// que su solapa no sale de ninguna parte.
///
/// No es una hipótesis. Medido sobre papel 2×2 con las opciones por defecto:
///
/// | Árbol | Hojas | Caminos activos | Holguras que sobran |
/// |---|---|---|---|
/// | estrella 5 | 5 | 4 | — (todas tensas) |
/// | estrella 7 | 7 | **1** | 1e-4 … 3.8e-3 |
/// | estrella 8 | 8 | **1** | 3e-6 … 1.1e-3 |
/// | árbol con espina | 6 | **1** | 8.7e-4 … 5.1e-2 |
///
/// Con UN camino activo entre siete hojas no hay nada que parta el papel. Y las
/// holguras están de dos a cuatro órdenes por encima de la tolerancia, así que
/// no son ruido numérico: son hojas genuinamente sueltas.
///
/// # Qué hace, y por qué es seguro
///
/// A cada hoja de grado < 2 la lleva al vértice más cercano de su región
/// factible —el papel menos los discos de radio `escala · longitud` de las
/// demás—, que es donde dos restricciones se tocan a la vez. Los candidatos son
/// EXACTOS (cortes circunferencia-circunferencia, circunferencia-lado del papel,
/// y las esquinas), no una búsqueda numérica.
///
/// **La escala no baja nunca.** Los pares que no tocan a la hoja movida no
/// cambian, y los que la tocan siguen cumpliendo `distancia ≥ escala · longitud`
/// por la propia definición de región factible. Así que el mínimo sobre pares
/// —que es la escala— se queda donde estaba o sube. Mover es gratis; lo que se
/// gana es que la hoja pasa a estar SUJETA.
///
/// Lo que NO hace: no busca un empaquetado mejor (eso es `packing_search`, y su
/// óptimo es NP-duro) ni garantiza que los caminos activos resultantes no se
/// crucen. Lo segundo lo sigue comprobando `faces::planar_faces` aguas abajo,
/// que es quien tiene el criterio.
pub fn tighten_free_leaves(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    paper_size: f64,
    tolerance: f64,
) -> Vec<Point2<f64>> {
    let n = positions.len();
    let mut pos = positions.to_vec();
    let lengths = tree.leaf_path_lengths();

    for _ in 0..MAX_TIGHTENING_MOVES {
        let degrees = leaf_graph_degrees(tree, &pos, scale, paper_size, tolerance);
        let Some(target) = (0..n).find(|&i| degrees[i] < 2) else {
            return pos; // todas sujetas: no hay nada que asentar
        };

        // Candidatos EXACTOS: donde dos restricciones se tocan a la vez.
        let radius = |j: usize| lengths.get(target, j).map(|l| scale * l);
        let mut candidates: Vec<Point2<f64>> = vec![
            Point2::new(0.0, 0.0),
            Point2::new(paper_size, 0.0),
            Point2::new(0.0, paper_size),
            Point2::new(paper_size, paper_size),
        ];
        for j in 0..n {
            if j == target {
                continue;
            }
            let Some(rj) = radius(j) else { continue };
            candidates.extend(circle_paper_sides(pos[j], rj, paper_size));
            for k in (j + 1)..n {
                if k == target {
                    continue;
                }
                let Some(rk) = radius(k) else { continue };
                candidates.extend(circle_circle(pos[j], rj, pos[k], rk));
            }
        }

        // El más cercano a donde está, entre los que la dejan SUJETA. Mover poco
        // no es estética: el empaquetado que se recibe ya es el mejor que
        // `packing_search` encontró, y esto lo repara, no lo rehace.
        let current = pos[target];
        let mut best: Option<(f64, Point2<f64>)> = None;
        for p in candidates {
            if !position_is_feasible(tree, &pos, scale, paper_size, tolerance, target, p) {
                continue;
            }
            let probe = {
                let mut probe = pos.clone();
                probe[target] = p;
                leaf_graph_degrees(tree, &probe, scale, paper_size, tolerance)[target]
            };
            if probe < 2 {
                continue;
            }
            let d = (p - current).norm();
            // Desempate lexicográfico por posición: dos candidatos a la misma
            // distancia no pueden depender del orden en que se generaron.
            let better = match best {
                None => true,
                Some((bd, bp)) => {
                    d < bd - tolerance
                        || ((d - bd).abs() <= tolerance
                            && (p.x, p.y).partial_cmp(&(bp.x, bp.y)) == Some(Ordering::Less))
                }
            };
            if better {
                best = Some((d, p));
            }
        }

        match best {
            // Si el mejor sitio es donde ya está, moverla no arregla nada y
            // repetirlo sería un bucle: se deja como está y que el diagnóstico
            // lo dé quien tiene el vocabulario (`faces`).
            Some((d, p)) if d > tolerance => pos[target] = p,
            _ => return pos,
        }
    }
    pos
}

/// Extrae los POLÍGONOS ACTIVOS de un empaquetado: las caras en que los caminos
/// tensos parten el papel, cada una con el nodo del árbol de cada esquina.
///
/// `positions` son las posiciones de las hojas en el orden de `tree.leaves()`
/// (lo que devuelve `packing::FeasiblePacking::positions`).
///
/// # El grafo es SOLO DE HOJAS, y esa es toda la diferencia
///
/// Paso 3 del algoritmo de Lang: «build planar graph G with vertices = leaves,
/// edges = active paths ∪ boundary edges». Ni un vértice más. En particular el
/// CONTORNO DEL PAPEL no está en el grafo, y no es un olvido: Lang es explícito
/// en que el papel fuera de la envolvente de las hojas no pertenece a ningún
/// polígono activo y se pliega por debajo. La cara exterior del grafo ES esa
/// envolvente.
///
/// La versión anterior planarizaba contra el cuadrado completo y descartaba los
/// caminos activos que caían sobre el borde, porque chocaban con el contorno que
/// `planarize` añade. Eso rompía la fractura de borde por una vía indirecta y
/// difícil de ver: un stub insertado en un lado del papel solo tiene caminos
/// hacia sus vecinas del borde —justo los descartados—, así que nunca llegaba a
/// ser vértice de la subdivisión y el lado con holgura seguía ahí. Con el grafo
/// de hojas no hay contorno que esquivar y el stub es un vértice más.
///
/// # Por qué cada esquina es una hoja SIN comprobarlo
///
/// Antes había que buscar qué hoja hay en cada esquina de cada cara, y las caras
/// cuyas esquinas no eran hojas se descartaban. Ahora los vértices del grafo SON
/// las hojas, indexadas igual que `positions`: el nodo de cada esquina se lee,
/// no se busca. Un invariante que el tipo garantiza vale más que una
/// comprobación que hay que acordarse de hacer.
pub fn active_polygons(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    paper_size: f64,
    tolerance: f64,
) -> Result<Vec<ActivePolygon>, DesignError> {
    let leaves = tree.leaves();
    if positions.len() != leaves.len() {
        return Err(DesignError::Planar(format!(
            "{} posiciones para {} hojas",
            positions.len(),
            leaves.len()
        )));
    }
    let paths = crate::tree::active_paths(tree, positions, scale, tolerance)
        .map_err(DesignError::TreeCondition)?;
    if paths.is_empty() {
        return Err(DesignError::NoActivePaths);
    }

    // Aristas del grafo: los caminos activos MÁS las aristas de borde entre
    // hojas consecutivas de cada lado (paso 2 de Lang: «inactive hull edges»).
    // Las que salen por duplicado —una hoja pegada a su vecina de lado a la
    // distancia exacta genera la misma arista por los dos caminos— las
    // deduplica `faces::planar_faces`: es la misma arista, no un error.
    let tol = paper_size * CORNER_MATCH_RATIO;
    let mut edges: Vec<(usize, usize)> = paths.iter().map(|p| p.leaves).collect();
    for side in leaves_on_each_side(positions, paper_size, tol) {
        for w in side.windows(2) {
            edges.push((w[0], w[1]));
        }
    }

    let cycles =
        crate::faces::planar_faces(positions, &edges, tol).map_err(DesignError::Faces)?;
    if cycles.is_empty() {
        return Err(DesignError::NoActivePolygons);
    }
    Ok(cycles
        .into_iter()
        .map(|cycle| ActivePolygon {
            corners: cycle.iter().map(|&i| positions[i]).collect(),
            nodes: cycle.iter().map(|&i| leaves[i]).collect(),
        })
        .collect())
}

/// Cuántas elecciones de orejas coherentes se prueban antes de rendirse.
///
/// La coherencia es NECESARIA y no suficiente: además hay que llegar a que las
/// siete moléculas acepten sus orejas y a una asignación axial que pliegue, así
/// que se prueban en orden hasta que una sale.
///
/// El valor NO es a ojo, y el anterior (64) sí lo era. Medido cuántas
/// elecciones coherentes hay y cuántas aceptan TODAS las moléculas:
///
/// ```text
///   estrella 5    47 coherentes,  47 aceptadas
///   estrella 6   150 coherentes,  45 aceptadas   ← con tope 64 no llegaba
///   estrella 7    64 coherentes,   0 aceptadas
///   estrella 8   150 coherentes,   0 aceptadas
///   bicho        102 coherentes,  21 aceptadas   ← con tope 64 no llegaba
/// ```
///
/// Con 64 se cortaba la enumeración antes de las soluciones que sí existen. El
/// tope sigue existiendo porque el 2-factor puede tener un número exponencial de
/// soluciones y colgarse no es "nunca falla" — doctrina de
/// `layer_order::MAX_FACES_EXACT` — pero ahora está por encima de lo que los
/// casos medidos necesitan, no por debajo.
pub const MAX_EAR_SOLUTIONS: usize = 512;

/// Tope de tramos axiales cuya montaña/valle se decide por barrido exhaustivo.
/// El límite se declara en el tipo y no se esconde — doctrina de
/// `layer_order::MAX_FACES_EXACT` y `flat_fold::MAX_COUNT_DEGREE`: 2²⁰ ya es un
/// millón de patrones que validar, y colgarse no es «nunca falla».
pub const MAX_AXIAL_UNKNOWNS: usize = 20;

/// Clave canónica de un lado de polígono activo: el par de nodos, ordenado. Dos
/// polígonos vecinos nombran el MISMO lado con esta clave aunque lo recorran en
/// sentidos opuestos, que es justo lo que hace falta para saber que lo comparten.
fn side_key(poly: &ActivePolygon, k: usize) -> (NodeId, NodeId) {
    let n = poly.nodes.len();
    let (a, b) = (poly.nodes[k], poly.nodes[(k + 1) % n]);
    (a.min(b), a.max(b))
}

/// Elecciones de OREJA coherentes entre polígonos vecinos.
///
/// # El problema, y por qué tiene esta forma
///
/// Cada polígono activo de `k` lados se lleva `k − 2` orejas: en el nodo de
/// colapso de su molécula hay `k` crestas montaña y Maekawa (|M − V| = 2) admite
/// exactamente `k − 2` valles. Dicho al revés —y esta es la forma útil— **cada
/// polígono deja exactamente DOS de sus lados sin oreja**, tenga los lados que
/// tenga.
///
/// Un lado INTERIOR pertenece a dos polígonos, y los dos tienen que decir lo
/// mismo sobre él: si uno pone oreja y el otro no, el pie de esa bisagra queda
/// de grado 3 y el patrón no pliega, se pinte como se pinte. Un lado de BORDE
/// solo tiene un dueño y nadie le lleva la contraria.
///
/// Con eso, el problema es exactamente un **2-factor** del grafo cuyos vértices
/// son los polígonos y cuyas aristas son los lados: elegir un subconjunto de
/// lados —los que se quedan SIN oreja— que toque a cada polígono exactamente dos
/// veces. No todo grafo tiene uno, y por eso esto devuelve una lista que puede
/// venir vacía en vez de fingir una respuesta.
///
/// Se devuelven hasta `limit` soluciones porque la coherencia es NECESARIA pero
/// no suficiente: medido sobre la estrella de 5, de 3⁸ = 6561 elecciones hay 47
/// coherentes y solo 34 de ellas dejan además todos los grados interiores pares.
/// Quien llama las prueba en orden.
pub fn coherent_ear_choices(polys: &[ActivePolygon], limit: usize) -> Vec<Vec<Vec<usize>>> {
    let mut decided: std::collections::BTreeMap<(NodeId, NodeId), bool> = Default::default();
    let mut out = Vec::new();
    earless_search(polys, 0, &mut decided, &mut out, limit);
    out
}

/// Los conjuntos de orejas que un polígono PUEDE servir de verdad, probándolos
/// contra su propia molécula.
///
/// # Por qué hay que preguntárselo a la molécula
///
/// [`coherent_ear_choices`] resuelve el 2-factor sobre el grafo de adyacencia y
/// no mira DENTRO de ningún barrido. Por eso propone conjuntos que la geometría
/// no puede atender: un lado que muere en una fusión no llega al terminal y no
/// puede llevarse una oreja, y entonces sale
/// [`crate::molecule::MoleculeError::EarsNotHonoured`].
///
/// Preguntar primero cuesta `C(k, 2)` llamadas por polígono —45 para uno de diez
/// lados— y a cambio la búsqueda deja de proponer imposibles.
///
/// # Y sobre todo: hace que el error diga la verdad
///
/// Un dominio VACÍO no significa «no encontré combinación de orejas»: significa
/// que ese polígono no se puede rellenar, se pidan las orejas que se pidan. Está
/// medido y es lo que pasa hoy: en la estrella de 8 el polígono de 9 lados falla
/// los 36 conjuntos por `NotConvex`, y en la de 7 le pasa lo mismo al de 10 lados
/// y al de 4. Sin esta comprobación el mensaje que llegaba era `EarsNotHonoured`
/// —el error de OTRO polígono, el primero que fallara— y mandaba a arreglar la
/// coordinación cuando lo que falta es la fractura de Lang (§5.2).
///
/// Devuelve los conjuntos viables y, si no hay ninguno, la causa representativa.
pub fn feasible_ear_sets(
    polygon: &ActivePolygon,
    tree: &Tree,
    scale: f64,
    tolerance: f64,
) -> (Vec<Vec<usize>>, Option<String>) {
    let k = polygon.corners.len();
    if k < 3 {
        return (Vec::new(), Some("polígono de menos de 3 lados".into()));
    }
    let need = k - 2;
    let mut out = Vec::new();
    let mut cause = None;
    for mask in 0u32..(1u32 << k) {
        if mask.count_ones() as usize != need {
            continue;
        }
        let ears: Vec<usize> = (0..k).filter(|i| mask >> i & 1 == 1).collect();
        match crate::molecule::universal_molecule_with_ears(
            &polygon.corners,
            tree,
            &polygon.nodes,
            scale,
            &ears,
            tolerance,
        ) {
            Ok(_) => out.push(ears),
            Err(e) => {
                if cause.is_none() {
                    cause = Some(format!("{e:?}"));
                }
            }
        }
    }
    let cause = if out.is_empty() { cause } else { None };
    (out, cause)
}

/// Elecciones coherentes RESTRINGIDAS a lo que cada polígono puede servir.
///
/// Mismo criterio de coherencia que [`coherent_ear_choices`] —los dos dueños de
/// cada lado interior tienen que coincidir— pero eligiendo dentro del dominio de
/// cada polígono en vez de sobre todos los repartos combinatorios. Nunca propone
/// algo que la molécula vaya a rechazar.
pub fn coherent_ear_choices_within(
    polys: &[ActivePolygon],
    domains: &[Vec<Vec<usize>>],
    limit: usize,
) -> Vec<Vec<Vec<usize>>> {
    let mut chosen: Vec<Vec<usize>> = vec![Vec::new(); polys.len()];
    let mut out = Vec::new();
    domain_search(polys, domains, 0, &mut chosen, &mut out, limit);
    out
}

/// Backtracking sobre los dominios: el polígono `i` prueba cada conjunto suyo y
/// se comprueba contra los YA elegidos en los lados que comparte con ellos.
fn domain_search(
    polys: &[ActivePolygon],
    domains: &[Vec<Vec<usize>>],
    i: usize,
    chosen: &mut Vec<Vec<usize>>,
    out: &mut Vec<Vec<Vec<usize>>>,
    limit: usize,
) {
    if out.len() >= limit {
        return;
    }
    if i == polys.len() {
        out.push(chosen.clone());
        return;
    }
    for candidate in &domains[i] {
        // Coherencia contra los polígonos ya decididos: en cada lado compartido,
        // o los dos ponen oreja o ninguno.
        let compatible = (0..i).all(|j| {
            (0..polys[i].nodes.len()).all(|a| {
                let key = side_key(&polys[i], a);
                match (0..polys[j].nodes.len()).find(|&b| side_key(&polys[j], b) == key) {
                    None => true,
                    Some(b) => candidate.contains(&a) == chosen[j].contains(&b),
                }
            })
        });
        if !compatible {
            continue;
        }
        chosen[i] = candidate.clone();
        domain_search(polys, domains, i + 1, chosen, out, limit);
        chosen[i] = Vec::new();
        if out.len() >= limit {
            return;
        }
    }
}

/// Backtracking del 2-factor: `decided[lado] == true` significa «este lado se
/// queda SIN oreja». Se recorre polígono a polígono; cada uno debe acabar con
/// exactamente dos, contando los que ya fijó un vecino.
fn earless_search(
    polys: &[ActivePolygon],
    i: usize,
    decided: &mut std::collections::BTreeMap<(NodeId, NodeId), bool>,
    out: &mut Vec<Vec<Vec<usize>>>,
    limit: usize,
) {
    if out.len() >= limit {
        return;
    }
    if i == polys.len() {
        // Traducción a lo que pide la molécula: los lados que SÍ llevan oreja.
        let solution = polys
            .iter()
            .map(|poly| {
                (0..poly.nodes.len())
                    .filter(|&k| !decided[&side_key(poly, k)])
                    .collect()
            })
            .collect();
        out.push(solution);
        return;
    }

    let poly = &polys[i];
    let k = poly.nodes.len();
    let mut fixed_earless = 0usize;
    let mut open: Vec<usize> = Vec::new();
    for s in 0..k {
        match decided.get(&side_key(poly, s)) {
            Some(true) => fixed_earless += 1,
            Some(false) => {}
            None => open.push(s),
        }
    }
    if fixed_earless > 2 {
        return; // un vecino ya le dejó demasiados lados pelados
    }
    let need = 2 - fixed_earless;
    if need > open.len() {
        return;
    }

    // Combinaciones de `need` lados abiertos, en orden lexicográfico creciente:
    // el barrido es determinista y no depende de en qué orden lleguen.
    let mut combo: Vec<usize> = (0..need).collect();
    loop {
        let picked: Vec<usize> = combo.iter().map(|&c| open[c]).collect();
        let mut touched: Vec<(NodeId, NodeId)> = Vec::new();
        for &s in &open {
            let key = side_key(poly, s);
            // Un lado puede repetirse dentro del MISMO polígono; entonces ya
            // quedó decidido en esta misma vuelta y no se vuelve a tocar.
            if decided.contains_key(&key) {
                continue;
            }
            decided.insert(key, picked.contains(&s));
            touched.push(key);
        }
        earless_search(polys, i + 1, decided, out, limit);
        for key in touched {
            decided.remove(&key);
        }
        if out.len() >= limit || need == 0 {
            return;
        }

        // Siguiente combinación.
        let mut c = need;
        loop {
            if c == 0 {
                return;
            }
            c -= 1;
            if combo[c] != c + open.len() - need {
                combo[c] += 1;
                for d in (c + 1)..need {
                    combo[d] = combo[d - 1] + 1;
                }
                break;
            }
        }
    }
}

/// Los creases del CP que caen sobre uno de los ejes interiores: las incógnitas
/// de montaña/valle que el ensamblado tiene que resolver.
fn axial_creases(
    cp: &CreasePattern,
    axes: &[(Point2<f64>, Point2<f64>)],
    tolerance: f64,
) -> Vec<usize> {
    (0..cp.creases.len())
        .filter(|&ci| {
            let c = &cp.creases[ci];
            if matches!(
                c.assignment,
                crate::cp::CreaseAssignment::Border | crate::cp::CreaseAssignment::Flat
            ) {
                return false;
            }
            let (a, b) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
            let mid = Point2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            axes.iter().any(|(u, w)| {
                let d = w - u;
                let len2 = d.norm_squared();
                if len2 <= tolerance * tolerance {
                    return false;
                }
                let normal = Vector2::new(-d.y, d.x) / len2.sqrt();
                (mid - u).dot(&normal).abs() <= tolerance && {
                    let t = (mid - u).dot(&d) / len2;
                    (-tolerance..=1.0 + tolerance).contains(&t)
                }
            })
        })
        .collect()
}

/// Decide la montaña/valle de los tramos axiales por barrido exhaustivo y
/// devuelve el CP con esa asignación puesta.
///
/// El criterio de aceptación es la plano-plegabilidad LOCAL de todos los
/// vértices interiores — el mismo gate que `universal_molecule` se aplica a sí
/// misma. Es NECESARIA, no suficiente: el orden de capas global sigue siendo
/// NP-duro y `layer_order::exact_layer_order` no llega a estos tamaños (su tope
/// son 10 caras y aquí hay decenas). Lo que sale de aquí no promete plegado
/// global; eso lo dice el validador de siempre, que tiene la última palabra.
fn resolve_axial_assignment(
    cp: &CreasePattern,
    unknown: &[usize],
    tolerance: f64,
) -> Result<CreasePattern, DesignError> {
    if unknown.len() > MAX_AXIAL_UNKNOWNS {
        return Err(DesignError::TooManyAxialUnknowns {
            count: unknown.len(),
            limit: MAX_AXIAL_UNKNOWNS,
        });
    }
    // La PARIDAD primero, porque decide si buscar tiene sentido. Un vértice
    // interior de grado impar no pliega plano jamás —Maekawa pide |M − V| = 2 y
    // con grado impar esa cuenta no cierra— así que barrer 2^k asignaciones para
    // acabar diciendo «no encontré» sería gastar el tiempo y, peor, mandar a
    // buscar donde no hay nada. Lección de 8.12, donde 16 384 candidatos dieron
    // cero por esta misma razón.
    for v in 0..cp.vertices.len() {
        if cp.vertices[v].is_boundary {
            continue;
        }
        let degree = cp
            .creases
            .iter()
            .filter(|c| {
                (c.v0 == v || c.v1 == v)
                    && !matches!(
                        c.assignment,
                        crate::cp::CreaseAssignment::Border | crate::cp::CreaseAssignment::Flat
                    )
            })
            .count();
        if degree % 2 == 1 {
            let p = cp.vertices[v].position;
            return Err(DesignError::OddDegreeVertex { x: p.x, y: p.y, degree });
        }
    }

    let mut work = cp.clone();
    for mask in 0u32..(1u32 << unknown.len()) {
        for (i, &ci) in unknown.iter().enumerate() {
            let magnitude = work.creases[ci].target_fold_angle.abs();
            // Convención del formato, la misma que pone `planar`: valle +,
            // montaña −.
            let (assignment, angle) = if mask >> i & 1 == 1 {
                (crate::cp::CreaseAssignment::Mountain, -magnitude)
            } else {
                (crate::cp::CreaseAssignment::Valley, magnitude)
            };
            work.creases[ci].assignment = assignment;
            work.creases[ci].target_fold_angle = angle;
        }
        let folds = (0..work.vertices.len()).all(|v| {
            work.vertices[v].is_boundary
                || crate::flat_fold::vertex_flat_foldable(&work, v, tolerance).is_ok()
        });
        if folds {
            return Ok(work);
        }
    }
    Err(DesignError::NoFoldableAxialAssignment)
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
/// Lo que NO promete, MEDIDO (ver `tests/design_coverage_test.rs`, que fija la
/// CAUSA EXACTA de cada caso, no un «falla» genérico):
///
/// - **Hoy solo sale adelante la estrella de 4 puntas en papel cuadrado.** No es
///   una estimación: está fijado en tests. Las estrellas de 3, 5, 6, 7 y 8 y
///   cualquier árbol con ESPINA fallan.
/// - La estrella de 4 funciona por un motivo concreto y poco tranquilizador: pone
///   una punta en cada esquina del cuadrado, así que el papel entero es UN solo
///   polígono activo. Al haber uno solo no hay ningún eje INTERIOR que pegar.
/// - **El hueco principal está en esta misma función**, no en [`active_polygons`]:
///   `universal_molecule` devuelve los lados de su polígono como borde, y aquí se
///   descartan. Los lados interiores son caminos activos —pliegues axiales de
///   verdad— y al perderlos lo que colgaba de ellos queda suelto. Pero reponerlos
///   NO basta, y lo que falta ya no es su asignación M/V: con los ejes puestos el
///   CP planariza entero y se rompe por PARIDAD — seis vértices interiores de
///   grado 3, inmunes a cualquier color. Medido en `tests/axis_assembly_test.rs`,
///   que refuta el diagnóstico anterior con la búsqueda exhaustiva.
/// - Hay empaquetados que no son «bien formados» en el sentido de Lang: las
///   estrellas de 7 y 8 y el árbol con espina dejan puntas que no llegan a ser
///   esquina de ningún polígono activo. Eso lo denuncia [`crate::faces`] con
///   nombre propio, y la causa está aguas arriba, en `packing`.
/// - La escala es una COTA INFERIOR del óptimo (`packing`, NP-hard).
/// - Los polígonos activos deben ser ESTRICTAMENTE convexos: la molécula lo exige
///   (Bowers y Streinu). Ojo a la consecuencia medida en la estrella de 6: un stub
///   de [`boundary_stub`] cae SOBRE el lado que parte, así que introduce una
///   esquina de 180° que la molécula rechaza — salvo que ese stub tenga además un
///   camino activo hacia el interior, que es lo que salva a la estrella de 5.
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
    // ASENTAR antes de fracturar: las hojas sueltas se llevan a donde quedan
    // sujetas, y solo después se miran los lados del papel con holgura. Al revés
    // no vale — un stub se coloca a partir de las posiciones, y moverlas después
    // lo dejaría partiendo un par que ya no es el que era.
    let settled = tighten_free_leaves(tree, positions, scale, paper_size, tolerance);
    // Las ESQUINAS antes que los lados: un stub de esquina cambia quiénes son las
    // hojas consecutivas de cada lado, y esos pares son justo lo que fractura
    // `with_boundary_stubs`. Al revés se fracturaría entre pares que la esquina
    // va a dejar de tener al lado.
    let (with_corners, corner_pos) =
        with_corner_stubs(tree, &settled, scale, paper_size, tolerance)?;
    let (tree, positions) =
        with_boundary_stubs(&with_corners, &corner_pos, scale, paper_size, tolerance)?;
    let (tree, positions) = (&tree, &positions[..]);

    let polygons = active_polygons(tree, positions, scale, paper_size, tolerance)?;

    // Los EJES INTERIORES: los lados que dos polígonos comparten. Son caminos
    // activos —pliegues de verdad— y hay que emitirlos; los lados con un solo
    // dueño son borde del papel y los repone `planarize`.
    let mut owners: std::collections::BTreeMap<(NodeId, NodeId), Vec<(usize, usize)>> =
        Default::default();
    for (pi, poly) in polygons.iter().enumerate() {
        for k in 0..poly.nodes.len() {
            owners.entry(side_key(poly, k)).or_default().push((pi, k));
        }
    }
    let axes: Vec<(Point2<f64>, Point2<f64>)> = owners
        .values()
        .filter(|o| o.len() == 2)
        .map(|o| {
            let (pi, k) = o[0];
            let poly = &polygons[pi];
            (poly.corners[k], poly.corners[(k + 1) % poly.corners.len()])
        })
        // Un eje que cae SOBRE el borde del papel no se emite: el contorno lo
        // repone `planarize`, y emitirlo encima es pintar montaña sobre borde.
        .filter(|(a, b)| !on_paper_border(*a, *b, paper_size, paper_size * CORNER_MATCH_RATIO))
        .collect();

    // La COORDINACIÓN, en dos pasos.
    //
    // PRIMERO se le pregunta a cada molécula qué repartos de oreja puede servir
    // de verdad. Sin esto, el 2-factor propone sobre el grafo de adyacencia sin
    // mirar dentro de ningún barrido, y el error que llegaba era el del primer
    // polígono que fallase — que no tiene por qué ser el que importa. Medido: en
    // la estrella de 8 el mensaje decía `EarsNotHonoured` mientras la causa real
    // era que su polígono de NUEVE lados falla los 36 repartos por `NotConvex`.
    // Un dominio vacío no es «no encontré combinación»: es «este polígono no se
    // puede rellenar», y hay que decirlo así.
    let mut domains = Vec::with_capacity(polygons.len());
    for poly in &polygons {
        let (sets, cause) = feasible_ear_sets(poly, tree, scale, tolerance);
        if let Some(cause) = cause {
            return Err(DesignError::Molecule(cause));
        }
        domains.push(sets);
    }

    // DESPUÉS el 2-factor, ya restringido a esos dominios. Sigue haciendo falta
    // probar cada solución entera —ensamblado y asignación axial— porque la
    // coherencia no basta: medido, de las 47 coherentes de la estrella de 5 solo
    // 34 dejan la paridad limpia.
    let choices = coherent_ear_choices_within(&polygons, &domains, MAX_EAR_SOLUTIONS);
    if choices.is_empty() {
        return Err(DesignError::NoCoherentEarChoice);
    }
    // Se guarda el error de la elección que llegó MÁS LEJOS, no el de la última.
    // Con «la última» el mensaje dependía de en qué orden se enumeran las
    // elecciones, y escondía el fallo interesante detrás de uno trivial: es lo
    // que hizo perder tiempo diagnosticando la estrella de 6.
    fn how_far(e: &DesignError) -> u8 {
        match e {
            DesignError::Molecule(_) => 0,
            DesignError::Planar(_) => 1,
            DesignError::TooManyAxialUnknowns { .. } => 2,
            // La paridad se detecta ANTES de barrer asignaciones, así que llega
            // menos lejos que agotar la búsqueda — pero más que planarizar.
            DesignError::OddDegreeVertex { .. } => 2,
            DesignError::NoFoldableAxialAssignment => 3,
            _ => 0,
        }
    }
    let mut deepest: Option<DesignError> = None;
    for ears in &choices {
        match assemble_molecules(&polygons, tree, ears, &axes, scale, paper_size, tolerance) {
            Ok(cp) => return Ok(cp),
            Err(e) => {
                if deepest.as_ref().is_none_or(|d| how_far(&e) > how_far(d)) {
                    deepest = Some(e);
                }
            }
        }
    }
    Err(deepest.unwrap_or(DesignError::NoFoldableAxialAssignment))
}

/// Pega las moléculas de todos los polígonos activos con UNA elección de orejas
/// concreta, repone los ejes interiores y resuelve su montaña/valle.
#[allow(clippy::too_many_arguments)]
fn assemble_molecules(
    polygons: &[ActivePolygon],
    tree: &Tree,
    ears: &[Vec<usize>],
    axes: &[(Point2<f64>, Point2<f64>)],
    scale: f64,
    paper_size: f64,
    tolerance: f64,
) -> Result<CreasePattern, DesignError> {
    // Las ESQUINAS se saben EXACTAMENTE: vienen de `active_polygons` y todos los
    // polígonos que comparten una la nombran con el mismo `f64`. Pero cada
    // molécula planariza por dentro con SU rejilla, relativa a SU polígono, así
    // que devuelve la misma esquina con redondeos distintos.
    //
    // Medido en la estrella de 6: la hoja de (0.6667, 2) vuelve como
    // 0.6666666666400, ...405, ...407 y ...410 según qué molécula la emita —
    // cuatro valores para un mismo vértice, dispersos 1e-12. El paso de rejilla
    // de `planar` es RELATIVE_EPSILON·extensión = 2e-12, así que unos caen en una
    // celda y otros en la vecina, y aparece una arista de 1e-12 de largo SOBRE el
    // borde del papel: `ConflictingOverlap { Mountain, Border }`.
    //
    // Se devuelven a su valor canónico. No es una tolerancia a ojo: el radio es
    // el mismo `CORNER_MATCH_RATIO` con el que este módulo decide en todas partes
    // si dos puntos son la misma esquina, tres órdenes por encima de la
    // dispersión medida y muy por debajo de cualquier distancia real del patrón.
    // Doctrina del módulo: no se le pregunta a la coma flotante lo que ya se sabe.
    let snap_radius = paper_size * CORNER_MATCH_RATIO;
    let snap = |p: Point2<f64>| -> Point2<f64> {
        polygons
            .iter()
            .flat_map(|poly| poly.corners.iter())
            .find(|c| (p - c.coords).coords.norm() <= snap_radius)
            .copied()
            .unwrap_or(p)
    };

    let mut segments: Vec<Segment> = Vec::new();
    for (pi, poly) in polygons.iter().enumerate() {
        let cp = crate::molecule::universal_molecule_with_ears(
            &poly.corners,
            tree,
            &poly.nodes,
            scale,
            &ears[pi],
            tolerance,
        )
        .map_err(|e| DesignError::Molecule(format!("{e:?}")))?;
        // Los pliegues de cada molécula se acumulan en coordenadas de papel; el
        // planarizador final los pega y extrae las caras del conjunto — el mismo
        // camino por el que pasa cualquier dibujo del editor.
        //
        // HUECO CONOCIDO, medido (8.11). `universal_molecule` devuelve los lados
        // de su polígono como `Border` (los pone `planarize_with_border`), y aquí
        // se descartan. Con UN solo polígono activo —la estrella de 4— eso es
        // correcto: sus lados SON el borde del papel y `planarize` los repone.
        // Con varios polígonos, los lados INTERIORES son caminos activos, o sea
        // pliegues de verdad, y al descartarlos lo que colgaba de ellos queda
        // suelto: la estrella de 5 muere en «pliegue colgante cerca de (0.5, 0.5)».
        //
        // Emitirlos con una asignación inventada NO es la salida, y está MEDIDO:
        // ponerlos todos a montaña hace que la estrella de 5 devuelva un CP de 56
        // pliegues con 6 violaciones de Kawasaki y 7 de plano-plegabilidad. Es el
        // peor resultado posible — un patrón que parece bueno y no pliega—, así
        // que se prefiere el fallo ruidoso.
        //
        // CORRECCIÓN (ver `tests/axis_assembly_test.rs`). Este comentario decía
        // que la pieza que falta es la ASIGNACIÓN M/V de esos ejes. Es FALSO, y
        // lo refuta una búsqueda exhaustiva: 2⁸ = 256 asignaciones con un color
        // por eje, y 2¹⁴ = 16 384 con un color por SEGMENTO axial, dan CERO
        // candidatos válidos y siempre el mismo mínimo de 6 violaciones.
        //
        // La causa no es de color, es de GRADO: al pegar las moléculas quedan
        // seis vértices interiores de grado 3, y un vértice interior de grado
        // impar no pliega plano nunca (Maekawa pediría |M − V| = 2 con M + V = 3).
        // Cada uno está sobre un eje interior con sus dos tramos axiales y UNA
        // sola bisagra: la molécula del otro lado no emitió su mitad. Espejarla
        // tampoco vale, y también está medido — cierra los grados 3 y traslada la
        // paridad a seis vértices de grado 5. Las dos moléculas que comparten un
        // eje producen estructuras INCOMPATIBLES sobre él.
        //
        // Y LA CAUSA DE ESO, medida (`tests/ear_coordination_test.rs`): un
        // polígono de k lados emite k−2 perpendiculares —correcto para una
        // molécula AISLADA, porque en el nodo de colapso hay k crestas montaña y
        // Maekawa pide k−2 valles— pero CUÁL de los k lados se lleva cada oreja
        // lo decide un criterio LOCAL (`sweep_front`, terminal de punto: ordena
        // las normales y se queda con las k−2 últimas). Al pegar, el lado
        // compartido deja de ser borde: si una molécula pone oreja ahí y la otra
        // no, ese punto queda de grado 3. El SITIO no está en duda —el pie cae
        // exactamente sobre el nodo interno que el árbol predice para el eje, a
        // 1e-12—; lo que falta es decidir QUIÉN lo emite, de acuerdo con el
        // vecino.
        //
        // Con la elección coordinada la estrella de 5 SALE: de 3⁸ elecciones,
        // 47 son coherentes, 34 dejan la paridad limpia, y sobre ellas hay 8
        // asignaciones M/V de los ejes que pliegan localmente. Falta llevar eso
        // a esta función: coordinar la oreja entre polígonos vecinos y resolver
        // la M/V de los ejes.
        for crease in &cp.creases {
            let assignment = match crease.assignment {
                crate::cp::CreaseAssignment::Mountain => SegmentAssignment::Mountain,
                crate::cp::CreaseAssignment::Valley => SegmentAssignment::Valley,
                _ => continue,
            };
            let (a, b) = (
                snap(cp.vertices[crease.v0].position),
                snap(cp.vertices[crease.v1].position),
            );
            if on_paper_border(a, b, paper_size, paper_size * CORNER_MATCH_RATIO) {
                continue;
            }
            segments.push(Segment { p1: (a.x, a.y), p2: (b.x, b.y), assignment });
        }
    }
    // Los ejes entran con un color PROVISIONAL: solo hace falta que existan para
    // que el planarizador extraiga las caras. Quién es montaña y quién valle lo
    // decide `resolve_axial_assignment` sobre el CP ya montado, que es donde se
    // puede ver el vértice entero.
    for (a, b) in axes {
        segments.push(Segment::mountain((a.x, a.y), (b.x, b.y)));
    }
    let cp = planar::planarize(paper_size, &segments)
        .map_err(|e| DesignError::Planar(e.to_string()))?;
    let unknown = axial_creases(&cp, axes, tolerance);
    resolve_axial_assignment(&cp, &unknown, tolerance)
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

    /// GARANTIZA que el mensaje que cruza a la interfaz habla del MODELO y no
    /// del grafo, sin perder por el camino la causa técnica.
    ///
    /// El cliente enseña este `Display` tal cual a quien acaba de dibujar un
    /// muñeco de palos. «El vértice 3 tiene una sola arista» es exacto y no
    /// señala nada que esa persona pueda ver. Las dos mitades importan y por eso
    /// se fijan las dos: sin la traducción el mensaje no sirve para actuar, y
    /// sin el detalle técnico no sirve para depurar.
    #[test]
    fn the_message_that_reaches_the_interface_speaks_about_the_model() {
        use crate::faces::FaceError;

        let msg = DesignError::Faces(FaceError::DanglingVertex(3)).to_string();
        assert!(msg.contains("punta"), "debe hablar de puntas, no de vértices: {msg}");
        assert!(msg.contains("vértice 3"), "y NO puede perder la causa técnica: {msg}");

        let cross = DesignError::Faces(FaceError::EdgesCross {
            edge_a: 0,
            edge_b: 1,
            x: 1.0,
            y: 1.0,
        })
        .to_string();
        assert!(cross.contains("empaquetado"), "el cruce apunta al empaquetado: {cross}");

        // Ninguna variante puede quedarse sin mensaje: el comodín da uno
        // genérico, pero tiene que decir algo del papel.
        let generic = DesignError::Faces(FaceError::Internal("x")).to_string();
        assert!(generic.contains("papel"), "hasta el caso genérico habla del papel: {generic}");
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

/// Tope de fracturas por llamada. Cada una añade una hoja y vuelve a mirar; el
/// tope está para que un caso patológico falle en vez de crecer sin fin.
pub const MAX_FRACTURES: usize = 16;

/// LA FRACTURA de Lang (§5.2): parte los polígonos activos NO CONVEXOS.
///
/// # Por qué aparece un vértice reflejo
///
/// Medido en los tres casos que fallan —estrella 7 polígonos 0 y 2, estrella 8
/// polígono 1—: el vértice reflejo está SIEMPRE sobre una hoja que cae en el
/// INTERIOR del papel, nunca sobre una del borde. Alrededor de una hoja interior
/// los polígonos activos incidentes se reparten 360°, y basta que los demás
/// sumen menos de 180 para que el que queda pase de 180 y se doble.
///
/// No es «grado 2», que era la sospecha anotada: la estrella 7 tiene TRES
/// polígonos incidentes en sus dos vértices reflejos y se dobla igual. Lo común
/// es la hoja interior, no cuántos vecinos tenga.
///
/// # La construcción
///
/// Lang añade un vértice interno unido por caminos activos, y cuenta cuatro
/// condiciones geométricas contra cuatro grados de libertad. Aquí se planta un
/// STUB colgado de la propia hoja reflejo `r`, con longitud `L` libre, y se le
/// pide un segundo camino activo con otra hoja `u` del mismo polígono:
///
/// ```text
/// |p_s − p_r| = scale·L                      (cuelga de r)
/// |p_s − p_u| = scale·(L + d_T(r, u))        (activo con u: el camino pasa por r)
/// ```
///
/// Restando, `L` desaparece y queda `|p_s − p_u| − |p_s − p_r| = scale·d_T(r,u)`,
/// que es una HIPÉRBOLA de focos `p_r` y `p_u`. Cualquier punto de esa rama
/// sirve y fija `L`; lo que elige cuál es la DIRECCIÓN: el stub tiene que caer
/// dentro del ángulo reflejo para partirlo, así que se lanza por su bisectriz.
///
/// Con la dirección fijada la hipérbola se resuelve en forma cerrada. Con
/// `p_s = p_r + t·d`, `D = |p_r − p_u|` y `c = scale·d_T(r,u)`:
///
/// ```text
/// |p_r + t·d − p_u| = t + c
/// D² + 2t·(d · (p_r − p_u)) + t² = t² + 2ct + c²
/// t = (c² − D²) / (2·(d · (p_r − p_u) − c))
/// ```
///
/// Sirve el `t > 0` que además deje el stub dentro del papel y no viole la
/// condición de árbol con ninguna otra hoja —la construcción solo fuerza las dos
/// igualdades, con `r` y con `u`, así que las desigualdades hay que comprobarlas—.
///
/// # CUATRO caminos activos, no dos
///
/// La versión de dos caminos se escribió, se midió y se descartó: el stub
/// entraba, el vértice reflejo SOBREVIVÍA y el bucle refracturaba el mismo
/// vértice hasta dejar su arista en 0.0019. La razón es topológica —un nodo con
/// dos caminos parte el polígono en 2, y el sector reflejo queda entero dentro
/// de uno—. Con cuatro se parte en cuatro (Lang §5.2, verbatim: «Adding a vertex
/// to the interior of an order-N polygon with four active paths creates four new
/// polygons»), y cada trozo recibe solo una parte del ángulo.
///
/// El sistema 4×4 no tiene forma cerrada y lo resuelve Newton: ver
/// [`newton_stub`]. Se prueban combinaciones de cuatro vértices del polígono
/// sobre cada arista candidata, empezando por la de la propia hoja reflejo, y la
/// semilla es la bisectriz del ángulo reflejo — por donde el stub tiene que
/// entrar para partirlo.
///
/// # Dónde queda, medido
///
/// * **Estrella de 8: reflejos 1 → 0**, polígonos 5 → 8 (uno partido en cuatro,
///   exactamente lo que Lang predice) y las **8 moléculas salen**.
/// * En los cuatro árboles sin vértices reflejos no cambia nada: mismos
///   polígonos, mismas moléculas, ni una hoja de más.
/// * La estrella de 7 tiene DOS vértices reflejos: **el primero se fractura**
///   —su polígono es de 10 lados y hay combinaciones de sobra— y el segundo no.
///   Con el primero partido pasa de 3 de 5 moléculas a **7 de 8**.
///
/// Un reflejo que no sale se SALTA, no aborta: abortar tiraba también las
/// fracturas que sí se podían hacer, y la estrella de 7 se quedaba sin ninguna.
///
/// En total, sobre los seis árboles: **38 de 39 moléculas**.
///
/// # El que no sale, y por qué
///
/// El segundo reflejo de la estrella de 7 está en `x = 1.9998`, a `2·10⁻⁴` del
/// borde del papel, y su polígono es un CUADRILÁTERO: con cuatro vértices solo
/// existe UNA combinación de cuatro, así que no hay dónde elegir. La bisectriz
/// del ángulo reflejo apunta hacia fuera del papel, de modo que ni siquiera
/// sirve de semilla —se prueban además el centroide y los puntos medios hacia
/// cada vértice—.
///
/// Y no es que el método se atasque: **Newton converge siempre** —medido, cero
/// fallos de convergencia—. Lo que pasa es que converge a raíces inalcanzables.
/// Con la única combinación posible hay unas nueve aristas que cumplen la
/// condición de signos de ODS, y sus soluciones caen fuera del papel, violan la
/// condición de árbol con otra hoja —una da `lm = 0.0014` pegada a la hoja
/// vecina— o dejan `dm` fuera de su arista. No hay ninguna alcanzable.
///
/// Descartado por medición: una REJILLA de semillas dentro del polígono, más
/// tres arranques distintos para `lm` y `dm`. No cambia el resultado, así que no
/// se queda: el problema no es la cuenca de convergencia.
///
/// Lang avisa de este caso desde el otro extremo (SoCG 1996 §6.1, verbatim):
/// «**To avoid terminal vertices in the interior of the square** (which give
/// rise to wrapped flaps...), the coordinates of the terminal vertices may be
/// constrained to lie on the boundary of the square». O sea que la alternativa
/// documentada a fracturar es no llegar a tener la hoja ahí: restringir el
/// empaquetado a que las puntas caigan en el borde. Es más barato que la
/// fractura y recorta el espacio de diseños; la fractura es lo general.
pub fn fracture_reflex_vertices(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    paper_size: f64,
    tolerance: f64,
) -> Result<(Tree, Vec<Point2<f64>>), DesignError> {
    let mut edges: Vec<crate::tree::TreeEdge> = tree.edges().to_vec();
    let mut new_positions: Vec<Point2<f64>> = positions.to_vec();
    let mut next_id = tree.node_count();
    // Cuántos reflejos se han intentado y no salieron: se dejan atrás para que
    // uno imposible no bloquee a los demás.
    let mut saltados = 0usize;

    for _ in 0..MAX_FRACTURES {
        let actual = Tree::new(next_id, &edges)
            .map_err(|e| DesignError::Planar(format!("árbol con fracturas inválido: {e}")))?;
        let polys = active_polygons(&actual, &new_positions, scale, paper_size, tolerance)?;
        // TODOS los reflejos, no solo el primero, y el que no salga se SALTA en
        // vez de abortar. Si uno bloquea, abortar tira también las fracturas que
        // sí se podían hacer: medido en la estrella de 7, cuyo primer reflejo se
        // fractura y el segundo no.
        let reflejos = reflex_vertices(&polys, tolerance);
        let Some((poly, k)) = reflejos.into_iter().nth(saltados) else {
            break; // no queda ninguno que no se haya intentado ya
        };
        let n = poly.corners.len();
        let r = poly.nodes[k];
        let p_r = poly.corners[k];

        // CUATRO caminos activos, resueltos por Newton (Lang §6.1). Con dos el
        // stub cae sobre una hipérbola y se resuelve en cerrado, pero un nodo
        // con dos caminos parte el polígono en 2 y el sector reflejo queda
        // entero dentro de uno: está MEDIDO que el vértice reflejo sobrevive y
        // el bucle refractura el mismo vértice hasta dejar su arista en 0.0019.
        //
        // Se prueban combinaciones de cuatro vértices del polígono sobre cada
        // arista candidata del árbol, empezando por la de la propia hoja
        // reflejo. La semilla es la bisectriz del ángulo reflejo, que es por
        // donde el stub tiene que entrar para partirlo.
        // La bisectriz del ángulo REFLEJO apunta hacia donde el ángulo se abre
        // más de 180°, o sea al lado contrario de la bisectriz interior.
        let antes_p = poly.corners[(k + n - 1) % n];
        let despues_p = poly.corners[(k + 1) % n];
        let e1 = (antes_p - p_r.coords).coords.normalize();
        let e2 = (despues_p - p_r.coords).coords.normalize();
        let suma = e1 + e2;
        let d = if suma.norm() <= tolerance {
            Vector2::new(-e1.y, e1.x)
        } else {
            -suma.normalize()
        };

        let candidatas: Vec<(usize, NodeId, NodeId, f64)> = {
            let mut v: Vec<_> = edges
                .iter()
                .enumerate()
                .map(|(idx, e)| (idx, e.a, e.b, e.length))
                .collect();
            // La arista de la hoja reflejo primero: es la que reparte su ángulo.
            v.sort_by_key(|(_, a, b, _)| usize::from(*a != r && *b != r));
            v
        };

        let vertices: Vec<(Point2<f64>, NodeId)> = (0..n)
            .map(|idx| (poly.corners[idx], poly.nodes[idx]))
            .collect();

        let mut encontrado: Option<(usize, Point2<f64>, f64, f64)> = None;
        'busqueda: for (idx_arista, ua, ub, largo_arista) in &candidatas {
            if *largo_arista <= tolerance {
                continue;
            }
            for a in 0..n {
                for b in (a + 1)..n {
                    for c in (b + 1)..n {
                        for e in (c + 1)..n {
                            let cuatro = [
                                vertices[a],
                                vertices[b],
                                vertices[c],
                                vertices[e],
                            ];
                            // VARIAS SEMILLAS, no la bisectriz sola.
                            //
                            // Con Newton el stub no tiene por qué estar sobre la
                            // bisectriz del ángulo reflejo — eso era una
                            // simplificación de la versión de dos caminos, donde
                            // la dirección había que fijarla a mano. Aquí la
                            // posición la determina el sistema y la semilla solo
                            // tiene que caer en la cuenca de convergencia.
                            //
                            // Y la bisectriz sola no basta, medido: en la
                            // estrella de 7 el vértice reflejo está en x=1.9998
                            // con la bisectriz apuntando a (0.87, −0.50), así
                            // que se sale del papel a 2·10⁻⁴ y no hay stub
                            // posible sobre ella. El centroide del polígono y los
                            // puntos medios hacia cada vértice sí lo resuelven.
                            let centro = {
                                let mut acc = Vector2::zeros();
                                for (q, _) in &vertices {
                                    acc += q.coords;
                                }
                                Point2::from(acc / n as f64)
                            };
                            let arranques: Vec<Point2<f64>> = std::iter::once(
                                p_r + d * (largo_arista * 0.5 * scale).max(tolerance),
                            )
                            .chain(std::iter::once(centro))
                            .chain(
                                vertices
                                    .iter()
                                    .map(|(q, _)| Point2::from((q.coords + centro.coords) * 0.5)),
                            )
                            .collect();
                            let Some((p_s, lm, dm)) = arranques.iter().find_map(|q| {
                                newton_stub(
                                    &actual,
                                    &cuatro,
                                    *ua,
                                    *ub,
                                    *largo_arista,
                                    scale,
                                    (q.x, q.y, largo_arista * 0.5, largo_arista * 0.5),
                                    tolerance,
                                )
                            }) else {
                                continue;
                            };
                            if p_s.x < -tolerance
                                || p_s.y < -tolerance
                                || p_s.x > paper_size + tolerance
                                || p_s.y > paper_size + tolerance
                            {
                                continue;
                            }
                            // La CONDICIÓN DE ÁRBOL con todas las demás hojas:
                            // el sistema solo fuerza las cuatro igualdades.
                            let cabe = actual.leaves().iter().enumerate().all(|(li, &hoja)| {
                                let Some(p_j) = new_positions.get(li) else {
                                    return true;
                                };
                                let (Ok(la), Ok(lb)) =
                                    (actual.path_length(hoja, *ua), actual.path_length(hoja, *ub))
                                else {
                                    return false;
                                };
                                let base = if (lb - la - largo_arista).abs() <= tolerance {
                                    la + dm
                                } else {
                                    lb + largo_arista - dm
                                };
                                (p_s - p_j.coords).coords.norm() >= scale * (base + lm) - tolerance
                            });
                            if !cabe {
                                continue;
                            }
                            encontrado = Some((*idx_arista, p_s, lm, dm));
                            break 'busqueda;
                        }
                    }
                }
            }
        }

        let Some((idx_arista, p_s, largo, delta)) = encontrado else {
            saltados += 1;
            continue;
        };
        let arista_r = idx_arista;
        // Partir la arista candidata en el ancla, y colgar de ahí.
        let arista = edges.swap_remove(arista_r);
        let medio = next_id;
        next_id += 1;
        edges.push(crate::tree::TreeEdge::new(arista.a, medio, delta));
        edges.push(crate::tree::TreeEdge::new(medio, arista.b, arista.length - delta));
        edges.push(crate::tree::TreeEdge::new(medio, next_id, largo));
        new_positions.push(p_s);
        next_id += 1;
    }

    let fracturado = Tree::new(next_id, &edges)
        .map_err(|e| DesignError::Planar(format!("árbol con fracturas inválido: {e}")))?;
    Ok((fracturado, new_positions))
}

/// Todos los vértices reflejos, como `(polígono, índice)`.
fn reflex_vertices(
    polys: &[ActivePolygon],
    tolerance: f64,
) -> Vec<(&ActivePolygon, usize)> {
    let mut out = Vec::new();
    for poly in polys {
        let n = poly.corners.len();
        for k in 0..n {
            let a = poly.corners[(k + n - 1) % n];
            let b = poly.corners[k];
            let c = poly.corners[(k + 1) % n];
            let u = b - a;
            let v = c - b;
            let cross = u.x * v.y - u.y * v.x;
            let escala = u.norm() * v.norm();
            if escala > tolerance && cross / escala < -tolerance {
                out.push((poly, k));
            }
        }
    }
    out
}

/// Iteraciones de Newton-Raphson para el stub de la fractura.
pub const MAX_NEWTON_STEPS: usize = 64;

/// El sistema 4×4 de la fractura, resuelto por NEWTON-RAPHSON.
///
/// Lang (SoCG 1996 §6.1, verbatim): «active polygons can be fractured into
/// smaller polygons by adding a stub to the subtree of size, length, and
/// location that create four active paths. In this case, we have four equalities
/// with four unknowns (the x and y coordinates of the new node, the length of
/// the stub, and the distance between the point of attachment and the nearest
/// node), **which may be solved by Newton-Raphson or equivalent algorithm**».
///
/// Nótese el contraste, que Lang subraya: la molécula universal SÍ tiene forma
/// cerrada —el inset sale de una cuadrática—, la fractura NO. Con dos caminos
/// activos el stub cae sobre una hipérbola y eso sí se resuelve en cerrado, pero
/// **dos no bastan**: un nodo con dos caminos parte el polígono en 2 y el sector
/// reflejo queda entero dentro de uno. Con cuatro se parte en 4, y cada trozo
/// recibe solo una parte del ángulo (Lang §5.2: «Adding a vertex to the interior
/// of an order-N polygon with four active paths creates four new polygons»).
///
/// # Las ecuaciones
///
/// Incógnitas `(x, y, lm, dm)`: posición del stub, su longitud, y a qué
/// distancia del nodo `ua` sale de la arista `eab`. Para cada uno de los cuatro
/// vértices `ui` elegidos, la condición de camino activo es
///
/// ```text
/// F_i = scale·(dist_arbol(ui, ancla) + lm) − |ui − um| = 0
/// ```
///
/// y `dist_arbol(ui, ancla)` vale `L(ui,ua) + dm` si `ui` cuelga del lado de
/// `ua`, o `L(ui,ub) + (len − dm)` si cuelga del otro. Ese cambio de signo en
/// `dm` es lo que ODS (A.7) exige que esté representado en las cuatro
/// ecuaciones: sin vértices a ambos lados el stub no reparte nada.
///
/// El jacobiano es inmediato:
///
/// ```text
/// ∂F_i/∂x  = (ui,x − x) / |ui − um|
/// ∂F_i/∂y  = (ui,y − y) / |ui − um|
/// ∂F_i/∂lm = scale
/// ∂F_i/∂dm = ± scale
/// ```
#[allow(clippy::too_many_arguments)]
fn newton_stub(
    tree: &Tree,
    objetivo: &[(Point2<f64>, NodeId)],
    ua: NodeId,
    ub: NodeId,
    largo_arista: f64,
    scale: f64,
    inicial: (f64, f64, f64, f64),
    tolerance: f64,
) -> Option<(Point2<f64>, f64, f64)> {
    // De qué lado de la arista cuelga cada vértice, y su distancia al nodo de
    // ese lado. En un árbol, `ui` está del lado de `ua` exactamente cuando
    // `L(ui,ub) = L(ui,ua) + len`.
    let mut lados: Vec<(f64, f64)> = Vec::with_capacity(objetivo.len());
    for (_, nodo) in objetivo {
        let la = tree.path_length(*nodo, ua).ok()?;
        let lb = tree.path_length(*nodo, ub).ok()?;
        if (lb - la - largo_arista).abs() <= tolerance {
            lados.push((la, 1.0)); // lado de `ua`: la distancia crece con dm
        } else if (la - lb - largo_arista).abs() <= tolerance {
            lados.push((lb + largo_arista, -1.0)); // lado de `ub`
        } else {
            return None; // la arista no está en el camino: combinación inválida
        }
    }
    // ODS A.7: «both signs of dm must be represented among the four equations».
    if !(lados.iter().any(|(_, s)| *s > 0.0) && lados.iter().any(|(_, s)| *s < 0.0)) {
        return None;
    }

    let (mut x, mut y, mut lm, mut dm) = inicial;
    for _ in 0..MAX_NEWTON_STEPS {
        let mut f = [0.0_f64; 4];
        let mut j = [[0.0_f64; 4]; 4];
        for (i, ((p, _), (base, signo))) in objetivo.iter().zip(lados.iter()).enumerate() {
            let dx = p.x - x;
            let dy = p.y - y;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= tolerance {
                return None; // el stub encima de un vértice no es un stub
            }
            f[i] = scale * (base + signo * dm + lm) - dist;
            j[i][0] = dx / dist;
            j[i][1] = dy / dist;
            j[i][2] = scale;
            j[i][3] = scale * signo;
        }
        if f.iter().all(|v| v.abs() <= tolerance) {
            let dentro = dm > tolerance
                && dm < largo_arista - tolerance
                && lm > tolerance
                && x.is_finite()
                && y.is_finite();
            return dentro.then_some((Point2::new(x, y), lm, dm));
        }
        let paso = resolver_4x4(&j, &f)?;
        x -= paso[0];
        y -= paso[1];
        lm -= paso[2];
        dm -= paso[3];
        if !(x.is_finite() && y.is_finite() && lm.is_finite() && dm.is_finite()) {
            return None;
        }
    }
    None
}

/// Eliminación gaussiana con pivoteo parcial para el paso de Newton.
fn resolver_4x4(a: &[[f64; 4]; 4], b: &[f64; 4]) -> Option<[f64; 4]> {
    let mut m = [[0.0_f64; 5]; 4];
    for i in 0..4 {
        m[i][..4].copy_from_slice(&a[i]);
        m[i][4] = b[i];
    }
    for col in 0..4 {
        let pivote = (col..4).max_by(|&r, &s| m[r][col].abs().total_cmp(&m[s][col].abs()))?;
        if m[pivote][col].abs() < 1e-12 {
            return None; // jacobiano singular: esa combinación no determina nada
        }
        m.swap(col, pivote);
        for fila in (col + 1)..4 {
            let factor = m[fila][col] / m[col][col];
            let (arriba, abajo) = m.split_at_mut(fila);
            for (destino, origen) in abajo[0]
                .iter_mut()
                .zip(arriba[col].iter())
                .skip(col)
            {
                *destino -= factor * origen;
            }
        }
    }
    let mut x = [0.0_f64; 4];
    for fila in (0..4).rev() {
        let mut suma = m[fila][4];
        for k in (fila + 1)..4 {
            suma -= m[fila][k] * x[k];
        }
        x[fila] = suma / m[fila][fila];
    }
    Some(x)
}
