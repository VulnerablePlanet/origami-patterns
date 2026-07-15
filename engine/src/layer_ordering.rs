//! Ordenación de capas de un plegado plano (Fase 5.6, ver `docs/plan.md`).
//!
//! Dado un crease pattern con su asignación M/V, decidir en qué orden se apilan
//! las caras que se superponen sin que el papel se atraviese a sí mismo. Es el
//! último eslabón que separa "cada vértice pliega plano" (Fase 5.1) de "el
//! patrón PLIEGA".
//!
//! # Qué certifica este módulo (y qué NO)
//!
//! Entrega DOS funciones, y la separación es el diseño entero:
//!
//! 1. [`layer_order_check`] VERIFICA un orden de capas dado. Es EXACTO y
//!    POLINÓMICO: no hay búsqueda, no hay heurística, no hay tope. Su `Ok(())`
//!    certifica que `(f, λ)` es un estado plegado plano GLOBAL de verdad — no una
//!    condición necesaria, el estado entero (ver "El teorema que lo hace posible").
//! 2. [`layer_order_search`] BUSCA un orden. Es exponencial, y por eso lleva un
//!    presupuesto de nodos DECLARADO EN EL TIPO: su `Err` significa "me rendí",
//!    nunca "no existe".
//!
//! El nombre de la segunda es `layer_order_search` y no `layer_order_solve` por
//! la misma razón por la que `packing::packing_search` no se llama
//! `optimal_packing`: el problema es NP-duro. Misma disciplina que
//! `flat_fold::local_flat_foldability_check` (lleva `local` porque certifica
//! VÉRTICES y no PATRONES) y que `tree::tree_condition_check` (certifica
//! DESIGUALDADES, no plegabilidad). La lección de la Fase 4.2 es sagrada: un
//! nombre que promete más de lo que certifica es un bug de diseño.
//!
//! Ojo con el matiz que decide el tipo de retorno de la búsqueda: cuando el
//! recorrido EXHAUSTIVO termina dentro del presupuesto, "no hay orden válido"
//! es un TEOREMA sobre esta instancia, no un fracaso. Por eso el resultado no
//! es `Option<LayerOrder>` sino [`SearchOutcome`] dentro de un `Result`:
//!
//! ```text
//!     Ok(SearchOutcome::Found(order))   → existe, y aquí está (certificado)
//!     Ok(SearchOutcome::NoValidOrder)   → NO existe (búsqueda exhaustiva completa)
//!     Err(SearchLimit::…)               → no lo sé (me quedé sin presupuesto)
//! ```
//!
//! "No existe" y "no lo sé" son respuestas DISTINTAS y este módulo no las
//! mezcla. Colapsarlas en `None` sería exactamente el `is_valid` mentiroso que
//! este proyecto no se permite.
//!
//! # El teorema que lo hace posible
//!
//! La definición clásica de estado plegado (Demaine y O'Rourke, *Geometric
//! Folding Algorithms: Linkages, Origami, Polyhedra*, Cambridge University
//! Press, 2007, cap. 11) ordena PARES DE PUNTOS: `λ(p, q)` para todo par de
//! puntos del papel que caen encima. Es infinita, así que no es un algoritmo.
//!
//! Akitaya, Demaine y Ku ("Computing Flat-Folded States", 8OSME, 2024) dan la
//! definición FACEWISE — `λij` entre cada par de CARAS que se superponen, un
//! número finito de variables y de restricciones — y demuestran que es
//! equivalente. Literal (Teorema 1):
//!
//! > "An isometric flat folding of a face-convex crease pattern has a valid
//! > pointwise layer order if and only if it has a valid facewise layer order."
//!
//! Ese "if and only if" es lo que convierte a [`layer_order_check`] en un
//! certificador de verdad y no en una condición necesaria más. Y ese
//! "face-convex" es una HIPÓTESIS que hay que ganarse: [`flat_folding_map`] la
//! comprueba y rechaza los CPs con caras no convexas
//! ([`FoldingMapError::NonConvexFace`]) en vez de dar un veredicto que el
//! teorema no respalda. Misma disciplina que `molecule::active_polygon_check`,
//! que certifica la hipótesis del Teorema 4 de Lang sin construir nada.
//!
//! # Las condiciones de no-cruce
//!
//! Los nombres taco-taco / taco-tortilla / tortilla-tortilla son de Akitaya,
//! Cheung, Demaine, Horiyama, Hull, Ku, Tachi y Uehara, "Box Pleating is Hard",
//! JCDCGG 2015, Springer, pp. 167–179 (DOI 10.1007/978-3-319-48532-4_15), donde
//! aparecen bautizados como propiedades del orden de capas global:
//!
//! > "Consistency (Tortilla-Tortilla Property) […] Informally, if two regions
//! > completely overlap in the folding, one must be entirely above the other."
//!
//! > "Face-Crease Non-crossing (Taco-Tortilla Property) […] Informally, if a
//! > region overlaps a nonadjacent internal crease, the region cannot be between
//! > the regions adjacent to the crease."
//!
//! > "Crease-Crease Non-crossing (Taco-Taco Property) […] Informally, if two
//! > creases overlap in the folding, either the regions incident to one crease
//! > lie entirely above the regions incident to the other […]"
//!
//! Las CONDICIONES en sí son bastante más viejas que sus nombres: son los casos
//! 2, 4 y 5 del capítulo 11 de Demaine y O'Rourke (2007), y la idea de
//! superponer todas las caras en la geometría plegada es de Jacques Justin,
//! "Towards a Mathematical Theory of Origami", *Proceedings of the 2nd
//! International Meeting of Origami Science and Scientific Origami*, ed. Koryo
//! Miura, Otsu, Japón, 1994, pp. 15–29 (su "s-net"). Este módulo implementa la
//! formulación FACEWISE de Akitaya, Demaine y Ku (§3.2) porque es la única
//! finita, y por tanto la única programable.
//!
//! Las cinco familias de restricciones sobre `λij` (§3.2), con `λij = +1` si la
//! cara `i` está ENCIMA de la `j`:
//!
//! ```text
//!   1. Antisimetría:      λij = −λji
//!   2. Transitividad:     λij, λjk, λki NO todas iguales   (i, j, k se solapan)
//!   3. Tortilla-tortilla: eij SIN plegar; cara k solapa eij      → λik = λjk
//!                         eij, ekl SIN plegar y solapadas        → λik = λjl
//!   4. Taco-tortilla:     eij PLEGADA; cara k solapa eij         → λik = λjk
//!                         eij PLEGADA, ekl sin plegar, solapadas → λik = λjk
//!   5. Taco-taco:         eij, ekl PLEGADAS y solapadas
//!                         → λik + λjk + λil + λjl ≡ 0  (mod 4)
//! ```
//!
//! La antisimetría NO aparece en el código como restricción, y no es un olvido:
//! [`LayerOrder`] guarda UN valor por par NO ORDENADO `(i, j)` con `i < j`, así
//! que `λji` no existe como dato independiente y la antisimetría se cumple POR
//! CONSTRUCCIÓN. Es la lección de la Fase 5.5 ("no le preguntes a la coma
//! flotante lo que ya sabes") aplicada a la combinatoria: cuando un hecho es
//! exacto y gratis, codificarlo en el TIPO es mejor que pedirle a un buscador
//! que lo redescubra y a un verificador que lo compruebe.
//!
//! # La asignación M/V no es un dato aparte: FIJA variables
//!
//! Este módulo NO busca la asignación M/V (eso es la Fase 5.5b y está bloqueado).
//! La consume. Akitaya, Demaine y Ku, §5.2, literal:
//!
//! > "a crease assignment for crease e means that, for the pair of faces Fi, Fj
//! > that bound e, the assignment of λij is prescribed."
//!
//! La regla exacta, deducida y verificada a mano (ver `layer_ordering_test.rs`):
//! sea `u_i = +1` si la cara `i` llega al plegado SIN reflejar y `−1` si llega
//! reflejada (paridad del número de pliegues del camino BFS). Entonces
//!
//! ```text
//!     montaña  ⟺  λij · u_i = +1
//!     valle    ⟺  λij · u_i = −1
//! ```
//!
//! Está bien definida (no depende de a cuál de las dos caras llames `i`): al
//! intercambiar `i` y `j` se niegan LOS DOS factores —`λji = −λij` por
//! antisimetría y `u_j = −u_i` porque un pliegue refleja— y el producto no se
//! mueve.
//!
//! HONESTIDAD SOBRE EL SIGNO GLOBAL: las cinco familias de restricciones son
//! INVARIANTES bajo `λ → −λ` (girar el modelo entero). Es decir, la
//! FACTIBILIDAD no distingue un estado de su imagen especular, y por tanto un
//! error global de signo en la regla de arriba sería INDETECTABLE por
//! satisfacibilidad: la búsqueda seguiría acertando en todos los "sí" y todos los
//! "no". Lo único que fija el convenio es la física, y aquí se fija contra el
//! convenio del propio repo (`cp::Crease::target_fold_angle`: valle positivo,
//! montaña negativo, ver `docs/cp-format.md`) con un plegado que se comprueba con
//! un papel de verdad: sostén la mitad `y > 0` sobre la mesa y sube la mitad
//! `y < 0` hasta posarla ENCIMA. La cara movida (reflejada) queda arriba, las dos
//! caras suben desde el pliegue y el lomo queda ABAJO: eso es un VALLE. La cara
//! quieta tiene `u_i = +1` y está debajo (`λij = −1`), luego `λij · u_i = −1` para
//! valle. `layer_ordering_test.rs` fija ese caso con esa cuenta.
//!
//! # Los muros teóricos, y quién los demostró de verdad
//!
//! Decidir si un crease pattern pliega plano es NP-completo INCLUSO con la
//! asignación M/V dada. La atribución correcta importa y es más fina que la que
//! circula (y que la que estaba en `docs/plan.md`):
//!
//! * Marshall Bern y Barry Hayes, "The Complexity of Flat Origami", *Proceedings
//!   of the 7th Annual ACM-SIAM Symposium on Discrete Algorithms* (SODA '96),
//!   1996, pp. 175–183, AFIRMARON el resultado (y sí demostraron, ese sí, que
//!   Kawasaki + bipartición no bastan, refutando la conjetura de Hull).
//! * Pero su prueba tiene un ERROR. Lo encontraron Akitaya et al. veinte años
//!   después, en "Box Pleating is Hard", §1, literal:
//!
//!   > "Flat foldability of general crease patterns was first claimed to be hard
//!   > for over twenty years."
//!
//!   > "While the gadgets in the hardness proof presented in [BH96] for
//!   > unassigned crease patterns are relatively straightforward, their gadgets
//!   > for assigned crease patterns are considerably more convoluted, and quite
//!   > difficult to check. In fact, we have found an error in even their
//!   > unassigned crossover gadget where signals are not guaranteed to transmit
//!   > correctly for wires that do not cross orthogonally, which is required in
//!   > their construction."
//!
//!   Fíjate en el "claimed" y en el "we have found an error": durante veinte años
//!   el resultado se citó como demostrado sin estarlo. Y el diagnóstico que dan
//!   es exactamente la tesis de este módulo: *"Part of the reason no one found
//!   this error until now is that there was no formal framework in which to prove
//!   statements about flat-folded states. We attempt to provide such a
//!   framework."* El marco formal es lo que aquí se implementa.
//! * La NP-dureza QUEDA demostrada por Akitaya et al. (2015/2016) y además para
//!   el caso mucho más restringido del box pleating, con y sin asignación.
//!
//! La complejidad de LO QUE HACE CADA FUNCIÓN de este módulo también está
//! demostrada, y es la razón de que la división en dos sea posible (Akitaya,
//! Demaine y Ku, §4, Teorema 2): verificar un orden facewise está en P, y por
//! tanto encontrarlo está en NP. Verificar NO es el problema duro; buscar sí.
//!
//! # LÍMITES DECLARADOS
//!
//! * **Caras convexas obligatorias.** Es la hipótesis del Teorema 1, no una
//!   comodidad. CP con una cara no convexa → error explícito, nunca un veredicto.
//! * **[`MAX_FACES`] en el tipo.** La generación de restricciones recorre TRIPLES
//!   de caras (O(n³)); la búsqueda es exponencial. Sin tope no da error: se
//!   CUELGA, y colgarse no es "nunca panic" (doctrina de `flat_fold::DegreeTooLarge`
//!   y `packing::MAX_LEAVES`).
//! * **Presupuesto de nodos en la búsqueda.** Ver arriba: `Err` es "me rendí".
//! * **Los predicados de solape son de coma flotante, y eso es una frontera
//!   REAL, no un descuido.** La geometría plegada sale de una CADENA de
//!   reflexiones, y la literatura reconoce que la precisión necesaria es un
//!   problema ABIERTO. Akitaya, Demaine y Ku, §1, literal:
//!
//!   > "Given a crease pattern, the geometry of the folded state and overlaps can
//!   > be found in polynomial time on a real RAM, but it remains open how many
//!   > bits of precision are necessary to do this correctly on a word RAM."
//!
//!   Por eso este módulo no promete decidir la plano-plegabilidad de un CP
//!   arbitrario: promete decidir el sistema de restricciones que SUS predicados
//!   de solape producen. Cuando esos predicados se contradicen entre sí, el
//!   módulo lo DICE ([`FoldingMapError::InconsistentOverlap`]) en vez de
//!   silenciar la restricción que le falta el dato. Una restricción que se cae
//!   por una tolerancia es un "sí" regalado, y este módulo no regala síes.
//! * **Determinismo bit a bit para un CP FIJO**, no bajo reetiquetado de caras:
//!   la transformación de cada cara es el producto de las reflexiones del camino
//!   del árbol BFS, y el árbol lo fija la numeración. Mismo límite honesto que
//!   `packing` (determinista bajo permutación de aristas, no bajo reetiquetado de
//!   nodos). La parte COMBINATORIA sí es exacta: las restricciones se evalúan en
//!   `i32`, donde no hay asociatividad que romper (la lección de 5.1c solo aplica
//!   a la geometría).

