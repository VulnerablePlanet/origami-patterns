//! Teoría de árboles de Lang (Fase 5.3, ver `docs/plan.md`): la ENTRADA del
//! diseño inverso de origami.
//!
//! El camino de TreeMaker es `árbol → empaquetado → molécula → crease pattern`.
//! Este módulo es el primer eslabón: el ÁRBOL con longitudes, la métrica de
//! camino que induce, y la *condición de árbol* que relaciona ese árbol
//! abstracto con posiciones concretas sobre el papel.
//!
//! El árbol es la figura de palotes del modelo terminado: cada HOJA es una
//! punta (pata, cabeza, cola…) y la longitud de cada arista es la longitud de
//! ese segmento en el modelo plegado. Un árbol de origami no es un grafo
//! cualquiera: tiene que ser un ÁRBOL, y [`Tree::new`] lo comprueba en vez de
//! confiar en el llamador.
//!
//! # Qué certifica este módulo (y qué NO)
//!
//! Certifica DESIGUALDADES, no plegabilidad. `tree_condition_check(...) == Ok(())`
//! significa EXACTAMENTE:
//!
//! > "estas posiciones de hojas y esta escala satisfacen las N(N−1)/2
//! > desigualdades de camino de Lang"
//!
//! y NUNCA "este árbol es realizable como crease pattern" ni "este
//! empaquetado existe". Por eso la función se llama `tree_condition_check` y no
//! `is_packable` / `is_realizable`. Es la misma disciplina que
//! `flat_fold::local_flat_foldability_check` (que certifica VÉRTICES, jamás
//! PATRONES): la lección de la Fase 4.2 es sagrada — un nombre que promete más
//! de lo que certifica es un bug de diseño.
//!
//! # La teoría (verificada contra la fuente primaria)
//!
//! Fuente: Robert J. Lang, "A Computational Algorithm for Origami Design",
//! *Proceedings of the 12th Annual ACM Symposium on Computational Geometry*
//! (SoCG '96), 1996, pp. 98–105.
//!
//! **La condición es NECESARIA. Eso está demostrado y es lo que este módulo
//! comprueba.** Lang, Teorema 2 (§3.1), literal:
//!
//! > "For any uniaxial base, the distance between any two terminal vertices in
//! > the crease pattern is greater than or equal to the sum of the lengths of
//! > the edges connecting the two corresponding terminal nodes in the tree
//! > graph."
//!
//! Es decir `|p_u − p_v| ≥ s · pathLength(u, v)`. La razón geométrica: al
//! plegar una base uniaxial todo camino se PROYECTA sobre el árbol, y una
//! proyección solo puede ACORTAR (cada segmento se reduce por `cos θ ≤ 1`,
//! Teorema 1 de Lang). Así que el papel entre dos puntas tiene que dar de sí,
//! como mínimo, lo que mide el camino que las une en el árbol.
//!
//! **Sobre la SUFICIENCIA hay que tener mucho cuidado, y aquí está el matiz que
//! decide el nombre de la API.** Lang escribe en §3.2:
//!
//! > "In the next sections, I will show that the tree conditions are by
//! > themselves sufficient for the existence of the desired crease pattern."
//!
//! Pero lo que efectivamente demuestra (Teorema 4, §5.1) es más estrecho:
//!
//! > "Any active polygon that satisfies the tree conditions for a given subtree
//! > can be folded into a uniaxial base whose projection is the subtree."
//!
//! La hipótesis es *active polygon*: una región cuya frontera está formada
//! EXCLUSIVAMENTE por caminos activos (§4). Satisfacer las desigualdades NO te
//! da esa hipótesis, por dos motivos independientes:
//!
//! 1. **Puede no haber ningún camino activo.** Con una escala suficientemente
//!    pequeña TODAS las desigualdades son estrictas, no hay caminos activos, y
//!    por tanto no hay ningún polígono activo sobre el que aplicar el Teorema
//!    4. El propio Lang lo reconoce como una premisa del algoritmo (§6.1):
//!    *"Once a pattern of nodes and active constraints is found that forms a
//!    network of active polygons…"*. Eso es una SUPOSICIÓN sobre el resultado
//!    de la optimización, no una consecuencia de las desigualdades. Es
//!    exactamente por eso que la Fase 5.4 MAXIMIZA la escala (ver
//!    [`max_scale`]): en el óptimo los caminos activos aparecen, porque son
//!    justamente las restricciones que impiden crecer más.
//! 2. **La molécula universal necesita CONVEXIDAD.** La construcción de Lang
//!    (§5.1) encoge el polígono hacia dentro por las bisectrices de sus
//!    esquinas; está planteada sobre polígonos convexos, y la formalización
//!    posterior lo fija explícitamente: Bowers y Streinu ("Lang's Universal
//!    Molecule algorithm", *Annals of Mathematics and Artificial Intelligence*
//!    74(3), 2015, pp. 371–400) describen el algoritmo como uno que *"computes
//!    a crease pattern of a convex polygonal region, starting with a compatible
//!    metric tree"*. Cuando el polígono activo no es convexo, Lang no aplica la
//!    molécula universal: lo FRACTURA añadiendo aristas nuevas al árbol (§5.2,
//!    *fracture algorithm*), que es otro algoritmo con sus propias condiciones.
//!
//! CONCLUSIÓN OPERATIVA, y es la que fija el contrato de este módulo: la
//! condición de árbol es **necesaria siempre, y suficiente solo bajo hipótesis
//! adicionales (escala óptima que genere una red de polígonos activos, y
//! convexidad de esos polígonos) que este módulo NO comprueba y que no le
//! corresponden**. Verificarlas es trabajo de 5.4 (empaquetado) y 5.5
//! (molécula). Ninguna función de aquí puede prometer "empaquetable".
//!
//! # Caminos activos
//!
//! Un camino ACTIVO es un par de hojas donde la desigualdad se cumple con
//! IGUALDAD (Lang, §4). No es un detalle: por el Teorema 3 de Lang,
//!
//! > "Every active path is either a crease or the edge of the square."
//!
//! O sea, los caminos activos SON estructura del crease pattern, no un
//! subproducto del optimizador. Marcarlos ([`active_paths`]) es medio valor de
//! este módulo: es lo que 5.4 deja tenso y lo que 5.5 recibe como frontera de
//! los polígonos activos.
//!
//! # La métrica de camino y su oráculo
//!
//! [`Tree::path_length`] induce una MÉTRICA DE ÁRBOL sobre las hojas. Las
//! métricas de árbol están caracterizadas por la **condición de los cuatro
//! puntos** (Buneman, "The recovery of trees from measures of dissimilarity",
//! en *Mathematics in the Archaeological and Historical Sciences*, Edinburgh
//! University Press, 1971, pp. 387–395): para cualesquiera cuatro hojas
//! `w, x, y, z`, de las tres sumas
//!
//! ```text
//!     d(w,x) + d(y,z)      d(w,y) + d(x,z)      d(w,z) + d(x,y)
//! ```
//!
//! **las dos mayores son IGUALES**. Es un teorema clásico y completamente
//! independiente de cómo esté implementado `path_length`, así que sirve de
//! oráculo real (no de reimplementación comparada consigo misma): si la
//! distancia de camino estuviera mal, la condición de los cuatro puntos lo caza.
//! Es EL test del módulo — ver `tree_test.rs`.
//!
//! # Determinismo
//!
//! Misma entrada → misma salida BIT A BIT, y la garantía llega a la ARITMÉTICA,
//! no solo al orden de la salida. Es la lección del bug de ULPs de `planar`
//! (`docs/plan.md`, punto 5.1c): ordenar la salida no basta para prometer
//! determinismo si los números que la producen dependen del orden de entrada.
//!
//! Aquí el peligro concreto es la SUMA. El camino entre dos nodos es un
//! CONJUNTO de aristas determinado por la topología, pero `a + b + c` en f64 no
//! es asociativo: sumarlas en el orden en que las encuentra un recorrido (que
//! depende del orden de la lista de aristas de entrada) daría resultados que
//! difieren en ULPs al permutar la entrada. Por eso [`Tree::path_length`] ordena
//! las longitudes del camino por `f64::total_cmp` ANTES de sumarlas: el orden de
//! sumación pasa a ser función solo del MULTICONJUNTO de longitudes, que es
//! invariante bajo permutación de aristas, bajo intercambio de extremos de una
//! arista, y también bajo reetiquetado de nodos. Como efecto secundario, sumar
//! de menor a mayor es además el orden numéricamente más preciso.
//!
//! # Límites declarados
//!
//! 1. Solo la condición de árbol sobre HOJAS. Lang (§3.2) señala que el Teorema
//!    1 aplica a TODO par de puntos del papel, pero las *tree conditions* solo a
//!    los vértices terminales; eso es lo que hay aquí. Los "ríos" (aristas
//!    interiores con anchura, que en TreeMaker son restricciones adicionales) NO
//!    están: son 5.4.
//! 2. Longitudes de arista ESTRICTAMENTE positivas ([`Tree::new`] rechaza el
//!    cero). No es purismo: es lo que hace que [`max_scale`] sea una función
//!    TOTAL. Ver el razonamiento en [`max_scale`].
//! 3. No se comprueba que las hojas caigan DENTRO del papel. Este módulo no sabe
//!    qué papel hay; la restricción `0 ≤ u ≤ 1` de Lang (§6.1, condición (b)) es
//!    del optimizador de 5.4, que sí conoce el dominio.
//! 4. Coste O(L²·n) para la matriz de hojas (L hojas, n nodos), por recalcular
//!    el camino de cada par en vez de acumular distancias. Es el precio del
//!    determinismo del punto anterior, y es irrelevante a la escala de estos
//!    árboles (TreeMaker rara vez pasa de decenas de puntas).

