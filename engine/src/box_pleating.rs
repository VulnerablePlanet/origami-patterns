//! Box pleating: crease patterns sobre la REJILLA CUADRADA, con todos los
//! pliegues a múltiplos de 45° (Fase 5.7, ver `docs/plan.md`).
//!
//! Es el estilo que usan los diseñadores de verdad desde Neal Elias, y el que el
//! editor 2D de la Fase 4.1 ya invita a dibujar: su rejilla de snap
//! (`client/src/editor.rs`, `grid_step() = paper_size / grid_divisions`) coloca
//! cada extremo en un punto del lattice, y este módulo es el que además exige lo
//! que el editor NO exige — que las direcciones sean múltiplos de 45°.
//!
//! # LO PRIMERO, PORQUE CAMBIA PARA QUÉ SIRVE ESTE MÓDULO: la rejilla NO hace tratable la plano-plegabilidad
//!
//! La pregunta obvia al llegar aquí es si restringir a la rejilla convierte en
//! tratable lo que en general es NP-hard. La respuesta está demostrada y es NO.
//!
//! Hugo A. Akitaya, Kenneth C. Cheung, Erik D. Demaine, Takashi Horiyama,
//! Thomas C. Hull, Jason S. Ku, Tomohiro Tachi y Ryuhei Uehara, "Box Pleating is
//! Hard", en *Discrete and Computational Geometry and Graphs* (JCDCGG 2015,
//! revised selected papers), Lecture Notes in Computer Science 9943, Springer,
//! 2016, pp. 167–179. Del resumen, literal:
//!
//! > "Flat foldability of general crease patterns was first claimed to be hard
//! > for over twenty years. In this paper we prove that deciding flat foldability
//! > remains NP-complete even for box pleating, where creases form a subset of a
//! > square grid with diagonals."
//!
//! Y los dos teoremas, literales:
//!
//! > "**Unassigned-Flat-Foldability** is NP-complete, even for box pleated
//! > crease patterns."
//!
//! > "Deciding flat foldability of box pleated crease patterns with assigned
//! > creases is NP-complete."
//!
//! Las dos versiones: sin asignación M/V Y con la asignación M/V DADA. No hay
//! puerta trasera. Es más, los autores acotan hasta el número de capas:
//! `Unassigned-k-Layer-Flat-Foldability` es NP-completo para `k ≥ 9` y
//! `Assigned-k-Layer-Flat-Foldability` para `k ≥ 25`, ambos ya sobre patrones box
//! pleated. Ni siquiera "pocas capas" salva el caso.
//!
//! CONSECUENCIA DE DISEÑO, y es el módulo entero: aquí NO hay ninguna función que
//! decida si un patrón de rejilla pliega plano, ni la habrá por ser de rejilla.
//! El valor de este módulo es OTRO, y conviene decirlo sin adornos:
//!
//! 1. CONSTRUCCIÓN EXACTA. Sobre rejilla la aritmética del arreglo plano es
//!    ENTERA: no hay tolerancia que ajustar ni caso que la rompa (ver "El teorema
//!    de la media rejilla").
//! 2. VERIFICACIÓN EXACTA. [`box_pleated_check`] certifica la DEFINICIÓN de
//!    Akitaya et al. con aritmética entera y tolerancia CERO en la parte que
//!    importa (el ángulo).
//! 3. UNA COTA DE GRADO REAL, que es lo único que la rejilla sí regala: solo hay
//!    8 direcciones, luego todo vértice tiene grado ≤ 8 (ver [`MAX_GRID_DEGREE`]),
//!    y la teoría LOCAL de [`crate::flat_fold`] pasa a ser TOTAL sobre rejilla —
//!    su tope `MAX_COUNT_DEGREE = 16` no puede dispararse nunca. La teoría local
//!    se vuelve gratis; la global sigue siendo NP-completa. Esa frase es el
//!    resumen honesto de lo que la rejilla compra.
//!
//! Por eso este módulo se llama `box_pleating` y sus funciones `..._check` y
//! `grid_planarize`, y no hay ningún `is_flat_foldable`. Misma disciplina que
//! `flat_fold::local_flat_foldability_check` (lleva `local` porque certifica
//! VÉRTICES, no PATRONES), que `tree::tree_condition_check` (certifica
//! DESIGUALDADES, no plegabilidad), que `packing::packing_search` (devuelve una
//! COTA INFERIOR, no el óptimo) y que `molecule::rabbit_ear_molecule` (solo cubre
//! el triángulo). Un nombre que promete más de lo que certifica es un bug de
//! diseño.
//!
//! # Un aviso sobre Bern y Hayes que este repo debería tener a la vista
//!
//! `flat_fold`, `molecule` y `docs/plan.md` citan a Bern y Hayes ("The Complexity
//! of Flat Origami", SODA '96, pp. 175–183) como la DEMOSTRACIÓN de que la
//! plano-plegabilidad es NP-hard. Akitaya et al. matizan eso, y conviene saberlo.
//! Literal, de su introducción:
//!
//! > "In fact, we have found an error in even their unassigned crossover gadget
//! > where signals are not guaranteed to transmit correctly for wires that do not
//! > cross orthogonally, which is required in their construction."
//!
//! Y por eso su resumen dice "was first CLAIMED to be hard for over twenty
//! years". La conclusión NO cambia —la plano-plegabilidad es NP-completa— pero
//! quien la sostiene hoy es este trabajo de 2016, no el de 1996: como box pleating
//! es un CASO PARTICULAR del problema general, probar la dureza aquí implica la
//! dureza allí. El resultado general es un COROLARIO del de rejilla, que es justo
//! lo contrario de lo que la intuición sugiere.
//!
//! No se toca la documentación de los otros módulos desde aquí (no es su fase),
//! pero queda anotado: citar a Bern y Hayes para "es NP-hard" es correcto en el
//! resultado y frágil en la atribución.
//!
//! # El teorema de la media rejilla (y por qué este módulo no usa NINGUNA tolerancia para cruzar)
//!
//! Aquí está la ventaja de la rejilla, y es exacta.
//!
//! **Teorema.** Sean dos segmentos con extremos en el lattice entero y
//! direcciones a múltiplos de 45° (pendientes en `{0, ∞, +1, −1}`). Si se cortan
//! en un punto, ese punto tiene coordenadas SEMIENTERAS (múltiplos de 1/2).
//!
//! *Demostración*, por casos sobre el par de pendientes. Toda recta que pasa por
//! un punto entero con pendiente en `{0, ∞, +1, −1}` es `y = c`, `x = c`,
//! `y = x + b` o `y = −x + b`, con `c, b` ENTEROS.
//!
//! ```text
//!   0 con ∞    →  (c₂, c₁)                             entero
//!   0 con ±1   →  y = c, y = ±x + b  →  x = ±(c − b)    entero
//!   ∞ con ±1   →  x = c, y = ±c + b                     entero
//!   +1 con −1  →  y = x + b₁, y = −x + b₂
//!                 →  x = (b₂ − b₁)/2,  y = (b₂ + b₁)/2  SEMIENTERO
//!   pendientes iguales → paralelas: o no se cortan, o son colineales
//! ```
//!
//! El único caso que se sale del lattice entero es diagonal contra antidiagonal, y
//! cae exactamente en la MITAD. Además `b₂ − b₁` y `b₂ + b₁` tienen la MISMA
//! paridad, así que el corte es entero-entero o mitad-mitad, nunca mezcla. ∎
//!
//! **Corolario, que es lo que se explota.** Al DOBLAR las coordenadas (trabajar en
//! unidades de MEDIO paso) todo corte es un punto ENTERO del lattice doblado. Y
//! como la dirección de cada segmento es primitiva en ese lattice, los puntos del
//! lattice por los que pasa son exactamente `p₀ + t·dir` con `t` entero. Luego:
//!
//! > Todo punto donde dos segmentos se tocan está ENTRE LOS PUNTOS QUE AMBOS
//! > ENUMERAN.
//!
//! Eso hace que [`grid_planarize`] no calcule NINGUNA intersección: enumera los
//! puntos de cada segmento con sumas de enteros y parte donde coinciden dos o más.
//! No hay `t = (q−p)×s / (r×s)`, no hay `PARALLEL_SIN_EPS`, no hay un caso astilla
//! que rompa la tolerancia. La decisión topológica —quién corta a quién y dónde—
//! es un TEOREMA, no una pregunta a la coma flotante.
//!
//! Es la lección de la Fase 5.5 llevada a su conclusión ("no le preguntes a la
//! coma flotante lo que ya sabes"): allí se pasó UN punto conocido como esquina
//! explícita para no obligar a `planar` a redescubrirlo; aquí se conocen TODOS, y
//! por eso a `planar` se le entregan los segmentos YA PARTIDOS y las esquinas de
//! borde YA INSERTADAS. `planar` sigue haciendo lo que sabe hacer (deduplicar,
//! armar caras, marcar borde) y no tiene que DECIDIR nada geométrico: los extremos
//! que debe unificar le llegan bit a bit idénticos.
//!
//! # Por qué el CP que sale vive en la rejilla DOBLADA, y no es un detalle
//!
//! Del teorema se sigue algo que sorprende y que el editor debe saber: un trazado
//! con extremos en la rejilla de `n` divisiones produce vértices que NO siempre
//! están en esa rejilla. Dos diagonales de una sola celda —`(0,0)→(1,1)` y
//! `(0,1)→(1,0)`— se cortan en `(½, ½)`, que no es un punto de la rejilla de paso
//! 1. Está en la de paso ½.
//!
//! Por eso [`grid_planarize`] devuelve un CP box-pleated sobre
//! `grid.refined(2)`, NO sobre `grid`, y la firma de [`box_pleated_check`] exige
//! que le digas EN QUÉ rejilla comprobar. El factor 2 es exacto y suficiente (el
//! teorema dice que no hace falta más), y va explícito en vez de escondido: un
//! módulo que dijera "es box pleating" sin decir sobre qué lattice estaría
//! ocultando justo la parte interesante. La definición de Akitaya et al. es
//! "every vertex lies on two dimensional integer lattice" — el lattice es parte
//! del enunciado, no del contexto.
//!
//! # La cota de grado 8: lo único que la rejilla sí regala
//!
//! Desde un punto del lattice solo salen 8 direcciones a múltiplos de 45°. Dos
//! creases del mismo vértice en la MISMA dirección serían colineales solapadas, y
//! `planar` las unifica o las rechaza. Luego todo vértice de un CP box-pleated
//! tiene grado ≤ 8 ([`MAX_GRID_DEGREE`]). No es una observación de eficiencia:
//! es lo que hace TOTAL a la teoría local. `flat_fold::count_flat_foldable_assignments`
//! enumera `2^d` y por eso declara `MAX_COUNT_DEGREE = 16` en el tipo; sobre
//! rejilla `d ≤ 8 < 16`, así que `DegreeTooLarge` NO PUEDE ocurrir y el conteo son
//! `2^8 = 256` asignaciones como mucho. `box_pleating_test.rs` lo comprueba.
//!
//! Que la teoría local sea total y la global siga siendo NP-completa no es una
//! contradicción: es exactamente la distancia que separa
//! `local_flat_foldability_check` de un `flat_fold_check` que no existe.
//!
//! # Determinismo
//!
//! Misma entrada → misma salida BIT A BIT, y la garantía llega a la ARITMÉTICA,
//! no solo al orden de la salida (lección de la Fase 5.1c).
//!
//! Aquí es casi gratis, y por una razón que merece decirse: **el estado es
//! ENTERO**. No hay sumas de `f64` que canonicalizar como en `tree::path_length` o
//! `molecule::incenter`, porque no hay sumas de `f64` en absoluto — el arreglo se
//! decide con enteros. El ÚNICO punto donde entra la coma flotante es la
//! inmersión final [`GridSpec::point`], que es `i as f64 * step`: UNA multiplicación
//! correctamente redondeada, función solo de `i`. El mismo índice da siempre el
//! mismo `f64`, sin importar por qué camino se llegó a él. Eso es justo lo que a
//! `planar` le costó un bug en 5.1c conseguir para los puntos de corte.
//!
//! El orden de los `Vec` de salida lo fija `planar` (ordena por posición, no por
//! llegada), y los puntos de partición se recorren en orden creciente del
//! parámetro entero `t`. `box_pleating_test.rs` lo verifica permutando la entrada
//! e invirtiendo los extremos de cada trazo, comparando con `to_bits()` — nunca
//! con tolerancia.
//!
//! # Sobre las tolerancias: dónde SÍ hay una, y por qué es honesta
//!
//! [`box_pleated_check`] hace DOS preguntas distintas y solo una es exacta:
//!
//! 1. "¿Este vértice está en el lattice?" — TOLERANTE, por necesidad. Un
//!    `CreasePattern` es `f64`, y puede venir de cualquier sitio. De hecho viene
//!    perturbado incluso desde aquí: `planar` cuantiza TODA coordenada a su
//!    rejilla de `RELATIVE_EPSILON = 1e-12` relativo, así que `pos_of(key)` da
//!    `k · (paper_size·1e-12)`, que NO es exactamente `i · step`. Preguntar esto
//!    con igualdad exacta rechazaría CPs perfectamente box-pleated. Sería una
//!    exactitud de mentira.
//! 2. "¿Esta crease va a un múltiplo de 45°?" — EXACTA. Una vez reconocidos los
//!    dos extremos como índices ENTEROS, la pregunta es `di == 0 || dj == 0 ||
//!    |di| == |dj|`: aritmética entera, sin `atan2`, sin epsilon angular, sin
//!    error de redondeo. Esta es la parte que la rejilla vuelve exacta, y es la
//!    que define el box pleating.
//!
//! El margen de la primera está CALCULADO, no elegido a ojo. `planar` desplaza
//! cada coordenada como mucho medio paso de su rejilla, `0.5·1e-12·paper_size`,
//! o sea `0.5·1e-12·divisions·step`. La tolerancia de reconocimiento es
//! `step · LATTICE_RELATIVE_EPSILON = step · 1e-6`. Hace falta
//! `0.5·1e-12·divisions < 1e-6`, es decir `divisions < 2·10⁶`, y
//! [`MAX_DIVISIONS`] la corta MUY por debajo. Por el otro lado la tolerancia debe
//! quedar bajo medio paso para no confundir dos puntos vecinos: `1e-6 ≪ 0.5` con
//! seis órdenes de sobra. La ambigüedad no es improbable: es IMPOSIBLE en todo el
//! dominio del tipo. Eso es un argumento, no una esperanza.
//!
//! # Límites declarados
//!
//! 1. NO se decide plano-plegabilidad, ni global ni con M/V dada. Es NP-completo
//!    incluso aquí (Akitaya et al.). Lo que hay es `flat_fold` por vértice, que la
//!    rejilla vuelve total pero NO global.
//! 2. NO hay moléculas de rejilla (waterbomb, sawhorse) ni la 5.3–5.5 sobre
//!    lattice. Y no es por tiempo: es la MISMA barrera de la Fase 5.5b — la
//!    geometría se construye, la asignación M/V no (Lang, §5.3: "a complete
//!    algorithm for crease assignment is still not yet known"). La rejilla no
//!    mueve esa barrera ni un milímetro; ahora, además, se sabe POR QUÉ no puede
//!    moverla (`Assigned-Flat-Foldability` es NP-completo sobre box pleating).
//!    Construir la geometría de una molécula de rejilla e INVENTARLE una
//!    asignación sería exactamente el `is_valid` mentiroso que este proyecto no se
//!    permite.
//! 3. Papel CUADRADO `[0, paper_size]²` alineado con la rejilla, como el editor.
//! 4. [`MAX_DIVISIONS`] y [`MAX_PIECES`] son topes DECLARADOS en el tipo, no
//!    adornos: sin ellos una entrada grande no da error, CUELGA el proceso, y
//!    colgarse no es "nunca panic" (doctrina de `flat_fold::DegreeTooLarge` y
//!    `packing::MAX_LEAVES`).
//! 5. El factor de refinado 2 cubre los cortes de un trazado box-pleated. Si
//!    alguien compone la salida consigo misma (creases nuevas apoyadas en vértices
//!    semienteros), los extremos ya no son pares en el lattice doblado y el
//!    teorema deja de aplicar tal cual: hay que refinar otra vez. No se hace aquí
//!    porque este módulo construye de UN trazado, no compone.