use crate::cp::{CreaseAssignment, CreaseId, CreasePattern, FaceId};
use nalgebra::{Matrix2, Point2, Vector2};
use std::collections::BTreeMap;
use thiserror::Error;

/// Número máximo de caras admitido por [`flat_folding_map`].
///
/// La generación de restricciones recorre triples de caras: O(n³). Con 64 caras
/// son ~262 000 triples (milisegundos). Sin tope, un CP grande no da error: se
/// cuelga. El límite se declara en el tipo, como `packing::MAX_LEAVES` y
/// `flat_fold::MAX_COUNT_DEGREE`.
pub const MAX_FACES: usize = 64;

/// Presupuesto de nodos por defecto de [`layer_order_search`].
///
/// La búsqueda es exponencial en el número de variables libres. Este número no
/// es un teorema: es el punto donde este módulo decide rendirse y DECIRLO.
pub const DEFAULT_NODE_BUDGET: u64 = 2_000_000;

/// Tolerancia RELATIVA de los predicados de solape (× extensión de la geometría
/// plegada).
///
/// POR QUÉ NO es `planar::RELATIVE_EPSILON` (1e-12): son dos preguntas
/// distintas, y el mismo razonamiento que separó `skeleton::EVENT_RELATIVE_EPSILON`.
/// Aquel epsilon responde "¿son estos dos puntos el MISMO punto salvo ruido?"
/// sobre coordenadas que el usuario dibujó. Este responde "¿estas dos caras se
/// solapan en ÁREA?" sobre coordenadas que son el producto de una CADENA de
/// reflexiones: la posición de una cara a profundidad `d` del árbol BFS ha pasado
/// por `d` reflexiones, cada una con su redondeo. El error crece con la
/// profundidad, no con un solo redondeo.
///
/// 1e-9 relativo es además la tolerancia con la que el engine ya valida aguas
/// arriba (`kawasaki_tolerance`): dos caras que se solapan menos que eso no son
/// distinguibles por nada de lo que este repo hace antes de llegar aquí.
pub const OVERLAP_RELATIVE_EPSILON: f64 = 1e-9;

