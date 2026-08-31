//! Molécula de Lang: de un POLÍGONO ACTIVO a un CREASE PATTERN (Fases 5.5 y
//! 5.5b, ver `docs/plan.md`).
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
//! Entrega TRES cosas distintas, y la separación es el diseño entero:
//!
//! 1. [`active_polygon_check`] certifica la HIPÓTESIS del Teorema 4 de Lang
//!    sobre un polígono de CUALQUIER número de lados: que es un polígono activo
//!    convexo coherente con su subárbol. No construye nada.
//! 2. [`rabbit_ear_molecule`] entrega la CONCLUSIÓN — el crease pattern — para
//!    el TRIÁNGULO, con la asignación clásica derivada a mano y la elección de
//!    oreja explícita.
//! 3. [`universal_molecule`] (Fase 5.5b) entrega la conclusión para el polígono
//!    activo convexo GENERAL, por el barrido de Lang (§5.1) con una asignación
//!    canónica del esqueleto (§5.3) VERIFICADA a la salida. Incluye las
//!    PARTICIONES (el gusset), recurriendo en las dos submoléculas. Su único
//!    límite lleva tipo: una asignación que no pliega es
//!    [`MoleculeError::CanonicalAssignmentDoesNotFold`], nunca un CP inválido en
//!    silencio.
//!
//! El nombre `rabbit_ear_molecule` dice "triángulo" a propósito: es el caso
//! cerrado, clásico y verificable de cabeza, y sigue siendo el oráculo del caso
//! general (el barrido sobre un triángulo DEBE reproducirlo, y el test lo
//! exige). `universal_molecule` puede llamarse así porque lo que no cubre lo
//! declara en el tipo — misma disciplina que
//! `flat_fold::local_flat_foldability_check`, que lleva `local` porque certifica
//! VÉRTICES y no PATRONES, y que `tree::tree_condition_check`, que no se llama
//! `is_packable` porque certifica DESIGUALDADES y no plegabilidad.
//!
//! # La barrera de la asignación, y cómo se cruza sin mentir
//!
//! Durante la Fase 5.5 este módulo se detuvo en el triángulo porque el caso
//! general necesita el ingrediente que la literatura no da cerrado: la
//! ASIGNACIÓN montaña/valle. Lang, §5.3, literal:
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
//! La Fase 5.5b cruza la barrera con tres piezas, ninguna de las cuales es una
//! promesa:
//!
//! * Lo que el §5.3 SÍ fija (verificado contra el paper: las bisectrices que
//!   cruzan el anillo son MONTAÑAS, los caminos reducidos activos que cruzan el
//!   núcleo son VALLES) se aplica tal cual.
//! * La libertad que el §5.3 deja abierta (las perpendiculares) se fija con una
//!   ELECCIÓN CANÓNICA cuya aritmética de Maekawa se deriva a mano en el doc de
//!   [`universal_molecule`].
//! * Y como Kawasaki en los terminales de grado alto NO tiene teorema aquí, la
//!   salida se pasa por `flat_fold::local_flat_foldability_check`: el *"by
//!   empirical means"* de Lang hecho EXACTO — elección determinista más
//!   verificador independiente, en vez de búsqueda a ojo. Un módulo que dice la
//!   verdad vale más que uno que promete.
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
//! 1. [`rabbit_ear_molecule`] construye SOLO TRIÁNGULOS y rechaza el resto con
//!    [`MoleculeError::NotATriangle`]; el caso general es [`universal_molecule`].
//! 2. [`universal_molecule`] cubre el polígono activo convexo general, con
//!    contracciones, terminales y PARTICIONES (gussets), recurriendo. Lo único
//!    que no promete es plegar cuando su asignación canónica no cierra: entonces
//!    devuelve [`MoleculeError::CanonicalAssignmentDoesNotFold`] en vez de un CP
//!    inválido.
//! 3. La molécula de UN polígono, aislada. La frontera del CP que sale de aquí es
//!    `Border`. En un empaquetado real un camino activo entre dos polígonos
//!    activos es un VALLE, no un borde (Lang, §5.3); coser moléculas vecinas es
//!    trabajo de quien las una, y este módulo no lo hace ni lo promete.
//! 4. Sin ríos, sin fractura, sin polígonos no convexos, sin agujeros.
//! 5. La elección de oreja (`ear_edge`) es del llamador en la rabbit ear; el
//!    barrido fija su libertad equivalente con la elección canónica documentada
//!    en [`universal_molecule`] (y el gate la vigila).
//!
//! # El siguiente escalón
//!
//! Las perpendiculares a un GUSSET se dejan sin plegar (la elección canónica
//! pone las orejas de los terminales en lados originales). Basta para las
//! moléculas cuyos terminales lo permiten, y el gate rechaza por tipo las que
//! no; el par equilibrado montaña/valle sobre un gusset —que acopla las dos
//! submoléculas— es lo que faltaría derivar para levantar ese último matiz.
//! Fuera del módulo: los ríos, la fractura de §5.2 y los polígonos no convexos,
//! cada uno OTRO algoritmo.

use crate::cp::CreasePattern;
use crate::flat_fold::{local_flat_foldability_check, FlatFoldViolation};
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
        "el vértice {vertex} gira a la DERECHA (|sin θ| con signo = {turn}): la \
         molécula universal exige un polígono convexo. Un vértice reflejo no es un \
         caso difícil de esta construcción, es un caso de otra: Lang FRACTURA los \
         polígonos no convexos (§5.2). El giro NULO —un vértice de 180°— sí se \
         admite: su bisectriz interior es la perpendicular al lado y el barrido \
         queda en su punto más estable; lo produce el propio pipeline al partir un \
         lado del papel con un stub colineal"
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
        "la propagación de bisagras dejó el vértice ({x}, {y}) con grado {degree},          suma alterna {alternating} y sectores {sectors:?} (grados): un vértice          interior necesita grado PAR —si no, no hay asignación M/V posible, sea          cual sea— y suma alterna nula, que es Kawasaki. El fallo es de la          GEOMETRÍA, no de la asignación: ninguna montaña ni valle arregla un          vértice que no cierra. Los sectores vienen en el error a propósito: si          los rayos de la cresta no son opuestos, el cruce no es el que la ley de          reflexión supone"
    )]
    PropagationLeftBadVertex {
        x: f64,
        y: f64,
        degree: usize,
        alternating: f64,
        sectors: Vec<f64>,
    },
    #[error(
        "se pidió oreja en el lado {side}, pero el polígono tiene {sides} lados \
         (se numeran desde 0, del vértice i al i+1)"
    )]
    EarSideOutOfRange { side: usize, sides: usize },
    #[error(
        "se pidieron orejas en los lados {requested:?} y el barrido solo pudo \
         ponerlas en {granted:?}. No es un capricho del criterio: en el nodo de \
         colapso hay k crestas montaña y Maekawa (|M − V| = 2) admite EXACTAMENTE \
         k − 2 valles, así que dos de los lados se quedan sin oreja por teorema. \
         Además un lado que ya murió en una fusión o una partición deja de estar \
         disponible. Quien coordina las orejas entre moléculas vecinas necesita \
         enterarse de esto, no recibir un patrón que finge haberle hecho caso"
    )]
    EarsNotHonoured {
        requested: Vec<usize>,
        granted: Vec<usize>,
    },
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
        "el polígono activo tiene {sides} lados y esta función solo construye la \
         molécula del TRIÁNGULO (rabbit ear); para el polígono activo convexo \
         general está `universal_molecule`, el barrido de la Fase 5.5b"
    )]
    NotATriangle { sides: usize },
    #[error(
        "la arista de oreja {ear_edge} no existe: el polígono tiene {sides} lados (0..{sides})"
    )]
    EarEdgeOutOfRange { ear_edge: usize, sides: usize },
    #[error(
        "la asignación canónica del barrido no pasa la caracterización local de \
         plano-plegabilidad en {} vértice(s): la molécula NO se emite — un CP \
         inválido en silencio sería el bug de diseño que este módulo no se permite",
        .violations.len()
    )]
    CanonicalAssignmentDoesNotFold { violations: Vec<FlatFoldViolation> },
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