use crate::cp::{CreasePattern, CreaseId, VertexId};
use crate::planar::{planarize_with_border, PlanarError, Segment, SegmentAssignment};
use nalgebra::Point2;
use std::collections::HashMap;
use thiserror::Error;

// ---------------------------------------------------------------------------
// Constantes y topes declarados
// ---------------------------------------------------------------------------

/// Grado máximo de un vértice en un crease pattern box-pleated.
///
/// Desde un punto del lattice hay exactamente 8 direcciones a múltiplos de 45°
/// (0°, 45°, ..., 315°). Dos creases del mismo vértice en la misma dirección
/// serían colineales solapadas, cosa que `planar` unifica o rechaza. Luego 8.
///
/// No es trivia: es lo que hace TOTAL la teoría local sobre rejilla. Como
/// `flat_fold::MAX_COUNT_DEGREE` es 16, el tope de `count_flat_foldable_assignments`
/// NO PUEDE dispararse sobre un CP box-pleated. Ver la sección de la cota de grado
/// en la documentación del módulo.
pub const MAX_GRID_DEGREE: usize = 8;

/// Tope de divisiones de la rejilla, declarado en el tipo.
///
/// Acota el lattice (y con él la aritmética entera, muy lejos de saturar `i64`) y
/// mantiene válido el margen de [`LATTICE_RELATIVE_EPSILON`] (ver la sección de
/// tolerancias del módulo: hace falta `divisions < 2·10⁶`; aquí hay tres órdenes
/// de sobra). La rejilla por defecto del editor es 8.
pub const MAX_DIVISIONS: u32 = 1024;

