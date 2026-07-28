//! Empaquetado de Lang (Fase 5.4, ver `docs/plan.md`): el segundo eslabón del
//! camino TreeMaker `árbol → EMPAQUETADO → molécula → crease pattern`.
//!
//! Dado un árbol de origami ([`crate::tree::Tree`]) y un papel, colocar las
//! HOJAS sobre el papel de forma que la ESCALA del modelo sea lo mayor posible
//! sin romper la condición de árbol de Lang. La escala es lo único que se
//! optimiza porque es lo único que importa: fija de una vez el tamaño de todas
//! las puntas respecto del papel.
//!
//! # Qué certifica este módulo (y qué NO). Léelo antes de usar la API
//!
//! [`packing_search`] devuelve un [`FeasiblePacking`]. Ese tipo certifica DOS
//! cosas, ambas comprobadas por código de la Fase 5.3 (que no es de este
//! módulo) antes de construirlo:
//!
//! 1. Las hojas caen DENTRO del papel.
//! 2. `tree::tree_condition_check(tree, positions, best_found_scale, 0.0)` es
//!    `Ok(())` — con tolerancia CERO.
//!
//! Y NO certifica —jamás, bajo ninguna opción— que `best_found_scale` sea la
//! escala ÓPTIMA. Es una COTA INFERIOR de ella: el óptimo es mayor o igual, y
//! cuánto mayor no se sabe. Por eso el campo se llama `best_found_scale` y no
//! `optimal_scale`, la función se llama `packing_search` y no `optimal_packing`,
//! y el tipo se llama `FeasiblePacking` y no `OptimalPacking`. Un nombre que
//! promete más de lo que certifica es un bug de diseño (la lección de la Fase
//! 4.2), y aquí prometer optimalidad no sería una imprecisión: sería falso.
//!
//! Es la misma disciplina de `flat_fold::local_flat_foldability_check` (que
//! certifica VÉRTICES, nunca PATRONES) y de `tree::tree_condition_check` (que
//! certifica DESIGUALDADES, nunca plegabilidad).
//!
//! # Por qué no se puede prometer el óptimo: es NP-hard, y está demostrado
//!
//! No es una limitación de esta implementación. Es del problema.
//!
//! Fuente: Erik D. Demaine, Sándor P. Fekete y Robert J. Lang, "Circle Packing
//! for Origami Design Is Hard", en *Origami⁵: Fifth International Meeting of
//! Origami Science, Mathematics, and Education (5OSME)*, A K Peters/CRC Press,
//! 2011, pp. 609–626 (arXiv:1008.1224). Literal:
//!
//! > "The general tree method optimization problem is NP-hard."
//!
//! La prueba reduce **3-Partition** (fuertemente NP-completo) a una instancia
//! del método del árbol. Y el enunciado del artículo confirma además que la
//! formulación de este módulo es LA de Lang, no una simplificación: la
//! restricción de papel es sobre los VÉRTICES terminales,
//!
//! > "vᵢ ∈ P′ for all i"
//!
//! es decir la HOJA cae dentro del papel — no el círculo entero de radio
//! `s · lᵢ`, que puede sobresalir y ser recortado por el borde. Esa es la razón
//! de que este módulo restrinja puntos a `[0, size]²` y no discos.
//!
//! Consecuencia operativa, y es la que fija el contrato: salvo que P = NP, no
//! existe un algoritmo polinómico que devuelva el óptimo. Cualquier cosa que
//! corra en tiempo razonable devuelve una COTA INFERIOR. Lo honesto no es
//! esconderlo detrás de un nombre bonito: es ponerlo en el tipo.
//!
//! # El problema, formalmente (Lang §6.1)
//!
//! Fuente: Robert J. Lang, "A Computational Algorithm for Origami Design",
//! *Proceedings of the 12th Annual ACM Symposium on Computational Geometry*
//! (SoCG '96), 1996, pp. 98–105, §6.1. Maximizar `m` (aquí `scale`) sujeto a:
//!
//! ```text
//!     (a)  |p_u − p_v| ≥ scale · pathLength(u, v)   para TODO par de hojas
//!     (b)  p_u ∈ [0, size]²                          para TODA hoja
//! ```
//!
//! **Es un programa NO CONVEXO, y no hay atajo.** La restricción (a) es
//! `|p_u − p_v| ≥ c`: el COMPLEMENTO de un disco. El complemento de un conjunto
//! convexo con interior no vacío no es convexo, así que la región factible es
//! una intersección de complementos de discos — llena de agujeros y de óptimos
//! locales. Ninguna relajación convexa da el óptimo, y ningún método de descenso
//! local puede certificar que lo alcanzó.
//!
//! # Qué método se usa, y por qué
//!
//! Ascenso local MONÓTONO sobre la función objetivo no suave
//!
//! ```text
//!     f(P) = min sobre pares (u,v) de |p_u − p_v| / pathLength(u, v)
//! ```
//!
//! que es exactamente `tree::max_scale(tree, P)`: la mayor escala admisible para
//! esas posiciones. Maximizar `f` sobre `P` ES el problema de Lang — la
//! restricción (a) deja de ser restricción y pasa a ser el objetivo, que es lo
//! que convierte un problema con `N(N−1)/2` restricciones en uno con solo la
//! caja (b), que se satisface por PROYECCIÓN (recorte a `[0, size]`).
//!
//! `f` es el mínimo de funciones suaves, luego es no suave justo donde importa
//! (en los caminos activos, que es donde el mínimo se alcanza). Se ataca con un
//! subgradiente: en cada iteración empujan los pares del MÍNIMO y los que están
//! cerca de él (los casi activos), con la dirección `∂/∂p_u (d/l) = û/l`, y el
//! paso se acepta SOLO si `f` mejora de verdad; si no, el paso se reduce a la
//! mitad. Dos consecuencias que no son estéticas:
//!
//! 1. `f` NUNCA decrece a lo largo de la búsqueda. El resultado es siempre al
//!    menos tan bueno como el mejor arranque, jamás peor.
//! 2. No hace falta ninguna tolerancia para decidir si un paso "va bien": la
//!    decisión es una comparación de `f`, exacta.
//!
//! Multiarranque con SEMILLA explícita para paliar (nunca resolver) la no
//! convexidad: el arranque 0 es una REJILLA determinista que cubre el papel
//! (para 4 hojas son exactamente las 4 esquinas) y el resto son uniformes
//! pseudoaleatorios. Se queda el mejor.
//!
//! POR QUÉ un PRNG propio (SplitMix64, 10 líneas) y no el crate `rand`: `rand`
//! no garantiza estabilidad de valores entre versiones. Prometer "reproducible
//! bit a bit con la semilla" apoyándose en él sería una garantía que un
//! `cargo update` puede romper en silencio — exactamente la clase de promesa
//! falsa que este proyecto no admite. SplitMix64 escrito aquí está congelado
//! para siempre. Es además el mismo criterio que ya usan los tests de `tree`.
//!
//! # Determinismo
//!
//! Misma entrada → misma salida BIT A BIT, incluida la aritmética (lección de
//! 5.1c, `docs/plan.md`). El multiarranque es pseudoaleatorio pero la semilla es
//! un parámetro explícito de [`SearchOptions`], no del reloj ni del sistema.
//!
//! Alcance EXACTO de la garantía, que es más estrecho que el de `tree` y hay que
//! decirlo: la salida es idéntica bit a bit bajo PERMUTACIÓN de las aristas de
//! entrada y bajo INTERCAMBIO de los extremos de una arista, porque `Tree` es
//! canónico bajo ambas y todo lo demás aquí se deriva de él. NO lo es bajo
//! REETIQUETADO de los nodos: reetiquetar reordena `Tree::leaves()`, y el orden
//! de las hojas decide qué punto de arranque recibe cada una y en qué orden se
//! acumulan los subgradientes (`a + b + c` no es asociativo en f64). `tree`
//! puede prometer invarianza bajo reetiquetado porque su suma se canonicaliza
//! por el MULTICONJUNTO de longitudes; una búsqueda no tiene ningún multiconjunto
//! que canonicalizar, porque el estado ES el vector de posiciones. Es un LÍMITE
//! DECLARADO, no un descuido.
//!
//! # Límites declarados
//!
//! 1. **No se representan los ríos como objetos.** Las aristas interiores tienen
//!    ANCHURA y TreeMaker las dibuja como ríos entre los círculos.
//!
//!    CORREGIDO (8.10): una versión anterior de este punto añadía que, por eso,
//!    en un árbol con espina la escala «puede ser optimista». Es FALSO, y lo
//!    desmiente la cita de Lang §6.1 que está más arriba en este mismo archivo:
//!    la restricción es `|p_u − p_v| ≥ scale · pathLength(u, v)` para todo par de
//!    HOJAS, y `pathLength` recorre las aristas interiores. La anchura de la
//!    espina YA está contada en las restricciones hoja-a-hoja; el río es una
//!    forma de DIBUJARLA, no una restricción que falte.
//!
//!    Lo que sí falta de verdad está en `design`: la subdivisión del papel en
//!    polígonos activos no sabe tratar las esquinas del papel sin hoja ni los
//!    cruces de caminos activos. Ver `engine/tests/design_coverage_test.rs`,
//!    donde la frontera real está medida y fijada.
//! 2. **Solo papel CUADRADO** `[0, size]²` ([`SquarePaper`]). Lang admite
//!    cualquier polígono `P′`.
//! 3. **La escala devuelta es una COTA INFERIOR del óptimo.** Ver arriba: el
//!    problema es NP-hard.
//! 4. **Ni los polígonos activos ni su convexidad se calculan.** La molécula
//!    universal los necesita convexos (Bowers y Streinu, *Annals of Mathematics
//!    and Artificial Intelligence* 74(3), 2015, pp. 371–400); construirlos y
//!    fracturarlos si no lo son (Lang §5.2) es trabajo de 5.5. Este módulo deja
//!    los caminos ACTIVOS tensos, que es su frontera, y nada más.
//! 5. **Tope de hojas** ([`MAX_LEAVES`]), declarado en el tipo
//!    ([`PackingError::TooManyLeaves`]) por el mismo motivo que
//!    `flat_fold::DegreeTooLarge`: el coste es `O(L²)` por iteración y sin tope
//!    una entrada grande no da un error, se CUELGA — y colgarse no satisface
//!    "nunca panic".