/// Convexidad + giro total 2π. Ver la nota "Por qué la convexidad basta
/// para la simplicidad" de [`active_polygon_check`].
///
/// # Por qué el giro NULO se admite, y el negativo no
///
/// Este criterio exigía convexidad ESTRICTA: rechazaba también los vértices de
/// 180°, con el argumento de que «no son esquina y no definen bisectriz». La
/// segunda mitad es falsa. En un giro de 180° la bisectriz interior está
/// perfectamente definida —es la perpendicular al lado— y la cinemática del
/// barrido queda en su punto MÁS estable: `|v| = 1/sin(θ/2) = 1` y
/// `cot(θ/2) = cot(90°) = 0`. No hay nada mal condicionado.
///
/// Y no es un caso raro: lo produce el propio pipeline. [`crate::design`] parte
/// los lados del papel con holgura metiendo un stub COLINEAL entre las dos hojas
/// vecinas, y ese stub es un nodo del árbol con un camino activo tenso a cada
/// lado. Rechazarlo era rechazar la reparación que el diseño acababa de hacer.
///
/// MEDIDO antes de tocarlo, sobre la estrella de 6 puntas: los dos polígonos con
/// un vértice de 180° pasan por [`universal_molecule`] ENTERA y salen con 10
/// vértices, 17 creases y 8 caras — incluido el gate de plano-plegabilidad local
/// que la función se aplica a sí misma. El barrido no se rompe; lo único que
/// rompía era este `if`. (Corrige una nota anterior del proyecto que daba por
/// medido que «relajar la comprobación de la molécula rompe el barrido por
/// dentro»: eso no se sostiene para el giro nulo.)
///
/// El giro NEGATIVO sigue siendo un error, y por un motivo distinto de grado: un
/// vértice reflejo no es un caso difícil de esta construcción, es un caso de
/// otra —la fractura de Lang (§5.2)—, y el mensaje lo dice.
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
        if turn < -TURN_SIN_EPS {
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
            return Err(MoleculeError::UnknownNode { vertex: i, node: u });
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
        return Err(MoleculeError::EarEdgeOutOfRange { ear_edge, sides: n });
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
// La conclusión general: la molécula universal (el barrido de Lang, §5.1)
// ---------------------------------------------------------------------------

/// Una esquina del FRENTE del barrido: un vértice del polígono reducido a la
/// altura actual.
///
/// Cada esquina lleva sus dos lados como [`SideInfo`] (normal interior + su
/// origen), no como índices: tras una PARTICIÓN uno de los lados puede ser un
/// gusset, que no es ningún lado del polígono de entrada. La cinemática de la
/// esquina sale de las normales de esos dos lados; mientras no cambian, la
/// trayectoria es un segmento recto de bisectriz y el ridge que deja atrás es
/// exactamente `source → pos`. En una partición, la esquina que toca el gusset
/// SÍ cambia de lados: su ángulo se divide, así que emite el ridge acumulado,
/// resetea `source` y recalcula su cinemática en cada submolécula.
#[derive(Clone, Copy)]
struct SweepCorner {
    /// Posición actual sobre el frente.
    pos: Point2<f64>,
    /// Velocidad por unidad de altura: por la bisectriz interior, con módulo
    /// `1/sin(α/2)` para que ambos lados adyacentes avancen a ritmo 1.
    vel: Vector2<f64>,
    /// `cot(α/2)`: el ritmo al que esta esquina consume longitud de sus lados
    /// adyacentes y de los caminos reducidos (la ec. (3) de Lang).
    cot: f64,
    /// Dónde nació el ridge de esta esquina: un vértice original del polígono,
    /// un nodo de fusión anterior o un extremo de partición.
    source: Point2<f64>,
    /// El lado del frente entrante (a su izquierda en CCW).
    left: SideInfo,
    /// El lado del frente saliente (a su derecha en CCW).
    right: SideInfo,
    /// De qué ESQUINAS ORIGINALES del polígono viene esta esquina del frente,
    /// como máscara de bits. Arranca con la suya y acumula las de cada fusión.
    ///
    /// Es lo que permite darle PROFUNDIDAD a los nodos que el barrido emite: un
    /// nodo donde coalesce un grupo tiene por profundidad el nodo del árbol donde
    /// se encuentran las hojas de ese grupo (ver [`tree_meeting_node`]). Sin este
    /// rastro, el interior de la molécula no sabe a qué punto del árbol va a
    /// parar, y la bisagra —que es una línea de profundidad constante— no se
    /// puede construir sin adivinar.
    ///
    /// Máscara y no `Vec` para que `SweepCorner` siga siendo `Copy`: el barrido
    /// copia esquinas constantemente y un polígono activo no llega a 64 lados
    /// (la molécula universal se atasca mucho antes).
    origins: u64,
}

/// Un lado sobre el que corre el frente: su normal interior unitaria y su
/// ORIGEN — un lado del polígono de entrada (con índice, para las
/// perpendiculares y el borde) o un SEGMENTO DE PARTICIÓN (un gusset ya
/// emitido como valle).
///
/// La normal se guarda en vez de recalcularse porque tras una partición el
/// lado ya no es ningún lado del polígono de entrada; y se COPIA de esquina a
/// esquina en fusiones y particiones, así que dos esquinas vecinas comparten
/// el lado bit a bit y la coherencia se puede comprobar con igualdad exacta.
#[derive(Clone, Copy, PartialEq)]
struct SideInfo {
    /// Normal interior unitaria del lado (apunta hacia dentro del frente).
    normal: Vector2<f64>,
    /// `Some(s)` = lado original `s` del polígono; `None` = segmento de
    /// partición. Las perpendiculares solo se pliegan hacia lados ORIGINALES:
    /// un pie sobre la valley de partición crearía un vértice interior de
    /// grado 3 (valle, valle, perpendicular), que no puede cumplir Maekawa; el
    /// par equilibrado (un pie por cada submolécula, una montaña y un valle)
    /// existe en la superficie de Lang pero acopla las dos mitades y NO está
    /// derivado aquí — la elección canónica es dejarlas SIN PLEGAR ("most of
    /// these creases are in fact uncreased", Lang §5.3), y el gate vigila que
    /// la aritmética cierre.
    origin: Option<usize>,
}

/// Cinemática de una esquina del frente a partir de las normales interiores
/// unitarias de sus dos lados originales: `(velocidad, cot(α/2))`.
///
/// La identidad que lo hace robusto: con `α` el ángulo interior,
/// `n_izq · n_der = −cos α`, así que `1 + n_izq · n_der = 2·sin²(α/2)` y
/// `(n_izq + n_der) / (2·sin²(α/2))` apunta por la bisectriz interior con
/// módulo exactamente `1/sin(α/2)` — sin normalizar sumas casi nulas ni
/// dividir por senos de ángulos que no se han medido.
fn corner_kinematics(
    n_left: &Vector2<f64>,
    n_right: &Vector2<f64>,
) -> Result<(Vector2<f64>, f64), MoleculeError> {
    let dot = n_left.dot(n_right);
    let denom = 1.0 + dot;
    if !(denom.is_finite() && denom > TURN_SIN_EPS) {
        // Con 3 o más esquinas el frente es un polígono convexo con lados de
        // direcciones todas distintas (offset de uno estrictamente convexo);
        // una esquina entre lados (anti)paralelos solo podría aparecer en el
        // estado de 2 esquinas, que no pasa por aquí. Si aparece, es un bug.
        return Err(MoleculeError::Internal(
            "esquina del frente con lados paralelos pese a la convexidad estricta",
        ));
    }
    let vel = (n_left + n_right) / denom;
    let half = (-dot).clamp(-1.0, 1.0).acos() / 2.0;
    let cot = half.cos() / half.sin();
    if !(vel.x.is_finite() && vel.y.is_finite() && cot.is_finite() && cot > 0.0) {
        return Err(MoleculeError::Internal("cinemática de esquina no finita"));
    }
    Ok((vel, cot))
}

/// Altura, desde el estado ACTUAL del frente, a la que el camino reducido entre
/// dos esquinas NO adyacentes se ACTIVA — el evento que en Lang parte la
/// molécula con un gusset.
///
/// Es la primera raíz físicamente válida de `|ΔP + h·Δv| = L − h·rate`
/// (distancia geométrica entre las esquinas = longitud reducida de la ec. (3)),
/// elevada al cuadrado para no perseguir raíces de normas. `None` significa que
/// el camino no se activa nunca: o las esquinas no se acercan lo bastante, o el
/// árbol entre ellas se consume antes (la rama con `L − h·rate < 0` de la
/// ecuación al cuadrado es espuria y se descarta).
fn split_height(
    delta_p: Vector2<f64>,
    delta_v: Vector2<f64>,
    length: f64,
    rate: f64,
    tolerance: f64,
) -> Option<f64> {
    // Activo YA: la holgura actual no supera la tolerancia. Altura 0 — el
    // polígono debió subdividirse antes de llegar aquí.
    if delta_p.norm() - length <= tolerance {
        return Some(0.0);
    }
    let a = delta_v.norm_squared() - rate * rate;
    let b = 2.0 * (delta_p.dot(&delta_v) + length * rate);
    let c = delta_p.norm_squared() - length * length;
    // Raíces robustas de a·h² + b·h + c = 0: forma estable que evita la resta
    // cancelante calculando primero q con el signo de b (Kahan). El caso a = 0
    // exacto degenera en lineal; un a diminuto pero no nulo pasa por la rama
    // cuadrática, donde la forma estable sigue dando c/q correcto y q/a se
    // dispara a una raíz enorme que los filtros de validez descartan.
    let mut roots: [Option<f64>; 2] = [None, None];
    if a == 0.0 {
        if b != 0.0 {
            roots[0] = Some(-c / b);
        }
    } else {
        let disc = b * b - 4.0 * a * c;
        if disc >= 0.0 {
            let q = -0.5 * (b + b.signum() * disc.sqrt());
            roots[0] = Some(q / a);
            if q != 0.0 {
                roots[1] = Some(c / q);
            }
        }
    }
    let mut best: Option<f64> = None;
    for r in roots.into_iter().flatten() {
        if r.is_finite() && r > 0.0 && length - r * rate >= -tolerance {
            best = Some(match best {
                Some(current) if current <= r => current,
                _ => r,
            });
        }
    }
    best
}

/// Media CANÓNICA de puntos que deben coincidir: se suman en orden
/// lexicográfico de posición para que el resultado sea función del CONJUNTO y
/// no del orden de llegada. Mismo truco y mismo motivo que [`incenter`]: la
/// suma de f64 no es asociativa y el determinismo bit a bit es una garantía de
/// este módulo, no una aspiración.
fn canonical_mean_point(mut points: Vec<Point2<f64>>) -> Point2<f64> {
    points.sort_by(point_cmp);
    let mut sum = Vector2::new(0.0, 0.0);
    for p in &points {
        sum += p.coords;
    }
    Point2::from(sum / points.len() as f64)
}

/// Media canónica de valores que deben coincidir. Misma disciplina que
/// [`canonical_mean_point`].
fn canonical_mean_f64(mut values: Vec<f64>) -> f64 {
    values.sort_by(|x, y| x.total_cmp(y));
    let sum: f64 = values.iter().sum();
    sum / values.len() as f64
}

/// ¿Es el par de puntos `(a0, a1)` canónicamente MENOR que `(b0, b1)`? Cada par
/// se ordena por [`point_cmp`] (menor primero) y luego se comparan lexicográfico
/// y total. Desempata particiones simultáneas sin depender del etiquetado de la
/// entrada: solo de la geometría, que la rotación no cambia.
fn split_key_less(a0: Point2<f64>, a1: Point2<f64>, b0: Point2<f64>, b1: Point2<f64>) -> bool {
    let order = |p: Point2<f64>, q: Point2<f64>| {
        if point_cmp(&p, &q) == Ordering::Greater {
            (q, p)
        } else {
            (p, q)
        }
    };
    let (alo, ahi) = order(a0, a1);
    let (blo, bhi) = order(b0, b1);
    match point_cmp(&alo, &blo) {
        Ordering::Less => true,
        Ordering::Greater => false,
        Ordering::Equal => point_cmp(&ahi, &bhi) == Ordering::Less,
    }
}

/// El barrido recursivo de UN frente (Lang §5.1, Bowers–Streinu §4). Consume un
/// frente cíclico de esquinas y su matriz de longitudes reducidas, procesa
/// contracciones y terminales, y en cada PARTICIÓN recurre en las dos
/// submoléculas. Todo se emite al conjunto COMPARTIDO (`ridges`, `gussets`,
/// `perp_requests`), así que las submoléculas se pegan solas al planarizar.
///
/// La corrección de esta separación en subproblemas es el Main Theorem de
/// Bowers–Streinu; ver [`universal_molecule`] para la asignación y el gate.
#[allow(clippy::too_many_arguments)]
fn sweep_front(
    mut corners: Vec<SweepCorner>,
    mut lmat: Vec<Vec<f64>>,
    tolerance: f64,
    drift_budget: f64,
    ears: &[usize],
    ridges: &mut Vec<Segment>,
    gussets: &mut Vec<Segment>,
    perp_requests: &mut Vec<(Point2<f64>, usize)>,
    // Nodos que el barrido emite, con la MÁSCARA de esquinas originales de las
    // que vienen. Es lo que les da profundidad: ver `SweepCorner::origins`.
    inner_nodes: &mut Vec<(Point2<f64>, u64)>,
) -> Result<(), MoleculeError> {
    // Cada fusión reduce el número de esquinas y cada partición recurre y
    // retorna, así que el barrido de ESTE frente termina en a lo sumo tantos
    // eventos como esquinas tenía al entrar.
    let max_events = corners.len();
    for _ in 0..max_events {
        let k = corners.len();

        // INVARIANTE (doble derivación): cada lado del frente sigue siendo un
        // camino activo — su longitud geométrica y su longitud reducida son la
        // misma cantidad por dos caminos distintos. La coherencia de lados se
        // comprueba por igualdad EXACTA del `SideInfo` (se copia, no se
        // recalcula).
        for s in 0..k {
            let t = (s + 1) % k;
            if corners[s].right != corners[t].left {
                return Err(MoleculeError::Internal(
                    "lados incoherentes entre esquinas vecinas del frente",
                ));
            }
            let gap = (corners[t].pos - corners[s].pos).norm();
            if (gap - lmat[s][t]).abs() > drift_budget {
                return Err(MoleculeError::Internal(
                    "un lado del frente dejó de ser un camino activo durante el barrido",
                ));
            }
        }

        // Altura del siguiente evento de CONTRACCIÓN: el mínimo de
        // gap / (cot_i + cot_j) sobre los lados del frente.
        let mut dh = f64::INFINITY;
        let mut rate_min = f64::INFINITY;
        let mut argmin = 0usize;
        let mut side_rates = vec![0.0_f64; k];
        for s in 0..k {
            let t = (s + 1) % k;
            let rate = corners[s].cot + corners[t].cot;
            let gap = (corners[t].pos - corners[s].pos).norm();
            side_rates[s] = rate;
            let h = gap / rate;
            if h < dh {
                dh = h;
                rate_min = rate;
                argmin = s;
            }
        }
        if !(dh.is_finite() && dh >= 0.0) {
            return Err(MoleculeError::Internal("altura de contracción no finita"));
        }

        // El siguiente evento de PARTICIÓN: el camino reducido entre esquinas NO
        // adyacentes que se activa antes. El desempate ante alturas iguales es
        // GEOMÉTRICO (el par cuyo extremo canónicamente menor es menor), y por
        // eso invariante por rotación de la entrada; los índices de anillo, que
        // sí rotan, no deciden nada. Por el teorema de unicidad de
        // Bowers–Streinu el orden de eventos simultáneos no cambia el CP final,
        // así que este desempate solo fija el camino, no el resultado.
        let mut split: Option<(f64, usize, usize)> = None;
        if k > 3 {
            for i in 0..k {
                for j in (i + 2)..k {
                    if i == 0 && j == k - 1 {
                        continue; // adyacentes por el cierre del ciclo
                    }
                    let rate = corners[i].cot + corners[j].cot;
                    if let Some(h) = split_height(
                        corners[j].pos - corners[i].pos,
                        corners[j].vel - corners[i].vel,
                        lmat[i][j],
                        rate,
                        tolerance,
                    ) {
                        let better = match split {
                            None => true,
                            Some((hb, ib, jb)) => {
                                h < hb - tolerance
                                    || ((h - hb).abs() <= tolerance
                                        && split_key_less(
                                            corners[i].pos,
                                            corners[j].pos,
                                            corners[ib].pos,
                                            corners[jb].pos,
                                        ))
                            }
                        };
                        if better {
                            split = Some((h, i, j));
                        }
                    }
                }
            }
        }

        // Si la partición es ESTRICTAMENTE anterior a la contracción, se corta
        // por el gusset. Un empate dentro de tolerancia gana la contracción: los
        // eventos simultáneos se resuelven contrayendo primero (Bowers–Streinu),
        // que es exactamente la coincidencia normal de los terminales.
        if let Some((h_split, i, j)) = split {
            if h_split < dh - tolerance {
                return split_and_recurse(
                    corners,
                    lmat,
                    i,
                    j,
                    h_split,
                    tolerance,
                    drift_budget,
                    ears,
                    ridges,
                    gussets,
                    perp_requests,
                    inner_nodes,
                );
            }
        }

        // --- Rama de CONTRACCIÓN: avance del frente y de la reducción. ---
        for c in corners.iter_mut() {
            c.pos += c.vel * dh;
        }
        let cots: Vec<f64> = corners.iter().map(|c| c.cot).collect();
        for (a, row) in lmat.iter_mut().enumerate() {
            for (b, l) in row.iter_mut().enumerate() {
                if a != b {
                    *l -= dh * (cots[a] + cots[b]);
                }
            }
        }

        // Lados MUERTOS, en unidades de longitud. El margen no es un factor a
        // ojo: un lado con residuo de entrada ≤ tolerance fija su altura de
        // contracción con error ≤ tolerance/rate_s, y devuelto a longitud por su
        // ritmo da gap(dh) ≤ tolerance·(1 + rate_s/rate_min). El argmin se
        // declara muerto incondicionalmente: garantiza progreso con tolerance=0.
        let mut dead = vec![false; k];
        let mut all_dead = true;
        for s in 0..k {
            let t = (s + 1) % k;
            let gap = (corners[t].pos - corners[s].pos).norm();
            dead[s] = s == argmin || gap <= tolerance * (1.0 + side_rates[s] / rate_min);
            all_dead &= dead[s];
        }

        if all_dead {
            // TERMINAL DE PUNTO: el frente entero coalide en un nodo.
            let node = canonical_mean_point(corners.iter().map(|c| c.pos).collect());
            // Doble derivación: el árbol debe agotarse EXACTAMENTE al colapsar.
            for (a, row) in lmat.iter().enumerate() {
                if row.iter().skip(a + 1).any(|l| l.abs() > drift_budget) {
                    return Err(MoleculeError::Internal(
                        "el frente colapsó en un punto con árbol sin consumir",
                    ));
                }
            }
            inner_nodes.push((node, corners.iter().fold(0u64, |m, c| m | c.origins)));
            for c in &corners {
                if (node - c.source).norm() > tolerance {
                    ridges.push(Segment::mountain(
                        (c.source.x, c.source.y),
                        (node.x, node.y),
                    ));
                }
            }
            // Perpendiculares: los `k−2` valles que Maekawa exige (M = k ridges).
            // Se pliegan sobre los lados ORIGINALES.
            //
            // CUÁLES no es indiferente, y no se decide aquí. Una molécula
            // AISLADA puede elegirlos por un criterio GEOMÉTRICO —la dirección
            // de su normal interior, que no depende del etiquetado de la
            // entrada— y así el CP sale invariante por rotación; para el
            // triángulo 3-4-5 eso elige el lado 2 y reproduce
            // `rabbit_ear(ear_edge = 2)`. Pero al PEGAR moléculas ese criterio
            // local es justo lo que rompe el patrón: el lado compartido deja de
            // ser borde, y si una molécula pone oreja ahí y la vecina no, el pie
            // queda de grado 3 y no pliega jamás (`design`, y la medición de
            // `tests/ear_coordination_test.rs`).
            //
            // Por eso `ears` manda: son los lados que quien coordina —hoy
            // `design`— pide que la lleven. Lo que sobra tras atenderlos se
            // completa con el criterio geométrico de siempre, así que con
            // `ears` vacío el comportamiento es el de antes, bit a bit.
            let mut dying: Vec<(Vector2<f64>, usize)> = corners
                .iter()
                .filter_map(|c| c.right.origin.map(|s| (c.right.normal, s)))
                .collect();
            dying.sort_by(|a, b| {
                a.0.x
                    .total_cmp(&b.0.x)
                    .then_with(|| a.0.y.total_cmp(&b.0.y))
            });
            let need = k.saturating_sub(2);
            let (wanted, rest): (Vec<_>, Vec<_>) =
                dying.into_iter().partition(|(_, s)| ears.contains(s));
            // Los pedidos primero y en su orden canónico; si son más de los que
            // Maekawa admite, los que no caben se quedan fuera y quien pidió se
            // entera por `EarsNotHonoured` — nunca en silencio.
            let mut chosen: Vec<usize> = wanted.into_iter().map(|(_, s)| s).take(need).collect();
            let skip = rest.len().saturating_sub(need - chosen.len().min(need));
            chosen.extend(rest.into_iter().skip(skip).map(|(_, s)| s));
            for side in chosen {
                perp_requests.push((node, side));
            }
            return Ok(());
        }

        // FUSIONES: grupos cíclicos de esquinas unidas por lados muertos. El
        // arranque en la primera esquina con lado izquierdo VIVO hace la
        // partición determinista y garantiza que ningún grupo quede partido por
        // el cierre del ciclo.
        let start = match (0..k).find(|&i| !dead[(i + k - 1) % k]) {
            Some(s) => s,
            None => {
                return Err(MoleculeError::Internal(
                    "sin esquina de arranque pese a haber lados vivos",
                ))
            }
        };
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut current: Vec<usize> = Vec::new();
        for step in 0..k {
            let i = (start + step) % k;
            current.push(i);
            if !dead[i] {
                groups.push(std::mem::take(&mut current));
            }
        }
        if !current.is_empty() {
            return Err(MoleculeError::Internal(
                "partición cíclica del frente incompleta",
            ));
        }

        let mut new_corners: Vec<SweepCorner> = Vec::new();
        let mut members: Vec<Vec<usize>> = Vec::new();
        let mut fresh: Vec<bool> = Vec::new();
        for group in &groups {
            if group.len() == 1 {
                new_corners.push(corners[group[0]]);
                members.push(group.clone());
                fresh.push(false);
                continue;
            }
            // El nodo de fusión: media canónica de posiciones coincidentes. Es
            // el incentro del triángulo virtual del lado muerto y los dos lados
            // exteriores, y de ahí hereda la Kawasaki de la rabbit ear.
            let node = canonical_mean_point(group.iter().map(|&i| corners[i].pos).collect());
            inner_nodes.push((node, group.iter().fold(0u64, |m, &i| m | corners[i].origins)));
            for &i in group {
                if (node - corners[i].source).norm() > tolerance {
                    ridges.push(Segment::mountain(
                        (corners[i].source.x, corners[i].source.y),
                        (node.x, node.y),
                    ));
                }
            }
            // Una perpendicular VALLE por lado muerto ORIGINAL; los gussets ya
            // son valles y no reciben perpendicular.
            for w in 0..group.len() - 1 {
                if let Some(side) = corners[group[w]].right.origin {
                    perp_requests.push((node, side));
                }
            }
            let first = group[0];
            let last = group[group.len() - 1];
            new_corners.push(SweepCorner {
                pos: node,
                vel: Vector2::new(0.0, 0.0), // se rellena si el barrido continúa
                cot: 0.0,
                source: node,
                left: corners[first].left,
                right: corners[last].right,
                // La esquina fusionada hereda TODAS las de su grupo: su
                // profundidad es donde se encuentran todas esas hojas.
                origins: group.iter().fold(0u64, |m, &i| m | corners[i].origins),
            });
            members.push(group.clone());
            fresh.push(true);
        }

        let kk = new_corners.len();
        if kk < 2 {
            return Err(MoleculeError::Internal(
                "el frente quedó con menos de dos esquinas sin colapsar en punto",
            ));
        }
        // Reconstrucción de las longitudes reducidas. Doble derivación: los
        // constituyentes de una fusión llevan marcadores coincidentes, así que
        // sus longitudes hacia cualquier otra esquina deben coincidir; la
        // canónica es su media ordenada.
        let mut new_lmat = vec![vec![0.0_f64; kk]; kk];
        for a in 0..kk {
            for b in (a + 1)..kk {
                let mut candidates: Vec<f64> = Vec::new();
                for &i in &members[a] {
                    for &j in &members[b] {
                        candidates.push(lmat[i][j]);
                    }
                }
                let (lo, hi) = candidates
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), &v| {
                        (lo.min(v), hi.max(v))
                    });
                if hi - lo > drift_budget {
                    return Err(MoleculeError::Internal(
                        "los constituyentes de una fusión discrepan sobre la longitud reducida",
                    ));
                }
                let l = canonical_mean_f64(candidates);
                new_lmat[a][b] = l;
                new_lmat[b][a] = l;
            }
        }
        corners = new_corners;
        lmat = new_lmat;

        if corners.len() == 2 {
            // TERMINAL DE SEGMENTO: la ESPINA. El frente degeneró en un segmento
            // cuyos extremos son los dos últimos nodos; es un camino reducido
            // ACTIVO del árbol (por eso montaña: la espina de la base).
            let p = corners[0].pos;
            let q = corners[1].pos;
            let d = (q - p).norm();
            if d <= tolerance {
                return Err(MoleculeError::Internal(
                    "terminal de segmento degenerado en un punto",
                ));
            }
            if (lmat[0][1] - d).abs() > drift_budget {
                return Err(MoleculeError::Internal(
                    "la espina no coincide con el camino reducido que la sostiene",
                ));
            }
            // Un extremo que nunca se fundió llega con su ridge pendiente
            // (colineal con la espina); los recién fundidos tienen source == pos.
            for c in &corners {
                if (c.pos - c.source).norm() > tolerance {
                    ridges.push(Segment::mountain(
                        (c.source.x, c.source.y),
                        (c.pos.x, c.pos.y),
                    ));
                }
            }
            ridges.push(Segment::mountain((p.x, p.y), (q.x, q.y)));
            return Ok(());
        }

        // El barrido continúa: cinemática de las esquinas recién fundidas (las
        // supervivientes conservan la suya: sus lados no cambiaron).
        for (idx, c) in corners.iter_mut().enumerate() {
            if fresh[idx] {
                let (vel, cot) = corner_kinematics(&c.left.normal, &c.right.normal)?;
                c.vel = vel;
                c.cot = cot;
            }
        }
    }

    Err(MoleculeError::Internal(
        "el barrido no terminó en los eventos previstos",
    ))
}