/// Tope de tramos que se le entregan a `planar`, declarado en el tipo.
///
/// [`grid_planarize`] parte cada trazo en los puntos donde otro lo toca, así que
/// el número de tramos no lo fija el número de trazos sino su LONGITUD TOTAL en
/// pasos. `planar` es O(n²) por pares: sin este tope, un trazado denso sobre una
/// rejilla fina no daría error, se quedaría clavado. Y colgarse no es "nunca
/// panic" — misma doctrina que `flat_fold::DegreeTooLarge` y `packing::MAX_LEAVES`.
/// [`MAX_DIVISIONS`] por sí solo NO basta: unos pocos trazos largos ya pasarían de
/// aquí.
pub const MAX_PIECES: usize = 2048;

/// Tolerancia RELATIVA (× paso de la rejilla) para RECONOCER que un punto `f64`
/// es un punto del lattice.
///
/// Solo se usa para la pregunta "¿en qué punto del lattice cae este vértice?", que
/// es inevitablemente tolerante: un `CreasePattern` es `f64` y `planar` cuantiza a
/// su propia rejilla de 1e-12 relativo. La pregunta que DEFINE el box pleating —si
/// una crease va a un múltiplo de 45°— se responde después con aritmética ENTERA y
/// tolerancia cero.
///
/// El valor no está elegido a ojo: hay seis órdenes de margen por arriba (medio
/// paso) y seis por abajo (el desplazamiento que `planar` puede introducir). Ver
/// la sección de tolerancias del módulo para la cuenta.
pub const LATTICE_RELATIVE_EPSILON: f64 = 1e-6;