/// Posición relativa de dos caras que se superponen en el plegado.
///
/// El valor se lee SIEMPRE respecto de la clave `(i, j)` con `i < j`:
/// [`Order::Above`] significa "la cara `i` está encima de la cara `j`".
///
/// Que el tipo solo tenga dos variantes es deliberado: `λ` no puede valer otra
/// cosa, así que no hay ningún estado inválido que validar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Order {
    /// La cara de índice MENOR del par está encima.
    Above,
    /// La cara de índice MENOR del par está debajo.
    Below,
}

impl Order {
    /// `+1` = encima, `−1` = debajo. La aritmética de las restricciones vive en
    /// `i32`: es exacta y no tiene asociatividad que romper.
    fn sign(self) -> i32 {
        match self {
            Order::Above => 1,
            Order::Below => -1,
        }
    }

    fn from_sign(s: i32) -> Order {
        if s > 0 {
            Order::Above
        } else {
            Order::Below
        }
    }

    /// La contraria. `λji = −λij`.
    pub fn flipped(self) -> Order {
        match self {
            Order::Above => Order::Below,
            Order::Below => Order::Above,
        }
    }
}

/// Un orden de capas facewise: un valor por cada par de caras que se superponen.
///
/// Guarda UN valor por par NO ORDENADO `(i, j)` con `i < j`. Por eso la
/// antisimetría `λij = −λji` no es una restricción que comprobar sino una
/// propiedad del tipo: `λji` no existe como dato, se calcula. Ver el doc del
/// módulo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LayerOrder {
    /// Clave siempre `(min, max)`. Determinista al recorrer: `BTreeMap`.
    entries: BTreeMap<(FaceId, FaceId), Order>,
}

impl LayerOrder {
    pub fn new() -> LayerOrder {
        LayerOrder::default()
    }

    /// Fija `λij`. `set(i, j, Above)` y `set(j, i, Below)` escriben LO MISMO:
    /// no hay forma de guardar un par antisimétricamente inconsistente.
    pub fn set(&mut self, i: FaceId, j: FaceId, order: Order) {
        if i < j {
            self.entries.insert((i, j), order);
        } else if j < i {
            self.entries.insert((j, i), order.flipped());
        }
    }

    /// `λij`: `Some(Above)` si la cara `i` está encima de la `j`. `None` si el
    /// par no tiene orden asignado.
    pub fn get(&self, i: FaceId, j: FaceId) -> Option<Order> {
        if i < j {
            self.entries.get(&(i, j)).copied()
        } else if j < i {
            self.entries.get(&(j, i)).map(|o| o.flipped())
        } else {
            None
        }
    }

    /// Pares con orden asignado, en orden ascendente y determinista.
    pub fn pairs(&self) -> impl Iterator<Item = (FaceId, FaceId, Order)> + '_ {
        self.entries.iter().map(|(&(i, j), &o)| (i, j, o))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// El plegado plano isométrico no se pudo construir. Nunca es un veredicto sobre
/// la plegabilidad: es "no puedo ni empezar".
#[derive(Debug, Clone, PartialEq, Error)]
pub enum FoldingMapError {
    #[error("el CP no tiene caras")]
    NoFaces,
    #[error("{count} caras por encima del máximo {max}")]
    TooManyFaces { count: usize, max: usize },
    #[error("la cara {face} tiene menos de 3 vértices")]
    DegenerateFace { face: FaceId },
    #[error("la cara {face} no es convexa (hipótesis del Teorema 1 de Akitaya, Demaine y Ku)")]
    NonConvexFace { face: FaceId },
    #[error("geometría no utilizable en la cara {face}: coordenada no finita o arista nula")]
    DegenerateGeometry { face: FaceId },
    #[error("la crease interior {crease} no separa exactamente 2 caras, sino {faces}")]
    CreaseNotBetweenTwoFaces { crease: CreaseId, faces: usize },
    #[error("el grafo de caras no es conexo: la cara {face} no se alcanza desde la cara 0")]
    DisconnectedFaces { face: FaceId },
    #[error(
        "el plegado no cierra en la crease {crease}: las reflexiones del camino BFS no coinciden \
         (residuo {residual:e}). El CP no admite ningún plegado plano isométrico con estos \
         pliegues — es un fallo de Kawasaki, no de las capas"
    )]
    InconsistentFoldingMap { crease: CreaseId, residual: f64 },
    #[error(
        "los predicados de solape se contradicen: la crease {crease} solapa la cara {face}, pero \
         las caras {a} y {b} que la bordean no se solapan con ella en área. La tolerancia de coma \
         flotante no alcanza para esta geometría; este módulo no certifica lo que no puede decidir"
    )]
    InconsistentOverlap {
        crease: CreaseId,
        face: FaceId,
        a: FaceId,
        b: FaceId,
    },
}

/// Por qué un orden de capas propuesto NO es válido.
///
/// Lleva los índices para EXPLICAR, nunca un booleano: misma forma que
/// `FlatFoldViolation` y `KawasakiViolation`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayerViolation {
    /// Dos caras se superponen y el orden no dice cuál va encima. La condición
    /// de existencia de Box Pleating is Hard.
    MissingOrder { a: FaceId, b: FaceId },
    /// El orden ordena dos caras que NO se superponen. No es inofensivo: un
    /// orden con pares de más no es el objeto que el Teorema 1 caracteriza.
    SpuriousOrder { a: FaceId, b: FaceId },
    /// Tres caras que se superponen sin orden total entre ellas: `λij`, `λjk`,
    /// `λki` son las tres iguales (un ciclo).
    Transitivity { i: FaceId, j: FaceId, k: FaceId },
    /// Tortilla-tortilla: una cara se cuela ENTRE las dos caras de una crease
    /// SIN plegar (que en el plegado son la misma hoja continua de papel).
    TortillaTortilla {
        crease: CreaseId,
        i: FaceId,
        j: FaceId,
        k: FaceId,
        l: FaceId,
    },
    /// Taco-tortilla: una cara se cuela ENTRE las dos caras de una crease
    /// PLEGADA, o sea, atraviesa el lomo del taco.
    TacoTortilla {
        crease: CreaseId,
        i: FaceId,
        j: FaceId,
        k: FaceId,
    },
    /// Taco-taco: dos tacos cuyos lomos se solapan se cruzan en vez de anidarse
    /// o apilarse. `λik + λjk + λil + λjl ≢ 0 (mod 4)`.
    TacoTaco {
        creases: (CreaseId, CreaseId),
        i: FaceId,
        j: FaceId,
        k: FaceId,
        l: FaceId,
    },
}

/// La búsqueda se rindió. NUNCA significa "no existe" — para eso está
/// [`SearchOutcome::NoValidOrder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SearchLimit {
    #[error(
        "presupuesto de {budget} nodos agotado con {free} variables libres: NO se sabe si existe \
         un orden válido (esto no es un 'no')"
    )]
    NodeBudgetExhausted { budget: u64, free: usize },
}

/// El resultado de una búsqueda que SÍ terminó.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchOutcome {
    /// Existe, y aquí está. Certificado: pasa [`layer_order_check`].
    Found(LayerOrder),
    /// NO existe ningún orden de capas válido para este plegado y esta
    /// asignación M/V. El recorrido fue EXHAUSTIVO y terminó dentro del
    /// presupuesto, así que esto es un teorema sobre esta instancia, no un
    /// "no lo encontré".
    NoValidOrder,
}