use crate::tree::{self, LeafDistances, Tree, MAX_COORDINATE};
use nalgebra::{Point2, Vector2};
use thiserror::Error;

// ---------------------------------------------------------------------------
// Constantes
// ---------------------------------------------------------------------------

/// Número máximo de hojas que [`packing_search`] acepta.
///
/// POR QUÉ existe: cada iteración recorre los `L(L−1)/2` pares, y se corren
/// `restarts × max_iterations` iteraciones. Sin tope, un árbol de 500 puntas no
/// devolvería un error: dejaría el proceso colgado minutos u horas. Ese es
/// exactamente el fallo que `flat_fold::DegreeTooLarge` existe para impedir, y
/// la doctrina del proyecto es la misma: el límite se DECLARA EN EL TIPO.
///
/// POR QUÉ 64: son 2016 pares por iteración, y con las opciones por defecto
/// (32 arranques × 2000 iteraciones) del orden de 1.3·10⁸ evaluaciones de par —
/// segundos, no horas. Es también holgadamente más de lo que el método del árbol
/// usa en la práctica: los modelos de TreeMaker rara vez pasan de unas decenas
/// de puntas.
pub const MAX_LEAVES: usize = 64;

/// Paso inicial del ascenso, como fracción del lado del papel.
const INITIAL_STEP_RATIO: f64 = 0.25;

/// Paso por debajo del cual el arranque se declara ESTANCADO, como fracción del
/// lado del papel. Con `1e-12` el paso ya no mueve nada apreciable: es ruido
/// numérico contra coordenadas de orden `size`.
const MIN_STEP_RATIO: f64 = 1e-12;