/// Procesa una PARTICIÓN (el gusset de Lang §5.1) para el par de esquinas no
/// adyacentes `(i, j)` (índices de anillo, `i < j`) cuyo camino reducido se
/// activa a altura `h_split`, y recurre el barrido en las dos submoléculas.
///
/// La geometría: se avanza el frente hasta el instante del gusset, se dibuja el
/// segmento de partición `pos_i → pos_j` como VALLE, y las dos esquinas del
/// corte emiten su ridge acumulado y resetean su origen para seguir barriendo
/// desde el corte en cada mitad (su ángulo queda dividido por el gusset). Cada
/// submolécula recibe la submatriz de longitudes reducidas correspondiente.
#[allow(clippy::too_many_arguments)]
fn split_and_recurse(
    mut corners: Vec<SweepCorner>,
    mut lmat: Vec<Vec<f64>>,
    i: usize,
    j: usize,
    h_split: f64,
    tolerance: f64,
    drift_budget: f64,
    ears: &[usize],
    ridges: &mut Vec<Segment>,
    gussets: &mut Vec<Segment>,
    perp_requests: &mut Vec<(Point2<f64>, usize)>,
    inner_nodes: &mut Vec<(Point2<f64>, u64)>,
) -> Result<(), MoleculeError> {
    let k = corners.len();
    // Avance hasta el instante del gusset (frente y reducción del árbol).
    for c in corners.iter_mut() {
        c.pos += c.vel * h_split;
    }
    let cots: Vec<f64> = corners.iter().map(|c| c.cot).collect();
    for (a, row) in lmat.iter_mut().enumerate() {
        for (b, l) in row.iter_mut().enumerate() {
            if a != b {
                *l -= h_split * (cots[a] + cots[b]);
            }
        }
    }

    let pi = corners[i].pos;
    let pj = corners[j].pos;
    let dlen = (pj - pi).norm();
    // Doble derivación: el gusset MIDE lo que el camino reducido del árbol dice.
    if (dlen - lmat[i][j]).abs() > drift_budget {
        return Err(MoleculeError::Internal(
            "el gusset no coincide con el camino reducido que lo activa",
        ));
    }
    if dlen <= tolerance {
        return Err(MoleculeError::Internal("gusset degenerado en un punto"));
    }

    // El segmento de partición es una VALLE (Lang §5.3, Bowers–Streinu §2).
    gussets.push(Segment::valley((pi.x, pi.y), (pj.x, pj.y)));

    // Las dos esquinas del corte dividen su ángulo: emiten el ridge acumulado
    // (montaña) hasta el corte y resetean `source` para barrer desde ahí.
    for &c_idx in &[i, j] {
        let c = corners[c_idx];
        if (c.pos - c.source).norm() > tolerance {
            ridges.push(Segment::mountain(
                (c.source.x, c.source.y),
                (c.pos.x, c.pos.y),
            ));
        }
    }
    corners[i].source = pi;
    corners[j].source = pj;

    // Normal interior del gusset para la submolécula IZQUIERDA (esquinas i..=j):
    // la que apunta hacia su centroide. La DERECHA usa su opuesta (mismo
    // soporte, lado contrario), así ambas comparten la recta del gusset.
    let u = (pj - pi) / dlen;
    let n_perp = Vector2::new(-u.y, u.x);
    let left_idx: Vec<usize> = (i..=j).collect();
    let right_idx: Vec<usize> = (j..k).chain(0..=i).collect();
    let mut centroid = Vector2::new(0.0, 0.0);
    for &ix in &left_idx {
        centroid += corners[ix].pos.coords;
    }
    centroid /= left_idx.len() as f64;
    let mid = (pi.coords + pj.coords) * 0.5;
    let left_normal = if n_perp.dot(&(centroid - mid)) >= 0.0 {
        n_perp
    } else {
        -n_perp
    };

    let (left_corners, left_lmat) = build_subfront(&corners, &lmat, &left_idx, left_normal)?;
    let (right_corners, right_lmat) = build_subfront(&corners, &lmat, &right_idx, -left_normal)?;

    sweep_front(
        left_corners,
        left_lmat,
        tolerance,
        drift_budget,
        ears,
        ridges,
        gussets,
        perp_requests,
        inner_nodes,
    )?;
    sweep_front(
        right_corners,
        right_lmat,
        tolerance,
        drift_budget,
        ears,
        ridges,
        gussets,
        perp_requests,
        inner_nodes,
    )
}