use nalgebra::Point2;
use std::collections::VecDeque;
use thiserror::Error;

// ---------------------------------------------------------------------------
// Constantes numéricas
// ---------------------------------------------------------------------------

/// Cota de |coordenada| y de longitud de arista.
///
/// POR QUÉ existe y por qué vale justo esto: garantiza por DEMOSTRACIÓN que
/// ninguna distancia euclídea puede desbordar a infinito. Con `|x| ≤ 1e150`, la
/// mayor diferencia posible es `2e150` y su cuadrado `4e300`, holgadamente por
/// debajo de `f64::MAX ≈ 1.8e308`; la suma de dos cuadrados da `8e300`, que
/// sigue siendo finita. Sin esta cota, dos hojas en `±1e308` producirían una
/// distancia `inf`, y `max_scale` devolvería `inf` en silencio: una mentira
/// mucho peor que un error.
///
/// No es la misma pregunta que `skeleton::MAX_OFFSET_RATIO` (que protege de la
/// cancelación catastrófica lejos del origen, y es RELATIVA a la extensión).
/// Esta es una cota ABSOLUTA de desbordamiento: no hay "escala del problema"
/// contra la que relativizar, porque un árbol no tiene extensión propia hasta
/// que se le dan posiciones.
pub const MAX_COORDINATE: f64 = 1e150;