/// Restricción del sistema facewise (Akitaya, Demaine y Ku, §3.2).
///
/// La antisimetría NO está: es estructural (ver el doc del módulo).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Constraint {
    /// `λij`, `λjk`, `λki` no todas iguales.
    Transitivity { i: FaceId, j: FaceId, k: FaceId },
    /// `λik = λjl` (con `k == l` en el caso cara-contra-crease).
    TortillaTortilla {
        crease: CreaseId,
        i: FaceId,
        j: FaceId,
        k: FaceId,
        l: FaceId,
    },
    /// `λik = λjk`.
    TacoTortilla {
        crease: CreaseId,
        i: FaceId,
        j: FaceId,
        k: FaceId,
    },
    /// `λik + λjk + λil + λjl ≡ 0 (mod 4)`.
    TacoTaco {
        creases: (CreaseId, CreaseId),
        i: FaceId,
        j: FaceId,
        k: FaceId,
        l: FaceId,
    },
}

/// Una crease interior con su imagen en el plegado y las dos caras que separa.
#[derive(Debug, Clone)]
struct FoldedCrease {
    id: CreaseId,
    /// Extremos de la imagen `f(e)`.
    a: Point2<f64>,
    b: Point2<f64>,
    /// Las dos caras que bordea.
    left: FaceId,
    right: FaceId,
    /// PLEGADA (taco) si la asignación es montaña o valle; SIN plegar (tortilla)
    /// si es `Flat`. Akitaya, Demaine y Ku definen "folded" por la geometría
    /// ("an interior crease is folded if its bounding faces overlap in the
    /// folding"); aquí coincide con la asignación por construcción: reflejar las
    /// dos caras convexas a un mismo lado de la recta las hace solaparse cerca
    /// de la arista, y no reflejarlas las deja en semiplanos opuestos.
    folded: bool,
}

/// Un plegado plano isométrico de un CP: dónde cae cada cara y cómo se
/// superponen. Es `f` en la notación de la literatura; le falta `λ` para ser un
/// estado plegado.
///
/// Construir esto NO decide nada sobre plegabilidad: `f` existe siempre que se
/// cumpla Kawasaki en cada vértice, y eso es lo que la Fase 5.1 ya certificaba.
/// Lo que decide es si existe un `λ` compatible.
#[derive(Debug, Clone)]
pub struct FlatFolding {
    /// Imagen plegada de cada cara, normalizada a CCW.
    polygons: Vec<Vec<Point2<f64>>>,
    /// `+1` sin reflejar, `−1` reflejada. Paridad de pliegues del camino BFS.
    orientation: Vec<i32>,
    creases: Vec<FoldedCrease>,
    /// Pares `(i, j)` con `i < j` cuyas caras se superponen. Ascendente.
    overlaps: Vec<(FaceId, FaceId)>,
    var_of: BTreeMap<(FaceId, FaceId), usize>,
    constraints: Vec<Constraint>,
    /// Restricciones que tocan cada variable (el grafo de restricciones de
    /// Akitaya, Demaine y Ku §5.1).
    var_constraints: Vec<Vec<usize>>,
    /// Valor FIJADO por la asignación M/V, si lo hay. Ver el doc del módulo.
    pinned: Vec<Option<Order>>,
    epsilon: f64,
}

impl FlatFolding {
    pub fn face_count(&self) -> usize {
        self.polygons.len()
    }

    /// Imagen plegada de la cara `f` (normalizada a CCW).
    pub fn folded_polygon(&self, f: FaceId) -> &[Point2<f64>] {
        &self.polygons[f]
    }

    /// `+1` si la cara llega al plegado sin reflejar, `−1` si reflejada.
    pub fn orientation(&self, f: FaceId) -> i32 {
        self.orientation[f]
    }

    /// Pares de caras que se superponen (área positiva), `i < j`, ascendente.
    /// Son EXACTAMENTE las variables del sistema.
    pub fn overlapping_pairs(&self) -> &[(FaceId, FaceId)] {
        &self.overlaps
    }

    /// Número de restricciones generadas (transitividad + las tres de no-cruce).
    pub fn constraint_count(&self) -> usize {
        self.constraints.len()
    }

    /// Creases interiores PLEGADAS (tacos): las de asignación montaña o valle.
    pub fn folded_crease_count(&self) -> usize {
        self.creases.iter().filter(|c| c.folded).count()
    }

    /// Creases interiores SIN plegar (tortillas): las de asignación `Flat`.
    pub fn unfolded_crease_count(&self) -> usize {
        self.creases.iter().filter(|c| !c.folded).count()
    }

    /// Tolerancia ABSOLUTA con la que se decidieron los solapes
    /// ([`OVERLAP_RELATIVE_EPSILON`] × extensión de la geometría plegada).
    pub fn epsilon(&self) -> f64 {
        self.epsilon
    }

    /// Variables cuyo valor fija la asignación M/V del CP.
    pub fn pinned_count(&self) -> usize {
        self.pinned.iter().filter(|p| p.is_some()).count()
    }

    /// Variables libres: las que la búsqueda tiene que decidir. El exponente.
    pub fn free_count(&self) -> usize {
        self.pinned.iter().filter(|p| p.is_none()).count()
    }

    /// El orden de capas que la asignación M/V del CP fija, sin buscar nada.
    /// Solo contiene los pares de caras adyacentes por una crease plegada.
    pub fn pinned_order(&self) -> LayerOrder {
        let mut order = LayerOrder::new();
        for (v, &(i, j)) in self.overlaps.iter().enumerate() {
            if let Some(o) = self.pinned[v] {
                order.set(i, j, o);
            }
        }
        order
    }
}

// ===========================================================================
// Construcción del plegado
// ===========================================================================

/// Construye el plegado plano isométrico `f` de `cp`: refleja cada cara a través
/// de las creases PLEGADAS (montaña/valle) y deja quietas las `Flat`.
///
/// La cara 0 se queda donde está (`f` está definida salvo un movimiento rígido
/// global, que no afecta a ninguna de las preguntas de este módulo).
///
/// # Qué comprueba antes de devolver `Ok`
///
/// * Que todas las caras son CONVEXAS: es la hipótesis del Teorema 1 (ver el doc
///   del módulo), no un capricho de implementación.
/// * Que el plegado CIERRA: al llegar a una crease cuyas dos caras ya están
///   colocadas, la reflexión tiene que coincidir con lo ya calculado. Si no
///   coincide, el CP no admite plegado plano isométrico y eso es un fallo de
///   Kawasaki, no de capas ([`FoldingMapError::InconsistentFoldingMap`]).
///   `layer_ordering_test.rs` contrasta esa detección contra
///   `kawasaki::kawasaki_check`, que es código de otra fase y no sabe nada de
///   reflexiones.
pub fn flat_folding_map(cp: &CreasePattern) -> Result<FlatFolding, FoldingMapError> {
    let n = cp.faces.len();
    if n == 0 {
        return Err(FoldingMapError::NoFaces);
    }
    if n > MAX_FACES {
        return Err(FoldingMapError::TooManyFaces {
            count: n,
            max: MAX_FACES,
        });
    }
    check_faces(cp)?;

    let edge_faces = build_edge_faces(cp);
    let transforms = build_transforms(cp, &edge_faces)?;

    let polygons: Vec<Vec<Point2<f64>>> = (0..n)
        .map(|f| {
            let mut poly: Vec<Point2<f64>> = cp.faces[f]
                .vertices
                .iter()
                .map(|&v| transforms[f].apply(cp.vertices[v].position))
                .collect();
            // Normaliza a CCW: una reflexión invierte el sentido, y el recorte
            // convexo necesita un sentido conocido. Invertir la lista no mueve
            // ningún punto.
            if signed_area(&poly) < 0.0 {
                poly.reverse();
            }
            poly
        })
        .collect();

    let orientation: Vec<i32> = (0..n).map(|f| transforms[f].orientation()).collect();
    let extent = extent_of(&polygons);
    let epsilon = extent * OVERLAP_RELATIVE_EPSILON;

    let creases = build_folded_creases(cp, &edge_faces, &transforms);
    let overlaps = compute_overlaps(&polygons, epsilon, extent);
    let var_of: BTreeMap<(FaceId, FaceId), usize> = overlaps
        .iter()
        .enumerate()
        .map(|(v, &pair)| (pair, v))
        .collect();

    let constraints = build_constraints(&polygons, &creases, &var_of, epsilon, extent)?;
    let mut var_constraints = vec![Vec::new(); overlaps.len()];
    for (c, constraint) in constraints.iter().enumerate() {
        for pair in constraint_pairs(constraint) {
            let v = var_of[&normalize(pair)];
            if !var_constraints[v].contains(&c) {
                var_constraints[v].push(c);
            }
        }
    }

    let pinned = build_pinned(cp, &creases, &orientation, &var_of, overlaps.len());

    Ok(FlatFolding {
        polygons,
        orientation,
        creases,
        overlaps,
        var_of,
        constraints,
        var_constraints,
        pinned,
        epsilon,
    })
}