/// Factor de crecimiento del paso tras un paso ACEPTADO.
const STEP_GROWTH: f64 = 1.3;

/// Factor de reducción del paso tras un paso RECHAZADO.
const STEP_SHRINK: f64 = 0.5;

/// Anchura de la ventana del softmin, como fracción del objetivo actual.
///
/// POR QUÉ un softmin y no el mínimo pelado: el objetivo `f` es el MÍNIMO de los
/// cocientes, así que su subgradiente solo mira a los pares que alcanzan ese
/// mínimo. Empujar solo al par mínimo produce el zigzag clásico de los métodos de
/// subgradiente sobre un max-min: se separa un par, otro pasa a ser el mínimo, y
/// el paso siguiente deshace el anterior. El softmin
///
/// ```text
///     f_τ(P) = −τ · log Σ exp(−r_k / τ)
/// ```
///
/// es una aproximación SUAVE del mínimo que tiende a él cuando `τ → 0`, y su
/// gradiente pondera cada par por `exp(−(r_k − f)/τ)`: 1 para los que alcanzan el
/// mínimo, y decayendo suave para los casi activos. Así la dirección tiene en
/// cuenta a los pares que están a punto de convertirse en el cuello de botella
/// ANTES de que lo sean, que es justo lo que evita el zigzag.
///
/// POR QUÉ es un CALENDARIO y no una constante: `τ` es una temperatura con un
/// compromiso REAL medido, no ajustado a ojo. Con `τ` fijo, sobre estrellas de
/// `n` hojas en el cuadrado unidad (cuyo óptimo se conoce, ver `packing_test.rs`)
/// la fracción del óptimo alcanzada era:
///
/// ```text
///     τ        n=3        n=5        n=6
///     0.002    0.99989    0.93327    0.99557      ← frío: preciso pero se atasca
///     0.020    0.99817    1.00000    0.99991      ← caliente: fluye pero sesga
/// ```
///
/// Frío aproxima mejor al mínimo verdadero pero recupera el zigzag; caliente
/// fluye pero su óptimo no es el del problema. Ningún valor fijo gana en los dos.
/// La salida es un método de CONTINUACIÓN: se resuelve el problema suave (caliente),
/// y se usa su solución como arranque del siguiente, más frío. Cada etapa corre
/// hasta estancarse y reinicia el paso. Así el calor mueve el problema a la cuenca
/// correcta y el frío lo remata.
const SOFTMIN_SCHEDULE: [f64; 5] = [0.05, 0.02, 0.01, 0.005, 0.002];

/// Un par se ignora si su cociente supera al mínimo en más de `SOFTMIN_CUTOFF`
/// veces `τ`. Con 8, el peso descartado es `exp(−8) ≈ 3·10⁻⁴`: numéricamente
/// irrelevante y ahorra recorrer pares que no dicen nada.
const SOFTMIN_CUTOFF: f64 = 8.0;

/// Cuántos ULPs se admite bajar la escala para CERTIFICARLA con tolerancia cero.
///
/// Ver [`certify_scale`]. Uno o dos bastan siempre; ocho es margen sobrado y
/// convierte "no se pudo certificar" en un caso reportable en vez de un bucle.
const CERTIFY_STEPS: usize = 8;

// ---------------------------------------------------------------------------
// Errores
// ---------------------------------------------------------------------------

/// Motivos por los que no se puede ni intentar un empaquetado.
///
/// Ojo con lo que NO está aquí, que es tan deliberado como lo que sí:
///
/// * No hay variante "árbol con menos de dos hojas". Es IMPOSIBLE de construir:
///   `Tree::new` exige `node_count ≥ 2`, conexo y acíclico, y todo árbol de dos o
///   más nodos tiene al menos dos nodos de grado 1. Una variante que la función
///   jamás puede devolver es una forma pequeña de mentir (mismo criterio que
///   `tree::PositionsError`).
/// * No hay variante "el árbol no cabe en el papel". Un árbol grande no es un
///   error: es una escala pequeña. El número dice la verdad mejor que un `Err`.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum PackingError {
    #[error("el lado del papel no es finito ({0})")]
    NonFinitePaperSize(f64),
    #[error(
        "el lado del papel es {0}, que no es estrictamente positivo: \
         un papel sin área no admite ningún empaquetado, ni siquiera el trivial"
    )]
    NonPositivePaperSize(f64),
    #[error(
        "el lado del papel es {size}, por encima del máximo {max}: por encima de \
         esa cota la distancia euclídea entre dos hojas puede desbordar a infinito"
    )]
    PaperSizeOutOfRange { size: f64, max: f64 },
    #[error(
        "el árbol tiene {leaves} hojas, por encima del máximo {max}: la búsqueda \
         recorre los L(L−1)/2 pares en cada iteración y sin tope no daría un error, \
         se colgaría"
    )]
    TooManyLeaves { leaves: usize, max: usize },
    #[error("se pidieron 0 arranques: una búsqueda que no arranca no puede devolver ningún empaquetado")]
    NoRestarts,
    #[error("se pidieron 0 iteraciones por arranque: el ascenso no podría dar ni un paso")]
    NoIterations,
    #[error("inconsistencia interna del empaquetado: {0}")]
    Internal(&'static str),
}

// ---------------------------------------------------------------------------
// El papel
// ---------------------------------------------------------------------------

/// El papel del MVP: el cuadrado `[0, size]²`.
///
/// Existe como tipo (en vez de un `f64` suelto) para que "el lado es positivo,
/// finito y acotado" sea un invariante del TIPO y no una comprobación que cada
/// función tenga que recordar. Un `SquarePaper` que existe es un papel usable.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SquarePaper {
    size: f64,
}