// ---------------------------------------------------------------------------
// Errores
// ---------------------------------------------------------------------------

/// Motivos por los que un trazado de rejilla no produce un crease pattern.
///
/// Cada variante nombra la CAUSA y localiza al culpable por su índice EN LA
/// ENTRADA (mismo criterio que `planar`, `skeleton`, `tree` y `molecule`), y las
/// que pueden, llevan los NÚMEROS ENTEROS exactos que lo explican: `di`/`dj` de un
/// trazo torcido dicen mucho más que "no es 45°".
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BoxPleatError {
    #[error("tamaño de papel inválido: {0} (debe ser finito y > 0)")]
    InvalidPaperSize(String),
    #[error("la rejilla necesita al menos 1 división, se recibieron 0")]
    ZeroDivisions,
    #[error(
        "rejilla de {divisions} divisiones por encima del máximo {max}: el tope está \
         declarado a propósito (ver MAX_DIVISIONS)"
    )]
    TooManyDivisions { divisions: u32, max: u32 },
    #[error(
        "el trazo {segment} tiene un extremo ({i}, {j}) fuera de la rejilla \
         0..={divisions}: el papel es [0, paper_size]² y este módulo no recorta"
    )]
    PointOffGrid {
        segment: usize,
        i: i64,
        j: i64,
        divisions: u32,
    },
    #[error("el trazo {segment} es degenerado: sus dos extremos son el mismo punto ({i}, {j})")]
    DegenerateSegment { segment: usize, i: i64, j: i64 },
    #[error(
        "el trazo {segment} va de ({i0}, {j0}) a ({i1}, {j1}), o sea Δ = ({di}, {dj}), que NO \
         es un múltiplo de 45°: box pleating exige di == 0, dj == 0 o |di| == |dj| \
         (Akitaya et al.: \"the creases are aligned at multiples of 45° to each other\"). \
         La comprobación es aritmética ENTERA: aquí no hay tolerancia que aflojar"
    )]
    NotAt45 {
        segment: usize,
        i0: i64,
        j0: i64,
        i1: i64,
        j1: i64,
        di: i64,
        dj: i64,
    },
    #[error(
        "el trazado se parte en {pieces} tramos, por encima del máximo {max}: los tramos \
         no los fija el número de trazos sino su LONGITUD TOTAL en pasos, y `planar` es \
         O(n²) por pares (ver MAX_PIECES)"
    )]
    TooManyPieces { pieces: usize, max: usize },
    #[error("la planarización del crease pattern falló: {0}")]
    Planar(String),
    #[error("inconsistencia interna de box_pleating: {0}")]
    Internal(&'static str),
}

impl From<PlanarError> for BoxPleatError {
    fn from(e: PlanarError) -> Self {
        // Mismo criterio que `molecule::From<PlanarError>`: `PlanarError` no es
        // `Clone`/`PartialEq` y aquí no aporta el tipo, porque los segmentos que
        // recibe `planar` los construye ESTE módulo — un `PlanarError` desde aquí
        // solo puede ser (a) un trazado del usuario que no cierra caras (colgante,
        // desconectado, asignaciones en conflicto), que el mensaje ya explica, o
        // (b) un bug nuestro. Se conserva el mensaje, que es lo que explica.
        BoxPleatError::Planar(e.to_string())
    }
}

// ---------------------------------------------------------------------------
// La rejilla
// ---------------------------------------------------------------------------

/// Punto del LATTICE de una [`GridSpec`]: índices ENTEROS, no coordenadas.
///
/// El punto `(i, j)` de una rejilla de paso `s` está en `(i·s, j·s)`. Que el tipo
/// sea entero no es una comodidad: es lo que permite que todo el arreglo plano se
/// decida sin coma flotante (ver "El teorema de la media rejilla" en la
/// documentación del módulo).
///
/// SIEMPRE relativo a una [`GridSpec`] concreta. El mismo punto físico es `(1, 1)`
/// en una rejilla de 8 divisiones y `(2, 2)` en su `refined(2)`. Por eso las
/// funciones de este módulo piden la rejilla explícitamente: un `GridPoint` suelto
/// no significa nada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GridPoint {
    pub i: i64,
    pub j: i64,
}

impl GridPoint {
    pub fn new(i: i64, j: i64) -> Self {
        GridPoint { i, j }
    }
}

/// Trazo del editor sobre la rejilla: dos puntos del lattice y una asignación.
///
/// Es el `planar::Segment` de este módulo, pero con extremos ENTEROS. La
/// diferencia es el módulo entero: `planar::Segment` lleva `f64` y sus cruces son
/// una pregunta con tolerancia; aquí son un teorema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridSegment {
    pub a: GridPoint,
    pub b: GridPoint,
    pub assignment: SegmentAssignment,
}

impl GridSegment {
    /// Trazo de MONTAÑA (línea roja del editor).
    pub fn mountain(a: GridPoint, b: GridPoint) -> Self {
        GridSegment {
            a,
            b,
            assignment: SegmentAssignment::Mountain,
        }
    }

    /// Trazo de VALLE (línea azul del editor).
    pub fn valley(a: GridPoint, b: GridPoint) -> Self {
        GridSegment {
            a,
            b,
            assignment: SegmentAssignment::Valley,
        }
    }
}