// ---------------------------------------------------------------------------
// Tipos básicos
// ---------------------------------------------------------------------------

/// Índice de nodo del árbol, en `0..node_count`.
pub type NodeId = usize;

/// Arista del árbol con su LONGITUD (la longitud de ese segmento en el modelo
/// plegado, no en el papel).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeEdge {
    pub a: NodeId,
    pub b: NodeId,
    pub length: f64,
}

impl TreeEdge {
    pub fn new(a: NodeId, b: NodeId, length: f64) -> Self {
        TreeEdge { a, b, length }
    }
}

// ---------------------------------------------------------------------------
// Errores
// ---------------------------------------------------------------------------

/// Motivos por los que un grafo NO es un árbol de origami utilizable.
///
/// Cada variante nombra la CAUSA, no el síntoma, y localiza al culpable por su
/// índice EN LA ENTRADA (mismo criterio que `planar`: el índice de entrada es
/// el que el llamador conoce). Ojo con la consecuencia, que es deliberada: los
/// errores NO son invariantes bajo permutación de las aristas, y no deben
/// serlo; el `Tree` construido con éxito sí lo es.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum TreeError {
    #[error("un árbol de origami necesita al menos 2 nodos (una punta y algo de donde salga); se recibieron {0}")]
    TooFewNodes(usize),
    #[error("la arista {edge} referencia el nodo {node}, fuera del rango 0..{node_count}")]
    NodeOutOfRange {
        edge: usize,
        node: NodeId,
        node_count: usize,
    },
    #[error("la arista {edge} es un bucle sobre el nodo {node}: un árbol no tiene bucles")]
    SelfLoop { edge: usize, node: NodeId },
    #[error(
        "las aristas {edge} y {other} unen el mismo par de nodos ({a}, {b}): \
         dos aristas paralelas forman un ciclo de longitud 2, no un árbol"
    )]
    DuplicateEdge {
        edge: usize,
        other: usize,
        a: NodeId,
        b: NodeId,
    },
    #[error("la arista {edge} tiene longitud no finita ({length})")]
    NonFiniteLength { edge: usize, length: f64 },
    #[error(
        "la arista {edge} tiene longitud {length}, que no es estrictamente positiva: \
         una punta de longitud cero o negativa no es una punta"
    )]
    NonPositiveLength { edge: usize, length: f64 },
    #[error("la arista {edge} tiene longitud {length}, por encima del máximo {max}")]
    LengthOutOfRange {
        edge: usize,
        length: f64,
        max: f64,
    },
    #[error(
        "la arista {edge} ({a}–{b}) cierra un ciclo: sus dos extremos ya estaban \
         conectados por otro camino. Un árbol es acíclico por definición"
    )]
    Cycle { edge: usize, a: NodeId, b: NodeId },
    #[error(
        "el grafo tiene {components} componentes conexas (representantes: {representatives:?}); \
         un árbol es conexo: toda punta tiene que poder alcanzar a las demás"
    )]
    Disconnected {
        components: usize,
        representatives: Vec<NodeId>,
    },
    #[error("el nodo {0} no existe en este árbol")]
    UnknownNode(NodeId),
    #[error("inconsistencia interna del árbol: {0}")]
    Internal(&'static str),
}

/// Motivos por los que unas posiciones de hojas no son evaluables.
///
/// Separado de [`TreeConditionFailure`] a propósito: [`max_scale`] NO recibe
/// escala ni tolerancia, así que solo puede fallar por esto. Un tipo de error
/// con variantes que la función jamás devuelve es una forma pequeña de mentir.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum PositionsError {
    #[error("se esperaban {expected} posiciones (una por hoja), se recibieron {got}")]
    LeafCountMismatch { expected: usize, got: usize },
    #[error("la posición de la hoja {leaf} (nodo {node}) no es finita")]
    NonFinitePosition { leaf: usize, node: NodeId },
    #[error(
        "la posición de la hoja {leaf} (nodo {node}) tiene una coordenada de módulo {value}, \
         por encima del máximo {max}: por encima de esa cota la distancia euclídea puede \
         desbordar a infinito"
    )]
    CoordinateOutOfRange {
        leaf: usize,
        node: NodeId,
        value: f64,
        max: f64,
    },
    #[error("inconsistencia interna al medir el árbol: {0}")]
    Internal(&'static str),
}