/// Isometría del plano `p ↦ M p + t`. `M` es ortogonal; `det M = −1` si la cara
/// llegó reflejada.
#[derive(Debug, Clone, Copy)]
struct Isometry {
    m: Matrix2<f64>,
    t: Vector2<f64>,
}

impl Isometry {
    fn identity() -> Isometry {
        Isometry {
            m: Matrix2::identity(),
            t: Vector2::zeros(),
        }
    }

    fn apply(&self, p: Point2<f64>) -> Point2<f64> {
        Point2::from(self.m * p.coords + self.t)
    }

    /// `self ∘ other`.
    fn compose(&self, other: &Isometry) -> Isometry {
        Isometry {
            m: self.m * other.m,
            t: self.m * other.t + self.t,
        }
    }

    fn orientation(&self) -> i32 {
        if self.m.determinant() < 0.0 {
            -1
        } else {
            1
        }
    }

    /// Reflexión respecto de la recta que pasa por `a` con dirección UNITARIA `d`.
    /// `M = 2ddᵀ − I`, `t = a − M a`.
    fn reflection(a: Point2<f64>, d: Vector2<f64>) -> Isometry {
        let m = Matrix2::new(
            2.0 * d.x * d.x - 1.0,
            2.0 * d.x * d.y,
            2.0 * d.x * d.y,
            2.0 * d.y * d.y - 1.0,
        );
        Isometry {
            m,
            t: a.coords - m * a.coords,
        }
    }

    /// Distancia máxima entre las dos isometrías sobre `points` (métrica de
    /// cierre del BFS: cuánto se separan los dos caminos).
    fn max_deviation(&self, other: &Isometry, points: &[Point2<f64>]) -> f64 {
        points
            .iter()
            .map(|&p| (self.apply(p) - other.apply(p)).norm())
            .fold(0.0, f64::max)
    }
}

fn check_faces(cp: &CreasePattern) -> Result<(), FoldingMapError> {
    for (f, face) in cp.faces.iter().enumerate() {
        if face.vertices.len() < 3 {
            return Err(FoldingMapError::DegenerateFace { face: f });
        }
        for &v in &face.vertices {
            if v >= cp.vertices.len() {
                return Err(FoldingMapError::DegenerateGeometry { face: f });
            }
            let p = cp.vertices[v].position;
            if !p.x.is_finite() || !p.y.is_finite() {
                return Err(FoldingMapError::DegenerateGeometry { face: f });
            }
        }
        let poly: Vec<Point2<f64>> = face
            .vertices
            .iter()
            .map(|&v| cp.vertices[v].position)
            .collect();
        let scale = polygon_extent(&poly);
        if scale <= 0.0 {
            return Err(FoldingMapError::DegenerateGeometry { face: f });
        }
        let eps = scale * OVERLAP_RELATIVE_EPSILON;
        let k = poly.len();
        for i in 0..k {
            if (poly[(i + 1) % k] - poly[i]).norm() <= eps {
                return Err(FoldingMapError::DegenerateGeometry { face: f });
            }
        }
        // Convexidad: todos los giros del mismo signo. La convexidad es
        // invariante por isometrías, así que comprobarla en el papel vale para
        // el plegado.
        let area = signed_area(&poly);
        let turn_sign = if area >= 0.0 { 1.0 } else { -1.0 };
        for i in 0..k {
            let a = poly[(i + k - 1) % k];
            let b = poly[i];
            let c = poly[(i + 1) % k];
            let cross = cross2(b - a, c - b) * turn_sign;
            if cross < -eps * scale {
                return Err(FoldingMapError::NonConvexFace { face: f });
            }
        }
    }
    Ok(())
}

/// Mapa arista (par de vértices) → caras que la tienen como lado.
fn build_edge_faces(cp: &CreasePattern) -> BTreeMap<(usize, usize), Vec<FaceId>> {
    let mut map: BTreeMap<(usize, usize), Vec<FaceId>> = BTreeMap::new();
    for (f, face) in cp.faces.iter().enumerate() {
        let k = face.vertices.len();
        for i in 0..k {
            let a = face.vertices[i];
            let b = face.vertices[(i + 1) % k];
            map.entry(normalize((a, b))).or_default().push(f);
        }
    }
    for faces in map.values_mut() {
        faces.sort_unstable();
        faces.dedup();
    }
    map
}

fn normalize(pair: (usize, usize)) -> (usize, usize) {
    if pair.0 <= pair.1 {
        pair
    } else {
        (pair.1, pair.0)
    }
}

/// Coloca cada cara por BFS desde la cara 0, reflejando en las creases plegadas,
/// y comprueba que el plegado cierra en las aristas que no son del árbol.
fn build_transforms(
    cp: &CreasePattern,
    edge_faces: &BTreeMap<(usize, usize), Vec<FaceId>>,
) -> Result<Vec<Isometry>, FoldingMapError> {
    let n = cp.faces.len();
    // Adyacencia cara → (cara vecina, crease, ¿refleja?). Orden de índice de
    // crease: determinista.
    let mut adjacency: Vec<Vec<(FaceId, CreaseId, bool)>> = vec![Vec::new(); n];
    for (id, crease) in cp.creases.iter().enumerate() {
        if crease.assignment == CreaseAssignment::Border {
            continue;
        }
        let Some(faces) = edge_faces.get(&normalize((crease.v0, crease.v1))) else {
            return Err(FoldingMapError::CreaseNotBetweenTwoFaces { crease: id, faces: 0 });
        };
        if faces.len() != 2 {
            return Err(FoldingMapError::CreaseNotBetweenTwoFaces {
                crease: id,
                faces: faces.len(),
            });
        }
        let folded = crease.assignment.is_fold();
        adjacency[faces[0]].push((faces[1], id, folded));
        adjacency[faces[1]].push((faces[0], id, folded));
    }

    let mut transforms = vec![Isometry::identity(); n];
    let mut placed = vec![false; n];
    placed[0] = true;
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(0usize);

    while let Some(f) = queue.pop_front() {
        for &(g, id, folded) in &adjacency[f] {
            let step = if folded {
                let a = cp.vertices[cp.creases[id].v0].position;
                let b = cp.vertices[cp.creases[id].v1].position;
                let d = (b - a).normalize();
                transforms[f].compose(&Isometry::reflection(a, d))
            } else {
                transforms[f]
            };
            if placed[g] {
                // Arista fuera del árbol: el plegado tiene que CERRAR aquí.
                let poly: Vec<Point2<f64>> = cp.faces[g]
                    .vertices
                    .iter()
                    .map(|&v| cp.vertices[v].position)
                    .collect();
                let residual = step.max_deviation(&transforms[g], &poly);
                let scale = polygon_extent(&poly).max(1.0);
                if residual > scale * OVERLAP_RELATIVE_EPSILON {
                    return Err(FoldingMapError::InconsistentFoldingMap { crease: id, residual });
                }
                continue;
            }
            transforms[g] = step;
            placed[g] = true;
            queue.push_back(g);
        }
    }
    if let Some(f) = placed.iter().position(|&p| !p) {
        return Err(FoldingMapError::DisconnectedFaces { face: f });
    }
    Ok(transforms)
}