/// Construye una submolécula a partir de una lista de índices de anillo en orden
/// CCW y la normal interior de su gusset. La PRIMERA y la ÚLTIMA esquina son las
/// del corte: su lado hacia el gusset se sustituye y su cinemática se recalcula
/// (su ángulo ha cambiado). Devuelve `(esquinas, submatriz de longitudes)`.
fn build_subfront(
    corners: &[SweepCorner],
    lmat: &[Vec<f64>],
    idx: &[usize],
    gusset_normal: Vector2<f64>,
) -> Result<(Vec<SweepCorner>, Vec<Vec<f64>>), MoleculeError> {
    let m = idx.len();
    if m < 3 {
        return Err(MoleculeError::Internal(
            "submolécula con menos de tres lados tras una partición",
        ));
    }
    let gusset = SideInfo {
        normal: gusset_normal,
        origin: None,
    };
    let mut sub: Vec<SweepCorner> = idx.iter().map(|&ix| corners[ix]).collect();
    // La primera esquina entra por el gusset; la última sale por él.
    sub[0].left = gusset;
    sub[m - 1].right = gusset;
    let (v0, c0) = corner_kinematics(&sub[0].left.normal, &sub[0].right.normal)?;
    sub[0].vel = v0;
    sub[0].cot = c0;
    let (vl, cl) = corner_kinematics(&sub[m - 1].left.normal, &sub[m - 1].right.normal)?;
    sub[m - 1].vel = vl;
    sub[m - 1].cot = cl;

    let mut sub_l = vec![vec![0.0_f64; m]; m];
    for a in 0..m {
        for b in 0..m {
            sub_l[a][b] = lmat[idx[a]][idx[b]];
        }
    }
    Ok((sub, sub_l))
}

/// Construye la MOLÉCULA UNIVERSAL de un polígono activo convexo: el crease
/// pattern que lo colapsa en una base uniaxial, por el barrido de Lang (§5.1)
/// con la asignación canónica del esqueleto (§5.3) y un GATE de verificación a
/// la salida.
///
/// # El algoritmo
///
/// El frente (el polígono reducido) avanza hacia dentro a altura uniforme `h`;
/// cada esquina viaja por su bisectriz y deja atrás un RIDGE, y cada camino del
/// árbol se reduce según la ec. (3) de Lang, `l' = l − h·(cot γ_i + cot γ_j)`.
/// Tres desenlaces por evento (Lang §5.1, Bowers–Streinu §4):
///
/// * CONTRACCIÓN: un lado del frente se anula → sus esquinas se funden en un
///   nodo (el incentro del triángulo virtual de sus lados, y por eso hereda la
///   aritmética de la rabbit ear), con una perpendicular VALLE al lado muerto;
/// * PARTICIÓN (el gusset): un camino reducido entre dos esquinas NO adyacentes
///   se activa antes de que ningún lado se contraiga → se añade el SEGMENTO DE
///   PARTICIÓN (una VALLE, el "splitting segment" de Bowers–Streinu), el
///   polígono se corta en dos submoléculas por él y el barrido RECURRE en cada
///   una; las dos esquinas del corte dividen su ángulo y siguen barriendo en
///   ambas mitades;
/// * TERMINAL: el frente entero colapsa — en un PUNTO (grado n) o en un
///   SEGMENTO (la espina, que es un camino reducido activo del árbol).
///
/// La corrección y unicidad de esta superficie está demostrada: Bowers y
/// Streinu, "Lang's Universal Molecule Algorithm" (AMAI 74, 2015), Main
/// Theorem — la superficie de Lang existe y es única si y solo si el polígono
/// es de Lang, que es EXACTAMENTE lo que [`active_polygon_check`] certifica. En
/// particular las dos submoléculas de una partición son de Lang (Lemma 5), así
/// que la recursión está bien fundada y no puede toparse con un caso ajeno.
///
/// # La asignación canónica, y por qué hay un GATE
///
/// Del §5.3 de Lang (verificado contra el paper, no contra memoria): las
/// bisectrices que cruzan el anillo son MONTAÑAS, los caminos reducidos activos
/// que cruzan el núcleo son VALLES, y las perpendiculares son la libertad de
/// orientación de las solapas. Este módulo fija esa libertad con una elección
/// canónica: en cada fusión se pliega la perpendicular de CADA lado muerto
/// ORIGINAL, y en el terminal de punto se pliegan las que hagan falta para que
/// Maekawa cierre (`k−2` valles frente a `k` ridges), eligiendo los lados
/// ORIGINALES por un criterio GEOMÉTRICO (la dirección de su normal interior),
/// invariante por rotación de la entrada. Los segmentos de partición (gussets)
/// son ya valles y NO reciben perpendicular en esta elección canónica; el
/// terminal de punto de una submolécula triangular con un gusset por base pone
/// su "oreja"
/// en un lado original, que es una rabbit ear igual de válida. La aritmética de
/// Maekawa cierra en todos los casos verificados: un nodo de fusión con `j`
/// lados muertos originales recibe `j+1` montañas, emite 1 y pliega `j` valles
/// (`|M−V| = 2` ✓); el terminal de punto con `k` esquinas recibe `k` montañas y
/// pliega `k−2` valles ✓; una esquina de corte es un vértice de grado 4 con la
/// montaña entrante, las dos montañas salientes (una por submolécula) y la
/// valle del gusset (`|3−1| = 2` ✓).
///
/// Kawasaki, en cambio, solo está demostrado a mano para los nodos de fusión
/// (heredan la rabbit ear) y verificado en los terminales de las fixtures; para
/// un terminal de grado alto arbitrario NO hay teorema aquí. Por eso la función
/// no confía en su propia asignación: pasa la salida por
/// [`local_flat_foldability_check`] y, si no pliega, devuelve
/// [`MoleculeError::CanonicalAssignmentDoesNotFold`] en vez de un CP inválido.
/// Es el *"I can find a valid crease assignment by empirical means"* de Lang
/// hecho EXACTO: la búsqueda empírica se sustituye por una elección canónica
/// más un verificador independiente.
///
/// # Límites declarados
///
/// * Solo polígonos activos CONVEXOS ([`active_polygon_check`] entera, antes de
///   construir nada). Las submoléculas de una partición son convexas por
///   construcción (un corte recto de un convexo da dos convexos).
/// * Las perpendiculares a un gusset se dejan SIN PLEGAR (ver
///   [`SideInfo`]). Basta para las moléculas donde cada terminal coloca su
///   oreja en un lado original; si una configuración necesitara plegar la
///   perpendicular de un gusset (el par equilibrado montaña/valle que acopla
///   las dos mitades), el GATE la rechaza con
///   [`MoleculeError::CanonicalAssignmentDoesNotFold`] en vez de emitir un CP
///   que no cierra. Frontera vigilada por tipo, no silencio.
/// * `tolerance` es la tolerancia de COHERENCIA en unidades de papel, la misma
///   de [`active_polygon_check`]; se usa también como tolerancia del gate (los
///   residuos angulares de esta construcción son de orden `f64`, muy por debajo
///   de cualquier tolerancia razonable aquí).
///
/// # Determinismo
///
/// Misma entrada → mismo CP bit a bit, incluso rotando los vértices de entrada:
/// todos los puntos de fusión y longitudes canónicas se calculan como medias en
/// orden lexicográfico ([`canonical_mean_point`]), y `planar` canonicaliza la
/// salida. Sin panic para NINGUNA entrada.
///
/// # Doble derivación en tiempo de ejecución
///
/// Los invariantes del barrido se COMPRUEBAN, no se asumen: cada lado del
/// frente debe seguir siendo un camino activo (geometría y árbol son dos
/// derivaciones de la misma cantidad), los constituyentes de una fusión deben
/// coincidir sobre las longitudes reducidas que heredan, el terminal de punto
/// exige el árbol exhausto y el de segmento exige que la espina MIDA lo que el
/// camino reducido dice. Cualquier discrepancia por encima del presupuesto de
/// deriva es [`MoleculeError::Internal`]: preferimos un error ruidoso a un CP
/// bonito y falso.
pub fn universal_molecule(
    polygon: &[Point2<f64>],
    tree: &Tree,
    nodes: &[NodeId],
    scale: f64,
    tolerance: f64,
) -> Result<CreasePattern, MoleculeError> {
    universal_molecule_with_ears(polygon, tree, nodes, scale, &[], tolerance)
}


/// El BARRIDO de un polígono activo: valida la hipótesis, monta el frente y lo
/// recorre. Devuelve lo que el barrido emite —crestas, gussets y las
/// perpendiculares que pidió— sin decidir todavía qué hacer con ello.
///
/// Existe porque hay DOS formas de rematar una molécula a partir de aquí: el
/// reparto de orejas de [`universal_molecule_with_ears`] y la propagación de
/// bisagras de [`universal_molecule_propagated`]. El barrido es el mismo; lo que
/// cambia es cómo nacen las bisagras.
/// Lo que el barrido emite: crestas, gussets, las perpendiculares que pidió, y
/// los NODOS INTERIORES con la máscara de esquinas originales de las que vienen
/// —lo que les da profundidad, ver [`tree_meeting_node`].
type SweepOutput = (
    Vec<Segment>,
    Vec<Segment>,
    Vec<(Point2<f64>, usize)>,
    Vec<(Point2<f64>, u64)>,
);

fn sweep_molecule(
    polygon: &[Point2<f64>],
    tree: &Tree,
    nodes: &[NodeId],
    scale: f64,
    ears: &[usize],
    tolerance: f64,
) -> Result<SweepOutput, MoleculeError> {
    active_polygon_check(polygon, tree, nodes, scale, tolerance)?;
    let n = polygon.len();
    if let Some(&side) = ears.iter().find(|&&s| s >= n) {
        return Err(MoleculeError::EarSideOutOfRange { side, sides: n });
    }

    // Normales interiores unitarias de los lados originales. El frente arranca
    // paralelo a ellos; cada esquina se lleva las de sus dos lados en un
    // `SideInfo`, porque tras una partición un lado deja de ser un lado del
    // polígono de entrada.
    let mut side_normals: Vec<Vector2<f64>> = Vec::with_capacity(n);
    for s in 0..n {
        let d = polygon[(s + 1) % n] - polygon[s];
        let u = d / d.norm(); // longitud > 0: ya validada en check_geometry
        side_normals.push(Vector2::new(-u.y, u.x)); // interior = izquierda en CCW
    }

    let mut corners: Vec<SweepCorner> = Vec::with_capacity(n);
    for i in 0..n {
        let ls = (i + n - 1) % n;
        let left = SideInfo {
            normal: side_normals[ls],
            origin: Some(ls),
        };
        let right = SideInfo {
            normal: side_normals[i],
            origin: Some(i),
        };
        let (vel, cot) = corner_kinematics(&left.normal, &right.normal)?;
        corners.push(SweepCorner {
            pos: polygon[i],
            vel,
            cot,
            source: polygon[i],
            left,
            right,
            origins: 1u64 << (i % 64),
        });
    }

    // Longitudes reducidas (ec. (3) de Lang) entre esquinas del frente. La
    // submatriz de cada submolécula se hereda de esta en las particiones.
    let mut lmat = vec![vec![0.0_f64; n]; n];
    for i in 0..n {
        for j in (i + 1)..n {
            let l = scale * tree.path_length(nodes[i], nodes[j])?;
            lmat[i][j] = l;
            lmat[j][i] = l;
        }
    }

    // Presupuesto de deriva de las dobles derivaciones: dos cantidades
    // certificadas cada una a `tolerance` de la misma verdad difieren a lo sumo
    // en 2·tolerance, y una coincidencia transitiva encadena a lo sumo n de
    // ellas. No es un factor a ojo: es la propagación del residuo que
    // `active_polygon_check` certificó.
    let drift_budget = 2.0 * n as f64 * tolerance;

    // El barrido recursivo emite al conjunto COMPARTIDO; las submoléculas de
    // una partición se pegan solas al planarizar (la versión abierta y plana de
    // la operación de combinación de Bowers–Streinu).
    let mut ridges: Vec<Segment> = Vec::new();
    let mut gussets: Vec<Segment> = Vec::new();
    let mut perp_requests: Vec<(Point2<f64>, usize)> = Vec::new();
    let mut inner_nodes: Vec<(Point2<f64>, u64)> = Vec::new();
    sweep_front(
        corners,
        lmat,
        tolerance,
        drift_budget,
        ears,
        &mut ridges,
        &mut gussets,
        &mut perp_requests,
        &mut inner_nodes,
    )?;
    Ok((ridges, gussets, perp_requests, inner_nodes))
}