/// El par de hojas `(u, v)` INCUMPLE la desigualdad de camino de Lang.
///
/// Lleva datos para EXPLICAR, no un booleano: mismo criterio que
/// `KawasakiViolation` / `FlatFoldViolation`. Con esto el empaquetado de 5.4 (y
/// un futuro editor de árboles) puede decir "esta pata y esta antena están 0.03
/// demasiado juntas", que es accionable, en vez de "no se puede".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathViolation {
    /// Índices EN [`Tree::leaves`], siempre `leaves.0 < leaves.1`.
    pub leaves: (usize, usize),
    /// Los mismos dos nodos, en la numeración con la que el llamador construyó
    /// el árbol. Van los dos porque son dos lenguajes distintos: 5.4 optimiza
    /// sobre índices de hoja, el usuario piensa en nodos.
    pub nodes: (NodeId, NodeId),
    /// `|p_u − p_v|` sobre el papel.
    pub paper_distance: f64,
    /// `pathLength(u, v)` en el árbol.
    pub path_length: f64,
    /// `scale · path_length`: lo que el papel DEBERÍA dar de sí.
    pub required: f64,
    /// `required − paper_distance`, estrictamente mayor que la tolerancia.
    /// Cuánto falta, en unidades de papel. Misma convención que
    /// `KawasakiViolation::residual`: positivo = magnitud del incumplimiento.
    pub residual: f64,
}

/// Camino ACTIVO: el par `(u, v)` cumple la desigualdad con IGUALDAD (dentro de
/// la tolerancia).
///
/// Por el Teorema 3 de Lang, un camino activo es una crease o el borde del
/// papel. Son los pares que 5.4 deja TENSOS y los que generan la estructura del
/// crease pattern.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActivePath {
    /// Índices EN [`Tree::leaves`], siempre `leaves.0 < leaves.1`.
    pub leaves: (usize, usize),
    pub nodes: (NodeId, NodeId),
    pub paper_distance: f64,
    pub path_length: f64,
    /// `paper_distance − scale · path_length`. Es `≥ −tolerance` (si fuera más
    /// negativo sería una violación, no un camino activo) y `≤ tolerance` (si
    /// fuera mayor el camino tendría holgura). En un cálculo exacto vale 0.
    pub slack: f64,
}

/// Todo lo que puede impedir que la condición de árbol se cumpla.
///
/// Distingue "no puedo ni evaluar esto" de "lo he evaluado y falla", que son
/// dos conversaciones diferentes con el llamador.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum TreeConditionFailure {
    #[error(transparent)]
    Positions(#[from] PositionsError),
    #[error("escala inválida ({0}): debe ser finita y >= 0")]
    InvalidScale(f64),
    #[error("tolerancia inválida ({0}): debe ser finita y >= 0")]
    InvalidTolerance(f64),
    #[error("{} pares de hojas incumplen la desigualdad de camino", .0.len())]
    Paths(Vec<PathViolation>),
}

// ---------------------------------------------------------------------------
// Matriz de distancias entre hojas
// ---------------------------------------------------------------------------

/// Matriz simétrica de distancias de camino entre HOJAS, indexada por índices
/// de [`Tree::leaves`].
///
/// Existe como tipo propio (y no como `Vec<Vec<f64>>`) porque la simetría y la
/// diagonal nula son invariantes suyos, no del llamador.
#[derive(Debug, Clone, PartialEq)]
pub struct LeafDistances {
    n: usize,
    data: Vec<f64>,
}

impl LeafDistances {
    /// Número de hojas.
    pub fn len(&self) -> usize {
        self.n
    }

    pub fn is_empty(&self) -> bool {
        self.n == 0
    }

    /// `d(i, j)` entre las hojas de índice `i` y `j`. `None` si algún índice
    /// está fuera de rango.
    pub fn get(&self, i: usize, j: usize) -> Option<f64> {
        if i >= self.n || j >= self.n {
            return None;
        }
        self.data.get(i * self.n + j).copied()
    }
}

// ---------------------------------------------------------------------------
// El árbol
// ---------------------------------------------------------------------------

/// Árbol de origami: nodos, aristas con longitud, y la métrica que inducen.
///
/// Solo se construye por [`Tree::new`], que VALIDA. Un `Tree` que existe es un
/// árbol de verdad: conexo, acíclico, con longitudes finitas y positivas. Ese es
/// todo el sentido de que los campos sean privados.
///
/// CANONICIDAD (parte del contrato; 5.4 depende de ella): tras la validación,
/// cada arista se guarda con `a < b` y la lista se ordena por `(a, b)`. Así dos
/// entradas que describen el MISMO árbol con las aristas permutadas o con los
/// extremos intercambiados producen `Tree`s idénticos, campo a campo.
#[derive(Debug, Clone, PartialEq)]
pub struct Tree {
    node_count: usize,
    edges: Vec<TreeEdge>,
    /// Para cada nodo, sus `(vecino, índice de arista en `edges`)`, ordenados
    /// por vecino.
    adjacency: Vec<Vec<(NodeId, usize)>>,
    /// Nodos de grado 1, ascendentes. Son las PUNTAS del modelo.
    leaves: Vec<NodeId>,
}