fn build_folded_creases(
    cp: &CreasePattern,
    edge_faces: &BTreeMap<(usize, usize), Vec<FaceId>>,
    transforms: &[Isometry],
) -> Vec<FoldedCrease> {
    let mut out = Vec::new();
    for (id, crease) in cp.creases.iter().enumerate() {
        if crease.assignment == CreaseAssignment::Border {
            continue;
        }
        let faces = &edge_faces[&normalize((crease.v0, crease.v1))];
        let f = faces[0];
        out.push(FoldedCrease {
            id,
            a: transforms[f].apply(cp.vertices[crease.v0].position),
            b: transforms[f].apply(cp.vertices[crease.v1].position),
            left: faces[0],
            right: faces[1],
            folded: crease.assignment.is_fold(),
        });
    }
    out
}

/// `λij` que fija la asignación M/V: `montaña ⟺ λij·u_i = +1`, `valle ⟺ −1`.
/// Ver la derivación y su verificación a mano en el doc del módulo.
fn build_pinned(
    cp: &CreasePattern,
    creases: &[FoldedCrease],
    orientation: &[i32],
    var_of: &BTreeMap<(FaceId, FaceId), usize>,
    vars: usize,
) -> Vec<Option<Order>> {
    let mut pinned = vec![None; vars];
    for fc in creases.iter().filter(|c| c.folded) {
        let s = match cp.creases[fc.id].assignment {
            CreaseAssignment::Mountain => 1,
            CreaseAssignment::Valley => -1,
            _ => continue,
        };
        let (i, j) = (fc.left, fc.right);
        let Some(&v) = var_of.get(&normalize((i, j))) else {
            // Las dos caras de una crease plegada se solapan siempre cerca de la
            // arista; si el predicado dice que no, no se inventa nada: la
            // variable no existe y no se fija.
            continue;
        };
        // λij = u_i · s, y luego se traduce a la clave (min, max).
        let lambda_ij = orientation[i] * s;
        let order = if i < j {
            Order::from_sign(lambda_ij)
        } else {
            Order::from_sign(-lambda_ij)
        };
        pinned[v] = Some(order);
    }
    pinned
}

// ===========================================================================
// Predicados de solape
// ===========================================================================

fn cross2(a: Vector2<f64>, b: Vector2<f64>) -> f64 {
    a.x * b.y - a.y * b.x
}

fn signed_area(poly: &[Point2<f64>]) -> f64 {
    let n = poly.len();
    let mut acc = 0.0;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        acc += a.x * b.y - b.x * a.y;
    }
    acc / 2.0
}

fn polygon_extent(poly: &[Point2<f64>]) -> f64 {
    let mut lo = poly[0];
    let mut hi = poly[0];
    for p in poly {
        lo.x = lo.x.min(p.x);
        lo.y = lo.y.min(p.y);
        hi.x = hi.x.max(p.x);
        hi.y = hi.y.max(p.y);
    }
    (hi.x - lo.x).max(hi.y - lo.y)
}

fn extent_of(polygons: &[Vec<Point2<f64>>]) -> f64 {
    let all: Vec<Point2<f64>> = polygons.iter().flatten().copied().collect();
    polygon_extent(&all).max(f64::MIN_POSITIVE)
}

fn centroid(poly: &[Point2<f64>]) -> Point2<f64> {
    let mut acc = Vector2::zeros();
    for p in poly {
        acc += p.coords;
    }
    Point2::from(acc / poly.len() as f64)
}

/// Recorta el polígono convexo `subject` (CCW) contra el convexo `clip` (CCW)
/// por Sutherland-Hodgman. Ambos convexos → el resultado es convexo.
fn clip_convex(subject: &[Point2<f64>], clip: &[Point2<f64>]) -> Vec<Point2<f64>> {
    let mut out = subject.to_vec();
    let n = clip.len();
    for i in 0..n {
        if out.is_empty() {
            return out;
        }
        let a = clip[i];
        let b = clip[(i + 1) % n];
        let edge = b - a;
        let inside = |p: Point2<f64>| cross2(edge, p - a) >= 0.0;
        let input = std::mem::take(&mut out);
        let k = input.len();
        for j in 0..k {
            let cur = input[j];
            let next = input[(j + 1) % k];
            let cur_in = inside(cur);
            let next_in = inside(next);
            if cur_in {
                out.push(cur);
            }
            if cur_in != next_in {
                let d = next - cur;
                let denom = cross2(edge, d);
                if denom != 0.0 {
                    let t = cross2(edge, a - cur) / denom;
                    out.push(cur + d * t);
                }
            }
        }
    }
    out
}

/// Dos caras se superponen si sus imágenes comparten ÁREA positiva. Tocarse por
/// una arista no es solaparse (Akitaya, Demaine y Ku: el solape debe tener la
/// dimensión del mínimo de los objetos, y aquí ese mínimo es 2).
fn faces_overlap(a: &[Point2<f64>], b: &[Point2<f64>], epsilon: f64, extent: f64) -> bool {
    let inter = clip_convex(a, b);
    if inter.len() < 3 {
        return false;
    }
    signed_area(&inter).abs() > extent * epsilon
}

fn compute_overlaps(
    polygons: &[Vec<Point2<f64>>],
    epsilon: f64,
    extent: f64,
) -> Vec<(FaceId, FaceId)> {
    let n = polygons.len();
    let mut out = Vec::new();
    for i in 0..n {
        for j in (i + 1)..n {
            if faces_overlap(&polygons[i], &polygons[j], epsilon, extent) {
                out.push((i, j));
            }
        }
    }
    out
}

/// Recorta el segmento `a→b` contra el polígono convexo (CCW) `poly`.
/// Devuelve el intervalo `[t0, t1]` del parámetro, o `None` si no corta.
fn clip_segment(
    a: Point2<f64>,
    b: Point2<f64>,
    poly: &[Point2<f64>],
) -> Option<(f64, f64)> {
    let d = b - a;
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    let n = poly.len();
    for i in 0..n {
        let p = poly[i];
        let q = poly[(i + 1) % n];
        let edge = q - p;
        // Dentro ⟺ cross(edge, x − p) ≥ 0 (CCW).
        let num = cross2(edge, a - p);
        let den = cross2(edge, d);
        if den == 0.0 {
            if num < 0.0 {
                return None;
            }
            continue;
        }
        let t = -num / den;
        if den > 0.0 {
            t0 = t0.max(t);
        } else {
            t1 = t1.min(t);
        }
        if t0 > t1 {
            return None;
        }
    }
    Some((t0, t1))
}

/// ¿La imagen de la crease atraviesa el INTERIOR de la cara?
///
/// El recorte da la intersección con la cara CERRADA, así que un segmento que
/// va justo por encima de una arista daría longitud positiva sin entrar. Por eso
/// el punto medio del trozo recortado se comprueba ESTRICTAMENTE dentro. No es
/// un detalle: rozar no es atravesar, y una restricción de más es tan mentira
/// como una de menos.
fn crease_overlaps_face(
    a: Point2<f64>,
    b: Point2<f64>,
    poly: &[Point2<f64>],
    epsilon: f64,
) -> bool {
    let Some((t0, t1)) = clip_segment(a, b, poly) else {
        return false;
    };
    let d = b - a;
    if d.norm() * (t1 - t0) <= epsilon {
        return false;
    }
    let mid = a + d * (0.5 * (t0 + t1));
    strictly_inside(mid, poly, epsilon)
}

fn strictly_inside(p: Point2<f64>, poly: &[Point2<f64>], epsilon: f64) -> bool {
    let n = poly.len();
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let edge = b - a;
        let len = edge.norm();
        if len == 0.0 {
            continue;
        }
        // Distancia con signo a la recta soporte (CCW → positiva dentro).
        if cross2(edge, p - a) / len <= epsilon {
            return false;
        }
    }
    true
}