/// Dónde cruza la bisagra de profundidad `w` a una CRESTA, si la cruza.
///
/// # La idea, que hace innecesaria la ley de reflexión
///
/// Una cresta va del vértice de una esquina —una hoja `u` del árbol— a un nodo
/// interior de profundidad `m`. A lo largo de ella la profundidad recorre el
/// camino de árbol `u → m`, así que la bisagra de profundidad `w` la cruza si y
/// solo si `w` está EN ese camino, y lo hace en la fracción
/// `d_T(u,w) / d_T(u,m)`.
///
/// Eso da los puntos intermedios de la bisagra directamente. No hay que marchar
/// un rayo, ni acertar cómo se refleja, ni adivinar qué se está cruzando: la
/// bisagra es el conjunto de nivel `{profundidad = w}` y sus puntos se calculan,
/// no se persiguen.
///
/// Comprobación en el triángulo: la cresta va de la esquina al incentro, cuya
/// profundidad ES el nodo donde se encuentran las tres hojas. Para `w` igual a
/// ese nodo la fracción vale 1 —el extremo— y la bisagra termina justo ahí, que
/// es lo que se mide.
fn hinge_crosses_ridge(
    tree: &Tree,
    from_depth: NodeId,
    to_depth: NodeId,
    w: NodeId,
    a: Point2<f64>,
    b: Point2<f64>,
    tolerance: f64,
) -> Option<Point2<f64>> {
    let span = tree.path_length(from_depth, to_depth).ok()?;
    if span <= tolerance {
        return None;
    }
    let du = tree.path_length(from_depth, w).ok()?;
    let dv = tree.path_length(w, to_depth).ok()?;
    // `w` en el camino: en un árbol es una igualdad exacta, no una cercanía.
    if (du + dv - span).abs() > tolerance {
        return None;
    }
    let t = du / span;
    if !(tolerance..=1.0 - tolerance).contains(&t) {
        return None; // en un extremo: ese punto ya es vértice, no un cruce
    }
    Some(a + (b - a) * t)
}

/// ¿Se cortan estos dos segmentos en su INTERIOR? Tocarse por un extremo no
/// cuenta: dos bisagras pueden nacer o morir en el mismo punto.
fn segments_cross(
    a: (Point2<f64>, Point2<f64>),
    b: (Point2<f64>, Point2<f64>),
    tolerance: f64,
) -> bool {
    let (p, r) = (a.0, a.1 - a.0);
    let (q, sv) = (b.0, b.1 - b.0);
    let denominator = cross2(&r, &sv);
    if denominator.abs() <= f64::EPSILON {
        return false; // paralelos: no se cruzan en un punto
    }
    let w = q - p;
    let t = cross2(&w, &sv) / denominator;
    let u = cross2(&w, &r) / denominator;
    let inside = |x: f64| x > tolerance && x < 1.0 - tolerance;
    inside(t) && inside(u)
}

/// Tope de quiebros de una bisagra. Cada quiebro la mete en otra cara y una
/// molécula tiene un número finito; el tope está para que un caso patológico
/// falle en vez de colgarse.
const MAX_HINGE_BENDS: usize = 32;

/// Tiende la bisagra desde `start` hasta `target`, QUEBRÁNDOLA en cada cresta.
///
/// # Por qué no vale el segmento recto
///
/// Está demostrado por álgebra: donde una bisagra recta cruza una cresta recta
/// hay cuatro rayos, dos y dos opuestos, así que los sectores son `a`, `180−a`,
/// `a`, `180−a` y la suma alterna vale `4a − 360`. Se anula si y solo si
/// `a = 90°`. Un cruce oblicuo con la bisagra recta viola Kawasaki
/// NECESARIAMENTE.
///
/// # La ley del quiebro
///
/// Al cruzar una cresta se espeja la componente TANGENCIAL,
/// `d' = d − 2·(d · û)·û`, que conserva la normal —el camino sigue avanzando al
/// otro lado— e invierte la paralela. La fija Kawasaki: con la cresta recta los
/// sectores pasan a ser `φ`, `180−φ`, `ψ`, `180−ψ` con `φ + ψ = 180`, y la suma
/// alterna se anula. Comprobado con una cresta sobre el eje X y la bisagra
/// entrando a 30°: sectores 150, 30, 30, 150 y suma alterna exactamente 0.
///
/// # El criterio de aceptación, que es lo que esto tiene de nuevo
///
/// Los dos extremos se conocen ANTES de tender nada: los da la profundidad. Así
/// que la poligonal no se lanza a ciegas — **tiene que ATERRIZAR en `target`**, y
/// si no lo hace se devuelve `None` en vez de emitir un camino inventado.
///
/// Eso hace que las dos leyes se validen mutuamente: la profundidad da los
/// extremos, la reflexión da el camino, y la llegada demuestra que ambas son
/// correctas. Ninguna de las dos podía comprobarse sola.
fn hinge_polyline(
    start: Point2<f64>,
    direction: Vector2<f64>,
    target: Point2<f64>,
    ridges: &[(Point2<f64>, Point2<f64>)],
    tolerance: f64,
) -> Option<Vec<Segment>> {
    let mut out = Vec::new();
    let mut p = start;
    let mut dir = direction;
    for _ in 0..MAX_HINGE_BENDS {
        // ¿Está el destino sobre este tramo, antes de cualquier cresta?
        let to_target = target - p.coords;
        let along = to_target.coords.dot(&dir);
        let off = (to_target.coords - dir * along).norm();
        let target_here = along > tolerance && off <= tolerance;

        // Primer cruce con una cresta, tomándolas como SEGMENTOS y no como
        // rectas: reflejarse en la prolongación de una cresta que no se tiene
        // delante fue el error de la primera versión de esto.
        let mut hit: Option<(f64, Point2<f64>, usize)> = None;
        for (k, (a, b)) in ridges.iter().enumerate() {
            let e = b - a;
            let denominator = cross2(&dir, &e);
            if denominator.abs() <= f64::EPSILON {
                continue;
            }
            let w = a - p;
            let t = cross2(&w, &e) / denominator;
            let u = cross2(&w, &dir) / denominator;
            if t <= tolerance || u <= tolerance || u >= 1.0 - tolerance {
                continue; // detrás, o por un extremo de la cresta
            }
            // Un roce RASANTE no es un cruce. Si el rayo llega casi paralelo a la
            // cresta, espejar la componente tangencial da `d' ≈ −d`: la bisagra
            // se dobla sobre su propio camino y `planar` lo denuncia como cara de
            // área nula. Se mide con el seno del ángulo de incidencia, que es
            // invariante de escala — no con una distancia, que dependería del
            // tamaño del papel.
            let incidence = cross2(&dir, &(e / e.norm())).abs();
            if incidence <= tolerance.sqrt() {
                continue;
            }
            if hit.is_none_or(|(bt, _, _)| t < bt) {
                hit = Some((t, p + dir * t, k));
            }
        }

        match hit {
            Some((t, cut, k)) if !target_here || t < along - tolerance => {
                // Un tramo de longitud casi nula no es un pliegue: es un vértice
                // partido en dos, y `planar` lo denuncia como cara de área nula.
                // Se quiebra igual —el rumbo sí cambia— pero no se emite nada.
                if (cut - p.coords).coords.norm() > tolerance {
                    out.push(Segment::valley((p.x, p.y), (cut.x, cut.y)));
                }
                let (a, b) = ridges[k];
                let e = b - a;
                let length = e.norm();
                if length <= tolerance {
                    return None;
                }
                let u = e / length;
                dir -= u * (2.0 * dir.dot(&u));
                p = cut;
            }
            _ if target_here => {
                if (target - p.coords).coords.norm() > tolerance {
                    out.push(Segment::valley((p.x, p.y), (target.x, target.y)));
                }
                return Some(out);
            }
            // Ni cresta delante ni destino en el camino: la bisagra se perdió.
            _ => return None,
        }
    }
    None
}

