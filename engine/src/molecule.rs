//! Molécula de Lang: de un POLÍGONO ACTIVO a un CREASE PATTERN (Fase 5.5, ver
//! `docs/plan.md`).
//!
//! Es el tercer eslabón del camino de TreeMaker — `árbol → empaquetado →
//! MOLÉCULA → crease pattern` — y el único que produce creases de verdad. La
//! Fase 5.3 ([`crate::tree`]) da el árbol y sus caminos activos; la 5.4 dará el
//! empaquetado que los tensa; aquí el polígono cuya frontera son esos caminos
//! se rellena con los pliegues que lo colapsan en una base uniaxial.
//!
//! Fuente primaria de todo este módulo: Robert J. Lang, "A Computational
//! Algorithm for Origami Design", *Proceedings of the 12th Annual ACM Symposium
//! on Computational Geometry* (SoCG '96), 1996, pp. 98–105, §4 y §5.
//!
//! # QUÉ ENTREGA ESTE MÓDULO, Y QUÉ NO
//!
//! Entrega DOS cosas distintas, y la separación es el diseño entero:
//!
//! 1. [`active_polygon_check`] certifica la HIPÓTESIS del Teorema 4 de Lang
//!    sobre un polígono de CUALQUIER número de lados: que es un polígono activo
//!    convexo coherente con su subárbol. No construye nada.
//! 2. [`rabbit_ear_molecule`] entrega la CONCLUSIÓN — el crease pattern — y
//!    SOLO para el TRIÁNGULO.
//!
//! El nombre `rabbit_ear_molecule` dice "triángulo" a propósito, y no
//! `universal_molecule`. La molécula universal de Lang cubre todo polígono
//! convexo; este módulo cubre el caso de tres lados. Llamarlo universal sería
//! prometer lo que no cumple, que es el bug de diseño que este proyecto no se
//! permite (lección de la Fase 4.2; misma disciplina que
//! `flat_fold::local_flat_foldability_check`, que lleva `local` porque certifica
//! VÉRTICES y no PATRONES, y que `tree::tree_condition_check`, que no se llama
//! `is_packable` porque certifica DESIGUALDADES y no plegabilidad).
//!
//! # Por qué se para en el triángulo: la barrera es de la LITERATURA, no de las ganas
//!
//! La geometría de la molécula universal para polígonos de orden superior es
//! accesible (ver "El siguiente escalón", abajo). Lo que NO existe es el otro
//! ingrediente que un `CreasePattern` necesita: la ASIGNACIÓN montaña/valle.
//! Lang lo dice él mismo, §5.3, literal:
//!
//! > "a complete algorithm for crease assignment is still not yet known. As a
//! > practical matter, I find that once I know the location of all of the
//! > creases, I can find a valid crease assignment by empirical means."
//!
//! Y sobre la familia de perpendiculares a los caminos activos, §5.3:
//!
//! > "Most of these creases are in fact uncreased; however, some also become
//! > mountain and/or valley folds. The assignment of these remaining creases
//! > depends upon the specific configuration chosen for the flaps of the base.
//! > If a flap is turned one way, some creases will be valley, others will be
//! > mountain, and some will be uncreased; turn the flap the other way, and the
//! > assignments change."
//!
//! En el fondo está Bern y Hayes ("The Complexity of Flat Origami", SODA '96):
//! decidir si un crease pattern admite asignación plano-plegable es NP-completo
//! — el mismo teorema por el que `flat_fold` lleva `local` en el nombre.
//!
//! El TRIÁNGULO se libra de esa barrera porque su asignación no hay que
//! buscarla: es clásica, cerrada y verificable a mano (Lang, §5.1: *"The
//! bisectors form mountain folds and the perpendiculars from the intersection of
//! the bisectors to the three edges become valley folds"*). Por eso este módulo
//! entrega el triángulo con un `CreasePattern` completo y CERTIFICADO, y no
//! entrega el cuadrilátero con una asignación inventada. Un módulo pequeño que
//! dice la verdad vale más que uno grande que miente.
//!
//! # La rabbit ear, y por qué es exactamente esto
//!
//! Sea un triángulo `A, B, C` cuyos tres lados son caminos activos del subárbol.
//! El crease pattern es:
//!
//! * las tres bisectrices `A→I`, `B→I`, `C→I`, concurrentes en el INCENTRO `I`,
//!   que son MONTAÑAS;
//! * UNA perpendicular `I→P` desde el incentro a uno de los tres lados (la
//!   "oreja"), que es VALLE.
//!
//! Lang describe las TRES perpendiculares; pero las tres a la vez darían grado 6
//! en `I` con 3 montañas y 3 valles, y eso incumple Maekawa (`|3 − 3| = 0 ≠ 2`).
//! No es una errata suya: es exactamente el "most of these creases are in fact
//! uncreased" de §5.3. De las tres perpendiculares de la familia, UNA se pliega
//! (la oreja) y DOS quedan sin plegar, y cuál es cuál es la libertad de
//! orientación de las solapas. Este módulo hace esa libertad EXPLÍCITA en el
//! parámetro `ear_edge` en vez de elegir en silencio, y no emite las dos
//! perpendiculares sin plegar: una línea sin plegar no es una crease.
//!
//! ## La aritmética, verificada a mano
//!
//! Con ángulos interiores `α, β, γ` en `A, B, C`, los cuatro sectores alrededor
//! de `I` cuando la oreja cae en el lado `AB` (en orden cíclico `A, P, B, C`)
//! son:
//!
//! ```text
//!     ∠(IA, IP) = π/2 − α/2        ∠(IP, IB) = π/2 − β/2
//!     ∠(IB, IC) = π/2 + α/2        ∠(IC, IA) = π/2 + β/2
//! ```
//!
//! porque `IP ⟂ AB` y el triángulo `A I P` tiene ángulos `α/2`, `π/2` y
//! `π/2 − α/2`. Suman `2π` ✓. Y la suma alternada de Kawasaki:
//!
//! ```text
//!     (π/2 − α/2) − (π/2 − β/2) + (π/2 + α/2) − (π/2 + β/2) = 0   ✓
//! ```
//!
//! Kawasaki se cumple EXACTAMENTE, y para las tres elecciones de oreja (el
//! argumento es simétrico). Maekawa: grado 4 con 3 montañas y 1 valle,
//! `|3 − 1| = 2` ✓. El sector mínimo estricto está delimitado por la oreja y una
//! bisectriz, que tienen asignación DISTINTA, así que Big-Little-Big también ✓.
//! `molecule_test.rs` comprueba estas cuentas contra el módulo con el triángulo
//! 3-4-5, y las contrasta además con los validadores independientes del engine.
//!
//! # El ORÁCULO: por qué este módulo no se valida a sí mismo
//!
//! El crease pattern que sale de aquí se comprueba con
//! [`crate::kawasaki::kawasaki_check`], [`crate::maekawa::maekawa_check`] y
//! [`crate::flat_fold::local_flat_foldability_check`] — código escrito por otras
//! fases, con sus propios oráculos, que no sabe nada de moléculas. Que un CP
//! generado aquí satisfaga Kawasaki en todos sus vértices interiores es un
//! oráculo REAL: no hay nada reimplementado contra lo que compararse. Si la
//! molécula miente, esos tres lo cazan.
//!
//! # Relación con la Fase 5.2 (y qué NO se duplica)
//!
//! El polígono reducido de Lang (§5.1: *"we inset the boundary of the polygon by
//! a distance h"*) es un offset UNIFORME: todas las aristas se mueven `h`, y los
//! vértices viajan por las bisectrices. Es decir, para un polígono convexo es
//! EXACTAMENTE `skeleton::offset_at(polygon, h)`, y el esqueleto de la 5.2 es su
//! andamio ya construido y ya probado. Lo que la molécula añade no es el offset:
//! es la REDUCCIÓN DEL ÁRBOL, la ecuación (3) de Lang,
//!
//! ```text
//!     l'_ij = l_ij − h · (cot γ_i + cot γ_j)
//! ```
//!
//! con `γ_i` el ángulo entre la bisectriz de la esquina `i` y su lado adyacente
//! (o sea `α_i/2`). Este módulo no reimplementa ni el offset ni el esqueleto ni
//! la aritmética del árbol: consume [`crate::tree`] para la hipótesis y
//! [`crate::planar::planarize_with_border`] para construir el `CreasePattern`.
//!
//! En el triángulo la reducción se cierra sola y no hace falta simularla, y ese
//! es el motivo por el que la rabbit ear es exacta. Con la identidad
//! `cot(α_i/2) = (s − a_i)/r = l_i/r` (tangente e inradio), la ecuación (3) da
//! `l'_ij = l_ij · (1 − h/r)`: los tres lados reducidos se anulan A LA VEZ en
//! `h = r`, el polígono reducido se evapora en el incentro y no hay recursión.
//! Lang, §5.1: *"If a polygon (active or reduced) has three sides ... the three
//! bisectors intersect at a point, and the polygon's reduced polygon evaporates
//! to a point, completing the desired crease pattern."*
//!
//! # CONVEXIDAD: comprobada, citada, y no negociable
//!
//! La molécula universal exige un polígono CONVEXO. Bowers y Streinu ("Lang's
//! Universal Molecule algorithm", *Annals of Mathematics and Artificial
//! Intelligence* 74(3), 2015, pp. 371–400) describen el algoritmo como uno que
//! *"computes a crease pattern of a convex polygonal region, starting with a
//! compatible metric tree"*. Cuando el polígono activo NO es convexo, Lang no
//! aplica la molécula: lo FRACTURA añadiendo un stub al subárbol (§5.2, *fracture
//! algorithm*), que es otro algoritmo con sus propias condiciones y no está aquí.
//! (La extensión a polígonos no convexos existe — Bowers y Streinu, "Geodesic
//! Universal Molecules" — y también es otro algoritmo.)
//!
//! Por eso [`active_polygon_check`] rechaza lo no convexo en vez de intentarlo:
//! un polígono cóncavo no es un caso difícil de esta construcción, es un caso de
//! OTRA.
//!
//! # El árbol es la HIPÓTESIS, no la geometría
//!
//! Decisión de diseño que conviene tener a la vista: el subárbol NO alimenta la
//! geometría de la rabbit ear. El incentro y la oreja se calculan del POLÍGONO
//! (incentro por la fórmula estándar, oreja por proyección ortogonal), y el árbol
//! solo se usa para CERTIFICAR que el polígono es activo.
//!
//! No es dejadez: es que en un polígono activo el árbol ya está en la geometría.
//! Las longitudes tangentes del triángulo (`(|AB| + |CA| − |BC|) / 2` desde `A`)
//! son exactamente las distancias del árbol a la MEDIANA de los tres nodos, que
//! es la identidad clásica `d(u, m) = (l_uv + l_uw − l_vw) / 2`. Y hacerlo así
//! tiene una consecuencia que sí importa: como la perpendicularidad y las
//! bisectrices salen de la geometría real y no de longitudes del árbol que solo
//! coinciden con ella DENTRO DE `tolerance`, Kawasaki se cumple con precisión de
//! `f64` (~1e-16 rad) y no con precisión de `tolerance`. Derivar el incentro de
//! las longitudes del árbol degradaría el residuo de Kawasaki hasta la
//! tolerancia de coherencia, que es del orden de 1e-9. La hipótesis se comprueba
//! con tolerancia; la construcción, no.
//!
//! # Determinismo
//!
//! Misma entrada → misma salida BIT A BIT, y la garantía llega a la ARITMÉTICA,
//! no solo al orden de la salida (lección de la Fase 5.1c, `docs/plan.md`).
//!
//! El punto de fuga concreto aquí es el INCENTRO, que es una suma de tres
//! términos ponderados: `a·pA + b·pB + c·pC`. Como `x + y + z` no es asociativo
//! en f64, sumarlos en el orden de la lista de entrada haría que ROTAR los
//! vértices del polígono (`[A,B,C]` → `[B,C,A]`, que es el MISMO polígono activo)
//! moviera el incentro unos ULPs. Por eso [`incenter`] ordena los tres términos
//! por la posición del vértice (`total_cmp` lexicográfico) ANTES de sumarlos, y
//! ordena también los tres pesos antes de sumar el denominador: mismo truco y
//! mismo motivo que `tree::path_length`. El resultado pasa a ser función solo del
//! CONJUNTO de vértices, que es lo que un polígono es.
//!
//! Lo demás ya es invariante por construcción: el peso de un vértice es la
//! longitud del lado opuesto, que se mide siempre sobre el mismo par ordenado; y
//! `planar` ordena los vértices del CP por posición, no por orden de llegada.
//! `molecule_test.rs` lo verifica rotando la entrada y comparando bit a bit.
//!
//! # Límites declarados
//!
//! 1. SOLO TRIÁNGULOS para el crease pattern. Un polígono activo convexo de 4 o
//!    más lados es válido para [`active_polygon_check`] y se rechaza con
//!    [`MoleculeError::NotATriangle`] en [`rabbit_ear_molecule`]. El límite está
//!    en el nombre, en el tipo y en el error.
//! 2. La molécula de UN polígono, aislada. La frontera del CP que sale de aquí es
//!    `Border`. En un empaquetado real un camino activo entre dos polígonos
//!    activos es un VALLE, no un borde (Lang, §5.3); coser moléculas vecinas es
//!    trabajo de quien las una, y este módulo no lo hace ni lo promete.
//! 3. Sin ríos, sin fractura, sin polígonos no convexos, sin agujeros.
//! 4. La elección de oreja (`ear_edge`) es del llamador. Las tres son válidas y
//!    este módulo no sabe cuál conviene: eso depende de la orientación deseada de
//!    las solapas, que es información que vive fuera de un polígono aislado.
//!
//! # El siguiente escalón
//!
//! Para el cuadrilátero convexo hace falta, además de la geometría (que es
//! `skeleton::offset_at` más la ecuación (3) para encontrar el `h` máximo y el
//! evento que lo detiene), resolver la asignación de las cuatro moléculas de la
//! figura 7 de Lang (Husimi, Maekawa, triángulo inscrito y gusset quad). Es
//! derivable a mano caso por caso, como se ha hecho aquí con la rabbit ear, pero
//! son cuatro derivaciones distintas y la familia de perpendiculares deja de ser
//! una sola oreja. El escalón siguiente NO es "generalizar el bucle": es
//! demostrar cuatro asignaciones.