impl Tree {
    /// Construye y VALIDA un árbol de origami.
    ///
    /// # Qué se comprueba, y por qué basta
    ///
    /// "Ser un árbol" son tres cosas: conexo, acíclico y `aristas == nodos − 1`.
    /// No hacen falta tres comprobaciones, porque son un teorema clásico: un
    /// grafo conexo y acíclico con `n` nodos tiene forzosamente `n − 1` aristas.
    /// Así que aquí se comprueban las dos primeras (con un union-find que
    /// detecta el ciclo al insertar la arista culpable, y un conteo de
    /// componentes al final) y la tercera SALE GRATIS. Comprobarla por separado
    /// no añadiría ninguna garantía; sí añadiría un camino de error que nunca se
    /// puede alcanzar, que es ruido.
    ///
    /// Además, por hipótesis de entrada:
    ///
    /// * `node_count ≥ 2`: un árbol de un solo nodo no tiene puntas.
    /// * Sin bucles ni aristas paralelas (ambos son ciclos, pero se reportan con
    ///   su nombre: el error debe nombrar la causa, no el síntoma — mismo
    ///   criterio que `skeleton::check_simple` frente al área).
    /// * Longitudes finitas, ESTRICTAMENTE positivas y acotadas por
    ///   [`MAX_COORDINATE`].
    ///
    /// # Por qué las longitudes estrictamente positivas NO son purismo
    ///
    /// Con toda longitud `> 0`, dos hojas DISTINTAS de un árbol están unidas por
    /// un camino no vacío, luego `pathLength(u, v) > 0` SIEMPRE. Eso convierte
    /// la división de [`max_scale`] en total: no hay caso `pathLength == 0` del
    /// que defenderse aguas abajo, porque el constructor lo hizo imposible.
    /// Prohibir el cero en la frontera es más barato y más honesto que tratarlo
    /// en cada consumidor.
    ///
    /// # Errores
    ///
    /// Ver [`TreeError`]. Nunca hace panic.
    pub fn new(node_count: usize, edges: &[TreeEdge]) -> Result<Tree, TreeError> {
        if node_count < 2 {
            return Err(TreeError::TooFewNodes(node_count));
        }

        // --- Validación por arista, en orden de entrada (los índices que el
        // llamador conoce).
        for (i, e) in edges.iter().enumerate() {
            if e.a >= node_count {
                return Err(TreeError::NodeOutOfRange {
                    edge: i,
                    node: e.a,
                    node_count,
                });
            }
            if e.b >= node_count {
                return Err(TreeError::NodeOutOfRange {
                    edge: i,
                    node: e.b,
                    node_count,
                });
            }
            if e.a == e.b {
                return Err(TreeError::SelfLoop { edge: i, node: e.a });
            }
            if !e.length.is_finite() {
                return Err(TreeError::NonFiniteLength {
                    edge: i,
                    length: e.length,
                });
            }
            if e.length <= 0.0 {
                return Err(TreeError::NonPositiveLength {
                    edge: i,
                    length: e.length,
                });
            }
            if e.length > MAX_COORDINATE {
                return Err(TreeError::LengthOutOfRange {
                    edge: i,
                    length: e.length,
                    max: MAX_COORDINATE,
                });
            }
        }

        // --- Aristas paralelas. O(m²) por pares: a la escala de estos árboles
        // (decenas de puntas) es irrelevante, y da el par de índices CULPABLES
        // en vez de un "hay un duplicado por ahí".
        for (i, e) in edges.iter().enumerate() {
            let (ea, eb) = canonical_pair(e.a, e.b);
            for (j, f) in edges.iter().enumerate().take(i) {
                let (fa, fb) = canonical_pair(f.a, f.b);
                if (ea, eb) == (fa, fb) {
                    return Err(TreeError::DuplicateEdge {
                        edge: i,
                        other: j,
                        a: ea,
                        b: eb,
                    });
                }
            }
        }

        // --- Aciclicidad: union-find. Insertar una arista cuyos extremos YA
        // estaban conectados es, exactamente, cerrar un ciclo.
        let mut dsu = Dsu::new(node_count);
        for (i, e) in edges.iter().enumerate() {
            if !dsu.union(e.a, e.b) {
                let (a, b) = canonical_pair(e.a, e.b);
                return Err(TreeError::Cycle { edge: i, a, b });
            }
        }

        // --- Conexión: ya sabemos que es un BOSQUE; es un árbol si y solo si
        // tiene una sola componente.
        let mut representatives: Vec<NodeId> = Vec::new();
        for v in 0..node_count {
            let r = dsu.find(v);
            if r == v {
                representatives.push(v);
            }
        }
        if representatives.len() > 1 {
            return Err(TreeError::Disconnected {
                components: representatives.len(),
                representatives,
            });
        }

        // --- Forma canónica: `a < b` y ordenadas por `(a, b)`. Esto es lo que
        // hace que permutar la entrada no cambie el `Tree`.
        let mut canon: Vec<TreeEdge> = edges
            .iter()
            .map(|e| {
                let (a, b) = canonical_pair(e.a, e.b);
                TreeEdge {
                    a,
                    b,
                    length: e.length,
                }
            })
            .collect();
        canon.sort_by(|x, y| x.a.cmp(&y.a).then(x.b.cmp(&y.b)));

        let mut adjacency: Vec<Vec<(NodeId, usize)>> = vec![Vec::new(); node_count];
        for (i, e) in canon.iter().enumerate() {
            adjacency[e.a].push((e.b, i));
            adjacency[e.b].push((e.a, i));
        }
        for adj in &mut adjacency {
            adj.sort_by_key(|&(v, _)| v);
        }

        let leaves: Vec<NodeId> = (0..node_count).filter(|&v| adjacency[v].len() == 1).collect();

        Ok(Tree {
            node_count,
            edges: canon,
            adjacency,
            leaves,
        })
    }