impl SquarePaper {
    /// Construye y VALIDA un papel cuadrado de lado `size`.
    ///
    /// # Errores
    ///
    /// [`PackingError::NonFinitePaperSize`], [`PackingError::NonPositivePaperSize`]
    /// (el cero incluido: un papel de área nula no admite empaquetado) y
    /// [`PackingError::PaperSizeOutOfRange`] por encima de [`MAX_COORDINATE`],
    /// que es la cota con la que `tree` demuestra que ninguna distancia desborda.
    pub fn new(size: f64) -> Result<SquarePaper, PackingError> {
        if !size.is_finite() {
            return Err(PackingError::NonFinitePaperSize(size));
        }
        if size <= 0.0 {
            return Err(PackingError::NonPositivePaperSize(size));
        }
        if size > MAX_COORDINATE {
            return Err(PackingError::PaperSizeOutOfRange {
                size,
                max: MAX_COORDINATE,
            });
        }
        Ok(SquarePaper { size })
    }

    /// El lado. Siempre finito, `> 0` y `≤ MAX_COORDINATE`.
    pub fn size(&self) -> f64 {
        self.size
    }

    /// `true` si el punto cae dentro del papel (bordes incluidos: Lang admite
    /// hojas EN el borde, y de hecho el óptimo suele ponerlas ahí).
    pub fn contains(&self, p: Point2<f64>) -> bool {
        p.x >= 0.0 && p.x <= self.size && p.y >= 0.0 && p.y <= self.size
    }
}

// ---------------------------------------------------------------------------
// Opciones
// ---------------------------------------------------------------------------

/// Parámetros de la búsqueda. La SEMILLA es explícita a propósito: sin ella,
/// "determinista" sería mentira.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SearchOptions {
    /// Semilla del multiarranque. Misma semilla + misma entrada → misma salida
    /// BIT A BIT, hoy y dentro de diez años (el PRNG vive en este archivo).
    pub seed: u64,
    /// Número de arranques. Los TRES primeros son DETERMINISTAS —rejilla,
    /// perímetro y perímetro desplazado medio paso—; del cuarto en adelante,
    /// pseudoaleatorios. Más arranques = más probabilidad de caer en la cuenca
    /// del óptimo global, y NUNCA una garantía de alcanzarlo.
    ///
    /// CONSECUENCIA que hay que conocer: con `restarts <= 3` la búsqueda no usa
    /// el RNG, así que la SEMILLA NO INFLUYE. No es un descuido —los arranques
    /// deterministas son los que más aciertan, porque el óptimo empuja las
    /// puntas al borde— pero significa que una búsqueda barata es reproducible
    /// con cualquier semilla, y que para explorar de verdad hacen falta más.
    pub restarts: usize,
    /// Tope de iteraciones POR ARRANQUE. Agotarlo no es un error: es un dato
    /// ([`SearchTermination::IterationBudgetExhausted`]).
    pub max_iterations: usize,
}

impl Default for SearchOptions {
    /// Semilla 0, 32 arranques, 2000 iteraciones. Elegidos para que los casos de
    /// unas pocas puntas —los del método del árbol— terminen en milisegundos.
    fn default() -> Self {
        SearchOptions {
            seed: 0,
            restarts: 32,
            max_iterations: 2000,
        }
    }
}

/// Cómo terminó el arranque GANADOR.
///
/// Se devuelve como DATO, nunca como error ni como `Ok` silencioso: "el
/// optimizador se quedó sin iteraciones y aún mejoraba" es información que el
/// llamador necesita para decidir si insiste con más presupuesto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchTermination {
    /// El ascenso dejó de encontrar mejoras: el paso cayó por debajo del umbral.
    ///
    /// Es un ÓPTIMO LOCAL del arranque ganador. NO es el óptimo global, y esta
    /// variante no lo insinúa — por eso se llama `LocallyStalled` y no
    /// `Converged`: "convergió" invita a leer "encontró la solución".
    LocallyStalled { iterations: usize },
    /// Se agotó el presupuesto de iteraciones. El empaquetado devuelto sigue
    /// siendo FACTIBLE (la factibilidad no depende de haber terminado), pero la
    /// búsqueda estaba aún mejorando: subir `max_iterations` puede subir la cota.
    IterationBudgetExhausted { iterations: usize },
}

// ---------------------------------------------------------------------------
// El resultado
// ---------------------------------------------------------------------------

/// Un empaquetado FACTIBLE del árbol sobre el papel.
///
/// # Qué garantiza este tipo
///
/// Solo lo construye [`packing_search`], y solo después de que la Fase 5.3
/// —código ajeno a este módulo, con su propio oráculo— lo confirme:
///
/// * toda hoja está DENTRO del papel, y
/// * `tree::tree_condition_check(tree, self.positions(), self.best_found_scale(), 0.0)`
///   es `Ok(())`, con tolerancia CERO.
///
/// # Qué NO garantiza
///
/// Que la escala sea la óptima. [`FeasiblePacking::best_found_scale`] es una
/// COTA INFERIOR de la escala óptima: `best_found_scale ≤ scale*`. No hay
/// ninguna cota superior, ni ninguna estimación de la distancia al óptimo, y no
/// puede haberla barata — el problema es NP-hard (ver la documentación del
/// módulo). El nombre del campo es el contrato.
#[derive(Debug, Clone, PartialEq)]
pub struct FeasiblePacking {
    positions: Vec<Point2<f64>>,
    best_found_scale: f64,
    termination: SearchTermination,
    restarts: usize,
    winning_restart: usize,
}

impl FeasiblePacking {
    /// Posiciones de las hojas, en el orden de [`Tree::leaves`]. Todas dentro del
    /// papel.
    pub fn positions(&self) -> &[Point2<f64>] {
        &self.positions
    }

    /// La MEJOR escala ENCONTRADA. Es una COTA INFERIOR de la escala óptima,
    /// certificada con tolerancia cero contra `tree::tree_condition_check`.
    ///
    /// Léase siempre así: *"existe un empaquetado con al menos esta escala, y es
    /// este"*. Nunca *"no existe uno mejor"*.
    pub fn best_found_scale(&self) -> f64 {
        self.best_found_scale
    }

    /// Cómo terminó el arranque ganador.
    pub fn termination(&self) -> SearchTermination {
        self.termination
    }