/// La molécula universal con las bisagras PROPAGADAS desde los nodos de
/// ramificación del árbol, en vez de repartidas entre lados.
///
/// # Qué cambia respecto de [`universal_molecule_with_ears`]
///
/// Aquella emite `k − 2` perpendiculares desde el nodo de colapso y necesita que
/// alguien de fuera decida qué lados se las llevan. Esta no decide nada: toma
/// TODOS los nodos de ramificación que el árbol pone sobre cada lado y lanza
/// desde cada uno una bisagra hacia dentro, que se refleja en las crestas hasta
/// salir por el borde.
///
/// Regla, verbatim — Lang & Demaine, «Facet Ordering and Crease Assignment in
/// Uniaxial Bases», *Origami⁴* (A K Peters, 2006), pp. 195–196:
///
/// > "we can identify vertices along the axial creases that correspond to the
/// > branch nodes along the tree, and then by propagating hinge creases out from
/// > them (and reflecting the hinge creases when they hit ridge creases), we can
/// > construct all of the hinge creases in the crease pattern."
///
/// # Por qué esto arregla el pegado, y el reparto no podía
///
/// Los nodos de ramificación de un lado los fija el ÁRBOL, y el árbol es el
/// mismo para los dos polígonos que comparten ese lado. Así que los dos emiten
/// bisagra en los mismos puntos y por el mismo sitio: al planarizar, las dos
/// mitades se funden en una bisagra recta que cruza el eje perpendicularmente y
/// deja el vértice de GRADO 4 con sectores 90/90/90/90.
///
/// Con el reparto, en cambio, cada eje interior tenía dos o tres nodos de
/// ramificación y cada vecino ponía bisagra en uno distinto: el punto quedaba
/// con sus dos tramos axiales colineales más UNA sola bisagra, o sea grado 3, y
/// un vértice interior de grado impar no pliega plano jamás. No era un problema
/// de coordinación — no había nada que coordinar.
///
/// # ESTADO: la bisagra se tiende por PROFUNDIDAD. Nadie la llama aún.
///
/// Polígonos que resuelve:
///
/// ```text
///   estrella 4    1 de 1      estrella 7    3 de 5
///   estrella 5    8 de 8      estrella 8    3 de 5
///   estrella 6    4 de 7      bicho         6 de 7
/// ```
///
/// 25 de 33 polígonos. Son DOS construcciones de la misma bisagra y se prueba la
/// molécula entera con cada una: los cruces exactos por profundidad recuperan un
/// polígono de la estrella de 6, y la poligonal reflejada dos del bicho. Elegir
/// por BISAGRA no bastaba —un camino puede no cruzar y aun así estropear la
/// molécula más adelante—, así que se elige por MOLÉCULA.
///
/// Los puntos intermedios se ordenan por ELEVACIÓN, que es la coordenada real del
/// barrido: el conjunto de nivel avanza hacia dentro desde el pie, que está a
/// elevación 0 sobre la frontera. Antes se ordenaban por distancia al pie, que
/// era una heurística. El recuento no cambia al corregirlo —el orden solo importa
/// cuando hay varios cruces, y en los casos medidos no los hay— pero el criterio
/// pasa a ser el correcto en vez del que casualmente funcionaba.
///
/// El árbol con ESPINA —la forma de cualquier animal, y el objetivo real del
/// proyecto— pasa de 4 a 6 de 7 al quebrar la bisagra en vez de tenderla recta.
/// La estrella de 6 pierde uno por un tramo degenerado de la poligonal («cara
/// acotada con área nula»), que es el fleco que queda.
///
/// # Cómo se tiende, y por qué ya no se marcha un rayo
///
/// La bisagra une PUNTOS DE IGUAL PROFUNDIDAD, que es lo que una línea de nivel
/// es. El pie sobre la frontera tiene por profundidad su nodo de ramificación
/// —la biyección camino-axial ↔ árbol— y el barrido emite sus nodos interiores
/// con la máscara de esquinas de las que vienen, cuya profundidad da
/// [`tree_meeting_node`]. Se unen los dos que coinciden.
///
/// Antes esto se intentaba MARCHANDO un rayo desde el pie y reflejándolo en las
/// crestas. Exigía acertar la ley de reflexión Y adivinar qué se estaba cruzando,
/// y fallaba en cuanto una bisagra tenía que cruzar algo. Medido, el cambio de
/// enfoque mejora tres casos: estrella 6 pasa de 1 a 4 de 7, estrella 8 de 2 a 3
/// de 5, y el bicho de 3 a 4 de 7. Los dos extremos se conocen; no hay nada que
/// adivinar.
///
/// La ley de reflexión sigue derivada y comprobada en la historia del proyecto
/// —espejar la componente tangencial, que es lo que Kawasaki obliga— por si
/// hiciera falta para el caso que queda.
///
/// # Lo que falta, y ahora se sabe exactamente qué es
///
/// Los EXTREMOS de la bisagra son correctos —los da la profundidad— pero el
/// camino entre ellos NO es un segmento recto, y eso está demostrado:
///
/// Donde una bisagra recta cruza una cresta recta hay cuatro rayos, dos y dos
/// opuestos, así que los sectores son `a`, `180−a`, `a`, `180−a` y la suma
/// alterna vale `4a − 360`. **Se anula si y solo si `a = 90°`.** Un cruce
/// oblicuo con la bisagra recta viola Kawasaki necesariamente, y es justo lo que
/// mide el gate en los casos que fallan: grado 4 y suma alterna de unos 20°.
///
/// Así que el camino tiene que QUEBRARSE en cada cresta, que es lo que Lang &
/// Demaine llaman «reflecting». Las dos piezas encajan: la profundidad da los
/// extremos, la ley de reflexión —espejar la componente tangencial, ya derivada y
/// comprobada— da el camino, y que la poligonal ATERRICE en el extremo previsto
/// es la comprobación de que ambas son correctas.
///
/// La poligonal reflejada YA se tiende (ver [`hinge_polyline`]), con el
/// criterio de aceptación que hacía falta: los dos extremos se conocen de
/// antemano, así que el camino tiene que ATERRIZAR en el previsto o no se emite.
/// Eso hace que las dos leyes se validen mutuamente —la profundidad da los
/// extremos, la reflexión da el camino, la llegada demuestra que ambas son
/// correctas— algo que marchar a ciegas no podía comprobar.
///
/// # El fleco que queda, y tres intentos que NO lo movieron
///
/// En la estrella de 6, tres de sus siete polígonos mueren en «cara acotada con
/// área nula»: algo de la poligonal degenera al planarizar. Se probaron tres
/// cosas y ninguna cambió el recuento, así que quedan escritas para no repetirse:
///
/// 1. Descartar los tramos de longitud casi nula al emitirlos.
/// 2. Descartar los roces RASANTES con una cresta —donde `d' ≈ −d` y la bisagra
///    se doblaría sobre su propio camino—, medidos por el seno del ángulo de
///    incidencia, que es invariante de escala.
/// 3. Emparejar los pies de distinta cara antes de tender (ya estaba).
///
/// Las dos primeras se CONSERVAN aunque no muevan estos casos: el defecto que
/// evitan es real y silencioso —un vértice partido en dos, una bisagra doblada
/// sobre sí— y aparecería en cuanto la geometría lo permitiera. Pero conviene
/// saber que no son la causa de lo que hoy falla.
///
/// Y la causa tampoco es la que parecía. Se instrumentó la emisión y se buscaron
/// SOLAPES COLINEALES entre los segmentos que salen de aquí —una bisagra corriendo
/// por encima de una cresta, que es lo que produciría una cara de área nula—:
/// **no hay ninguno**, en ninguno de los siete polígonos. La degeneración no está
/// en la entrada, aparece DURANTE la planarización.
///
/// # LO QUE EL ERROR ACABÓ DICIENDO, y es un invariante que faltaba
///
/// Al hacer que `planar` nombrase la cara degenerada y que el gate trajera los
/// sectores, los polígonos que fallan por Kawasaki resultaron ser todos del mismo
/// tipo. Ejemplo: sectores `[106.84, 73.16, 118.15, 61.85]`, que suman **180 y
/// 180 por pares**. Eso significa DOS RECTAS cruzándose, cada una con sus rayos
/// opuestos — y la suma alterna vale exactamente 90°.
///
/// No es una bisagra cruzando una cresta: ahí sí se quiebra. Son **dos bisagras
/// cruzándose entre sí**. Y eso no puede pasar:
///
/// > Las bisagras son CONJUNTOS DE NIVEL de la profundidad, y dos niveles
/// > distintos de una misma función NUNCA se cortan.
///
/// Así que un cruce entre bisagras es la prueba de que al menos una está mal
/// trazada. Es un invariante barato y potente: no hace falta saber cuál es el
/// camino correcto para detectar que el emitido no lo es.
///
/// **Ya está puesto**: cada camino se comprueba contra los ya tendidos y, cuando
/// una profundidad tiene VARIOS destinos, se elige el que llega sin cruzar en vez
/// del primero de la lista. Medido, el recuento no se mueve —en estos casos hay
/// un solo destino por profundidad, así que no hay entre qué elegir— pero el
/// fallo cambia de naturaleza y a mejor: donde antes se emitía una bisagra
/// demostrablemente mal trazada y el gate la cazaba por Kawasaki, ahora no se
/// emite nada y se denuncia como pliegue que FALTA. Es la diferencia entre un
/// patrón equivocado y un patrón incompleto, y este proyecto prefiere el segundo.
///
/// Lo que queda es encontrar el camino BUENO cuando el único candidato cruza.
///
/// Tampoco emite pseudohinges (Lang & Demaine p. 196).
///
/// `design` sigue usando [`universal_molecule_with_ears`], así que nada de esto
/// afecta todavía a la cobertura del diseño.
pub fn universal_molecule_propagated(
    polygon: &[Point2<f64>],
    tree: &Tree,
    nodes: &[NodeId],
    scale: f64,
    tolerance: f64,
) -> Result<CreasePattern, MoleculeError> {
    // DOS CONSTRUCCIONES de la misma bisagra, y se prueba la molécula ENTERA con
    // cada una. Los cruces exactos por profundidad son lo correcto en teoría,
    // pero el ORDEN en que se recorren los puntos intermedios es hoy una
    // heurística —distancia al pie— y en algunas moléculas la falla; la poligonal
    // reflejada no necesita ese orden porque lo descubre al avanzar.
    //
    // Medido, polígonos resueltos: por conjunto de nivel, estrella 6 sube de 3 a
    // 4 de 7 y el bicho baja de 6 a 4; por reflexión, al revés. Elegir por
    // BISAGRA no basta —un camino puede no cruzar y aun así estropear la molécula
    // más adelante—, así que se elige por MOLÉCULA: la que sale válida.
    match propagated_with(polygon, tree, nodes, scale, tolerance, true) {
        Ok(cp) => Ok(cp),
        Err(primero) => propagated_with(polygon, tree, nodes, scale, tolerance, false)
            .map_err(|_| primero),
    }
}