    /// Número de nodos.
    pub fn node_count(&self) -> usize {
        self.node_count
    }

    /// Aristas en FORMA CANÓNICA (`a < b`, ordenadas por `(a, b)`). NO es el
    /// orden de entrada, a propósito: ver la nota de canonicidad de [`Tree`].
    pub fn edges(&self) -> &[TreeEdge] {
        &self.edges
    }

    /// Hojas (nodos de grado 1) en orden ascendente. Son las PUNTAS del modelo,
    /// y su ORDEN define el índice de hoja que usan [`PathViolation`],
    /// [`ActivePath`], [`LeafDistances`] y el parámetro `positions` de
    /// [`tree_condition_check`].
    pub fn leaves(&self) -> &[NodeId] {
        &self.leaves
    }

    /// Índice de hoja de un nodo, o `None` si el nodo no es una hoja.
    pub fn leaf_index(&self, node: NodeId) -> Option<usize> {
        self.leaves.binary_search(&node).ok()
    }

    /// Grado de un nodo. `None` si el nodo no existe.
    pub fn degree(&self, node: NodeId) -> Option<usize> {
        self.adjacency.get(node).map(|a| a.len())
    }

    /// Longitud del ÚNICO camino que une `u` y `v` en el árbol.
    ///
    /// Definida para CUALQUIER par de nodos, no solo hojas: 5.4 la necesitará
    /// también sobre nodos interiores para los ríos. `path_length(u, u) == 0`.
    ///
    /// GARANTÍA de determinismo hasta la aritmética: las longitudes del camino
    /// se ordenan por `f64::total_cmp` antes de sumarse, así que el resultado es
    /// función solo del multiconjunto de longitudes del camino — bit a bit
    /// idéntico bajo permutación de las aristas de entrada, bajo intercambio de
    /// los extremos de una arista y bajo reetiquetado de los nodos. Ver la nota
    /// de determinismo del módulo.
    ///
    /// COSTE: O(n) por llamada (un recorrido en anchura). No hay caché.
    pub fn path_length(&self, u: NodeId, v: NodeId) -> Result<f64, TreeError> {
        if u >= self.node_count {
            return Err(TreeError::UnknownNode(u));
        }
        if v >= self.node_count {
            return Err(TreeError::UnknownNode(v));
        }
        if u == v {
            return Ok(0.0);
        }
        let parents = self.parents_from(u);
        let path = self
            .path_edges(&parents, v, u)
            .ok_or(TreeError::Internal(
                "no hay camino entre dos nodos de un árbol conexo",
            ))?;
        Ok(self.sum_lengths(&path))
    }

    /// Matriz de distancias de camino entre todas las HOJAS.
    ///
    /// Es la entrada natural de la condición de árbol: las N(N−1)/2 desigualdades
    /// de Lang son exactamente los pares de esta matriz.
    ///
    /// COSTE: O(L²·n). Se recalcula el camino de cada par en vez de acumular
    /// distancias durante un solo recorrido; eso último rompería la
    /// canonicalización del orden de sumación (ver [`Tree::path_length`]) y con
    /// ella el determinismo. El intercambio es consciente y es el mismo que
    /// hicieron `planar` (O(n²) por pares) y `skeleton` (O(n³) por recálculo):
    /// la garantía matemática manda sobre la constante asintótica.
    pub fn leaf_path_lengths(&self) -> LeafDistances {
        let n = self.leaves.len();
        let mut data = vec![0.0; n * n];
        for i in 0..n {
            let parents = self.parents_from(self.leaves[i]);
            for j in (i + 1)..n {
                let d = match self.path_edges(&parents, self.leaves[j], self.leaves[i]) {
                    Some(path) => self.sum_lengths(&path),
                    // Inalcanzable en un árbol validado. Cero es el valor que
                    // menos miente si el imposible ocurriera: haría que toda
                    // condición de árbol se cumpla trivialmente para ese par,
                    // no que se invente una restricción.
                    None => 0.0,
                };
                data[i * n + j] = d;
                data[j * n + i] = d;
            }
        }
        LeafDistances { n, data }
    }

    // -----------------------------------------------------------------------
    // Internos
    // -----------------------------------------------------------------------

    /// Recorrido en anchura desde `root`: para cada nodo, `(padre, arista)`.
    fn parents_from(&self, root: NodeId) -> Vec<Option<(NodeId, usize)>> {
        let mut parents: Vec<Option<(NodeId, usize)>> = vec![None; self.node_count];
        let mut seen = vec![false; self.node_count];
        let mut queue = VecDeque::new();
        seen[root] = true;
        queue.push_back(root);
        while let Some(u) = queue.pop_front() {
            for &(v, e) in &self.adjacency[u] {
                if !seen[v] {
                    seen[v] = true;
                    parents[v] = Some((u, e));
                    queue.push_back(v);
                }
            }
        }
        parents
    }