use crate::cp::CreasePattern;
use crate::planar::{planarize_with_border, PlanarError, Segment};
use crate::tree::{NodeId, Tree, TreeError};
use nalgebra::{Point2, Vector2};
use std::cmp::Ordering;
use thiserror::Error;

// ---------------------------------------------------------------------------
// Constantes numéricas
// ---------------------------------------------------------------------------

/// Tolerancia RELATIVA (× extensión del polígono) por defecto para decidir si un
/// camino de la frontera está ACTIVO.
///
/// Es la misma pregunta y el mismo valor que `skeleton::EVENT_RELATIVE_EPSILON`,
/// y por el mismo motivo: aquí se compara `|p_i − p_j|` (una raíz cuadrada)
/// contra `scale · pathLength` (un producto sobre una suma de longitudes del
/// árbol), o sea dos cadenas aritméticas distintas que en el óptimo del
/// empaquetado de la 5.4 solo coincidirán a nivel de redondeo acumulado. 1e-12
/// (el `planar::RELATIVE_EPSILON`) es la pregunta EQUIVOCADA: aquella cuantiza
/// coordenadas que el usuario dibujó; esta decide si dos cantidades CALCULADAS
/// por caminos distintos son la misma.
///
/// Es además la tolerancia con la que el engine ya valida aguas abajo (Kawasaki,
/// plano-plegabilidad local): un desajuste más fino que esto no es distinguible
/// por nada de lo que este repo hace después.
pub const ACTIVE_RELATIVE_EPSILON: f64 = 1e-9;