    /// Cuántos arranques se corrieron.
    pub fn restarts(&self) -> usize {
        self.restarts
    }

    /// Índice del arranque que ganó. El 0 es la rejilla determinista; que gane
    /// otro significa que el multiarranque sirvió de algo en esta instancia.
    pub fn winning_restart(&self) -> usize {
        self.winning_restart
    }
}

// ---------------------------------------------------------------------------
// La búsqueda
// ---------------------------------------------------------------------------

/// Busca un empaquetado de escala grande por ascenso local con multiarranque.
///
/// **No devuelve el óptimo, y no puede.** Devuelve el mejor empaquetado que
/// encontró, con su escala certificada como COTA INFERIOR de la óptima. El
/// problema es NP-hard (Demaine, Fekete y Lang, 2011); ver la documentación del
/// módulo antes de construir nada encima de esto.
///
/// # Garantías
///
/// * El resultado es SIEMPRE factible: hojas dentro del papel y condición de
///   árbol satisfecha a `best_found_scale` con tolerancia CERO, comprobado con
///   `tree::tree_condition_check` (Fase 5.3) antes de devolverlo.
/// * Determinista: misma entrada + misma semilla → misma salida bit a bit. Ver
///   el alcance exacto en la sección de determinismo del módulo (no cubre el
///   reetiquetado de nodos).
/// * Nunca hace panic, nunca cuelga: el trabajo está acotado por
///   `restarts × max_iterations` y por [`MAX_LEAVES`].
///
/// # Errores
///
/// Ver [`PackingError`]. Todos son estructurales (papel o opciones inválidos,
/// árbol demasiado grande): un árbol que no cabe holgadamente NO es un error, es
/// una escala pequeña.
pub fn packing_search(
    tree: &Tree,
    paper: &SquarePaper,
    options: &SearchOptions,
) -> Result<FeasiblePacking, PackingError> {
    let leaf_count = tree.leaves().len();
    if leaf_count > MAX_LEAVES {
        return Err(PackingError::TooManyLeaves {
            leaves: leaf_count,
            max: MAX_LEAVES,
        });
    }
    if options.restarts == 0 {
        return Err(PackingError::NoRestarts);
    }
    if options.max_iterations == 0 {
        return Err(PackingError::NoIterations);
    }
    // `Tree::new` garantiza `node_count >= 2`, conexo y acíclico, luego SIEMPRE
    // hay al menos dos hojas. Esto no es una comprobación defensiva: es la
    // afirmación de que no hace falta ninguna, y si el imposible ocurriera se
    // reporta como lo que sería (un fallo interno), no como entrada inválida.
    if leaf_count < 2 {
        return Err(PackingError::Internal(
            "un árbol validado siempre tiene al menos dos hojas",
        ));
    }

    let table = PairTable::build(tree, leaf_count)?;
    let size = paper.size();

    let mut rng = SplitMix64::new(options.seed);
    let mut best: Option<(Vec<Point2<f64>>, f64, SearchTermination, usize)> = None;

    for restart in 0..options.restarts {
        // El arranque 0 es la rejilla DETERMINISTA; los demás, pseudoaleatorios.
        // El RNG se consume igual en todos los casos para que el arranque `k` no
        // dependa de si el 0 lo usó o no.
        // Arranques 0..=2 DETERMINISTAS, el resto pseudoaleatorios.
        //
        // Los dos del PERÍMETRO se añadieron con evidencia (8.10): sin ellos el
        // ascenso local se quedaba en óptimos flojos y la estrella de 3 acababa
        // con las tres parejas a 2.0697/2.0708/2.0722 —casi tensas, ninguna
        // tensa—, y sin caminos tensos no hay red que parta el papel. La
        // literatura dice que en un empaquetado bueno las puntas se van al borde
        // y ocupan las esquinas; ninguno de los 32 arranques probaba eso.
        //
        // Para `count = 4` el arranque de perímetro ES exactamente una punta por
        // esquina; para 8, cuatro esquinas y cuatro puntos medios.
        let mut positions = match restart {
            0 => grid_start(leaf_count, size),
            1 => perimeter_start(leaf_count, size, 0.0),
            2 => perimeter_start(leaf_count, size, 0.5),
            _ => random_start(&mut rng, leaf_count, size),
        };
        if restart <= 2 {
            // Mantiene la secuencia del RNG alineada con `restart`: el arranque
            // `k` no depende de cuántos deterministas lo precedieron.
            let _ = random_start(&mut rng, leaf_count, size);
        }

        let outcome = ascend(&table, &mut positions, size, options.max_iterations);

        // ESTRICTAMENTE mayor: los empates los gana el arranque de índice menor.
        // Sin esa regla el resultado dependería del orden de recorrido, y "misma
        // entrada → misma salida" dejaría de ser cierto en cuanto dos arranques
        // cayeran en óptimos locales equivalentes (que es lo NORMAL cuando el
        // problema tiene simetrías, como el cuadrado).
        let better = match &best {
            None => true,
            Some((_, score, _, _)) => outcome.score > *score,
        };
        if better {
            best = Some((positions, outcome.score, outcome.termination, restart));
        }
    }

    let (positions, _, termination, winning_restart) = best.ok_or(PackingError::Internal(
        "el multiarranque no dejó ningún resultado pese a correr al menos un arranque",
    ))?;

    // La ÚLTIMA palabra la tiene la Fase 5.3, no este módulo.
    let best_found_scale = certify_scale(tree, &positions)?;

    Ok(FeasiblePacking {
        positions,
        best_found_scale,
        termination,
        restarts: options.restarts,
        winning_restart,
    })
}

// ---------------------------------------------------------------------------
// Certificación: aquí manda la Fase 5.3
// ---------------------------------------------------------------------------