#[allow(clippy::too_many_arguments)]
fn propagated_with(
    polygon: &[Point2<f64>],
    tree: &Tree,
    nodes: &[NodeId],
    scale: f64,
    tolerance: f64,
    level_set: bool,
) -> Result<CreasePattern, MoleculeError> {
    let n = polygon.len();
    // El barrido se corre SIN orejas: sus perpendiculares se descartan a
    // propósito, porque es justo lo que esta función sustituye.
    let (ridges, gussets, _, inner_nodes) =
        sweep_molecule(polygon, tree, nodes, scale, &[], tolerance)?;

    let mut segments: Vec<Segment> = ridges;
    segments.extend(gussets);

    // TODOS los pies primero, agrupados por PROFUNDIDAD.
    //
    // El recorrido lado a lado no basta: dos pies de LADOS DISTINTOS pueden
    // compartir nodo de ramificación, y entonces la bisagra que los une atraviesa
    // la molécula de parte a parte sin pasar por ningún nodo interior. Tratarlos
    // por separado dejaba esa bisagra sin emitir y el vértice de grado impar.
    // Cada pie con la dirección interior de SU lado: la bisagra arranca
    // perpendicular al camino axial, y luego se quiebra en las crestas.
    type Foot = (Point2<f64>, Vector2<f64>);
    let mut feet_by_depth: std::collections::BTreeMap<NodeId, Vec<Foot>> = Default::default();
    for side in 0..n {
        let (a, b) = (polygon[side], polygon[(side + 1) % n]);
        let (nu, nv) = (nodes[side], nodes[(side + 1) % n]);
        let span = tree.path_length(nu, nv)?;
        if span <= tolerance {
            continue;
        }
        let d = b - a;
        let length = d.norm();
        if length <= tolerance {
            return Err(MoleculeError::DegenerateEdge { edge: side });
        }
        let inward = Vector2::new(-d.y, d.x) / length; // interior = izquierda en CCW
        for (branch, from_u) in path_branch_nodes(tree, nu, nv) {
            let t = from_u / span;
            // Un pie pegado a una esquina no abre solapa nueva: la esquina ya es
            // un vértice y meterlo otra vez solo crea una arista de longitud nula.
            if t * length <= tolerance || (1.0 - t) * length <= tolerance {
                continue;
            }
            feet_by_depth.entry(branch).or_default().push((a + d * t, inward));
        }
    }

    // La profundidad de cada nodo interior que el barrido emitió.
    let depth_of_inner: Vec<(Point2<f64>, Option<NodeId>)> = inner_nodes
        .iter()
        .map(|(p, mask)| {
            let members: Vec<NodeId> = (0..n)
                .filter(|i| mask >> (i % 64) & 1 == 1)
                .map(|i| nodes[i])
                .collect();
            (*p, tree_meeting_node(tree, &members, tolerance))
        })
        .collect();

    // La PROFUNDIDAD de los dos extremos de cada cresta, reconstruida: el origen
    // es una esquina del polígono (y entonces su hoja) o un nodo interior (y
    // entonces su nodo de encuentro); el destino es siempre un nodo interior.
    // Con eso, `hinge_crosses_ridge` sabe dónde corta cada bisagra.
    let depth_at = |p: Point2<f64>| -> Option<NodeId> {
        for (i, c) in polygon.iter().enumerate() {
            if (p - c.coords).coords.norm() <= tolerance {
                return Some(nodes[i]);
            }
        }
        depth_of_inner
            .iter()
            .find(|(q, _)| (p - q.coords).coords.norm() <= tolerance)
            .and_then(|(_, w)| *w)
    };
    let ridge_depths: Vec<(Point2<f64>, Point2<f64>, NodeId, NodeId)> = segments
        .iter()
        .filter_map(|sg| {
            let a = Point2::new(sg.p1.0, sg.p1.1);
            let b = Point2::new(sg.p2.0, sg.p2.1);
            Some((a, b, depth_at(a)?, depth_at(b)?))
        })
        .collect();

    // Y ahora la bisagra de cada profundidad: une los puntos que la comparten,
    // QUEBRÁNDOSE en cada cresta que encuentre. El recto solo vale sin crestas en
    // medio, y por qué está demostrado en `hinge_polyline`.
    let ridge_lines: Vec<(Point2<f64>, Point2<f64>)> = segments
        .iter()
        .map(|s| (Point2::new(s.p1.0, s.p1.1), Point2::new(s.p2.0, s.p2.1)))
        .collect();
    let mut hinges: Vec<Segment> = Vec::new();
    for (branch, feet) in feet_by_depth {
        let inner: Vec<Point2<f64>> = depth_of_inner
            .iter()
            .filter(|(_, w)| *w == Some(branch))
            .map(|(p, _)| *p)
            .collect();
        for (i, (foot, inward)) in feet.iter().enumerate() {
            // TODOS los destinos de esa profundidad, no solo el primero: los
            // nodos interiores que la comparten y, si no hay ninguno, el otro
            // pie. Antes se cogía `inner.first()` sin más, que es elegir a ciegas
            // cuando hay varios.
            let mut targets: Vec<Point2<f64>> = inner.clone();
            if targets.is_empty() && feet.len() == 2 {
                targets.push(feet[1 - i].0);
            }

            let elegido = targets.into_iter().find_map(|target| {
                if (target - foot.coords).coords.norm() <= tolerance {
                    return None;
                }
                // Los puntos por donde pasa la bisagra: los cruces EXACTOS con
                // cada cresta cuyo camino de árbol contenga esta profundidad.
                // Se calculan, no se persiguen — ver `hinge_crosses_ridge`.
                // En el modo de REFLEXIÓN no se calculan puntos intermedios: la
                // poligonal los descubre al avanzar. Mezclar los dos daba el
                // segmento recto, que es justo la construcción que ya se demostró
                // incorrecta (Kawasaki obliga a 90° en un cruce recto).
                if !level_set {
                    let camino =
                        hinge_polyline(*foot, *inward, target, &ridge_lines, tolerance)?;
                    let cruza = camino.iter().any(|nuevo| {
                        let na = (
                            Point2::new(nuevo.p1.0, nuevo.p1.1),
                            Point2::new(nuevo.p2.0, nuevo.p2.1),
                        );
                        hinges.iter().any(|viejo| {
                            let va = (
                                Point2::new(viejo.p1.0, viejo.p1.1),
                                Point2::new(viejo.p2.0, viejo.p2.1),
                            );
                            segments_cross(na, va, tolerance)
                        })
                    });
                    return (!cruza).then_some(camino);
                }
                let mut puntos: Vec<Point2<f64>> = ridge_depths
                    .iter()
                    .filter_map(|(a, b, da, db)| {
                        hinge_crosses_ridge(tree, *da, *db, branch, *a, *b, tolerance)
                    })
                    .collect();
                puntos.push(target);
                // Ordenados por ELEVACIÓN, no por distancia al pie.
                //
                // El conjunto de nivel avanza hacia DENTRO: el pie está sobre la
                // frontera, a elevación 0, y el destino es el punto más hondo. La
                // distancia al pie era una heurística y en algunas moléculas
                // ordenaba mal —el bicho perdía dos polígonos por eso—. La
                // elevación es la coordenada real del barrido.
                //
                // En un polígono CONVEXO la elevación de un punto es su distancia
                // mínima a los lados: el frente a altura h es el conjunto de
                // puntos a distancia ≥ h de todos ellos, y cada esquina del frente
                // está a distancia exactamente h de sus dos lados. Por eso el
                // incentro de un triángulo tiene elevación igual al inradio.
                let elevation = |p: Point2<f64>| -> f64 {
                    (0..n)
                        .map(|k| {
                            let (a, b) = (polygon[k], polygon[(k + 1) % n]);
                            let e = b - a;
                            let len = e.norm();
                            if len <= tolerance {
                                f64::INFINITY
                            } else {
                                ((p - a.coords).coords.x * e.y
                                    - (p - a.coords).coords.y * e.x)
                                    .abs()
                                    / len
                            }
                        })
                        .fold(f64::INFINITY, f64::min)
                };
                puntos.sort_by(|p, q| elevation(*p).total_cmp(&elevation(*q)));
                let mut camino = Vec::new();
                let mut cursor = *foot;
                for punto in puntos {
                    if (punto - cursor.coords).coords.norm() > tolerance {
                        camino.push(Segment::valley(
                            (cursor.x, cursor.y),
                            (punto.x, punto.y),
                        ));
                        cursor = punto;
                    }
                    if (cursor - target.coords).coords.norm() <= tolerance {
                        break;
                    }
                }
                // Si el conjunto de nivel no da camino, se recurre a la
                // poligonal reflejada. Son DOS construcciones de lo mismo: los
                // cruces exactos por profundidad son lo correcto en teoría, pero
                // el ORDEN en que se recorren es hoy una heurística —distancia al
                // pie— y en algunas moléculas la falla. La reflejada no necesita
                // ese orden porque lo descubre al avanzar.
                //
                // Medido: por cruces exactos, la estrella de 6 sube de 3 a 4 de 7
                // y el bicho baja de 6 a 4; con las dos, se conservan ambos
                // máximos. La elección no es estética: se queda la que produce una
                // molécula válida.
                let camino = if camino.is_empty() {
                    hinge_polyline(*foot, *inward, target, &ridge_lines, tolerance)?
                } else {
                    camino
                };
                // EL INVARIANTE DE NO CRUCE: las bisagras son conjuntos de nivel
                // de la profundidad, y dos niveles distintos nunca se cortan. Un
                // camino que cruza a otro ya tendido está mal, y se sabe SIN
                // conocer cuál es el correcto.
                let cruza = camino.iter().any(|nuevo| {
                    let na = (
                        Point2::new(nuevo.p1.0, nuevo.p1.1),
                        Point2::new(nuevo.p2.0, nuevo.p2.1),
                    );
                    hinges.iter().any(|viejo| {
                        let va = (
                            Point2::new(viejo.p1.0, viejo.p1.1),
                            Point2::new(viejo.p2.0, viejo.p2.1),
                        );
                        segments_cross(na, va, tolerance)
                    })
                });
                if !cruza {
                    return Some(camino);
                }
                // El conjunto de nivel cruzó: se prueba la reflejada antes de
                // rendirse.
                let alterna = hinge_polyline(*foot, *inward, target, &ridge_lines, tolerance)?;
                let cruza_alterna = alterna.iter().any(|nuevo| {
                    let na = (
                        Point2::new(nuevo.p1.0, nuevo.p1.1),
                        Point2::new(nuevo.p2.0, nuevo.p2.1),
                    );
                    hinges.iter().any(|viejo| {
                        let va = (
                            Point2::new(viejo.p1.0, viejo.p1.1),
                            Point2::new(viejo.p2.0, viejo.p2.1),
                        );
                        segments_cross(na, va, tolerance)
                    })
                });
                (!cruza_alterna).then_some(alterna)
            });
            if let Some(camino) = elegido {
                hinges.extend(camino);
            }
            if inner.is_empty() {
                break; // con dos pies basta tenderla una vez
            }
        }
    }
    // PSEUDOHINGES (Lang & Demaine 2006, p. 196). Un vértice de inset que no
    // queda conectado a la frontera por ninguna bisagra recibe una crease propia
    // que baja hasta ella. No mapea a ningún nodo de ramificación —por eso no es
    // una bisagra— y va siempre plegada.
    //
    // Aquí eso es: un nodo interior del barrido al que no llega ninguna bisagra
    // queda con solo sus crestas, y si son un número impar el vértice no puede
    // plegar. La pseudohinge cierra esa cuenta.
    //
    // MEDIDO, y el número total no lo delata: se dispara 6 veces sobre los 33
    // polígonos y la cuenta de moléculas válidas no se mueve. No es que no haga
    // nada — es que las moléculas donde salta tienen MÁS de un vértice roto. Sin
    // ella, la estrella de 6 y el bicho fallan por un vértice de grado 3; con
    // ella ese vértice desaparece y el gate pasa a quejarse del siguiente. Los 6
    // disparos caen todos en moléculas que ya fallaban: ninguna sana se toca.
    // Fijado en `pseudohinges_cierran_la_clase_de_grado_impar`.
    //
    // Los extremos se llevan aparte porque el bucle añade bisagras mientras
    // pregunta por ellas: una pseudohinge recién tendida también cuenta como
    // llegada para el nodo siguiente.
    let mut extremos: Vec<Point2<f64>> = hinges
        .iter()
        .flat_map(|h| [Point2::new(h.p1.0, h.p1.1), Point2::new(h.p2.0, h.p2.1)])
        .collect();
    for (node, _) in &depth_of_inner {
        if extremos.iter().any(|e| (e - node.coords).coords.norm() <= tolerance) {
            continue;
        }
        // Baja al lado más cercano, perpendicular: es la dirección de elevación
        // decreciente, la misma en la que la bisagra alcanzaría la frontera.
        let mut best: Option<(f64, Point2<f64>)> = None;
        for k in 0..n {
            let (a, b) = (polygon[k], polygon[(k + 1) % n]);
            let e = b - a;
            let len2 = e.norm_squared();
            if len2 <= tolerance * tolerance {
                continue;
            }
            let t = ((node - a.coords).coords.dot(&e) / len2).clamp(0.0, 1.0);
            let foot = a + e * t;
            let d = (node - foot.coords).coords.norm();
            if d > tolerance && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, foot));
            }
        }
        if let Some((_, foot)) = best {
            hinges.push(Segment::valley((node.x, node.y), (foot.x, foot.y)));
            extremos.push(*node);
            extremos.push(foot);
        }
    }

    segments.extend(hinges);

    // El borde va con las esquinas SOLAS. Los pies ya son extremo de su bisagra,
    // así que `planarize` los descubre al partir el lado por donde lo toca, y
    // salen con la posición EXACTA que se calculó.
    //
    // Insertarlos a mano parecía lo correcto —este módulo sabe dónde caen— y
    // está MEDIDO que estropea el arreglo: con los pies dentro, el incentro sale
    // de grado 3 y 5 en vez de 6; sin ellos, el arreglo es el que la teoría
    // predice (7 vértices, incentro de grado 6, el resto en el borde). El lado
    // ya se parte solo, y meterlo dos veces es lo que lo rompe.
    let border: Vec<(f64, f64)> = polygon.iter().map(|p| (p.x, p.y)).collect();
    let cp = planarize_with_border(&border, &segments)?;

    // EL GATE, y es OTRO que el de la puerta de las orejas — a propósito.
    //
    // Aquella comprueba plano-plegabilidad con la asignación canónica que ella
    // misma inventa. Esta no inventa ninguna: la montaña/valle de una bisagra la
    // decide el ENRAIZADO, que es posterior y ortogonal a construir la geometría
    // (Lang & Demaine §3.2). Pedirle aquí una asignación válida sería exigirle
    // algo que no es asunto suyo, y de hecho la rechazaba por «3 montañas, 0
    // valles» cuando la geometría era correcta.
    //
    // Así que se comprueba lo que SÍ es asunto suyo, y es independiente de la
    // asignación: que todo vértice interior tenga grado PAR —si no, no hay
    // asignación posible, sea cual sea— y que cumpla KAWASAKI, que es condición
    // de la geometría sola. Quien decide la M/V es `design`, que ya lo hace para
    // los ejes.
    for v in 0..cp.vertices.len() {
        if cp.vertices[v].is_boundary {
            continue;
        }
        let mut rays: Vec<f64> = cp
            .creases
            .iter()
            .filter(|c| {
                (c.v0 == v || c.v1 == v)
                    && !matches!(
                        c.assignment,
                        crate::cp::CreaseAssignment::Border | crate::cp::CreaseAssignment::Flat
                    )
            })
            .map(|c| {
                let other = if c.v0 == v { c.v1 } else { c.v0 };
                let d = cp.vertices[other].position - cp.vertices[v].position;
                d.y.atan2(d.x)
            })
            .collect();
        let position = cp.vertices[v].position;
        if rays.len() % 2 == 1 {
            return Err(MoleculeError::PropagationLeftBadVertex {
                x: position.x,
                y: position.y,
                degree: rays.len(),
                alternating: f64::NAN,
                sectors: Vec::new(),
            });
        }
        rays.sort_by(f64::total_cmp);
        let k = rays.len();
        let alternating: f64 = (0..k)
            .map(|i| {
                let mut sector = rays[(i + 1) % k] - rays[i];
                if sector < 0.0 {
                    sector += std::f64::consts::TAU;
                }
                if i % 2 == 0 {
                    sector
                } else {
                    -sector
                }
            })
            .sum();
        if alternating.abs() > tolerance * k as f64 {
            let sectors: Vec<f64> = (0..k)
                .map(|i| {
                    let mut sector = rays[(i + 1) % k] - rays[i];
                    if sector < 0.0 {
                        sector += std::f64::consts::TAU;
                    }
                    sector.to_degrees()
                })
                .collect();
            return Err(MoleculeError::PropagationLeftBadVertex {
                x: position.x,
                y: position.y,
                degree: k,
                alternating,
                sectors,
            });
        }
    }
    Ok(cp)
}