    /// Aristas del camino de `from` a `root`, subiendo por los padres. El
    /// contador de guarda hace imposible el bucle infinito aunque los enlaces
    /// estuvieran corruptos: nunca un cuelgue, siempre un `None`.
    fn path_edges(
        &self,
        parents: &[Option<(NodeId, usize)>],
        from: NodeId,
        root: NodeId,
    ) -> Option<Vec<usize>> {
        let mut out = Vec::new();
        let mut cur = from;
        for _ in 0..=self.node_count {
            if cur == root {
                return Some(out);
            }
            let (p, e) = (*parents.get(cur)?)?;
            out.push(e);
            cur = p;
        }
        None
    }

    /// Suma canónica de las longitudes de un conjunto de aristas: ordenadas por
    /// `total_cmp` y sumadas de menor a mayor. Ver la nota de determinismo del
    /// módulo — esto NO es un detalle de estilo, es la garantía.
    fn sum_lengths(&self, path: &[usize]) -> f64 {
        let mut lengths: Vec<f64> = path.iter().filter_map(|&e| self.edges.get(e)).map(|e| e.length).collect();
        lengths.sort_by(|x, y| x.total_cmp(y));
        lengths.iter().sum()
    }
}

// ---------------------------------------------------------------------------
// La condición de árbol
// ---------------------------------------------------------------------------

/// Comprueba las desigualdades de camino de Lang para unas posiciones de hojas
/// y una escala.
///
/// `Ok(())` significa EXACTAMENTE: *"para todo par de hojas `u, v`,
/// `|p_u − p_v| ≥ scale · pathLength(u, v) − tolerance`"*.
///
/// NO significa que el árbol sea empaquetable, ni que exista el crease pattern,
/// ni que la base uniaxial se pueda plegar. La condición es NECESARIA (Lang,
/// Teorema 2); su suficiencia exige hipótesis adicionales que este módulo no
/// comprueba. Ver la sección "Qué certifica este módulo (y qué NO)" de la
/// documentación del módulo — está escrita para leerse ANTES de usar esto.
///
/// # Parámetros
///
/// * `positions`: una por hoja, en el ORDEN de [`Tree::leaves`].
/// * `scale`: el factor `s` de Lang. Finito y `≥ 0`.
/// * `tolerance`: ABSOLUTA y en unidades de PAPEL (las mismas que
///   `positions`), porque es contra `|p_u − p_v|` contra lo que se compara.
///   `0.0` es válido y significa aritmética exacta.
///
/// # Errores
///
/// [`TreeConditionFailure::Paths`] lleva TODOS los pares que fallan con su
/// residuo, ordenados por índice de hoja, no el primero que aparece: un
/// optimizador necesita ver todas las restricciones violadas a la vez, y un
/// humano necesita saber cuánto falta.
pub fn tree_condition_check(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    tolerance: f64,
) -> Result<(), TreeConditionFailure> {
    let pairs = evaluate(tree, positions, scale, tolerance)?;
    let violations: Vec<PathViolation> = pairs.into_iter().filter_map(|p| p.violation).collect();
    if violations.is_empty() {
        Ok(())
    } else {
        Err(TreeConditionFailure::Paths(violations))
    }
}

/// Caminos ACTIVOS: los pares de hojas donde la desigualdad se cumple con
/// IGUALDAD dentro de `tolerance`.
///
/// POR QUÉ exige que la condición se cumpla (devuelve
/// [`TreeConditionFailure::Paths`] si no): "camino activo" está definido por
/// Lang (§4) sobre configuraciones que satisfacen las tree conditions. En una
/// configuración que las viola, un par "en igualdad" no es un camino tenso: es
/// ruido al lado de un par que ya se pasó de largo. Devolver algo llamado
/// `ActivePath` ahí sería prometer una estructura del crease pattern que no
/// existe.
///
/// Salida ordenada por `(leaves.0, leaves.1)`: determinista.
pub fn active_paths(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    tolerance: f64,
) -> Result<Vec<ActivePath>, TreeConditionFailure> {
    let pairs = evaluate(tree, positions, scale, tolerance)?;
    let violations: Vec<PathViolation> = pairs.iter().filter_map(|p| p.violation).collect();
    if !violations.is_empty() {
        return Err(TreeConditionFailure::Paths(violations));
    }
    Ok(pairs.into_iter().filter_map(|p| p.active).collect())
}