/// La mayor escala que estas posiciones soportan Y que `tree_condition_check`
/// confirma con tolerancia CERO.
///
/// # Por qué no basta con devolver `max_scale` tal cual
///
/// `max_scale` calcula `s = min |p_u − p_v| / pathLength(u,v)`. En ℝ exacto,
/// `s · pathLength(u,v) ≤ |p_u − p_v|` para todo par, trivialmente. En f64 NO
/// tiene por qué: `s` sale de una DIVISIÓN redondeada, y al volver a multiplicar
/// por la longitud el resultado puede pasarse de `|p_u − p_v|` por un ULP. El
/// propio `tree_test.rs` lo documenta al comprobar `max_scale` con una tolerancia
/// mínima en vez de con cero.
///
/// Eso deja dos salidas. Una: devolver `max_scale` y decir que la factibilidad
/// vale "salvo ULPs", con una tolerancia que el llamador tiene que recordar.
/// Otra: bajar la escala los poquísimos ULPs que hagan falta y devolver una que
/// pase con tolerancia CERO. Se hace lo segundo. La diferencia es de 1e-16
/// relativo —irrelevante para cualquier uso— y a cambio la garantía del tipo deja
/// de tener asteriscos: `FeasiblePacking` es factible, punto.
///
/// Bajar `s` solo puede AYUDAR: `slack = |p_u − p_v| − s·L` crece de forma
/// monótona al bajar `s` en todos los pares a la vez. Por eso el bucle termina, y
/// en la práctica lo hace en la primera o la segunda vuelta.
fn certify_scale(tree: &Tree, positions: &[Point2<f64>]) -> Result<f64, PackingError> {
    let mut scale = tree::max_scale(tree, positions).map_err(|_| {
        PackingError::Internal(
            "posiciones rechazadas por tree::max_scale pese a estar recortadas al papel",
        )
    })?;
    for _ in 0..CERTIFY_STEPS {
        if tree::tree_condition_check(tree, positions, scale, 0.0).is_ok() {
            return Ok(scale);
        }
        scale = next_below(scale);
    }
    Err(PackingError::Internal(
        "no se pudo certificar la escala con tolerancia cero en unos pocos ULPs",
    ))
}

/// El f64 inmediatamente inferior a `x`, para `x > 0` finito. Para `x ≤ 0`
/// devuelve `0.0`: la escala nunca es negativa, y a escala 0 la condición de
/// árbol se cumple trivialmente, así que ese caso jamás llega aquí — pero
/// restarle uno a los bits de `0.0` sería un desbordamiento, y un imposible no
/// justifica dejar un panic latente.
fn next_below(x: f64) -> f64 {
    // El NaN lo caza `!is_finite()`, no la comparación: `NaN <= 0.0` es FALSO.
    // Por eso el orden de las cláusulas no es intercambiable con un `!(x > 0.0)`
    // suelto, que sí atrapaba el NaN pero escondía dónde.
    if x <= 0.0 || !x.is_finite() {
        return 0.0;
    }
    f64::from_bits(x.to_bits() - 1)
}

// ---------------------------------------------------------------------------
// El ascenso
// ---------------------------------------------------------------------------

/// Los pares de hojas con su longitud de camino, aplanados y en un orden FIJO.
///
/// Se construye UNA vez por búsqueda a partir de `tree::leaf_path_lengths()`
/// (Fase 5.3): la métrica del árbol no se reimplementa aquí, se consume. Existe
/// porque `max_scale` recalcula la matriz de caminos en CADA llamada (es
/// `O(L²·n)`, y así lo documenta), y llamarlo dentro del bucle de ascenso —
/// millones de veces — convertiría la búsqueda en inviable. La puntuación interna
/// es solo la brújula del ascenso; la escala que se PUBLICA la sigue calculando
/// y certificando la 5.3 en [`certify_scale`].
struct PairTable {
    pairs: Vec<(usize, usize)>,
    lengths: Vec<f64>,
}

impl PairTable {
    fn build(tree: &Tree, leaf_count: usize) -> Result<PairTable, PackingError> {
        let distances: LeafDistances = tree.leaf_path_lengths();
        let mut pairs = Vec::with_capacity(leaf_count * (leaf_count - 1) / 2);
        let mut lengths = Vec::with_capacity(leaf_count * (leaf_count - 1) / 2);
        for i in 0..leaf_count {
            for j in (i + 1)..leaf_count {
                let l = distances.get(i, j).ok_or(PackingError::Internal(
                    "la matriz de caminos entre hojas está mal dimensionada",
                ))?;
                // `Tree::new` exige longitudes de arista estrictamente positivas,
                // luego dos hojas distintas están unidas por un camino de longitud
                // > 0. Si eso fallara, la división de abajo daría infinito y la
                // búsqueda perseguiría un espejismo.
                // El `is_nan` es explícito porque `NaN <= 0.0` es FALSO: sin él,
                // una longitud NaN se colaría y la división de abajo envenenaría
                // la búsqueda entera en silencio.
                if l.is_nan() || l <= 0.0 {
                    return Err(PackingError::Internal(
                        "longitud de camino no positiva entre dos hojas distintas",
                    ));
                }
                pairs.push((i, j));
                lengths.push(l);
            }
        }
        Ok(PairTable { pairs, lengths })
    }
}

/// `f(P) = min sobre pares de |p_u − p_v| / pathLength(u,v)`: la brújula del
/// ascenso. Mismo valor que `tree::max_scale` salvo el orden de recorrido, que
/// aquí es el mismo (`i < j` lexicográfico) — pero quien firma el número que se
/// publica es `tree::max_scale`, no esto.
fn score(table: &PairTable, positions: &[Point2<f64>]) -> f64 {
    let mut best = f64::INFINITY;
    for (k, &(i, j)) in table.pairs.iter().enumerate() {
        let d = (positions[j] - positions[i]).norm();
        let ratio = d / table.lengths[k];
        if ratio < best {
            best = ratio;
        }
    }
    best
}

struct AscentOutcome {
    score: f64,
    termination: SearchTermination,
}