/// Papel cuadrado `[0, paper_size]²` con una rejilla de `divisions × divisions`.
///
/// Es DELIBERADAMENTE el mismo contrato que `EditorSketch` de `client/src/editor.rs`
/// (Fase 4.1): mismo papel cuadrado, y `step() = paper_size / divisions` es
/// literalmente su `grid_step()`. Un `GridPoint (i, j)` es el punto al que el
/// editor snapea con `(clamped / step).round() * step`. Esa coherencia es el
/// motivo de que este módulo sea el "más útil para el editor manual" del plan: lo
/// que el usuario ya dibuja cae en este lattice sin conversión ninguna.
///
/// Lo que este módulo AÑADE sobre el editor es la restricción que el editor no
/// impone: las direcciones a múltiplos de 45°. El editor snapea los EXTREMOS pero
/// deja dibujar un trazo `(0,0)→(3,1)`, que está en la rejilla y NO es box
/// pleating. [`box_pleated_check`] y [`grid_planarize`] son los que lo dicen, y lo
/// dicen con los enteros en la mano.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridSpec {
    paper_size: f64,
    divisions: u32,
}

impl GridSpec {
    /// Construye la rejilla. `paper_size` finito y `> 0`; `divisions` en
    /// `1..=`[`MAX_DIVISIONS`].
    pub fn new(paper_size: f64, divisions: u32) -> Result<GridSpec, BoxPleatError> {
        if !paper_size.is_finite() || paper_size <= 0.0 {
            return Err(BoxPleatError::InvalidPaperSize(paper_size.to_string()));
        }
        if divisions == 0 {
            return Err(BoxPleatError::ZeroDivisions);
        }
        if divisions > MAX_DIVISIONS {
            return Err(BoxPleatError::TooManyDivisions {
                divisions,
                max: MAX_DIVISIONS,
            });
        }
        Ok(GridSpec {
            paper_size,
            divisions,
        })
    }

    pub fn paper_size(&self) -> f64 {
        self.paper_size
    }

    pub fn divisions(&self) -> u32 {
        self.divisions
    }

    /// Paso de la rejilla: `paper_size / divisions`. Es el `grid_step()` del
    /// editor, misma cuenta y mismo resultado bit a bit.
    pub fn step(&self) -> f64 {
        self.paper_size / f64::from(self.divisions)
    }

    /// La rejilla `factor` veces más fina sobre el MISMO papel.
    ///
    /// `refined(2)` es la que hace falta para alojar los cortes de un trazado box
    /// pleated (ver "El teorema de la media rejilla"). Va explícito porque el
    /// lattice es parte del enunciado de qué es box pleating, no un detalle
    /// interno.
    pub fn refined(&self, factor: u32) -> Result<GridSpec, BoxPleatError> {
        if factor == 0 {
            return Err(BoxPleatError::ZeroDivisions);
        }
        // `checked_mul` antes que el tope: un producto que desborda `u32` no debe
        // envolverse y colarse por debajo de MAX_DIVISIONS.
        let divisions = self
            .divisions
            .checked_mul(factor)
            .ok_or(BoxPleatError::TooManyDivisions {
                divisions: u32::MAX,
                max: MAX_DIVISIONS,
            })?;
        GridSpec::new(self.paper_size, divisions)
    }

    /// Inmersión EXACTA y CANÓNICA del lattice en el plano: `(i·step, j·step)`.
    ///
    /// Es el ÚNICO punto de todo el módulo donde entra la coma flotante, y es una
    /// multiplicación correctamente redondeada función solo de `i` (o de `j`). Por
    /// eso el mismo índice da siempre el mismo `f64` bit a bit, sin importar por
    /// qué camino se haya llegado a él: no hay suma que reordenar (lección de
    /// 5.1c) porque no hay suma.
    pub fn point(&self, p: GridPoint) -> Point2<f64> {
        let step = self.step();
        Point2::new(p.i as f64 * step, p.j as f64 * step)
    }

    /// Reconoce en qué punto del lattice cae `p`, o `None` si no cae en ninguno.
    ///
    /// TOLERANTE por necesidad, y es la única tolerancia del módulo: ver la
    /// sección "Sobre las tolerancias" de la documentación. La tolerancia es
    /// `step · `[`LATTICE_RELATIVE_EPSILON`], con seis órdenes de margen por
    /// ambos lados, así que sobre la salida de [`grid_planarize`] no puede fallar
    /// ni acertar por accidente.
    ///
    /// `None` también para coordenadas no finitas o fuera del rango del lattice:
    /// esta función RECONOCE, no extrapola.
    pub fn to_grid(&self, p: Point2<f64>) -> Option<GridPoint> {
        let step = self.step();
        let tol = step * LATTICE_RELATIVE_EPSILON;
        let recognize = |c: f64| -> Option<i64> {
            if !c.is_finite() {
                return None;
            }
            let k = (c / step).round();
            // Cota ANTES del cast: el cast de `f64` a `i64` satura en Rust (no hay
            // UB), pero saturar convertiría "está lejísimos" en "está en el índice
            // i64::MAX", que es una mentira. Fuera del lattice se dice `None`.
            if !k.is_finite() || k.abs() > f64::from(MAX_DIVISIONS) * 2.0 {
                return None;
            }
            if (c - k * step).abs() > tol {
                return None;
            }
            Some(k as i64)
        };
        Some(GridPoint::new(recognize(p.x)?, recognize(p.y)?))
    }
}

// ---------------------------------------------------------------------------
// Verificación: la definición de Akitaya et al.
// ---------------------------------------------------------------------------

/// Violación de la definición de box pleating en UN vértice o UNA crease.
///
/// Lleva datos para EXPLICAR, no un booleano: misma forma que
/// `flat_fold::FlatFoldViolation` y `KawasakiViolation`, y por el mismo motivo —
/// es lo que permite el feedback por vértice del editor (Fase 4.2).
#[derive(Debug, Clone, PartialEq)]
pub struct BoxPleatViolation {
    pub kind: BoxPleatViolationKind,
}