/// ¿Las imágenes de dos creases se solapan en LONGITUD positiva? Exige que sean
/// colineales: dos segmentos que se cruzan en un punto no se "solapan" (el
/// solape tendría dimensión 0, no 1).
fn creases_overlap(x: &FoldedCrease, y: &FoldedCrease, epsilon: f64) -> bool {
    let dx = x.b - x.a;
    let len = dx.norm();
    if len == 0.0 {
        return false;
    }
    let u = dx / len;
    let dy = y.b - y.a;
    let leny = dy.norm();
    if leny == 0.0 {
        return false;
    }
    // Colinealidad: misma recta soporte.
    if cross2(u, dy / leny).abs() * len > epsilon {
        return false;
    }
    if cross2(u, y.a - x.a).abs() > epsilon {
        return false;
    }
    // Intervalos sobre la recta.
    let p0 = 0.0f64;
    let p1 = len;
    let q0 = (y.a - x.a).dot(&u);
    let q1 = (y.b - x.a).dot(&u);
    let (q0, q1) = if q0 <= q1 { (q0, q1) } else { (q1, q0) };
    p0.max(q0) + epsilon < p1.min(q1)
}

/// Lado (`+1` / `−1`) del centroide de la cara respecto de la recta de la crease.
/// Las caras son convexas y tienen una arista SOBRE esa recta, así que su
/// centroide está estrictamente fuera de ella: el signo es robusto.
fn side_of(poly: &[Point2<f64>], a: Point2<f64>, dir: Vector2<f64>) -> i32 {
    if cross2(dir, centroid(poly) - a) >= 0.0 {
        1
    } else {
        -1
    }
}

// ===========================================================================
// Generación de restricciones (Akitaya, Demaine y Ku §3.2)
// ===========================================================================

fn constraint_pairs(c: &Constraint) -> Vec<(FaceId, FaceId)> {
    match *c {
        Constraint::Transitivity { i, j, k } => vec![(i, j), (j, k), (k, i)],
        Constraint::TortillaTortilla { i, j, k, l, .. } => vec![(i, k), (j, l)],
        Constraint::TacoTortilla { i, j, k, .. } => vec![(i, k), (j, k)],
        Constraint::TacoTaco { i, j, k, l, .. } => vec![(i, k), (j, k), (i, l), (j, l)],
    }
}

fn build_constraints(
    polygons: &[Vec<Point2<f64>>],
    creases: &[FoldedCrease],
    var_of: &BTreeMap<(FaceId, FaceId), usize>,
    epsilon: f64,
    extent: f64,
) -> Result<Vec<Constraint>, FoldingMapError> {
    let n = polygons.len();
    let mut out = Vec::new();

    // (2) Transitividad: todo triple de caras que se solapan dos a dos.
    for i in 0..n {
        for j in (i + 1)..n {
            if !var_of.contains_key(&(i, j)) {
                continue;
            }
            for k in (j + 1)..n {
                if var_of.contains_key(&(j, k)) && var_of.contains_key(&(i, k)) {
                    out.push(Constraint::Transitivity { i, j, k });
                }
            }
        }
    }

    // (3)-(5): las tres familias de no-cruce, por crease.
    for (x, cx) in creases.iter().enumerate() {
        let (i, j) = (cx.left, cx.right);
        let dir = cx.b - cx.a;

        // Cara suelta contra la crease. Las caras i y j se excluyen SIN
        // tolerancia y no por comodidad: f(e) es una arista del polígono convexo
        // f(F_i), y una arista de un convexo no corta su interior. Es un hecho
        // exacto, no una pregunta para la coma flotante (lección de 5.5).
        for (k, poly) in polygons.iter().enumerate() {
            if k == i || k == j {
                continue;
            }
            if !crease_overlaps_face(cx.a, cx.b, poly, epsilon) {
                continue;
            }
            // Si la crease atraviesa el interior de F_k, F_k se solapa con las
            // dos caras que la bordean: la recta entra en el interior de F_k por
            // los dos lados. Si el predicado de área lo niega, los dos
            // predicados se contradicen y este módulo lo DICE.
            if !var_of.contains_key(&normalize((i, k))) || !var_of.contains_key(&normalize((j, k)))
            {
                return Err(FoldingMapError::InconsistentOverlap {
                    crease: cx.id,
                    face: k,
                    a: i,
                    b: j,
                });
            }
            if cx.folded {
                out.push(Constraint::TacoTortilla {
                    crease: cx.id,
                    i,
                    j,
                    k,
                });
            } else {
                out.push(Constraint::TortillaTortilla {
                    crease: cx.id,
                    i,
                    j,
                    k,
                    l: k,
                });
            }
        }

        // Crease contra crease.
        for (y, cy) in creases.iter().enumerate() {
            if x == y || !creases_overlap(cx, cy, epsilon) {
                continue;
            }
            let (k, l) = (cy.left, cy.right);
            if [i, j].contains(&k) || [i, j].contains(&l) {
                // Dos aristas distintas de un mismo polígono convexo no pueden
                // ser colineales y solaparse. Defensivo.
                continue;
            }
            // Nombrar k = "la del lado de F_i" es lo que desambigua el
            // emparejamiento, y lo decide la GEOMETRÍA (el semiplano), no un
            // predicado de área: las dos creases son colineales, así que las
            // cuatro caras tienen una arista sobre la misma recta.
            let si = side_of(&polygons[i], cx.a, dir);
            let (k, l) = if side_of(&polygons[k], cx.a, dir) == si {
                (k, l)
            } else {
                (l, k)
            };
            match (cx.folded, cy.folded) {
                // (5) taco-taco. Deduplicado por índice: la restricción es
                // simétrica al intercambiar los papeles de las dos creases.
                (true, true) => {
                    if x > y {
                        continue;
                    }
                    let all = [(i, k), (j, k), (i, l), (j, l)];
                    if all.iter().all(|&p| var_of.contains_key(&normalize(p))) {
                        out.push(Constraint::TacoTaco {
                            creases: (cx.id, cy.id),
                            i,
                            j,
                            k,
                            l,
                        });
                    }
                }
                // (4) taco-tortilla con la tortilla en la otra crease. NO se
                // deduplica: los papeles de las dos creases NO son simétricos.
                (true, false) => {
                    if var_of.contains_key(&normalize((i, k)))
                        && var_of.contains_key(&normalize((j, k)))
                    {
                        out.push(Constraint::TacoTortilla {
                            crease: cx.id,
                            i,
                            j,
                            k,
                        });
                    }
                }
                // (3) tortilla-tortilla entre dos creases sin plegar. Simétrica
                // → deduplicada por índice.
                (false, false) => {
                    if x > y {
                        continue;
                    }
                    if var_of.contains_key(&normalize((i, k)))
                        && var_of.contains_key(&normalize((j, l)))
                    {
                        out.push(Constraint::TortillaTortilla {
                            crease: cx.id,
                            i,
                            j,
                            k,
                            l,
                        });
                    }
                }
                // El par (sin plegar, plegada) lo recoge la iteración en la que
                // la plegada hace de `cx`.
                (false, true) => {}
            }
        }
    }
    let _ = extent;
    Ok(out)
}

// ===========================================================================
// Verificación
// ===========================================================================