/// Ascenso con RECOCIDO de la temperatura del softmin: resuelve el problema
/// suave y va enfriando, usando cada solución como arranque de la siguiente.
///
/// El presupuesto de iteraciones es COMPARTIDO por las etapas: `max_iterations`
/// acota el trabajo total del arranque, no el de cada etapa, para que el contrato
/// de [`SearchOptions::max_iterations`] siga siendo "tope de iteraciones por
/// arranque" y no dependa de cuántas etapas tenga el calendario.
fn ascend(
    table: &PairTable,
    positions: &mut [Point2<f64>],
    size: f64,
    max_iterations: usize,
) -> AscentOutcome {
    let mut used = 0usize;
    let mut last = AscentOutcome {
        score: score(table, positions),
        termination: SearchTermination::LocallyStalled { iterations: 0 },
    };
    for &tau_ratio in SOFTMIN_SCHEDULE.iter() {
        if used >= max_iterations {
            return AscentOutcome {
                score: last.score,
                termination: SearchTermination::IterationBudgetExhausted {
                    iterations: max_iterations,
                },
            };
        }
        let stage = ascend_at_temperature(
            table,
            positions,
            size,
            tau_ratio,
            max_iterations - used,
            &mut used,
        );
        last = stage;
        if matches!(
            last.termination,
            SearchTermination::IterationBudgetExhausted { .. }
        ) {
            return AscentOutcome {
                score: last.score,
                termination: SearchTermination::IterationBudgetExhausted {
                    iterations: max_iterations,
                },
            };
        }
    }
    AscentOutcome {
        score: last.score,
        termination: SearchTermination::LocallyStalled { iterations: used },
    }
}

/// Ascenso de subgradiente proyectado con paso adaptativo, MONÓTONO, a
/// temperatura FIJA. Corre hasta estancarse o hasta agotar `budget`.
///
/// Un paso se acepta solo si `f` mejora ESTRICTAMENTE; si no, el paso se parte
/// por la mitad. De ahí que `f` no pueda decrecer nunca y que el resultado sea
/// siempre al menos tan bueno como el arranque. La proyección sobre el papel es
/// un simple recorte a `[0, size]`, que para una caja ES la proyección euclídea
/// exacta — no una aproximación.
fn ascend_at_temperature(
    table: &PairTable,
    positions: &mut [Point2<f64>],
    size: f64,
    tau_ratio: f64,
    budget: usize,
    used: &mut usize,
) -> AscentOutcome {
    let max_iterations = budget;
    let mut current = score(table, positions);
    let mut step = size * INITIAL_STEP_RATIO;
    let min_step = size * MIN_STEP_RATIO;
    let mut gradient = vec![Vector2::zeros(); positions.len()];
    let mut candidate = positions.to_vec();

    for iteration in 0..max_iterations {
        if step < min_step {
            *used += iteration;
            return AscentOutcome {
                score: current,
                termination: SearchTermination::LocallyStalled {
                    iterations: iteration,
                },
            };
        }

        for g in gradient.iter_mut() {
            *g = Vector2::zeros();
        }
        // Ventana del softmin. El `max` con un absoluto cubre el caso degenerado
        // `current == 0` (dos hojas en el mismo punto): con `τ = 0` los pesos
        // serían `exp(-inf)` y la dirección se perdería.
        let tau = current.max(size * 1e-9) * tau_ratio;
        let cutoff = current + tau * SOFTMIN_CUTOFF;
        for (k, &(i, j)) in table.pairs.iter().enumerate() {
            let delta = positions[j] - positions[i];
            let distance = delta.norm();
            let ratio = distance / table.lengths[k];
            if ratio > cutoff {
                continue;
            }
            let direction = if distance > 0.0 {
                delta / distance
            } else {
                // Dos hojas EXACTAMENTE en el mismo punto: no hay dirección de
                // separación definida. Se usa una determinista derivada de los
                // índices — cualquier dirección separa, y el determinismo no se
                // negocia.
                degenerate_direction(i, j)
            };
            // Peso del softmin: 1 en los pares que alcanzan el mínimo (`current`),
            // decayendo hacia 0 en los casi activos. `ratio >= current` siempre
            // (current ES el mínimo), luego el exponente es ≤ 0 y no desborda.
            let weight = ((current - ratio) / tau).exp() / table.lengths[k];
            // ∂/∂p_j de (|p_j − p_i| / l) es `direction / l`; en p_i, su opuesto.
            gradient[i] -= direction * weight;
            gradient[j] += direction * weight;
        }

        // PROYECCIÓN del gradiente sobre las direcciones factibles. Sin esto, una
        // hoja pegada al borde y empujada hacia FUERA conserva un gradiente
        // enorme que jamás se puede seguir (el recorte lo anula), y como el paso
        // se normaliza por el gradiente MAYOR, esa hoja atascada encoge el paso
        // de todas las demás hasta dejarlas inmóviles. El resultado era un
        // "estancamiento" en configuraciones que no son óptimos locales de nada:
        // simplemente tenían un punto contra la pared. Anular la componente
        // saliente es la proyección del gradiente sobre el cono tangente de la
        // caja, y deja que la hoja DESLICE por el borde en vez de empotrarse.
        for (idx, g) in gradient.iter_mut().enumerate() {
            let p = positions[idx];
            if (p.x <= 0.0 && g.x < 0.0) || (p.x >= size && g.x > 0.0) {
                g.x = 0.0;
            }
            if (p.y <= 0.0 && g.y < 0.0) || (p.y >= size && g.y > 0.0) {
                g.y = 0.0;
            }
        }

        let largest = gradient.iter().map(|g| g.norm()).fold(0.0f64, f64::max);
        // `is_nan` explícito por la misma razón que en `PairTable::build`. Aquí
        // `largest` sale de `fold(0.0, f64::max)`, que descarta los NaN y por
        // tanto nunca los propaga; se comprueba igual porque la seguridad de este
        // corte no debe depender de un detalle de `f64::max` a distancia.
        if largest.is_nan() || largest <= 0.0 {
            // Ninguna hoja puede moverse en ninguna dirección que mejore: o las
            // fuerzas se cancelan, o todas están contra el borde empujando hacia
            // fuera. Esta etapa no sabe hacia dónde ir.
            *used += iteration;
            return AscentOutcome {
                score: current,
                termination: SearchTermination::LocallyStalled {
                    iterations: iteration,
                },
            };
        }

        let factor = step / largest;
        for (idx, point) in candidate.iter_mut().enumerate() {
            let moved = positions[idx] + gradient[idx] * factor;
            // Proyección exacta sobre la caja `[0, size]²`.
            point.x = moved.x.clamp(0.0, size);
            point.y = moved.y.clamp(0.0, size);
        }

        let next = score(table, &candidate);
        if next > current {
            positions.copy_from_slice(&candidate);
            current = next;
            step = (step * STEP_GROWTH).min(size);
        } else {
            step *= STEP_SHRINK;
        }
    }

    *used += max_iterations;
    AscentOutcome {
        score: current,
        termination: SearchTermination::IterationBudgetExhausted {
            iterations: max_iterations,
        },
    }
}