/// Motivo concreto por el que un CP no es box-pleated sobre la rejilla dada.
#[derive(Debug, Clone, PartialEq)]
pub enum BoxPleatViolationKind {
    /// El vértice no cae en ningún punto del lattice. `position` es donde está;
    /// `nearest` el índice más cercano, cuando existe uno en rango (si el punto es
    /// no finito o está lejísimos, no lo hay).
    ///
    /// Es la mitad TOLERANTE de la comprobación: ver "Sobre las tolerancias".
    VertexOffLattice {
        vertex: VertexId,
        position: Point2<f64>,
        nearest: Option<GridPoint>,
    },
    /// La crease no va a un múltiplo de 45°. `di`/`dj` son los deltas ENTEROS del
    /// lattice: la comprobación es exacta, y estos son los números que la deciden.
    CreaseNotAt45 {
        crease: CreaseId,
        di: i64,
        dj: i64,
    },
    /// Los dos extremos de la crease caen en el MISMO punto del lattice. En un CP
    /// bien formado no puede pasar (`cp::check_integrity` prohíbe `v0 == v1` y
    /// `planar` deduplica), así que esto solo aparece con un CP construido a mano
    /// con dos vértices distintos sobre el mismo punto.
    CreaseDegenerateOnLattice { crease: CreaseId },
}