/// Cota de |coordenada| / extensión: protege de polígonos desproporcionadamente
/// lejos del origen, donde la cancelación catastrófica destruiría la geometría.
/// Misma cota y mismo motivo que `skeleton::MAX_OFFSET_RATIO` y
/// `planar::MAX_OFFSET_RATIO`.
const MAX_OFFSET_RATIO: f64 = 1e6;

/// Umbral de giro (producto vectorial normalizado por las dos longitudes, o sea
/// `|sin θ|`) bajo el cual una esquina no se considera un giro estricto. Mismo
/// criterio y mismo valor que `planar::PARALLEL_SIN_EPS` y su gemelo de
/// `skeleton`: por debajo de este ángulo la esquina está tan mal condicionada que
/// afirmar de qué lado gira no significa nada.
const TURN_SIN_EPS: f64 = 1e-12;

// ---------------------------------------------------------------------------
// Errores
// ---------------------------------------------------------------------------

/// Motivos por los que un polígono no admite molécula.
///
/// Cada variante nombra la CAUSA, no el síntoma, y localiza al culpable por su
/// índice EN LA ENTRADA (mismo criterio que `planar`, `skeleton` y `tree`). Las
/// variantes de camino llevan los números para EXPLICAR — cuánto falta y dónde —
/// igual que `PathViolation` o `KawasakiViolation`: un optimizador de la 5.4
/// necesita el residuo, no un booleano.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum MoleculeError {
    #[error("un polígono necesita al menos 3 vértices, se recibieron {0}")]
    TooFewVertices(usize),
    #[error(
        "se recibieron {polygon} vértices y {nodes} nodos: cada vértice del \
         polígono activo es un nodo terminal del subárbol, así que debe haber \
         exactamente uno por vértice"
    )]
    NodeCountMismatch { polygon: usize, nodes: usize },
    #[error("el vértice {vertex} tiene coordenadas no finitas")]
    NonFiniteCoordinate { vertex: usize },
    #[error("el polígono está desproporcionadamente lejos del origen")]
    FarFromOrigin,
    #[error("polígono degenerado: extensión o área nula")]
    Degenerate,
    #[error("la arista {edge} es degenerada (longitud menor que la tolerancia)")]
    DegenerateEdge { edge: usize },
    #[error("el polígono debe estar en orden antihorario (CCW); se recibió horario")]
    NotCounterClockwise,
    #[error(
        "el vértice {vertex} no es un giro a la izquierda estricto (|sin θ| con \
         signo = {turn}): la molécula universal exige un polígono ESTRICTAMENTE \
         CONVEXO. Un vértice reflejo (giro negativo) no es un caso difícil de esta \
         construcción, es un caso de otra: Lang FRACTURA los polígonos no convexos \
         (§5.2). Un vértice de 180° (giro nulo) no es una esquina y no define \
         bisectriz"
    )]
    NotConvex { vertex: usize, turn: f64 },
    #[error(
        "el polígono da {turns} vueltas sobre sí mismo (giro total {turning} rad, \
         se esperaba 2π): todos sus vértices giran a la izquierda pero el recorrido \
         se cierra más de una vez, así que no es simple"
    )]
    WindsMoreThanOnce { turns: usize, turning: f64 },
    #[error("el nodo {node} del vértice {vertex} no existe en el árbol")]
    UnknownNode { vertex: usize, node: NodeId },
    #[error(
        "los vértices {vertex} y {other} apuntan al mismo nodo {node}: cada vértice \
         del polígono activo es un nodo terminal DISTINTO del subárbol"
    )]
    RepeatedNode {
        vertex: usize,
        other: usize,
        node: NodeId,
    },
    #[error("escala inválida ({0}): debe ser finita y > 0")]
    InvalidScale(f64),
    #[error("tolerancia inválida ({0}): debe ser finita y >= 0")]
    InvalidTolerance(f64),
    #[error(
        "el lado {edge} (vértices {vertex}–{next}, nodos {a}–{b}) NO es un camino \
         activo: mide {paper_distance} y el camino en el árbol exige {required}, \
         una diferencia de {residual}. La frontera de un polígono activo está \
         formada EXCLUSIVAMENTE por caminos activos (Lang, §4-§5.1); un lado con \
         holgura significa que este polígono no es el que el empaquetado tensó"
    )]
    BoundaryPathNotActive {
        edge: usize,
        vertex: usize,
        next: usize,
        a: NodeId,
        b: NodeId,
        paper_distance: f64,
        required: f64,
        /// `|paper_distance − required|`, mayor que la tolerancia. Positivo en
        /// ambos sentidos: el lado puede quedarse corto (viola la condición de
        /// árbol) o sobrar (tiene holgura y no está tenso).
        residual: f64,
    },
    #[error(
        "la diagonal {vertex}–{other} (nodos {a}–{b}) incumple la condición de \
         árbol: mide {paper_distance} y el camino en el árbol exige al menos \
         {required}, le faltan {residual}"
    )]
    InteriorPathViolated {
        vertex: usize,
        other: usize,
        a: NodeId,
        b: NodeId,
        paper_distance: f64,
        required: f64,
        residual: f64,
    },
    #[error(
        "el polígono activo tiene {sides} lados y este módulo solo construye la \
         molécula del TRIÁNGULO (rabbit ear). No es un límite de la teoría sino de \
         lo que aquí se puede CERTIFICAR: la geometría de la molécula universal se \
         generaliza, pero la asignación montaña/valle no — Lang, §5.3: \"a complete \
         algorithm for crease assignment is still not yet known\""
    )]
    NotATriangle { sides: usize },
    #[error("la arista de oreja {ear_edge} no existe: el polígono tiene {sides} lados (0..{sides})")]
    EarEdgeOutOfRange { ear_edge: usize, sides: usize },
    #[error("el árbol rechazó una consulta: {0}")]
    Tree(#[from] TreeError),
    #[error("la planarización del crease pattern falló: {0}")]
    Planar(String),
    #[error("inconsistencia interna de la molécula: {0}")]
    Internal(&'static str),
}

impl From<PlanarError> for MoleculeError {
    fn from(e: PlanarError) -> Self {
        // `PlanarError` no es `Clone` ni `PartialEq` (lleva un `serde_json::Error`
        // por dentro de su árbol de conversiones), y `MoleculeError` sí quiere
        // serlo para que los tests puedan compararlo. Se conserva el mensaje, que
        // es lo que explica el problema; el tipo no aporta aquí, porque un
        // `PlanarError` desde este módulo solo puede ser un bug NUESTRO: los
        // segmentos que se le pasan a `planar` los construye este módulo, no el
        // usuario.
        MoleculeError::Planar(e.to_string())
    }
}

// ---------------------------------------------------------------------------
// La hipótesis: el polígono activo
// ---------------------------------------------------------------------------

/// Certifica que `polygon` es un POLÍGONO ACTIVO CONVEXO coherente con el
/// subárbol: la hipótesis exacta del Teorema 4 de Lang.
///
/// `Ok(())` significa EXACTAMENTE estas cuatro cosas y ninguna más:
///
/// 1. El polígono es geométricamente utilizable: al menos 3 vértices, finitos,
///    sin aristas degeneradas y con área no nula.
/// 2. Está en orden ANTIHORARIO (CCW) y es ESTRICTAMENTE CONVEXO. La convexidad
///    no es una comodidad de implementación: es la hipótesis del algoritmo (ver
///    la sección de convexidad del módulo, con la cita de Bowers y Streinu).
/// 3. Cada `nodes[i]` es un nodo DISTINTO y existente del árbol.
/// 4. Es ACTIVO: cada LADO cumple `|p_i − p_{i+1}| = scale · pathLength(u_i,
///    u_{i+1})` con IGUALDAD (dentro de `tolerance`) — que es la definición de
///    Lang (§4: *"an active path is a path between two terminal vertices whose
///    length is equal to the sum of the lengths of the edges connecting the two
///    corresponding terminal nodes"*) — y cada DIAGONAL cumple la desigualdad
///    `|p_i − p_j| ≥ scale · pathLength(u_i, u_j)`.
///
/// NO significa que exista la molécula, ni que este módulo sepa construirla (solo
/// sabe el triángulo), ni que el polígono se pliegue. Certifica la HIPÓTESIS; la
/// conclusión la entrega [`rabbit_ear_molecule`], y solo para tres lados. Por eso
/// esta función se llama `..._check` y no `is_foldable`.
///
/// # Por qué los LADOS con igualdad y las DIAGONALES con desigualdad
///
/// No son dos reglas: son la misma. Un polígono activo es, por definición, una
/// región cuya FRONTERA está formada exclusivamente por caminos activos. Que una
/// diagonal esté además activa no es un error — es justo el evento que en la
/// molécula universal PARTE el polígono en dos (Lang, §5.1) — así que aquí se
/// acepta: la diagonal solo tiene que cumplir la condición de árbol, que es
/// necesaria siempre (Lang, Teorema 2). Un LADO con holgura, en cambio, sí es un
/// error: significa que el polígono que llega no es el que el empaquetado tensó.
///
/// # Por qué la convexidad basta para la simplicidad
///
/// No hay comprobación de auto-intersección por pares como en
/// `skeleton::check_simple`, y no hace falta: por el teorema del giro de las
/// tangentes, un polígono cerrado cuyos giros son TODOS estrictamente a la
/// izquierda tiene giro total `2πk` con `k ≥ 1`, y es simple y convexo si y solo
/// si `k = 1`. Como cada ángulo exterior cae en `(0, π)`, comprobar el giro total
/// distingue `k = 1` (2π) de `k ≥ 2` (≥ 4π) con un margen enorme y sin necesidad
/// de ninguna tolerancia inventada. Es más barato que O(n²) y, sobre todo, es una
/// DEMOSTRACIÓN en vez de una batería de casos.
///
/// # Parámetros
///
/// * `polygon`: vértices en orden CCW. Cada uno es un vértice terminal del
///   crease pattern.
/// * `nodes`: el nodo del árbol de cada vértice, en el MISMO orden.
/// * `scale`: el factor `s` de Lang — el mismo que maximiza `tree::max_scale`.
///   Finito y `> 0`.
/// * `tolerance`: ABSOLUTA y en unidades de PAPEL (las mismas que `polygon`),
///   porque es contra `|p_i − p_j|` contra lo que se compara. Misma convención
///   que `tree::tree_condition_check`. Ver [`ACTIVE_RELATIVE_EPSILON`] para el
///   valor recomendado (relativo a la extensión del polígono).
///
/// # Garantías
///
/// Determinista y sin panic para NINGUNA entrada.
pub fn active_polygon_check(
    polygon: &[Point2<f64>],
    tree: &Tree,
    nodes: &[NodeId],
    scale: f64,
    tolerance: f64,
) -> Result<(), MoleculeError> {
    check_geometry(polygon)?;
    check_nodes(polygon, tree, nodes)?;
    if !scale.is_finite() || scale <= 0.0 {
        return Err(MoleculeError::InvalidScale(scale));
    }
    if !tolerance.is_finite() || tolerance < 0.0 {
        return Err(MoleculeError::InvalidTolerance(tolerance));
    }
    check_active(polygon, tree, nodes, scale, tolerance)
}

/// Geometría pura: finitud, escala, aristas, área, orientación y convexidad.
fn check_geometry(polygon: &[Point2<f64>]) -> Result<(), MoleculeError> {
    let n = polygon.len();
    if n < 3 {
        return Err(MoleculeError::TooFewVertices(n));
    }
    let (mut lo, mut hi) = (
        Point2::new(f64::INFINITY, f64::INFINITY),
        Point2::new(f64::NEG_INFINITY, f64::NEG_INFINITY),
    );
    let mut far = 0.0_f64;
    for (i, p) in polygon.iter().enumerate() {
        if !p.x.is_finite() || !p.y.is_finite() {
            return Err(MoleculeError::NonFiniteCoordinate { vertex: i });
        }
        lo = Point2::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = Point2::new(hi.x.max(p.x), hi.y.max(p.y));
        far = far.max(p.x.abs()).max(p.y.abs());
    }
    // La ESCALA del problema es la extensión del polígono: de ella derivan las
    // tolerancias absolutas. Misma convención que `planar` y `skeleton`.
    let extent = (hi.x - lo.x).max(hi.y - lo.y);
    if !extent.is_finite() || extent <= 0.0 {
        return Err(MoleculeError::Degenerate);
    }
    if far > extent * MAX_OFFSET_RATIO {
        return Err(MoleculeError::FarFromOrigin);
    }
    let eps = extent * crate::planar::RELATIVE_EPSILON;

    for i in 0..n {
        let d = polygon[(i + 1) % n] - polygon[i];
        if d.norm() <= eps {
            return Err(MoleculeError::DegenerateEdge { edge: i });
        }
    }

    // Área con signo ANTES que la convexidad: un polígono horario convexo debe
    // decir "estás en horario", no "tu primer vértice gira mal". El error tiene
    // que nombrar la causa que el llamador puede arreglar.
    let area2 = shoelace2(polygon);
    if area2.abs() <= eps * extent {
        return Err(MoleculeError::Degenerate);
    }
    if area2 < 0.0 {
        return Err(MoleculeError::NotCounterClockwise);
    }

    check_convex(polygon)
}

/// Convexidad estricta + giro total 2π. Ver la nota "Por qué la convexidad basta
/// para la simplicidad" de [`active_polygon_check`].
fn check_convex(polygon: &[Point2<f64>]) -> Result<(), MoleculeError> {
    let n = polygon.len();
    let mut turning = 0.0_f64;
    for i in 0..n {
        let incoming = polygon[i] - polygon[(i + n - 1) % n];
        let outgoing = polygon[(i + 1) % n] - polygon[i];
        // Se normaliza por las dos longitudes para que el criterio sea el SENO
        // del ángulo de giro y no un área: sin eso, el umbral dependería de la
        // escala de las aristas y un polígono grande pasaría por convexo con
        // esquinas que uno pequeño rechaza.
        let scale = incoming.norm() * outgoing.norm();
        if scale <= 0.0 {
            return Err(MoleculeError::Internal(
                "arista de longitud nula tras la validación de aristas",
            ));
        }
        let turn = cross2(&incoming, &outgoing) / scale;
        if turn <= TURN_SIN_EPS {
            return Err(MoleculeError::NotConvex { vertex: i, turn });
        }
        turning += cross2(&incoming, &outgoing).atan2(incoming.dot(&outgoing));
    }
    // Todos los giros son estrictamente a la izquierda, luego el giro total es
    // 2πk con k >= 1 y cada ángulo exterior cae en (0, π). El corte en 3π separa
    // k = 1 (2π) de k >= 2 (>= 4π) con margen de sobra: no es una tolerancia
    // ajustada a ojo, es la mitad del hueco entre dos casos discretos.
    use std::f64::consts::PI;
    if turning >= 3.0 * PI {
        let turns = (turning / (2.0 * PI)).round().max(2.0);
        return Err(MoleculeError::WindsMoreThanOnce {
            // El cast satura en Rust; `turning` está acotado por el número de
            // vértices (cada ángulo exterior es < π), así que nunca se acerca al
            // límite de usize.
            turns: turns as usize,
            turning,
        });
    }
    Ok(())
}

/// Los nodos: cardinalidad, existencia y unicidad.
fn check_nodes(
    polygon: &[Point2<f64>],
    tree: &Tree,
    nodes: &[NodeId],
) -> Result<(), MoleculeError> {
    if nodes.len() != polygon.len() {
        return Err(MoleculeError::NodeCountMismatch {
            polygon: polygon.len(),
            nodes: nodes.len(),
        });
    }
    for (i, &u) in nodes.iter().enumerate() {
        if tree.degree(u).is_none() {
            return Err(MoleculeError::UnknownNode {
                vertex: i,
                node: u,
            });
        }
        // O(n²) por pares, como `tree::new` con las aristas paralelas: a la
        // escala de estos polígonos (Lang: "polygons above order-6 are rare in
        // practice") es irrelevante, y da el par CULPABLE en vez de un "hay un
        // duplicado por ahí".
        for (j, &v) in nodes.iter().enumerate().take(i) {
            if u == v {
                return Err(MoleculeError::RepeatedNode {
                    vertex: i,
                    other: j,
                    node: u,
                });
            }
        }
    }
    Ok(())
}

/// La condición de actividad: lados con igualdad, diagonales con desigualdad.
fn check_active(
    polygon: &[Point2<f64>],
    tree: &Tree,
    nodes: &[NodeId],
    scale: f64,
    tolerance: f64,
) -> Result<(), MoleculeError> {
    let n = polygon.len();
    for i in 0..n {
        for j in (i + 1)..n {
            let paper_distance = (polygon[j] - polygon[i]).norm();
            let required = scale * tree.path_length(nodes[i], nodes[j])?;
            let slack = paper_distance - required;
            // Un lado es un par ADYACENTE en el ciclo: (i, i+1), y también
            // (0, n-1), que es la arista n-1.
            let edge = if j == i + 1 {
                Some(i)
            } else if i == 0 && j == n - 1 {
                Some(n - 1)
            } else {
                None
            };
            match edge {
                Some(edge) => {
                    if slack.abs() > tolerance {
                        return Err(MoleculeError::BoundaryPathNotActive {
                            edge,
                            vertex: i,
                            next: j,
                            a: nodes[i],
                            b: nodes[j],
                            paper_distance,
                            required,
                            residual: slack.abs(),
                        });
                    }
                }
                None => {
                    if slack < -tolerance {
                        return Err(MoleculeError::InteriorPathViolated {
                            vertex: i,
                            other: j,
                            a: nodes[i],
                            b: nodes[j],
                            paper_distance,
                            required,
                            residual: -slack,
                        });
                    }
                }
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// La conclusión: la rabbit ear del triángulo
// ---------------------------------------------------------------------------

/// Construye la molécula RABBIT EAR de un polígono activo TRIANGULAR: el crease
/// pattern que lo colapsa en una base uniaxial de tres solapas.
///
/// Es el caso `n = 3` de la molécula universal de Lang (§5.1), y el único que
/// este módulo entrega — ver "Por qué se para en el triángulo" en la
/// documentación del módulo: la barrera es que no existe algoritmo conocido de
/// asignación montaña/valle para el caso general, no la geometría.
///
/// # El crease pattern que sale
///
/// Cinco vértices y ocho aristas:
///
/// * el INCENTRO `I`, único vértice interior, de grado 4;
/// * los tres vértices del triángulo y el pie `P` de la oreja, todos de borde;
/// * tres MONTAÑAS `A→I`, `B→I`, `C→I` (las bisectrices);
/// * un VALLE `I→P` (la oreja, perpendicular al lado `ear_edge`);
/// * las cuatro aristas de borde, que son el triángulo partido en `P`.
///
/// Las otras dos perpendiculares de la familia de Lang quedan SIN PLEGAR y no se
/// emiten: una línea sin plegar no es una crease. Ver la discusión de Maekawa en
/// la documentación del módulo.
///
/// # Garantías, y quién las comprueba
///
/// El CP que sale satisface Kawasaki, Maekawa y plano-plegabilidad LOCAL en su
/// vértice interior. No lo decide este módulo: lo comprueban
/// `kawasaki::kawasaki_check`, `maekawa::maekawa_check` y
/// `flat_fold::local_flat_foldability_check` sobre la salida, en
/// `molecule_test.rs`. La aritmética está además verificada a mano en la
/// documentación del módulo y en el test del triángulo 3-4-5.
///
/// Lo que NO se certifica: que el CP pliegue plano GLOBALMENTE (es NP-completo,
/// Bern y Hayes; `flat_fold` lleva `local` en el nombre por lo mismo) ni que la
/// base plegada sea la del subárbol. Lo segundo es el Teorema 4 de Lang, y este
/// módulo lo INVOCA — no lo demuestra ni lo comprueba en tiempo de ejecución.
///
/// Determinista (misma entrada → mismo CP bit a bit, incluso rotando el orden de
/// los vértices de entrada) y sin panic para NINGUNA entrada.
///
/// # Parámetros
///
/// Los cuatro primeros y `tolerance` son los de [`active_polygon_check`], que se
/// invoca íntegra antes de construir nada.
///
/// * `ear_edge`: qué lado lleva la OREJA, en `0..3`. La arista `k` va del vértice
///   `k` al `(k + 1) % 3`. Las tres elecciones producen un CP válido y este
///   módulo no elige por ti: cuál conviene depende de la orientación deseada de
///   las solapas de la base, que es información que no está en un polígono
///   aislado. Es la libertad que Lang describe en §5.3 (*"If a flap is turned one
///   way, some creases will be valley, others will be mountain..."*), hecha
///   explícita en la firma en vez de escondida en el algoritmo.
///
/// # Errores
///
/// Ver [`MoleculeError`]. En particular [`MoleculeError::NotATriangle`] para todo
/// polígono activo válido de 4 o más lados: el límite está declarado en el tipo.
pub fn rabbit_ear_molecule(
    polygon: &[Point2<f64>],
    tree: &Tree,
    nodes: &[NodeId],
    scale: f64,
    ear_edge: usize,
    tolerance: f64,
) -> Result<CreasePattern, MoleculeError> {
    // La HIPÓTESIS primero, y entera: un polígono cóncavo de 4 lados es un caso
    // de la fractura de Lang (§5.2), no un "todavía no"; decirle `NotATriangle`
    // sería mandarlo a convertir su polígono en un triángulo cuando su problema
    // es otro. El error debe nombrar la causa más profunda.
    active_polygon_check(polygon, tree, nodes, scale, tolerance)?;

    let n = polygon.len();
    if n != 3 {
        return Err(MoleculeError::NotATriangle { sides: n });
    }
    if ear_edge >= n {
        return Err(MoleculeError::EarEdgeOutOfRange {
            ear_edge,
            sides: n,
        });
    }

    let incenter = incenter(polygon)?;
    let foot = perpendicular_foot(&incenter, &polygon[ear_edge], &polygon[(ear_edge + 1) % n])?;

    let i = (incenter.x, incenter.y);
    let mut segments: Vec<Segment> = polygon
        .iter()
        .map(|v| Segment::mountain((v.x, v.y), i))
        .collect();
    segments.push(Segment::valley(i, (foot.x, foot.y)));

    // El pie `P` entra como ESQUINA EXPLÍCITA del borde, insertada en el lado de
    // la oreja. No es un detalle de implementación: es lo que hace que la
    // construcción no dependa de ninguna tolerancia.
    //
    // POR QUÉ. Si el borde se pasara como el triángulo pelado, `P` sería un punto
    // que `planar` tendría que REDESCUBRIR intersectando el valle `I→P` con el
    // lado, y esa intersección es una pregunta de coma flotante con tolerancia
    // `eps/|I→P|`. En un triángulo astilla el valle mide el INRADIO —diminuto
    // frente al lado—, así que la palanca amplifica el error: cuantizar los cuatro
    // puntos (`I`, `P` y las dos esquinas del lado) desplaza la intersección hasta
    // algo más de un paso de rejilla, el parámetro se sale de `[0, 1+te]` y
    // `planar` concluye —correctamente, según su propia aritmética— que no hay
    // corte. Resultado: el lado no se parte, `P` queda de grado 1 y el CP se
    // rechaza como pliegue colgante. Caso real, cazado por la proptest:
    // triángulo de lados 0.759, 5.496, 6.116.
    //
    // La cuestión de fondo es que este módulo YA SABE que `P` está en el lado: lo
    // ha construido ahí. Hacer que `planar` lo deduzca por geometría numérica es
    // preguntar algo cuya respuesta ya se tiene, y aceptar que la respuesta
    // dependa de una tolerancia. Pasándolo como esquina, los lados `C→P` y `P→A`
    // existen POR CONSTRUCCIÓN y `P` tiene grado 3 siempre. `prepare_border` no
    // exige que las esquinas no sean colineales, y el área de la lazada no cambia
    // al insertar un punto que ya está sobre el contorno, así que el borde sigue
    // siendo el mismo triángulo con un vértice más.
    //
    // La alternativa era aflojar la tolerancia de `planar`, y se descartó: no se
    // toca un módulo con garantías de determinismo probadas (5.1c) para resolver
    // un problema que aquí desaparece por completo.
    let mut corners: Vec<(f64, f64)> = polygon.iter().map(|p| (p.x, p.y)).collect();
    corners.insert(ear_edge + 1, (foot.x, foot.y));

    // Del resto se encarga `planar`, que ya está probado: deduplica, arma las
    // caras y marca los vértices de borde. Reconstruir el CP a mano aquí sería
    // duplicar `planar` y arriesgarse a discrepar de él.
    Ok(planarize_with_border(&corners, &segments)?)
}

// ---------------------------------------------------------------------------
// Geometría de la rabbit ear
// ---------------------------------------------------------------------------

/// Incentro de un triángulo: el punto equidistante de sus tres lados, donde
/// concurren las tres bisectrices.
///
/// Es la fórmula de Lang (§5.1), `pE = (pA(b + c) + pB(c + a) + pC(a + b)) /
/// (2(a + b + c))`, donde sus `a, b, c` son las longitudes de las tres SOLAPAS
/// (las tangentes), no los lados — se ve en su figura 6, donde cada lado va
/// etiquetado con dos de ellas. Con esa lectura es la fórmula estándar del
/// incentro como media de los vértices ponderada por el LADO OPUESTO, que es como
/// se calcula aquí: `(a·pA + b·pB + c·pC) / (a + b + c)` con `a = |BC|`, etc.
///
/// POR QUÉ por los lados y no por las tangentes del árbol: así el punto es el
/// incentro del triángulo REAL que llegó, y las tres bisectrices son bisectrices
/// exactas. Derivarlo de longitudes del árbol (que solo coinciden con la
/// geometría dentro de `tolerance`) desplazaría el punto y degradaría el residuo
/// de Kawasaki de ~1e-16 a ~`tolerance`. Ver "El árbol es la HIPÓTESIS, no la
/// geometría" en la documentación del módulo.
///
/// DETERMINISMO: los tres términos se suman en el orden canónico de la POSICIÓN
/// de su vértice, no en el orden de entrada, porque `x + y + z` no es asociativo
/// en f64 y rotar el polígono es rotar la lista. Ver la nota de determinismo del
/// módulo — no es estilo, es la garantía.
fn incenter(triangle: &[Point2<f64>]) -> Result<Point2<f64>, MoleculeError> {
    if triangle.len() != 3 {
        return Err(MoleculeError::Internal("incentro de algo que no es un triángulo"));
    }
    // Peso de cada vértice = longitud del lado OPUESTO. El lado opuesto al
    // vértice `i` va de `i+1` a `i+2`, así que se mide siempre sobre el mismo
    // par ordenado sin importar cómo esté rotada la lista de entrada.
    let mut terms: Vec<(Point2<f64>, f64)> = (0..3)
        .map(|i| {
            let opposite = triangle[(i + 2) % 3] - triangle[(i + 1) % 3];
            (triangle[i], opposite.norm())
        })
        .collect();
    terms.sort_by(|x, y| point_cmp(&x.0, &y.0));

    let mut numerator = Vector2::new(0.0, 0.0);
    for (p, w) in &terms {
        numerator += p.coords * *w;
    }
    let mut weights: Vec<f64> = terms.iter().map(|t| t.1).collect();
    weights.sort_by(|x, y| x.total_cmp(y));
    let denominator: f64 = weights.iter().sum();
    if !(denominator.is_finite() && denominator > 0.0) {
        return Err(MoleculeError::Internal(
            "perímetro no positivo pese a la validación de aristas",
        ));
    }
    let p = Point2::from(numerator / denominator);
    if !p.x.is_finite() || !p.y.is_finite() {
        return Err(MoleculeError::Internal("incentro no finito"));
    }
    Ok(p)
}

/// Pie de la perpendicular desde `p` a la recta `a→b`: la OREJA.
///
/// POR QUÉ por proyección y no colocándolo a la distancia tangente desde `a`
/// (que en un triángulo activo es el mismo punto, porque el pie de la
/// perpendicular desde el incentro ES el punto de tangencia del incírculo): la
/// proyección garantiza la PERPENDICULARIDAD por construcción, y la
/// perpendicularidad es justo de lo que depende Kawasaki en el incentro (los
/// sectores `π/2 ± α/2` salen del triángulo rectángulo `A I P`). Colocarlo por
/// una longitud haría que el ángulo recto fuera una consecuencia de que las
/// cuentas cuadren, en vez de un hecho.
fn perpendicular_foot(
    p: &Point2<f64>,
    a: &Point2<f64>,
    b: &Point2<f64>,
) -> Result<Point2<f64>, MoleculeError> {
    let d = b - a;
    let len2 = d.norm_squared();
    if !(len2.is_finite() && len2 > 0.0) {
        return Err(MoleculeError::Internal(
            "arista de longitud nula tras la validación de aristas",
        ));
    }
    let t = (p - a).dot(&d) / len2;
    let foot = a + d * t;
    if !foot.x.is_finite() || !foot.y.is_finite() {
        return Err(MoleculeError::Internal("pie de la perpendicular no finito"));
    }
    Ok(foot)
}

// ---------------------------------------------------------------------------
// Utilidades
// ---------------------------------------------------------------------------

/// Orden lexicográfico TOTAL sobre puntos (x, luego y) vía `total_cmp`. Mismo
/// criterio que el `point_cmp` de `planar` (que es privado allí): total de verdad
/// sobre todo `f64`, así que sirve de criterio canónico sin depender de que nadie
/// haya validado nada antes.
fn point_cmp(p: &Point2<f64>, q: &Point2<f64>) -> Ordering {
    p.x.total_cmp(&q.x).then_with(|| p.y.total_cmp(&q.y))
}

fn cross2(a: &Vector2<f64>, b: &Vector2<f64>) -> f64 {
    a.x * b.y - a.y * b.x
}

/// Doble del área con signo (shoelace). Positivo si es CCW.
fn shoelace2(poly: &[Point2<f64>]) -> f64 {
    let n = poly.len();
    let mut s = 0.0;
    for i in 0..n {
        let a = &poly[i];
        let b = &poly[(i + 1) % n];
        s += a.x * b.y - b.x * a.y;
    }
    s
}