/// Escala MÁXIMA para la que estas posiciones satisfacen la condición de árbol:
///
/// ```text
///     max_scale = min sobre pares de hojas (u,v) de |p_u − p_v| / pathLength(u,v)
/// ```
///
/// Es la función objetivo de la Fase 5.4: el `m` que Lang maximiza (§6.1). En
/// `scale == max_scale`, los pares que alcanzan el mínimo son EXACTAMENTE los
/// caminos activos; ese es el puente entre este módulo y el empaquetado.
///
/// # Por qué es TOTAL (no hay `pathLength == 0` del que defenderse)
///
/// [`Tree::new`] exige longitudes estrictamente positivas, así que dos hojas
/// distintas de un árbol siempre están unidas por un camino de longitud `> 0`;
/// y exige `node_count ≥ 2`, así que siempre hay al menos dos hojas y el mínimo
/// nunca es sobre un conjunto vacío. La cota [`MAX_COORDINATE`] garantiza que
/// ninguna distancia desborde. Resultado: con posiciones válidas SIEMPRE hay un
/// valor finito y `≥ 0`. La totalidad no se consigue con `if` defensivos aguas
/// abajo, se consigue en el constructor.
///
/// Dos hojas en la MISMA posición dan `max_scale == 0`, y eso no es un caso
/// especial: con `scale == 0` la condición se cumple trivialmente (`0 ≥ 0`) y
/// es la única escala a la que se cumple. El número dice la verdad.
pub fn max_scale(tree: &Tree, positions: &[Point2<f64>]) -> Result<f64, PositionsError> {
    check_positions(tree, positions)?;
    let distances = tree.leaf_path_lengths();
    let n = tree.leaves().len();
    let mut best = f64::INFINITY;
    for i in 0..n {
        for j in (i + 1)..n {
            let path_length = distances
                .get(i, j)
                .ok_or(PositionsError::Internal("matriz de hojas mal dimensionada"))?;
            if path_length <= 0.0 {
                return Err(PositionsError::Internal(
                    "longitud de camino no positiva entre dos hojas distintas",
                ));
            }
            let d = (positions[j] - positions[i]).norm();
            best = best.min(d / path_length);
        }
    }
    if !best.is_finite() {
        return Err(PositionsError::Internal(
            "escala máxima no finita pese a las cotas de entrada",
        ));
    }
    Ok(best)
}

// ---------------------------------------------------------------------------
// Evaluación común
// ---------------------------------------------------------------------------

/// Resultado de evaluar UN par de hojas. Un par es violación, o activo, o
/// holgado: nunca dos cosas a la vez.
struct PairOutcome {
    violation: Option<PathViolation>,
    active: Option<ActivePath>,
}

/// El núcleo compartido por [`tree_condition_check`] y [`active_paths`]: un
/// solo sitio donde vive la desigualdad, para que las dos funciones no puedan
/// discrepar sobre qué es una violación y qué un camino activo.
fn evaluate(
    tree: &Tree,
    positions: &[Point2<f64>],
    scale: f64,
    tolerance: f64,
) -> Result<Vec<PairOutcome>, TreeConditionFailure> {
    check_positions(tree, positions)?;
    if !scale.is_finite() || scale < 0.0 {
        return Err(TreeConditionFailure::InvalidScale(scale));
    }
    if !tolerance.is_finite() || tolerance < 0.0 {
        return Err(TreeConditionFailure::InvalidTolerance(tolerance));
    }

    let distances = tree.leaf_path_lengths();
    let leaves = tree.leaves();
    let n = leaves.len();
    let mut out = Vec::new();
    for i in 0..n {
        for j in (i + 1)..n {
            let path_length = distances.get(i, j).ok_or(TreeConditionFailure::Positions(
                PositionsError::Internal("matriz de hojas mal dimensionada"),
            ))?;
            let paper_distance = (positions[j] - positions[i]).norm();
            let required = scale * path_length;
            let slack = paper_distance - required;
            let nodes = (leaves[i], leaves[j]);
            if slack < -tolerance {
                out.push(PairOutcome {
                    violation: Some(PathViolation {
                        leaves: (i, j),
                        nodes,
                        paper_distance,
                        path_length,
                        required,
                        residual: -slack,
                    }),
                    active: None,
                });
            } else if slack <= tolerance {
                out.push(PairOutcome {
                    violation: None,
                    active: Some(ActivePath {
                        leaves: (i, j),
                        nodes,
                        paper_distance,
                        path_length,
                        slack,
                    }),
                });
            } else {
                out.push(PairOutcome {
                    violation: None,
                    active: None,
                });
            }
        }
    }
    Ok(out)
}

/// Valida el vector de posiciones contra las hojas del árbol.
fn check_positions(tree: &Tree, positions: &[Point2<f64>]) -> Result<(), PositionsError> {
    let leaves = tree.leaves();
    if positions.len() != leaves.len() {
        return Err(PositionsError::LeafCountMismatch {
            expected: leaves.len(),
            got: positions.len(),
        });
    }
    for (i, p) in positions.iter().enumerate() {
        let node = leaves[i];
        if !p.x.is_finite() || !p.y.is_finite() {
            return Err(PositionsError::NonFinitePosition { leaf: i, node });
        }
        let far = p.x.abs().max(p.y.abs());
        if far > MAX_COORDINATE {
            return Err(PositionsError::CoordinateOutOfRange {
                leaf: i,
                node,
                value: far,
                max: MAX_COORDINATE,
            });
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Utilidades
// ---------------------------------------------------------------------------

fn canonical_pair(a: NodeId, b: NodeId) -> (NodeId, NodeId) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

/// Union-find con compresión de caminos y unión por tamaño. Solo se usa para
/// decidir aciclicidad y conexión durante la validación.
struct Dsu {
    parent: Vec<usize>,
    size: Vec<usize>,
}

impl Dsu {
    fn new(n: usize) -> Self {
        Dsu {
            parent: (0..n).collect(),
            size: vec![1; n],
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    /// `false` si ya estaban en la misma componente: la arista cierra un ciclo.
    fn union(&mut self, a: usize, b: usize) -> bool {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra == rb {
            return false;
        }
        let (big, small) = if self.size[ra] >= self.size[rb] {
            (ra, rb)
        } else {
            (rb, ra)
        };
        self.parent[small] = big;
        self.size[big] += self.size[small];
        true
    }
}