/// La molécula universal con la elección de OREJAS dictada desde fuera.
///
/// # Por qué existe, y por qué la elección no puede ser local
///
/// En el nodo de colapso del barrido hay `k` crestas montaña, así que Maekawa
/// (|M − V| = 2) admite EXACTAMENTE `k − 2` valles: `k − 2` de los `k` lados se
/// llevan una perpendicular —la «oreja»— y dos se quedan sin ella. Eso es un
/// teorema, no una preferencia. Un triángulo se lleva UNA oreja: es la rabbit
/// ear clásica de grado 4 (3M + 1V).
///
/// Lo que sí es una elección es CUÁLES. [`universal_molecule`] la hace por un
/// criterio geométrico local, y para una molécula suelta es la respuesta
/// correcta: no depende del etiquetado de la entrada, así que el CP sale
/// invariante por rotación.
///
/// Pero una molécula suelta es un caso raro. Al PEGAR dos moléculas por un
/// camino activo compartido, ese lado deja de ser borde del papel y los pies que
/// caen sobre él pasan a ser vértices INTERIORES. Si una molécula pone oreja
/// ahí y la vecina no, el pie queda de grado 3 — y un vértice interior de grado
/// impar no pliega plano jamás, se pinte como se pinte (Maekawa pediría
/// |M − V| = 2 con M + V = 3). Está medido en `tests/axis_assembly_test.rs`:
/// con la elección local, la estrella de 5 deja seis vértices así, y las 2¹⁴
/// asignaciones M/V posibles fallan todas.
///
/// El sitio del pie no está en duda —lo fija el árbol, y las dos moléculas lo
/// calculan igual hasta 1e-12—; lo que hay que acordar es QUIÉN lo emite. Por
/// eso la elección sube a quien ve a los dos vecinos: [`crate::design`].
///
/// # El contrato
///
/// `ears` son índices de lado del polígono de ENTRADA (del vértice `i` al
/// `i + 1`). Es una petición que se atiende o se denuncia, nunca a medias:
///
/// - Se sirven primero, en su orden canónico, y lo que sobre hasta `k − 2` se
///   completa con el criterio geométrico de siempre. Con `ears` vacío el
///   resultado es idéntico al de [`universal_molecule`], bit a bit.
/// - Si algún lado pedido no acaba con oreja, sale
///   [`MoleculeError::EarsNotHonoured`] con lo pedido y lo concedido. Pasa
///   cuando se piden más de `k − 2`, y cuando el lado ya había muerto en una
///   fusión o una partición y por tanto no llega al terminal.
pub fn universal_molecule_with_ears(
    polygon: &[Point2<f64>],
    tree: &Tree,
    nodes: &[NodeId],
    scale: f64,
    ears: &[usize],
    tolerance: f64,
) -> Result<CreasePattern, MoleculeError> {
    let n = polygon.len();
    let (ridges, gussets, perp_requests, _inner_nodes) =
        sweep_molecule(polygon, tree, nodes, scale, ears, tolerance)?;

    // EL CONTRATO DE LAS OREJAS, comprobado antes de seguir. Quien coordina
    // entre moléculas vecinas necesita saber si se le hizo caso: un patrón que
    // finge haber atendido la petición es peor que un error, porque el defecto
    // no aparece hasta el ensamblado y allí ya no se sabe de quién es.
    if !ears.is_empty() {
        let mut granted: Vec<usize> = perp_requests.iter().map(|(_, s)| *s).collect();
        granted.sort_unstable();
        granted.dedup();
        let mut requested: Vec<usize> = ears.to_vec();
        requested.sort_unstable();
        requested.dedup();
        if requested.iter().any(|s| !granted.contains(s)) {
            return Err(MoleculeError::EarsNotHonoured { requested, granted });
        }
    }

    // ------------------------------------------------------------------
    // Ensamblaje: pies de perpendicular como esquinas EXPLÍCITAS del borde
    // (misma lección que la rabbit ear: este módulo ya sabe que el pie está
    // en el lado; hacer que `planar` lo redescubra sería preguntar con
    // tolerancia algo que se sabe con certeza).
    // ------------------------------------------------------------------
    // (parámetro sobre el lado, pie, nodo) de una perpendicular pendiente.
    type SidePerp = (f64, Point2<f64>, Point2<f64>);
    let mut segments = ridges;
    segments.extend(gussets); // los valles de partición, dibujados una sola vez
    let mut requests_by_side: Vec<Vec<SidePerp>> = vec![Vec::new(); n];
    for (node, side) in perp_requests {
        let a = polygon[side];
        let b = polygon[(side + 1) % n];
        let d = b - a;
        let len2 = d.norm_squared();
        let len = len2.sqrt();
        // EL PIE LO FIJA EL ÁRBOL, NO ESTE BARRIDO.
        //
        // Aquí había una proyección ortogonal del nodo de colapso sobre el lado.
        // Es incorrecta, y la literatura lo dice: Lang & Demaine, «Facet Ordering
        // and Crease Assignment in Uniaxial Bases», Origami⁴ (A K Peters, 2006),
        // pp. 195–196 — «along any axial path in the crease pattern, there is a
        // one-to-one mapping between any point on the path and a unique point on
        // the metric tree. In particular, we can identify points on the crease
        // pattern that map to branch nodes on the metric tree. Such points must
        // be incident to hinge creases.»
        //
        // O sea: el pie es el punto del camino axial que, bajo esa biyección,
        // corresponde a un NODO DE RAMIFICACIÓN del árbol; sobre el lado que va
        // de la hoja `u` a la hoja `v` está en el parámetro
        // `t = d_T(u, w) / d_T(u, v)`. Depende solo del árbol y de las dos hojas
        // —comunes a los DOS polígonos que comparten el lado— así que el pie sale
        // idéntico desde ambos lados por construcción.
        //
        // POR QUÉ NO SE NOTABA. En un triángulo la rabbit ear no tiene grados de
        // libertad: el pie es el punto de tangencia del incírculo, y sus
        // longitudes de tangente SON las distancias de las hojas al único nodo
        // interno. Coincide con el árbol por geometría, y cualquier proyección
        // razonable acierta. Medido: la estrella de 5, toda triángulos, a 1e-12.
        // En cuadriláteros el barrido es multinivel y la proyección desliza el
        // pie. Medido: sobre un mismo eje de la estrella de 6, un polígono lo
        // ponía en (0.3333, 1.5000) y el vecino en (0.4258, 1.6387) — dos
        // vértices de grado 3, y por tanto un patrón que no pliega.
        let projected = (node - a).dot(&d) / len2;
        let t = {
            let (nu, nv) = (nodes[side], nodes[(side + 1) % n]);
            let span = tree.path_length(nu, nv)?;
            let anchored = if span > tolerance {
                path_branch_nodes(tree, nu, nv)
                    .into_iter()
                    .map(|(_, from_u)| from_u / span)
                    // Cuál de los nodos de ramificación es lo decide el barrido
                    // (es el que colapsó); el ÁRBOL solo corrige DÓNDE cae.
                    .min_by(|x, y| {
                        (x - projected)
                            .abs()
                            .total_cmp(&(y - projected).abs())
                    })
            } else {
                None
            };
            anchored.unwrap_or(projected)
        };
        if !t.is_finite() || t * len < -tolerance || (1.0 - t) * len < -tolerance {
            return Err(MoleculeError::Internal(
                "pie de perpendicular fuera de su lado",
            ));
        }
        // Pegado a un extremo → se usa el vértice EXACTO y no se inserta
        // esquina nueva: el segmento y el borde deben contar la misma historia.
        let foot = if t * len <= tolerance {
            a
        } else if (1.0 - t) * len <= tolerance {
            b
        } else {
            a + d * t
        };
        if (node - foot).norm() <= tolerance {
            return Err(MoleculeError::Internal(
                "perpendicular degenerada: el nodo toca el borde",
            ));
        }
        requests_by_side[side].push((t, foot, node));
    }
    let mut feet_by_side: Vec<Vec<Point2<f64>>> = vec![Vec::new(); n];
    for (side, mut reqs) in requests_by_side.into_iter().enumerate() {
        // Orden canónico a lo largo del lado; el desempate por nodo hace la
        // canonicalización de pies casi coincidentes independiente del orden
        // de emisión.
        reqs.sort_by(|x, y| x.0.total_cmp(&y.0).then_with(|| point_cmp(&x.2, &y.2)));
        let a = polygon[side];
        let b = polygon[(side + 1) % n];
        for (_, foot, node) in reqs {
            let foot = match feet_by_side[side].last() {
                // Dos perpendiculares con pies indistinguibles comparten el
                // pie canónico: dos esquinas de borde a distancia sub-tolerancia
                // serían la ambigüedad que este ensamblaje existe para evitar.
                Some(prev) if (foot - prev).norm() <= tolerance => *prev,
                _ => {
                    if foot != a && foot != b {
                        feet_by_side[side].push(foot);
                    }
                    foot
                }
            };
            segments.push(Segment::valley((node.x, node.y), (foot.x, foot.y)));
        }
    }
    let mut border: Vec<(f64, f64)> = Vec::new();
    for i in 0..n {
        border.push((polygon[i].x, polygon[i].y));
        for f in &feet_by_side[i] {
            border.push((f.x, f.y));
        }
    }
    let cp = planarize_with_border(&border, &segments)?;

    // El GATE. La asignación canónica no tiene teorema general de Kawasaki en
    // los terminales; esta función NO emite lo que no puede defender.
    if let Err(violations) = local_flat_foldability_check(&cp, tolerance) {
        return Err(MoleculeError::CanonicalAssignmentDoesNotFold { violations });
    }
    Ok(cp)
}

// ---------------------------------------------------------------------------
// Geometría de la rabbit ear
// ---------------------------------------------------------------------------

/// El nodo del árbol donde SE ENCUENTRAN un conjunto de hojas: el punto por el
/// que pasan todos los caminos entre ellas dos a dos.
///
/// # Para qué, y por qué es la pieza que faltaba
///
/// La bisagra es una línea de PROFUNDIDAD constante, y la profundidad de un punto
/// es el punto del árbol métrico al que va a parar cuando el papel se pliega
/// (Lang & Demaine, *Origami⁴* 2006, p. 195). Sobre la frontera esa profundidad
/// ya se sabe calcular —es la biyección camino-axial ↔ árbol de
/// [`path_branch_nodes`]— pero para el INTERIOR faltaba.
///
/// Y para los nodos que el barrido genera al colapsar o fusionar, la respuesta es
/// esta: un nodo donde coalescen las esquinas de un grupo de hojas tiene por
/// profundidad el nodo del árbol donde esas hojas se encuentran. En un triángulo
/// cuyas tres esquinas cuelgan de un mismo nodo, el incentro tiene por
/// profundidad ese nodo — y por eso las tres bisagras del triángulo terminan
/// justo ahí: los tres pies y el incentro comparten profundidad.
///
/// # El criterio, y por qué es exacto
///
/// `w` está en el camino de `u` a `v` si y solo si
/// `d(u,w) + d(w,v) = d(u,v)`. Es una igualdad EXACTA en un árbol, no una
/// cercanía: no hay atajos entre dos nodos. Se pide para TODOS los pares del
/// grupo, y entre los que cumplen se elige el más alejado de las hojas —el más
/// profundo—, que es donde el grupo entero converge y no un punto de paso
/// anterior.
///
/// Devuelve `None` si el grupo tiene menos de dos hojas o si ningún nodo cumple,
/// que en un árbol bien formado no debería ocurrir y por eso no se inventa nada.
pub fn tree_meeting_node(tree: &Tree, leaves: &[NodeId], tolerance: f64) -> Option<NodeId> {
    if leaves.len() < 2 {
        return None;
    }
    let mut best: Option<(NodeId, f64)> = None;
    for w in 0..tree.node_count() {
        let mut ok = true;
        let mut closest = f64::INFINITY;
        for (i, &u) in leaves.iter().enumerate() {
            let Ok(du) = tree.path_length(u, w) else {
                ok = false;
                break;
            };
            closest = closest.min(du);
            for &v in leaves.iter().skip(i + 1) {
                let (Ok(dv), Ok(duv)) = (tree.path_length(w, v), tree.path_length(u, v)) else {
                    ok = false;
                    break;
                };
                if (du + dv - duv).abs() > tolerance {
                    ok = false;
                    break;
                }
            }
            if !ok {
                break;
            }
        }
        if ok && best.is_none_or(|(_, d)| closest > d) {
            best = Some((w, closest));
        }
    }
    best.map(|(w, _)| w)
}

/// Nodos de RAMIFICACIÓN del camino de árbol `u → v`, con su distancia desde `u`.
///
/// Un nodo de grado ≥ 3 es donde el árbol se abre, y es lo que Lang & Demaine
/// (Origami⁴, 2006, pp. 195–196) identifican con los puntos del camino axial que
/// llevan bisagra. Los de grado 2 no cuentan: no son ramificación, solo un punto
/// de paso —los produce este mismo proyecto al partir una arista para colgar un
/// stub— y no abren ninguna solapa nueva.
pub fn path_branch_nodes_for_test(tree: &Tree, u: NodeId, v: NodeId) -> Vec<(NodeId, f64)> {
    path_branch_nodes(tree, u, v)
}

fn path_branch_nodes(tree: &Tree, u: NodeId, v: NodeId) -> Vec<(NodeId, f64)> {
    let n = tree.node_count();
    let mut adjacency: Vec<Vec<(NodeId, f64)>> = vec![Vec::new(); n];
    for e in tree.edges() {
        adjacency[e.a].push((e.b, e.length));
        adjacency[e.b].push((e.a, e.length));
    }
    let mut previous = vec![usize::MAX; n];
    let mut distance = vec![f64::NAN; n];
    let mut queue = std::collections::VecDeque::from([u]);
    distance[u] = 0.0;
    while let Some(x) = queue.pop_front() {
        for &(y, w) in &adjacency[x] {
            if distance[y].is_nan() {
                distance[y] = distance[x] + w;
                previous[y] = x;
                queue.push_back(y);
            }
        }
    }
    if distance[v].is_nan() {
        return Vec::new(); // el árbol es conexo, pero no se adivina: se dice
    }
    let mut out = Vec::new();
    let mut cursor = v;
    while cursor != u {
        if cursor != v && tree.degree(cursor).is_some_and(|d| d >= 3) {
            out.push((cursor, distance[cursor]));
        }
        cursor = previous[cursor];
    }
    // Orden canónico a lo largo del camino: la salida no depende del recorrido.
    out.sort_by(|x, y| x.1.total_cmp(&y.1));
    out
}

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
        return Err(MoleculeError::Internal(
            "incentro de algo que no es un triángulo",
        ));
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