/// Certifica que `cp` es BOX PLEATED sobre `grid`: la definición exacta de
/// Akitaya et al.
///
/// `Ok(())` significa EXACTAMENTE estas dos cosas y ninguna más, que son las dos
/// de la definición literal (*"We call a folding box pleating if every vertex lies
/// on two dimensional integer lattice, and the creases are aligned at multiples of
/// 45° to each other"*):
///
/// 1. Todo vértice del CP cae en un punto del lattice de `grid`.
/// 2. Toda crease va de un punto del lattice a otro en una dirección múltiplo de
///    45°.
///
/// NO significa que el CP pliegue plano. NO significa que exista asignación M/V
/// que lo haga. Las dos cosas son NP-completas incluso aquí (Akitaya et al., ver
/// la documentación del módulo), y ninguna función de este módulo las decide. Por
/// eso esto se llama `..._check`: certifica una DEFINICIÓN, que es una propiedad
/// sintáctica del patrón, no una propiedad de plegado.
///
/// Para lo que SÍ se puede certificar de un box pleated, el engine ya lo tiene y
/// no se duplica aquí: `kawasaki_check`, `maekawa_check` y —gracias a la cota de
/// grado 8, que la vuelve total— `flat_fold::local_flat_foldability_check`.
///
/// # En qué rejilla comprobar
///
/// `grid` es un PARÁMETRO y no un detalle: el CP que sale de [`grid_planarize`]
/// sobre una rejilla `g` es box-pleated sobre `g.refined(2)` y en general NO sobre
/// `g` (teorema de la media rejilla). Preguntar "¿es box pleating?" sin decir sobre
/// qué lattice es preguntar media pregunta.
///
/// # Garantías
///
/// Determinista (violaciones en orden: primero las de vértice por `VertexId`
/// ascendente, luego las de crease por `CreaseId` ascendente) y sin panic para
/// NINGUNA entrada, incluidos vértices en `NaN`/infinito.
pub fn box_pleated_check(
    cp: &CreasePattern,
    grid: &GridSpec,
) -> Result<(), Vec<BoxPleatViolation>> {
    let mut violations = Vec::new();

    // Primero RECONOCER todos los vértices, y guardar el resultado. Es la mitad
    // tolerante; el resto del chequeo ya es entero y se apoya en esto.
    let lattice: Vec<Option<GridPoint>> = cp
        .vertices
        .iter()
        .map(|v| grid.to_grid(v.position))
        .collect();

    for (v, gp) in lattice.iter().enumerate() {
        if gp.is_none() {
            violations.push(BoxPleatViolation {
                kind: BoxPleatViolationKind::VertexOffLattice {
                    vertex: v,
                    position: cp.vertices[v].position,
                    nearest: nearest_lattice_point(grid, cp.vertices[v].position),
                },
            });
        }
    }

    for (c, crease) in cp.creases.iter().enumerate() {
        // Un índice fuera de rango no es asunto de este módulo: lo rechaza
        // `cp::check_integrity` en la puerta de entrada. Aquí se ignora en vez de
        // indexar y hacer panic, porque "nunca panic" no admite excepciones.
        let (Some(&Some(a)), Some(&Some(b))) = (lattice.get(crease.v0), lattice.get(crease.v1))
        else {
            // Un extremo fuera del lattice ya se reportó como violación de
            // vértice. Añadir aquí "y además su crease es rara" sería ruido: la
            // causa es una sola y ya está nombrada.
            continue;
        };
        let di = b.i - a.i;
        let dj = b.j - a.j;
        if di == 0 && dj == 0 {
            violations.push(BoxPleatViolation {
                kind: BoxPleatViolationKind::CreaseDegenerateOnLattice { crease: c },
            });
        } else if !is_multiple_of_45(di, dj) {
            violations.push(BoxPleatViolation {
                kind: BoxPleatViolationKind::CreaseNotAt45 { crease: c, di, dj },
            });
        }
    }

    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

/// El corazón exacto del módulo: ¿la dirección `(di, dj)` es un múltiplo de 45°?
///
/// Horizontal (`dj == 0`), vertical (`di == 0`) o diagonal (`|di| == |dj|`).
/// Aritmética ENTERA: sin `atan2`, sin epsilon angular, sin redondeo. Esta es la
/// pregunta que define el box pleating, y sobre rejilla se responde exacta.
///
/// `(0, 0)` devolvería `true` y por eso el llamador lo descarta ANTES: un punto no
/// tiene dirección, y decir que la tiene sería exactamente el tipo de mentira
/// pequeña que este módulo no se permite.
fn is_multiple_of_45(di: i64, dj: i64) -> bool {
    di == 0 || dj == 0 || di.abs() == dj.abs()
}

/// El punto del lattice más cercano, para EXPLICAR un `VertexOffLattice`. No
/// aplica tolerancia (no decide nada: describe). `None` si no hay ninguno en rango
/// razonable, que es el caso de un punto no finito o disparatadamente lejano.
fn nearest_lattice_point(grid: &GridSpec, p: Point2<f64>) -> Option<GridPoint> {
    let step = grid.step();
    let round = |c: f64| -> Option<i64> {
        if !c.is_finite() {
            return None;
        }
        let k = (c / step).round();
        if !k.is_finite() || k.abs() > f64::from(MAX_DIVISIONS) * 2.0 {
            return None;
        }
        Some(k as i64)
    };
    Some(GridPoint::new(round(p.x)?, round(p.y)?))
}

// ---------------------------------------------------------------------------
// Construcción: del trazado de rejilla al CreasePattern
// ---------------------------------------------------------------------------

/// Construye el `CreasePattern` de un trazado box-pleated, con el arreglo plano
/// decidido en aritmética ENTERA.
///
/// # Qué devuelve, y sobre qué rejilla
///
/// Un CP box-pleated sobre **`grid.refined(2)`**, NO sobre `grid`: dos diagonales
/// de una misma celda se cortan en su centro, que no es un punto de `grid`. Ver
/// "El teorema de la media rejilla" y "Por qué el CP que sale vive en la rejilla
/// doblada" en la documentación del módulo. La forma de comprobarlo es
/// `box_pleated_check(&cp, &grid.refined(2)?)`, y así lo hace
/// `box_pleating_test.rs`.
///
/// # Cómo, y por qué así
///
/// No se calcula NINGUNA intersección. Por el teorema, todo punto donde dos trazos
/// se tocan es un punto del lattice doblado, y los puntos del lattice de un trazo
/// son `p₀ + t·dir` con `t` entero. Así que basta:
///
/// 1. enumerar los puntos del lattice de cada trazo (sumas de enteros);
/// 2. contar cuántos trazos pasan por cada punto;
/// 3. partir cada trazo en los puntos que comparte con otro (y en sus extremos).
///
/// Los tramos resultantes solo se tocan en extremos, y a `planar` se le entregan ya
/// partidos, junto con las esquinas de borde donde caen. `planar` deduplica, arma
/// las caras y marca el borde —lo que sabe hacer y está probado— sin tener que
/// DECIDIR ninguna geometría: los extremos que debe unificar le llegan bit a bit
/// idénticos, porque salen todos del mismo `GridSpec::point`.
///
/// Es la lección de la Fase 5.5 aplicada entera: lo que este módulo ya sabe
/// exacto no se le pregunta a la coma flotante.
///
/// # Errores
///
/// Ver [`BoxPleatError`]. En particular [`BoxPleatError::NotAt45`], que es la
/// puerta: un trazo de rejilla que no va a múltiplo de 45° se rechaza ANTES de
/// construir nada, con sus deltas enteros en el mensaje. Y
/// [`BoxPleatError::TooManyPieces`], que es el tope declarado.
///
/// Un trazado a medias (pliegues colgantes, islas desconectadas) sale como
/// [`BoxPleatError::Planar`] con el mensaje de `planar`, que ya explica el caso en
/// términos del dibujo: no se reescribe aquí lo que allí ya está dicho.
///
/// # Garantías
///
/// Determinista bit a bit —incluso permutando los trazos o invirtiendo sus
/// extremos— y sin panic para NINGUNA entrada.
pub fn grid_planarize(
    grid: &GridSpec,
    segments: &[GridSegment],
) -> Result<CreasePattern, BoxPleatError> {
    let fine = grid.refined(2)?;
    let n = i64::from(grid.divisions());

    // 1. Validar en el lattice de ENTRADA y pasar a coordenadas dobladas. Los
    //    extremos quedan en índices PARES del lattice fino, que es la hipótesis
    //    del teorema de la media rejilla.
    let mut doubled: Vec<(GridPoint, GridPoint, SegmentAssignment)> =
        Vec::with_capacity(segments.len());
    for (k, s) in segments.iter().enumerate() {
        for p in [s.a, s.b] {
            if p.i < 0 || p.i > n || p.j < 0 || p.j > n {
                return Err(BoxPleatError::PointOffGrid {
                    segment: k,
                    i: p.i,
                    j: p.j,
                    divisions: grid.divisions(),
                });
            }
        }
        let di = s.b.i - s.a.i;
        let dj = s.b.j - s.a.j;
        if di == 0 && dj == 0 {
            return Err(BoxPleatError::DegenerateSegment {
                segment: k,
                i: s.a.i,
                j: s.a.j,
            });
        }
        if !is_multiple_of_45(di, dj) {
            return Err(BoxPleatError::NotAt45 {
                segment: k,
                i0: s.a.i,
                j0: s.a.j,
                i1: s.b.i,
                j1: s.b.j,
                di,
                dj,
            });
        }
        doubled.push((
            GridPoint::new(s.a.i * 2, s.a.j * 2),
            GridPoint::new(s.b.i * 2, s.b.j * 2),
            s.assignment,
        ));
    }

    // 2. Los puntos del lattice fino de cada trazo. `steps` es el número de pasos
    //    primitivos: para (di, dj) a múltiplo de 45°, `max(|di|, |dj|)` es
    //    exactamente el gcd, así que `(di/steps, dj/steps)` es la dirección
    //    primitiva — una de las 8 — sin necesidad de calcular ningún gcd.
    let mut lattice_points: Vec<Vec<GridPoint>> = Vec::with_capacity(doubled.len());
    for (a, b, _) in &doubled {
        let di = b.i - a.i;
        let dj = b.j - a.j;
        let steps = di.abs().max(dj.abs());
        if steps == 0 {
            return Err(BoxPleatError::Internal(
                "trazo degenerado tras validar que no lo era",
            ));
        }
        if di % steps != 0 || dj % steps != 0 {
            return Err(BoxPleatError::Internal(
                "dirección no primitiva pese a ser múltiplo de 45°",
            ));
        }
        let (ui, uj) = (di / steps, dj / steps);
        let pts: Vec<GridPoint> = (0..=steps)
            .map(|t| GridPoint::new(a.i + ui * t, a.j + uj * t))
            .collect();
        lattice_points.push(pts);
    }

    // 3. Los NODOS: los puntos donde hay que partir. Un punto es nodo si
    //
    //    (a) es EXTREMO de algún trazo, o
    //    (b) pasan por él DOS DIRECCIONES DISTINTAS, o sea: dos trazos que se
    //        CRUZAN de verdad.
    //
    //    Los extremos entran aunque no los toque nadie: un pliegue colgante debe
    //    llegar a `planar` como tal para que lo diga con su propio mensaje, no
    //    desaparecer aquí.
    //
    //    LA CONDICIÓN (b) ES POR DIRECCIONES Y NO POR CUENTA DE TRAZOS, y no es un
    //    matiz: es un BUG que cazó el oráculo de `planar` (ver
    //    `the_integer_arrangement_agrees_with_the_floating_point_one` en
    //    `box_pleating_test.rs`). Contar trazos parece equivalente y no lo es —
    //    dos trazos COLINEALES SOLAPADOS pasan por los mismos puntos sin cruzarse
    //    en ninguno. Con la cuenta, cada punto interior del solape salía nodo y el
    //    CP se llenaba de vértices de grado 2 en mitad de una recta: puntos que no
    //    son esquina de nada. SOLAPAR NO ES CRUZAR. El caso mínimo que lo destapó:
    //    `(1,0)→(4,3)` con `(2,1)→(3,2)` dentro, que daba 9 vértices frente a los
    //    8 de `planar`.
    //
    //    La dirección se canonicaliza a UNA de las 4 clases de RECTA (`(1,0)`,
    //    `(1,1)`, `(0,1)`, `(1,-1)`) negando las que apuntan "hacia atrás": un
    //    trazo y el mismo trazo dibujado al revés tienen direcciones opuestas y
    //    son la MISMA recta. Sin esta canonicalización, invertir los extremos de un
    //    trazo cambiaría los nodos, y con ellos el CP — justo la clase de asimetría
    //    de entrada que la Fase 5.1c enseñó a no dejar viva.
    let mut directions: HashMap<GridPoint, [bool; 4]> = HashMap::new();
    let mut nodes: std::collections::HashSet<GridPoint> = std::collections::HashSet::new();
    for (pts, (a, b, _)) in lattice_points.iter().zip(doubled.iter()) {
        let class = direction_class(a, b)?;
        for p in pts {
            directions.entry(*p).or_insert([false; 4])[class] = true;
        }
        if let (Some(first), Some(last)) = (pts.first(), pts.last()) {
            nodes.insert(*first);
            nodes.insert(*last);
        }
    }
    for (p, classes) in &directions {
        if classes.iter().filter(|c| **c).count() >= 2 {
            nodes.insert(*p);
        }
    }

    // 4. Partir cada trazo en sus nodos. El recorrido va en orden creciente de `t`,
    //    que es un entero: el orden de los tramos es función solo de la geometría
    //    del trazo, no de cómo llegó.
    let mut pieces: Vec<Segment> = Vec::new();
    for (pts, (_, _, assignment)) in lattice_points.iter().zip(doubled.iter()) {
        let mut start = 0usize;
        for t in 1..pts.len() {
            if nodes.contains(&pts[t]) {
                let p1 = fine.point(pts[start]);
                let p2 = fine.point(pts[t]);
                pieces.push(Segment {
                    p1: (p1.x, p1.y),
                    p2: (p2.x, p2.y),
                    assignment: *assignment,
                });
                start = t;
            }
        }
        if start + 1 != pts.len() {
            return Err(BoxPleatError::Internal(
                "el último punto de un trazo no era nodo pese a ser su extremo",
            ));
        }
    }
    if pieces.len() > MAX_PIECES {
        return Err(BoxPleatError::TooManyPieces {
            pieces: pieces.len(),
            max: MAX_PIECES,
        });
    }

    // 5. El borde, con las esquinas donde caen los nodos YA INSERTADAS. Mismo
    //    motivo que el pie de la oreja en `molecule::rabbit_ear_molecule`: este
    //    módulo SABE exactamente qué puntos del borde toca el trazado, y obligar a
    //    `planar` a redescubrirlos sería convertir una certeza en una pregunta con
    //    tolerancia.
    let border = border_corners(&fine, &nodes)?;

    Ok(planarize_with_border(&border, &pieces)?)
}

/// Clase de RECTA de un trazo: `0 = (1,0)`, `1 = (1,1)`, `2 = (0,1)`, `3 = (1,−1)`.
///
/// Un trazo y el mismo trazo con los extremos invertidos tienen direcciones
/// primitivas OPUESTAS y son la misma recta, así que las ocho direcciones colapsan
/// en cuatro clases negando las que apuntan "hacia atrás" (criterio: primera
/// coordenada no nula positiva). De eso depende que invertir un trazo no cambie el
/// conjunto de nodos — y con él el CP.
fn direction_class(a: &GridPoint, b: &GridPoint) -> Result<usize, BoxPleatError> {
    let (di, dj) = (b.i - a.i, b.j - a.j);
    // Canonicalizar el sentido: (−1,1) y (1,−1) son la misma recta.
    let (di, dj) = if di < 0 || (di == 0 && dj < 0) {
        (-di, -dj)
    } else {
        (di, dj)
    };
    match (di.signum(), dj.signum()) {
        (1, 0) => Ok(0),
        (1, 1) => Ok(1),
        (0, 1) => Ok(2),
        (1, -1) => Ok(3),
        _ => Err(BoxPleatError::Internal(
            "dirección que no es múltiplo de 45° tras validar que lo era",
        )),
    }
}

/// Esquinas del borde del papel en orden CCW, con los nodos del trazado que caen
/// sobre él insertados en su sitio.
///
/// Recorre los cuatro lados en orden CCW y, en cada uno, inserta los nodos que le
/// pertenecen ordenados por su coordenada creciente a lo largo del lado. Las
/// cuatro esquinas se emiten una sola vez (cada lado aporta su origen y no su
/// final), así que el polígono no se cierra por duplicado.
fn border_corners(
    fine: &GridSpec,
    nodes: &std::collections::HashSet<GridPoint>,
) -> Result<Vec<(f64, f64)>, BoxPleatError> {
    let m = i64::from(fine.divisions());
    let mut corners: Vec<(f64, f64)> = Vec::new();
    // (origen, dirección) de los cuatro lados en CCW desde (0,0).
    let sides: [(GridPoint, (i64, i64)); 4] = [
        (GridPoint::new(0, 0), (1, 0)),
        (GridPoint::new(m, 0), (0, 1)),
        (GridPoint::new(m, m), (-1, 0)),
        (GridPoint::new(0, m), (0, -1)),
    ];
    for (origin, (ui, uj)) in sides {
        for t in 0..m {
            let p = GridPoint::new(origin.i + ui * t, origin.j + uj * t);
            // `t == 0` es la esquina del cuadrado: va siempre. El resto solo si el
            // trazado lo toca — insertar todos los puntos del borde llenaría el CP
            // de vértices de grado 2 sin significado.
            if t == 0 || nodes.contains(&p) {
                let q = fine.point(p);
                corners.push((q.x, q.y));
            }
        }
    }
    if corners.len() < 3 {
        return Err(BoxPleatError::Internal(
            "el borde del papel salió con menos de tres esquinas",
        ));
    }
    Ok(corners)
}