/// Verifica que `order` es un orden de capas VÁLIDO del plegado `folding`.
///
/// `Ok(())` certifica que `(f, order)` es un estado plegado plano GLOBAL: por el
/// Teorema 1 de Akitaya, Demaine y Ku, para CPs de caras convexas la definición
/// facewise que aquí se comprueba es EQUIVALENTE a la pointwise del capítulo 11
/// de Demaine y O'Rourke. No es una condición necesaria más: es el estado
/// entero. Esa equivalencia es lo que hace que esta función se llame `check` y
/// no `local_something`, al contrario que
/// `flat_fold::local_flat_foldability_check`.
///
/// Exacto y polinómico: NO hay búsqueda ni tope. Verificar está en P (Akitaya,
/// Demaine y Ku, §4); lo NP-duro es buscar.
///
/// Salida determinista: violaciones en el orden de generación de las
/// restricciones (índices ascendentes), primero las de dominio.
pub fn layer_order_check(
    folding: &FlatFolding,
    order: &LayerOrder,
) -> Result<(), Vec<LayerViolation>> {
    let mut violations = Vec::new();

    // Dominio: exactamente los pares que se superponen. Ni uno más, ni uno menos.
    for &(i, j) in &folding.overlaps {
        if order.get(i, j).is_none() {
            violations.push(LayerViolation::MissingOrder { a: i, b: j });
        }
    }
    for (i, j, _) in order.pairs() {
        if !folding.var_of.contains_key(&(i, j)) {
            violations.push(LayerViolation::SpuriousOrder { a: i, b: j });
        }
    }
    if !violations.is_empty() {
        return Err(violations);
    }

    let lambda = |i: FaceId, j: FaceId| -> i32 {
        order
            .get(i, j)
            .expect("dominio ya verificado")
            .sign()
    };

    for c in &folding.constraints {
        match *c {
            Constraint::Transitivity { i, j, k } => {
                let (a, b, d) = (lambda(i, j), lambda(j, k), lambda(k, i));
                if a == b && b == d {
                    violations.push(LayerViolation::Transitivity { i, j, k });
                }
            }
            Constraint::TortillaTortilla {
                crease,
                i,
                j,
                k,
                l,
            } => {
                if lambda(i, k) != lambda(j, l) {
                    violations.push(LayerViolation::TortillaTortilla {
                        crease,
                        i,
                        j,
                        k,
                        l,
                    });
                }
            }
            Constraint::TacoTortilla { crease, i, j, k } => {
                if lambda(i, k) != lambda(j, k) {
                    violations.push(LayerViolation::TacoTortilla { crease, i, j, k });
                }
            }
            Constraint::TacoTaco {
                creases,
                i,
                j,
                k,
                l,
            } => {
                let sum = lambda(i, k) + lambda(j, k) + lambda(i, l) + lambda(j, l);
                if sum.rem_euclid(4) != 0 {
                    violations.push(LayerViolation::TacoTaco {
                        creases,
                        i,
                        j,
                        k,
                        l,
                    });
                }
            }
        }
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

// ===========================================================================
// Búsqueda
// ===========================================================================

/// Presupuesto de la búsqueda. El límite va en el TIPO, no en un comentario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchOptions {
    /// Nodos del árbol de backtracking que se permiten visitar antes de rendirse.
    pub node_budget: u64,
}

impl Default for SearchOptions {
    fn default() -> SearchOptions {
        SearchOptions {
            node_budget: DEFAULT_NODE_BUDGET,
        }
    }
}

/// Busca un orden de capas válido para `folding`, respetando la asignación M/V
/// del CP (que FIJA las variables de las caras adyacentes por una crease
/// plegada; ver el doc del módulo).
///
/// Backtracking exhaustivo sobre las variables libres, en orden ascendente de
/// par de caras y probando [`Order::Above`] antes que [`Order::Below`]:
/// determinista, sin aleatoriedad (no hace falta ninguna, así que no hay ningún
/// PRNG que congelar).
///
/// # Qué significa cada salida, con precisión
///
/// * `Ok(Found(order))`: existe. El orden devuelto pasa [`layer_order_check`]
///   por construcción, y el test lo comprueba igualmente contra el verificador.
/// * `Ok(NoValidOrder)`: NO existe, y es un TEOREMA sobre esta instancia — el
///   recorrido fue exhaustivo. Con la asignación M/V dada, este CP no pliega
///   plano.
/// * `Err(NodeBudgetExhausted)`: no se sabe. NO es un "no".
///
/// La poda es la del grafo de restricciones (Akitaya, Demaine y Ku, §5.1): al
/// fijar una variable solo se revisan las restricciones que la tocan. Lo que NO
/// se implementa es la separación en componentes independientes de §5.3 (que es
/// una optimización, no una garantía) ni la propagación inicial de §5.2 más allá
/// de fijar las variables que la asignación M/V determina.
pub fn layer_order_search(
    folding: &FlatFolding,
    options: SearchOptions,
) -> Result<SearchOutcome, SearchLimit> {
    let vars = folding.overlaps.len();
    let mut assignment: Vec<Option<i32>> = vec![None; vars];

    // Las variables que fija la asignación M/V se colocan primero. Si ya se
    // contradicen entre sí, no hay nada que buscar.
    let mut free = Vec::new();
    for (v, slot) in assignment.iter_mut().enumerate() {
        match folding.pinned[v] {
            Some(o) => *slot = Some(o.sign()),
            None => free.push(v),
        }
    }
    for v in 0..vars {
        if folding.pinned[v].is_some() && !constraints_ok(folding, v, &assignment) {
            return Ok(SearchOutcome::NoValidOrder);
        }
    }

    let mut nodes = 0u64;
    match descend(folding, &free, 0, &mut assignment, &mut nodes, options.node_budget) {
        Descent::Found => {
            let mut order = LayerOrder::new();
            for (v, &(i, j)) in folding.overlaps.iter().enumerate() {
                let s = assignment[v].expect("todas las variables asignadas");
                order.set(i, j, Order::from_sign(s));
            }
            Ok(SearchOutcome::Found(order))
        }
        Descent::Exhausted => Ok(SearchOutcome::NoValidOrder),
        Descent::BudgetExhausted => Err(SearchLimit::NodeBudgetExhausted {
            budget: options.node_budget,
            free: free.len(),
        }),
    }
}

enum Descent {
    Found,
    Exhausted,
    BudgetExhausted,
}

fn descend(
    folding: &FlatFolding,
    free: &[usize],
    depth: usize,
    assignment: &mut Vec<Option<i32>>,
    nodes: &mut u64,
    budget: u64,
) -> Descent {
    if depth == free.len() {
        return Descent::Found;
    }
    let v = free[depth];
    for &s in &[1, -1] {
        *nodes += 1;
        if *nodes > budget {
            return Descent::BudgetExhausted;
        }
        assignment[v] = Some(s);
        if constraints_ok(folding, v, assignment) {
            match descend(folding, free, depth + 1, assignment, nodes, budget) {
                Descent::Found => return Descent::Found,
                Descent::BudgetExhausted => {
                    assignment[v] = None;
                    return Descent::BudgetExhausted;
                }
                Descent::Exhausted => {}
            }
        }
        assignment[v] = None;
    }
    Descent::Exhausted
}

/// ¿Sigue siendo satisfacible cada restricción que toca la variable `v`?
///
/// Solo declara VIOLADA una restricción cuyas variables están TODAS asignadas.
/// Con alguna libre, ninguna de las cuatro familias es refutable todavía: en
/// particular la de taco-taco nunca lo es — con tres variables asignadas la suma
/// es impar (`±1` o `±3`) y siempre existe un cuarto sumando `±1` que la lleva a
/// `0` o a `±4`. Comprobar solo lo decidible es lo que hace que la búsqueda sea
/// exhaustiva de verdad: podar de más sería perder soluciones.
fn constraints_ok(folding: &FlatFolding, v: usize, assignment: &[Option<i32>]) -> bool {
    let get = |i: FaceId, j: FaceId| -> Option<i32> {
        let var = folding.var_of[&normalize((i, j))];
        let s = assignment[var]?;
        Some(if i < j { s } else { -s })
    };
    for &c in &folding.var_constraints[v] {
        match folding.constraints[c] {
            Constraint::Transitivity { i, j, k } => {
                if let (Some(a), Some(b), Some(d)) = (get(i, j), get(j, k), get(k, i)) {
                    if a == b && b == d {
                        return false;
                    }
                }
            }
            Constraint::TortillaTortilla { i, j, k, l, .. } => {
                if let (Some(a), Some(b)) = (get(i, k), get(j, l)) {
                    if a != b {
                        return false;
                    }
                }
            }
            Constraint::TacoTortilla { i, j, k, .. } => {
                if let (Some(a), Some(b)) = (get(i, k), get(j, k)) {
                    if a != b {
                        return false;
                    }
                }
            }
            Constraint::TacoTaco { i, j, k, l, .. } => {
                if let (Some(a), Some(b), Some(c2), Some(d)) =
                    (get(i, k), get(j, k), get(i, l), get(j, l))
                {
                    if (a + b + c2 + d).rem_euclid(4) != 0 {
                        return false;
                    }
                }
            }
        }
    }
    true
}