/// Dirección unitaria determinista para el caso degenerado de dos hojas
/// exactamente en el mismo punto.
fn degenerate_direction(i: usize, j: usize) -> Vector2<f64> {
    // Un ángulo cualquiera, pero SIEMPRE el mismo para el mismo par.
    let k = (i.wrapping_mul(31).wrapping_add(j) % 97) as f64;
    let angle = std::f64::consts::TAU * k / 97.0;
    Vector2::new(angle.cos(), angle.sin())
}

// ---------------------------------------------------------------------------
// Arranques
// ---------------------------------------------------------------------------

/// Arranque 0: rejilla determinista que cubre el papel de borde a borde.
///
/// POR QUÉ una rejilla y no otro arranque aleatorio más: repartir puntos por todo
/// el papel es la conjetura razonable de partida para un problema de dispersión,
/// y hace que la búsqueda con `restarts = 1` siga siendo reproducible sin
/// depender de la semilla. Para 4 hojas la rejilla `2 × 2` son EXACTAMENTE las
/// cuatro esquinas del papel, que es el óptimo del caso canónico del método del
/// árbol; eso no es casualidad ni trampa, es que las esquinas son la respuesta
/// obvia y un optimizador que no la contemple está mal hecho.
fn grid_start(count: usize, size: f64) -> Vec<Point2<f64>> {
    let side = integer_sqrt_ceil(count).max(2);
    let spacing = size / (side - 1) as f64;
    let mut out = Vec::with_capacity(count);
    for k in 0..count {
        let row = k / side;
        let col = k % side;
        out.push(Point2::new(
            (col as f64 * spacing).min(size),
            (row as f64 * spacing).min(size),
        ));
    }
    out
}

/// Arranque sobre el PERÍMETRO del papel: `count` puntos repartidos por igual a
/// lo largo del contorno, empezando desplazados `offset` pasos.
///
/// POR QUÉ existe: el óptimo del empaquetado empuja las puntas al borde —una
/// punta en una esquina «gasta» el mínimo de papel—, así que el contorno es
/// donde hay que buscar. Con `offset = 0` y `count = 4` esto ES la solución
/// óptima del cuadrado; con `count = 8`, las cuatro esquinas y los cuatro puntos
/// medios. `offset = 0.5` da la configuración girada media casilla, que es la
/// buena cuando `count` no encaja con las esquinas.
///
/// No garantiza nada: es UN punto de partida más para el ascenso local, y el
/// resultado sigue siendo una cota inferior. Lo que sí hace es que la cuenca del
/// óptimo esté entre las que se exploran, en vez de depender de la suerte.
fn perimeter_start(count: usize, size: f64, offset: f64) -> Vec<Point2<f64>> {
    let perimeter = 4.0 * size;
    let step = perimeter / count as f64;
    // El recorte a `[0, size]` NO es defensivo: es NECESARIO. `4·size − t` no da
    // exactamente `size` cuando `t` sale de una división, así que el punto cae un
    // epsilon FUERA del papel y el invariante del módulo —«las hojas caen dentro
    // del papel»— se rompe. Lo cazó el test de propiedad, no el ojo.
    let clamp = |v: f64| v.clamp(0.0, size);
    (0..count)
        .map(|k| {
            let t = ((k as f64 + offset) * step).rem_euclid(perimeter);
            let p = if t < size {
                Point2::new(t, 0.0)
            } else if t < 2.0 * size {
                Point2::new(size, t - size)
            } else if t < 3.0 * size {
                Point2::new(3.0 * size - t, size)
            } else {
                Point2::new(0.0, 4.0 * size - t)
            };
            Point2::new(clamp(p.x), clamp(p.y))
        })
        .collect()
}

/// `ceil(sqrt(n))` en enteros, sin pasar por f64 (donde el redondeo de `sqrt`
/// puede dar `ceil(sqrt(k²)) = k+1` para `k` grandes).
fn integer_sqrt_ceil(n: usize) -> usize {
    let mut s = 0usize;
    while s * s < n {
        s += 1;
    }
    s
}

/// Arranque pseudoaleatorio: uniforme en `[0, size]²`.
fn random_start(rng: &mut SplitMix64, count: usize, size: f64) -> Vec<Point2<f64>> {
    (0..count)
        .map(|_| {
            let x = rng.next_unit() * size;
            let y = rng.next_unit() * size;
            Point2::new(x, y)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// PRNG
// ---------------------------------------------------------------------------

/// SplitMix64 (Steele, Lea y Flood, "Fast splittable pseudorandom number
/// generators", *OOPSLA '14*, pp. 453–472).
///
/// Vive AQUÍ, y no en el crate `rand`, para que "reproducible bit a bit con la
/// semilla" sea una garantía real: `rand` no promete estabilidad de valores entre
/// versiones, así que apoyarse en él haría que un `cargo update` pudiera cambiar
/// en silencio la salida de un módulo que promete determinismo. Son diez líneas y
/// están congeladas.
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> SplitMix64 {
        SplitMix64 { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniforme en `[0, 1)`, con los 53 bits de la mantisa. La división es exacta
    /// (potencia de dos), así que no introduce sesgo de redondeo.
    fn next_unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
    }
}
