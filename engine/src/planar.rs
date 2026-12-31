//! Del trazado del editor al `CreasePattern`: planarización del arreglo de
//! segmentos y extracción de caras (Fase 4.0, ver `docs/plan.md`).
//!
//! El editor manual entrega segmentos crudos montaña/valle dibujados sobre el
//! papel; este módulo los convierte en un `CreasePattern` estructuralmente
//! bien formado: vértices deduplicados por rejilla, TODAS las intersecciones
//! (incluidas T-junctions y extremos sobre el interior de otro segmento)
//! convertidas en vértices que parten ambos segmentos, contorno del papel como
//! creases `Border` subdivididas por esquinas y puntos de contacto, y caras
//! extraídas por recorrido de semiaristas con orden angular CCW.
//!
//! PRINCIPIO NO NEGOCIABLE del proyecto: la entrada procede del usuario, así
//! que este módulo NUNCA hace panic — toda entrada patológica termina en un
//! [`PlanarError`] explicable en el editor (segmento fuera del papel, pliegue
//! colgante, montaña dibujada sobre valle, trazado desconectado…).
//!
//! DETERMINISMO: la misma entrada (incluso permutada, o con los extremos de
//! cada segmento intercambiados) produce EXACTAMENTE el mismo `CreasePattern`.
//! Todo punto se cuantiza a una rejilla de paso `RELATIVE_EPSILON · escala`,
//! los vértices se ordenan lexicográficamente por coordenadas de rejilla, las
//! creases por sus índices de vértice y las caras por su ciclo canónico. Y la
//! garantía llega hasta la ARITMÉTICA, no solo hasta la ordenación: cada punto
//! de corte se calcula en un orden canónico derivado de la geometría del par
//! que lo produce (ver [`ordered_pair_split_points`]), porque un mismo cruce
//! calculado desde el otro segmento difiere en ULPs y un valor en la frontera
//! de una celda de rejilla caería entonces a un lado o al otro.
//!
//! Alcance exacto de esa garantía: cubre el `CreasePattern` de una planarización
//! con éxito. Los ERRORES no son invariantes bajo permutación, y deben no serlo:
//! identifican el trazo culpable por su índice en la entrada (`segment: usize`),
//! que es justo el índice que el editor conoce y que la permutación cambia.
//!
//! El papel del editor es el cuadrado `[0, paper_size]²` ([`planarize`]); el
//! núcleo del pipeline ([`planarize_with_border`]) trabaja sobre un polígono
//! simple arbitrario porque los papeles reales del proyecto no siempre son
//! cuadrados (el fixture Miura 3x3 es un hexágono CÓNCAVO — sus columnas se
//! cizallan alternadamente — y el roundtrip de tests lo reconstruye entero).

use crate::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use nalgebra::{Point2, Vector2};
use std::cmp::Ordering;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use thiserror::Error;

// ---------------------------------------------------------------------------
// Constantes numéricas
// ---------------------------------------------------------------------------

/// Tolerancia RELATIVA de la rejilla de cuantización (paso = extensión del
/// papel × esta constante). Dos puntos que caen en la misma celda colapsan al
/// mismo vértice.
///
/// Elección de 1e-12 (y no el 1e-9 "natural"): la cuantización PERTURBA cada
/// posición hasta medio paso de rejilla, y aguas abajo el pipeline valida con
/// tolerancias angulares de 1e-9 rad (`kawasaki_tolerance`, residuo de cierre
/// de lazos). Con rejilla relativa 1e-9 el error angular inducido en un
/// vértice con aristas de longitud ~1 es del MISMO orden que esas tolerancias
/// y un CP exacto podría dejar de validar tras planarizar; con 1e-12 queda
/// tres órdenes de magnitud por debajo, y sigue ~4 órdenes por encima del
/// ruido de la aritmética f64 (~1e-16 relativo), que es lo único que la
/// rejilla debe colapsar. Los extremos "casi iguales" a escala humana no son
/// problema de esta tolerancia: los unifica la rejilla de snap del editor
/// (Fase 4.1) antes de llegar aquí.
pub const RELATIVE_EPSILON: f64 = 1e-12;

/// Umbral de |sin θ| bajo el cual dos segmentos se tratan como paralelos (y
/// solo interactúan si además son colineales dentro de la tolerancia). Por
/// debajo de este ángulo el punto de cruce está tan mal condicionado que no
/// tiene sentido calcularlo.
const PARALLEL_SIN_EPS: f64 = 1e-12;

/// Cota de |coordenada| / extensión del borde: protege la cuantización de
/// papeles desproporcionadamente lejos del origen (las claves de rejilla se
/// saldrían del rango útil de i64 y la geometría perdería precisión).
const MAX_OFFSET_RATIO: f64 = 1e6;

/// Magnitud del ángulo objetivo por defecto de las creases del editor. El
/// SIGNO lo fija la asignación (valle +, montaña −, ver `docs/cp-format.md`);
/// la magnitud determina hasta dónde conduce `bar_hinge_solve` la crease
/// conductora (los objetivos de las no conductoras son solo guía de
/// signo/rama), y por tanto QUÉ SIGNIFICA el 100 % del indicador de plegado.
///
/// # Por qué π y no π/2
///
/// Aquí había π/2, con la nota de que «deja margen antes del plegado plano» y
/// de que la rueda de la Fase 4.3 no limita al usuario. Las dos cosas eran
/// falsas en la práctica: el indicador al 100 % dejaba el papel a MEDIO
/// PLEGAR, y no había forma de pasar de ahí porque el 100 % es el final del
/// recorrido, no un punto intermedio de él. Un pliegue de origami termina con
/// las dos caras juntas; pararse en 90° es entregar el papel a mitad de gesto.
///
/// El «margen» tampoco protegía de nada. Medido sobre un vértice de grado 4,
/// conduciendo hasta cada magnitud:
///
/// ```text
///   objetivo   deformación del último frame   fuera de plano   colisiones
///    162.00°   0.000e0                        0.4370           Passed
///    176.40°   1.110e-16                      0.0888           Passed
///    179.82°   1.110e-16                      0.0044           Passed
///    180.00°   3.140e-16                      0.0000           Passed
/// ```
///
/// A π exacto la deformación es 3.14e-16 —precisión de máquina— y el papel
/// queda EXACTAMENTE plano. No hay degeneración numérica.
///
/// Lo que sí hay a π EXACTO es un falso positivo de colisión, y por eso el
/// valor es 0.99·π y no π. Medido sobre los dos presets, conduciendo hasta
/// cada magnitud:
///
/// ```text
///            174.6°   176.4°   178.2°   179.8°   180.0°
///   Dome     Passed   Passed   Passed   Passed   Passed
///   Bridge   Passed   Passed   Passed   Passed   FAILED
/// ```
///
/// El Bridge aguanta 179.82° y revienta SOLO en 180.0°. No es autointersección:
/// es que en el plegado plano exacto las capas quedan coplanares y superpuestas
/// —que es lo que hace todo origami plano— y Möller, que no modela grosor de
/// papel, lo lee como penetración. Resolver eso de verdad es trabajo de
/// `layer_order` (Fase 5.6), no de esta constante. 0.99·π deja el papel a 1.8°
/// de plano, visualmente cerrado, lejos del punto degenerado.
///
/// Lo que este valor NO puede hacer es cerrar un patrón que no aplana. Con un
/// vértice que viola Kawasaki, pedir π lleva la conductora a 180° y deja las
/// demás donde la geometría las deja (90°, −120°, −90° en el caso medido). Eso
/// es el teorema hablando, no el motor: ver el [ADR-0009](../../docs/adr/0009-kawasaki-avisa-no-veta.md).
const DEFAULT_TARGET_MAGNITUDE: f64 = 0.99 * std::f64::consts::PI;

// ---------------------------------------------------------------------------
// Tipos de entrada y error
// ---------------------------------------------------------------------------

/// Asignación de un trazo del editor. Montaña/valle/corte: el borde del papel
/// lo aporta el propio módulo y las aristas `Flat` de triangulación no
/// existen a este nivel (son internas del engine).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SegmentAssignment {
    /// Línea roja del editor: pliegue hacia arriba, ángulo objetivo negativo.
    Mountain,
    /// Línea azul del editor: pliegue hacia abajo, ángulo objetivo positivo.
    Valley,
    /// Corte kirigami (Fase 6.2): el papel se separa a lo largo del trazo.
    /// Tras la planarización se aplica la cirugía de duplicación de vértices
    /// (ver [`apply_cuts`]) que convierte cada corte en dos labios de
    /// frontera libre.
    Cut,
    /// Tramo «sin plegar» (D2): conserva su geometría pero el motor lo trata
    /// como `Flat` (no-pliegue). SOLO es entrada de `planarize`; el documento
    /// del editor lo guarda aparte (`StrokeInfo`) y su `check_integrity` lo
    /// rechaza dentro de `ElementKind`.
    Unfolded,
}

impl SegmentAssignment {
    fn as_crease(self) -> CreaseAssignment {
        match self {
            SegmentAssignment::Mountain => CreaseAssignment::Mountain,
            SegmentAssignment::Valley => CreaseAssignment::Valley,
            SegmentAssignment::Cut => CreaseAssignment::Cut,
            SegmentAssignment::Unfolded => CreaseAssignment::Flat,
        }
    }
}

/// Trazo crudo del editor: un segmento con asignación montaña/valle.
#[derive(Debug, Clone, Copy)]
pub struct Segment {
    pub p1: (f64, f64),
    pub p2: (f64, f64),
    pub assignment: SegmentAssignment,
}

impl Segment {
    pub fn mountain(p1: (f64, f64), p2: (f64, f64)) -> Self {
        Segment { p1, p2, assignment: SegmentAssignment::Mountain }
    }

    pub fn valley(p1: (f64, f64), p2: (f64, f64)) -> Self {
        Segment { p1, p2, assignment: SegmentAssignment::Valley }
    }
}

/// Errores estructurados del pipeline. Cada variante es explicable en el
/// editor en términos del trazado del usuario; `Internal` señala invariantes
/// del algoritmo que no deberían romperse jamás (se devuelve como error en
/// vez de assert para respetar el principio de "nunca panic").
#[derive(Debug, Error)]
pub enum PlanarError {
    #[error("tamaño de papel inválido: {0} (debe ser finito y > 0)")]
    InvalidPaperSize(f64),
    #[error("borde de papel inválido: {0}")]
    InvalidBorder(&'static str),
    #[error("el segmento {segment} tiene coordenadas no finitas")]
    NonFiniteCoordinate { segment: usize },
    #[error("el segmento {segment} se sale del papel")]
    OutOfPaper { segment: usize },
    #[error("el segmento {segment} es degenerado (longitud menor que la tolerancia)")]
    DegenerateSegment { segment: usize },
    #[error(
        "asignaciones en conflicto ({a:?} sobre {b:?}) en el tramo cercano a ({x}, {y}): \
         un mismo tramo no puede ser montaña y valle a la vez, ni pisar el borde del papel"
    )]
    ConflictingOverlap { a: CreaseAssignment, b: CreaseAssignment, x: f64, y: f64 },
    #[error(
        "pliegue colgante cerca de ({x}, {y}): cada extremo debe terminar \
         en otro pliegue o en el borde del papel"
    )]
    DanglingCrease { x: f64, y: f64 },
    #[error(
        "cara no simple cerca de ({x}, {y}): un pliegue puente o un vértice \
         de pellizco no delimita paneles válidos"
    )]
    NonSimpleFace { x: f64, y: f64 },
    #[error(
        "cara acotada de área NULA cerca de ({x:.6}, {y:.6}): sus {vertices} vértices          están alineados. No es un panel, es un tramo recorrido de ida y vuelta —          suele significar que dos trazos distintos describen el mismo camino, o que          un trazo pasa exactamente por encima de otro tras partirse en sus cruces"
    )]
    DegenerateFace { x: f64, y: f64, vertices: usize },
    #[error("el trazado tiene partes desconectadas del borde del papel")]
    Disconnected,
    #[error(
        "los cortes desconectan el papel: una pieza quedaría suelta. El papel \
         debe seguir siendo UNA sola pieza (frontera de tipo de la Fase 6.2)"
    )]
    CutDisconnectsPaper,
    #[error(
        "corte demasiado corto cerca de ({x}, {y}): un corte de un solo tramo \
         entre dos uniones no separa el papel (actuaría como bisagra libre). \
         Alárgalo o llévalo hasta el borde"
    )]
    CutTooShort { x: f64, y: f64 },
    #[error("inconsistencia interna del arreglo plano: {0}")]
    Internal(&'static str),
}

// ---------------------------------------------------------------------------
// Cuantización
// ---------------------------------------------------------------------------

/// Celda de rejilla de un punto. El orden lexicográfico (x, luego y) de estas
/// claves es el criterio estable de ordenación de vértices.
type Key = (i64, i64);

/// Rejilla de cuantización: toda coordenada del arreglo final es un múltiplo
/// exacto del paso, lo que hace el dedupe y la comparación de puntos EXACTOS
/// (claves enteras) en vez de aproximados (f64 con tolerancia).
#[derive(Clone, Copy)]
struct Quantizer {
    step: f64,
}

impl Quantizer {
    fn key(&self, p: &Point2<f64>) -> Key {
        // El cast satura en Rust (no hay UB); las cotas de dominio validadas
        // aguas arriba garantizan que nunca se llega ni cerca del límite.
        ((p.x / self.step).round() as i64, (p.y / self.step).round() as i64)
    }

    fn pos_of(&self, k: Key) -> Point2<f64> {
        Point2::new(k.0 as f64 * self.step, k.1 as f64 * self.step)
    }

    fn snap(&self, p: &Point2<f64>) -> Point2<f64> {
        self.pos_of(self.key(p))
    }
}

/// Orden lexicográfico TOTAL sobre puntos (x, luego y) vía `total_cmp`: total
/// de verdad sobre todo `f64` (incluidos NaN y ceros con signo), así que sirve
/// de criterio canónico sin depender de que el llamador haya validado nada.
fn point_cmp(p: &Point2<f64>, q: &Point2<f64>) -> Ordering {
    p.x.total_cmp(&q.x).then_with(|| p.y.total_cmp(&q.y))
}

/// Segmento interno ya cuantizado, con la asignación final de crease y el
/// índice del segmento de entrada del que procede (None: borde del papel),
/// para reportar errores con el índice que el editor conoce.
///
/// La ORIENTACIÓN es canónica (`a <= b` en [`point_cmp`]), no la que dibujó el
/// usuario: ver [`RawSeg::new`].
struct RawSeg {
    a: Point2<f64>,
    b: Point2<f64>,
    assignment: CreaseAssignment,
    origin: Option<usize>,
}

impl RawSeg {
    /// Construye el segmento ORIENTÁNDOLO canónicamente: `a` es siempre el
    /// extremo menor en [`point_cmp`]. La orientación de un `RawSeg` no
    /// significa nada aguas abajo (los tramos se emiten como aristas no
    /// dirigidas, `ekey` las normaliza, y el chequeo de "tramo fuera del papel"
    /// mira el punto medio), pero SÍ entra en la aritmética del cruce: el punto
    /// se calcula como `a + (b − a)·t`, y con los extremos intercambiados el
    /// mismo cruce sale desplazado un ULP. Fijar la orientación aquí es lo que
    /// hace que dibujar el trazo "al revés" dé el mismo arreglo bit a bit.
    fn new(
        a: Point2<f64>,
        b: Point2<f64>,
        assignment: CreaseAssignment,
        origin: Option<usize>,
    ) -> Self {
        if point_cmp(&a, &b) == Ordering::Greater {
            RawSeg { a: b, b: a, assignment, origin }
        } else {
            RawSeg { a, b, assignment, origin }
        }
    }

    /// Orden total sobre la GEOMETRÍA del segmento (sus cuatro escalares, ya
    /// orientados). Ignora `assignment` y `origin` a propósito: lo que debe
    /// canonicalizar es el cálculo del cruce, que solo depende de la geometría.
    ///
    /// `Equal` implica que los cuatro `f64` son idénticos bit a bit (`total_cmp`
    /// no iguala valores distintos), es decir: el MISMO segmento geométrico.
    fn geom_cmp(&self, other: &RawSeg) -> Ordering {
        point_cmp(&self.a, &other.a).then_with(|| point_cmp(&self.b, &other.b))
    }
}

// ---------------------------------------------------------------------------
// API pública
// ---------------------------------------------------------------------------

/// Convierte el trazado del editor sobre el papel cuadrado `[0, paper_size]²`
/// en un `CreasePattern` bien formado. Ver el doc-comment del módulo para el
/// pipeline completo y las garantías (determinismo, nunca panic).
pub fn planarize(paper_size: f64, segments: &[Segment]) -> Result<CreasePattern, PlanarError> {
    if !paper_size.is_finite() || paper_size <= 0.0 {
        return Err(PlanarError::InvalidPaperSize(paper_size));
    }
    let border = [(0.0, 0.0), (paper_size, 0.0), (paper_size, paper_size), (0.0, paper_size)];
    planarize_with_border(&border, segments)
}

/// Núcleo del pipeline sobre un polígono de borde arbitrario (esquinas en
/// orden CCW o CW; se normaliza a CCW). El polígono debe ser SIMPLE (sin
/// autointersecciones): esa precondición es del llamador y no se valida — el
/// editor solo pasa el cuadrado; los tests usan el hexágono cóncavo del
/// fixture Miura. Puede ser cóncavo: un segmento que cruce por fuera del
/// papel (posible solo con borde cóncavo) se rechaza con `OutOfPaper`.
pub fn planarize_with_border(
    border_corners: &[(f64, f64)],
    segments: &[Segment],
) -> Result<CreasePattern, PlanarError> {
    let (corners, quant, eps) = prepare_border(border_corners)?;
    let raw = collect_raw_segments(&corners, segments, &quant, eps)?;
    let edges = split_and_dedupe(&raw, &corners, &quant, eps)?;
    build_crease_pattern(&edges, &quant)
}

// ---------------------------------------------------------------------------
// 0. Borde del papel: validación, cuantización y orientación canónica
// ---------------------------------------------------------------------------

fn prepare_border(
    border_corners: &[(f64, f64)],
) -> Result<(Vec<Point2<f64>>, Quantizer, f64), PlanarError> {
    if border_corners.len() < 3 {
        return Err(PlanarError::InvalidBorder("se requieren al menos tres esquinas"));
    }
    let mut xmin = f64::INFINITY;
    let mut xmax = f64::NEG_INFINITY;
    let mut ymin = f64::INFINITY;
    let mut ymax = f64::NEG_INFINITY;
    let mut far = 0.0_f64;
    for &(x, y) in border_corners {
        if !x.is_finite() || !y.is_finite() {
            return Err(PlanarError::InvalidBorder("esquina con coordenada no finita"));
        }
        xmin = xmin.min(x);
        xmax = xmax.max(x);
        ymin = ymin.min(y);
        ymax = ymax.max(y);
        far = far.max(x.abs()).max(y.abs());
    }
    // La ESCALA geométrica del problema es la extensión del papel: de ella
    // derivan el paso de rejilla y todas las tolerancias absolutas.
    let extent = (xmax - xmin).max(ymax - ymin);
    if extent <= 0.0 {
        return Err(PlanarError::InvalidBorder("borde degenerado (extensión nula)"));
    }
    if far > extent * MAX_OFFSET_RATIO {
        return Err(PlanarError::InvalidBorder(
            "el borde está desproporcionadamente lejos del origen",
        ));
    }
    let eps = extent * RELATIVE_EPSILON;
    let quant = Quantizer { step: eps };

    // Esquinas cuantizadas, sin repetidos consecutivos ni cierre duplicado.
    let mut corners: Vec<Point2<f64>> = Vec::with_capacity(border_corners.len());
    for &(x, y) in border_corners {
        let p = quant.snap(&Point2::new(x, y));
        if corners.last().map(|l| quant.key(l)) == Some(quant.key(&p)) {
            continue;
        }
        corners.push(p);
    }
    while corners.len() > 1
        && corners.first().map(|f| quant.key(f)) == corners.last().map(|l| quant.key(l))
    {
        corners.pop();
    }
    if corners.len() < 3 {
        return Err(PlanarError::InvalidBorder("borde degenerado tras cuantizar"));
    }
    let area2 = shoelace2(&corners);
    if area2.abs() < eps * extent {
        return Err(PlanarError::InvalidBorder("borde con área nula"));
    }
    // Orientación canónica CCW: coherente con la convención de caras del
    // formato y con la clasificación exterior/interior por signo de área.
    if area2 < 0.0 {
        corners.reverse();
    }
    Ok((corners, quant, eps))
}

// ---------------------------------------------------------------------------
// 1. Segmentos del usuario: validación de dominio y cuantización
// ---------------------------------------------------------------------------

fn collect_raw_segments(
    corners: &[Point2<f64>],
    segments: &[Segment],
    quant: &Quantizer,
    eps: f64,
) -> Result<Vec<RawSeg>, PlanarError> {
    let mut xmin = f64::INFINITY;
    let mut xmax = f64::NEG_INFINITY;
    let mut ymin = f64::INFINITY;
    let mut ymax = f64::NEG_INFINITY;
    for c in corners {
        xmin = xmin.min(c.x);
        xmax = xmax.max(c.x);
        ymin = ymin.min(c.y);
        ymax = ymax.max(c.y);
    }

    let mut raw: Vec<RawSeg> = Vec::with_capacity(segments.len() + corners.len());
    for (idx, seg) in segments.iter().enumerate() {
        let ends = [Point2::new(seg.p1.0, seg.p1.1), Point2::new(seg.p2.0, seg.p2.1)];
        for p in &ends {
            if !p.x.is_finite() || !p.y.is_finite() {
                return Err(PlanarError::NonFiniteCoordinate { segment: idx });
            }
            // Pre-chequeo de caja: además de dar el error obvio, protege la
            // cuantización de coordenadas arbitrariamente grandes.
            if p.x < xmin - eps || p.x > xmax + eps || p.y < ymin - eps || p.y > ymax + eps {
                return Err(PlanarError::OutOfPaper { segment: idx });
            }
        }
        // Los extremos a menos de eps del contorno se proyectan SOBRE él:
        // así un punto "en el borde" queda exactamente en la línea del borde
        // y su vértice subdivide el contorno sin dejar micro-huecos.
        // Se proyecta el punto TAL COMO LLEGA: cuantizado antes, su error se suma al de las
        // esquinas y juntos pasan de eps (hasta 1,41) sobre un lado inclinado.
        let a = snap_to_border(&ends[0], corners, quant, eps);
        let b = snap_to_border(&ends[1], corners, quant, eps);
        if !point_in_polygon(&a, corners, eps) || !point_in_polygon(&b, corners, eps) {
            return Err(PlanarError::OutOfPaper { segment: idx });
        }
        if quant.key(&a) == quant.key(&b) || (b - a).norm() < eps {
            return Err(PlanarError::DegenerateSegment { segment: idx });
        }
        raw.push(RawSeg::new(a, b, seg.assignment.as_crease(), Some(idx)));
    }

    // El contorno entra al MISMO pipeline de partición que los trazos del
    // usuario: las esquinas y los puntos de contacto lo subdividen solos, y
    // un trazo dibujado ENCIMA del borde acaba en conflicto de asignaciones
    // (Border vs Mountain/Valley) sin lógica especial. También se orienta
    // canónicamente: el recorrido CCW de `corners` fija la dirección de cada
    // lado, y esa dirección la decide el sentido de giro con el que llegó el
    // borde — otra dependencia del orden de entrada que no debe filtrarse a la
    // aritmética. `corners` conserva aparte su recorrido CCW, que sí importa
    // (clasificación dentro/fuera por ray-casting).
    let nc = corners.len();
    for i in 0..nc {
        raw.push(RawSeg::new(corners[i], corners[(i + 1) % nc], CreaseAssignment::Border, None));
    }
    Ok(raw)
}

// ---------------------------------------------------------------------------
// 2 + 3. Planarización completa y dedupe de aristas
// ---------------------------------------------------------------------------

/// Pares `(i, j)` con `i < j`, en orden, de segmentos que PUEDEN tocarse: los que comparten alguna
/// celda de una rejilla del tamaño medio de un segmento. Los demás están a más de `2·eps` y
/// [`pair_split_points`] no les daría ningún punto, así que el resultado es el de mirarlos todos.
///
/// MEDIDO: 18 364 trazos (un patrón de 9 065 caras) eran 169 millones de pares y 5,8 s.
fn near_pairs(raw: &[RawSeg], eps: f64) -> Vec<(usize, usize)> {
    let n = raw.len();
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in raw.iter().flat_map(|s| [s.a, s.b]) {
        lo = [lo[0].min(p.x), lo[1].min(p.y)];
        hi = [hi[0].max(p.x), hi[1].max(p.y)];
    }
    let side = (n as f64).sqrt().ceil().clamp(1.0, 1024.0);
    let cell = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / side).max(4.0 * eps);
    let at = |v: f64, k: usize| ((v - lo[k]) / cell).floor() as i64;
    let mut cells: Vec<((i64, i64), usize)> = Vec::with_capacity(4 * n);
    let pad = 2.0 * eps;
    for (i, s) in raw.iter().enumerate() {
        // por columnas (`a` es el extremo de menor x): en cada una, solo el trozo de recta que pasa
        let d = s.b - s.a;
        for cx in at(s.a.x - pad, 0)..=at(s.b.x + pad, 0) {
            let (y0, y1) = if d.x > pad {
                let y = |x: f64| s.a.y + d.y * ((x - s.a.x) / d.x).clamp(0.0, 1.0);
                let left = lo[0] + cx as f64 * cell;
                (y(left - pad), y(left + cell + pad))
            } else {
                (s.a.y, s.b.y)
            };
            // la pendiente puede amplificar el margen de x: `pad` se suma también en y
            for cy in at(y0.min(y1) - pad, 1)..=at(y0.max(y1) + pad, 1) {
                cells.push(((cx, cy), i));
            }
        }
    }
    cells.sort_unstable();
    let mut pairs = Vec::new();
    for group in cells.chunk_by(|a, b| a.0 == b.0) {
        for (k, &(_, i)) in group.iter().enumerate() {
            pairs.extend(group[k + 1..].iter().map(|&(_, j)| (i, j)));
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    pairs
}

/// Parte todos los segmentos en TODAS sus intersecciones mutuas y devuelve el
/// arreglo plano como aristas entre celdas de rejilla, deduplicadas.
///
/// Semántica de colineales solapados (la más simple de explicar al usuario):
/// los extremos de cada segmento parten al otro, y los tramos duplicados que
/// resultan se FUSIONAN si tienen la misma asignación; si tienen asignaciones
/// distintas (montaña sobre valle, o un trazo sobre el borde del papel) el
/// solape es un error `ConflictingOverlap` — no hay regla de prioridad tácita.
fn split_and_dedupe(
    raw: &[RawSeg],
    corners: &[Point2<f64>],
    quant: &Quantizer,
    eps: f64,
) -> Result<BTreeMap<(Key, Key), CreaseAssignment>, PlanarError> {
    let n = raw.len();
    // Puntos de corte por segmento. Cada intersección se calcula UNA vez por
    // par no ordenado y se comparte tal cual entre ambos segmentos: el mismo
    // valor f64 cae siempre en la misma celda, lo que elimina la asimetría
    // entre "el corte visto desde i" y "visto desde j" DENTRO de una corrida.
    //
    // Pero eso NO basta para el determinismo que promete el módulo: `i` y `j`
    // son posiciones en `raw`, o sea el orden en que el usuario dibujó. Al
    // permutar la entrada el mismo par geométrico llega como (j, i) y el cruce
    // se calcularía desde el otro segmento — mismo punto matemático, distinto
    // por ULPs, y un valor en la FRONTERA de una celda de rejilla cae entonces
    // a un lado o al otro. Por eso el par se pasa siempre en su orden canónico
    // (ver `ordered_pair_split_points`), y cada `RawSeg` llega ya orientado
    // canónicamente (ver `RawSeg::new`): juntos hacen que estos puntos sean
    // función SOLO del conjunto geométrico de segmentos.
    let mut splits: Vec<Vec<Point2<f64>>> = vec![Vec::new(); n];
    for (i, j) in near_pairs(raw, eps) {
        let (on_i, on_j) = ordered_pair_split_points(&raw[i], &raw[j], eps);
        splits[i].extend(on_i);
        splits[j].extend(on_j);
    }

    let mut edges: BTreeMap<(Key, Key), CreaseAssignment> = BTreeMap::new();
    for (i, seg) in raw.iter().enumerate() {
        let dir = seg.b - seg.a;
        let len2 = dir.norm_squared();
        let mut pts: Vec<(f64, Point2<f64>)> = Vec::with_capacity(splits[i].len() + 2);
        pts.push((0.0, seg.a));
        pts.push((1.0, seg.b));
        for p in &splits[i] {
            pts.push(((p - seg.a).dot(&dir) / len2, *p));
        }
        // Orden TOTAL, no solo por el parámetro: `splits[i]` llega en el orden
        // en que se recorrieron los pares, o sea el orden de entrada. Sin el
        // desempate por coordenadas, dos puntos con el mismo `t` quedarían en
        // el orden de inserción (`sort_by` es estable) y podrían emitir tramos
        // distintos. Empatar también en coordenadas implica el mismo punto bit
        // a bit, y entonces la misma celda: el orden ya da igual de verdad.
        pts.sort_by(|x, y| x.0.total_cmp(&y.0).then_with(|| point_cmp(&x.1, &y.1)));
        let keys: Vec<Key> = pts.iter().map(|(_, p)| quant.key(p)).collect();
        for w in 0..keys.len().saturating_sub(1) {
            let (ka, kb) = (keys[w], keys[w + 1]);
            if ka == kb {
                // Tramo más corto que la rejilla: colapsa (dedupe de vértices).
                continue;
            }
            if let Some(origin) = seg.origin {
                // Con borde CÓNCAVO un segmento con ambos extremos dentro
                // puede cruzar por fuera del papel. Las aristas del borde ya
                // lo partieron en los cruces, así que cada tramo está entero
                // dentro o fuera: basta clasificar su punto medio.
                let m = mid(&quant.pos_of(ka), &quant.pos_of(kb));
                if !point_in_polygon(&m, corners, eps) {
                    return Err(PlanarError::OutOfPaper { segment: origin });
                }
            }
            let ekey = if ka <= kb { (ka, kb) } else { (kb, ka) };
            match edges.entry(ekey) {
                Entry::Vacant(e) => {
                    e.insert(seg.assignment);
                }
                Entry::Occupied(e) => {
                    if *e.get() != seg.assignment {
                        let m = mid(&quant.pos_of(ka), &quant.pos_of(kb));
                        return Err(PlanarError::ConflictingOverlap {
                            a: *e.get(),
                            b: seg.assignment,
                            x: m.x,
                            y: m.y,
                        });
                    }
                }
            }
        }
    }
    Ok(edges)
}

/// Como [`pair_split_points`], pero evaluando el par SIEMPRE en su orden
/// geométrico canónico y devolviendo los vectores en el orden de los
/// argumentos. Esta es la pieza que hace la planarización independiente del
/// orden de la entrada.
///
/// [`pair_split_points`] es asimétrica en sus dos argumentos, por dos motivos
/// que conviene tener a la vista:
///
/// 1. calcula el cruce interior como `p + r·t` DESDE el primero, así que desde
///    el segundo (`q + s·u`) saldría el mismo punto matemático con otros ULPs;
/// 2. al hacer snap a un extremo mira `u` (el segundo) ANTES que `t` (el
///    primero), luego si los dos extremos casi coinciden elige el del segundo.
///
/// Ninguna de las dos es un problema mientras un mismo par geométrico se
/// evalúe siempre con los argumentos en el mismo orden — que es exactamente lo
/// que esta función garantiza, y por eso se razonan aquí en vez de intentar
/// simetrizar la fórmula (imposible: `p + r·t` y `q + s·u` no coinciden bit a
/// bit ni deben hacerlo).
///
/// Si los dos segmentos comparan `Equal` son el MISMO segmento bit a bit (un
/// duplicado del trazado) y no se intercambian, pero el orden da igual: con
/// argumentos de idéntico valor la llamada es literalmente la misma, así que
/// devuelve lo mismo se pida como se pida.
///
/// (Un duplicado NO aporta dos vectores vacíos, aunque lo parezca: en la rama
/// de colineales el parámetro del extremo lejano sale como `dot(r, r) / (lr·lr)`
/// con `lr = |r|`, y esa raíz redondeada al cuadrado no reconstruye `dot(r, r)`
/// exactamente — da 1 − 1 ULP, que pasa el test de interior estricto. Así que
/// el gemelo se parte a sí mismo por su propio extremo. Es inocuo: el punto
/// insertado es el extremo EXACTO, cae en la misma celda de rejilla que él y el
/// tramo de longitud cero muere en el `ka == kb` del dedupe.)
fn ordered_pair_split_points(
    si: &RawSeg,
    sj: &RawSeg,
    eps: f64,
) -> (Vec<Point2<f64>>, Vec<Point2<f64>>) {
    if si.geom_cmp(sj) == Ordering::Greater {
        let (on_j, on_i) = pair_split_points(sj, si, eps);
        (on_i, on_j)
    } else {
        pair_split_points(si, sj, eps)
    }
}

/// Puntos de corte que el par de segmentos induce el uno sobre el otro.
/// Devuelve (puntos sobre el primero, puntos sobre el segundo).
///
/// Casos cubiertos: cruce propio (un punto compartido), T-junction (el
/// extremo de uno cae en el interior del otro: se reutiliza el EXTREMO exacto
/// como punto de corte, evitando cualquier deriva numérica), y colineales
/// solapados (los extremos de cada uno parten al otro; la fusión de los
/// tramos duplicados ocurre después en el dedupe de aristas).
///
/// ASIMÉTRICA en sus dos argumentos a propósito: los llamadores deben pasar por
/// [`ordered_pair_split_points`], que fija el orden y con él el resultado.
fn pair_split_points(si: &RawSeg, sj: &RawSeg, eps: f64) -> (Vec<Point2<f64>>, Vec<Point2<f64>>) {
    let p = si.a;
    let r = si.b - si.a;
    let q = sj.a;
    let s = sj.b - sj.a;
    let lr = r.norm();
    let ls = s.norm();
    let mut on_i = Vec::new();
    let mut on_j = Vec::new();

    let cross_rs = cross2(&r, &s);
    if (cross_rs / (lr * ls)).abs() < PARALLEL_SIN_EPS {
        // Paralelos: solo interactúan si son colineales dentro de eps.
        let d = point_line_distance(&sj.a, &p, &r, lr).max(point_line_distance(&sj.b, &p, &r, lr));
        if d <= eps {
            for e in [sj.a, sj.b] {
                let t = (e - p).dot(&r) / (lr * lr);
                if t > 0.0 && t < 1.0 {
                    on_i.push(e);
                }
            }
            for e in [si.a, si.b] {
                let u = (e - q).dot(&s) / (ls * ls);
                if u > 0.0 && u < 1.0 {
                    on_j.push(e);
                }
            }
        }
        return (on_i, on_j);
    }

    let pq = q - p;
    let t = cross2(&pq, &s) / cross_rs;
    let u = cross2(&pq, &r) / cross_rs;
    // Un extremo a menos de una celda del otro segmento ES el contacto. Mirar solo dónde se cruzan
    // las rectas no basta: con ángulos rasantes el cruce se aleja del extremo 1/sen(ángulo) veces.
    // Lejos de las puntas se admite celda y media: redondear el extremo y el otro segmento puede
    // separarlos hasta √2 celdas, y el pliegue quedaría colgando.
    let touches = |e: &Point2<f64>, o: &Point2<f64>, d: &Vector2<f64>, l: f64| {
        let along = (e - o).dot(d) / l;
        let off = point_line_distance(e, o, d, l);
        (off <= eps && (-eps..=l + eps).contains(&along))
            || (off <= 1.5 * eps && (3.0 * eps..=l - 3.0 * eps).contains(&along))
    };
    let contact =
        [(&sj.a, &p, &r, lr), (&sj.b, &p, &r, lr), (&si.a, &q, &s, ls), (&si.b, &q, &s, ls)]
            .into_iter()
            .find(|(e, o, d, l)| touches(e, o, d, *l));
    if let Some((&e, ..)) = contact {
        return (vec![e], vec![e]);
    }
    // Tolerancias en el espacio del parámetro: eps geométrico sobre cada longitud.
    let te = eps / lr;
    let ue = eps / ls;
    if t < -te || t > 1.0 + te || u < -ue || u > 1.0 + ue {
        return (on_i, on_j);
    }
    let point = if u <= ue {
        sj.a
    } else if u >= 1.0 - ue {
        sj.b
    } else if t <= te {
        si.a
    } else if t >= 1.0 - te {
        si.b
    } else {
        p + r * t
    };
    on_i.push(point);
    on_j.push(point);
    (on_i, on_j)
}

// ---------------------------------------------------------------------------
// 4 + 5. Grafo plano, chequeos estructurales y extracción de caras
// ---------------------------------------------------------------------------

fn build_crease_pattern(
    edges: &BTreeMap<(Key, Key), CreaseAssignment>,
    quant: &Quantizer,
) -> Result<CreasePattern, PlanarError> {
    // Vértices en orden lexicográfico de rejilla (x, luego y): el criterio
    // estable que garantiza el determinismo de los índices de salida.
    let vkeys: BTreeSet<Key> = edges.keys().flat_map(|&(a, b)| [a, b]).collect();
    let vlist: Vec<Key> = vkeys.into_iter().collect();
    let vid: HashMap<Key, usize> = vlist.iter().enumerate().map(|(i, &k)| (k, i)).collect();
    let positions: Vec<Point2<f64>> = vlist.iter().map(|&k| quant.pos_of(k)).collect();
    let nv = positions.len();
    if nv == 0 {
        // Imposible: el borde siempre aporta al menos un triángulo de aristas.
        return Err(PlanarError::Internal("arreglo sin vértices"));
    }

    // Las claves del BTreeMap están ordenadas y la asignación de ids respeta
    // el orden de claves, así que edge_list sale ordenada por (v0, v1) con
    // v0 < v1: exactamente el orden canónico de las creases de salida.
    let mut edge_list: Vec<(usize, usize, CreaseAssignment)> = Vec::with_capacity(edges.len());
    for (&(ka, kb), &assignment) in edges {
        let (Some(&a), Some(&b)) = (vid.get(&ka), vid.get(&kb)) else {
            return Err(PlanarError::Internal("arista con vértice no internado"));
        };
        edge_list.push((a, b, assignment));
    }

    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nv];
    for &(a, b, _) in &edge_list {
        adj[a].push(b);
        adj[b].push(a);
    }

    // Pliegues colgantes: un vértice de grado 1 no puede delimitar caras (el
    // recorrido pasaría dos veces por la misma arista dentro de una cara).
    // Se reporta el de menor índice para que el error sea determinista.
    for (v, ns) in adj.iter().enumerate() {
        if ns.len() < 2 {
            return Err(PlanarError::DanglingCrease { x: positions[v].x, y: positions[v].y });
        }
    }

    // Conectividad: un componente flotante (una isla de pliegues que no toca
    // el borde ni otros pliegues) crearía una cara con agujero, que el
    // formato de caras (un solo ciclo) no puede representar.
    let mut seen = vec![false; nv];
    seen[0] = true;
    let mut reached = 1usize;
    let mut queue = VecDeque::from([0usize]);
    while let Some(v) = queue.pop_front() {
        for &u in &adj[v] {
            if !seen[u] {
                seen[u] = true;
                reached += 1;
                queue.push_back(u);
            }
        }
    }
    if reached < nv {
        return Err(PlanarError::Disconnected);
    }

    // Orden angular CCW de los vecinos de cada vértice. El desempate por
    // índice de vértice hace la ordenación total incluso ante ángulos
    // exactamente iguales (posible solo en configuraciones degeneradas).
    let mut order: Vec<Vec<usize>> = Vec::with_capacity(nv);
    for (v, ns) in adj.iter().enumerate() {
        let mut sorted = ns.clone();
        sorted.sort_by(|&x, &y| {
            let ax = angle_of(&positions[v], &positions[x]);
            let ay = angle_of(&positions[v], &positions[y]);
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

    // Recorrido de semiaristas con la regla "anterior en orden CCW": al
    // llegar a v desde u, la siguiente semiarista sale por el vecino
    // inmediatamente ANTERIOR a u en el orden angular CCW alrededor de v.
    // Con esta regla cada cara acotada se recorre CCW (interior a la
    // izquierda) y la cara exterior —única, porque el grafo es conexo— se
    // recorre CW, por lo que se identifica por su área con signo negativa.
    let total_half = 2 * edge_list.len();
    let mut visited: HashSet<(usize, usize)> = HashSet::with_capacity(total_half);
    let mut bounded: Vec<Vec<usize>> = Vec::new();
    let mut outer_count = 0usize;
    for &(a, b, _) in &edge_list {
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
                    return Err(PlanarError::Internal("semiarista sin posición angular"));
                };
                let m = order[v].len();
                cur = (v, order[v][(k + m - 1) % m]);
                if cur == start {
                    break;
                }
                if cycle.len() > total_half {
                    return Err(PlanarError::Internal("el recorrido de caras no cerró"));
                }
            }
            let area2 = shoelace2_ids(&cycle, &positions);
            if area2 < 0.0 {
                outer_count += 1;
                continue;
            }
            // Cara acotada: debe ser un polígono SIMPLE. Un vértice repetido
            // delata un pliegue puente (la cara recorre la misma arista dos
            // veces) o un vértice de pellizco (dos regiones unidas por un
            // punto): geometrías que los paneles del engine no representan.
            let mut seen_v: HashSet<usize> = HashSet::with_capacity(cycle.len());
            for &v in &cycle {
                if !seen_v.insert(v) {
                    return Err(PlanarError::NonSimpleFace {
                        x: positions[v].x,
                        y: positions[v].y,
                    });
                }
            }
            if area2 <= 0.0 {
                // El centroide sitúa la cara para quien depura: «área nula» a
                // secas obliga a instrumentar para saber siquiera dónde mirar.
                let n = cycle.len().max(1) as f64;
                let (sx, sy) = cycle
                    .iter()
                    .fold((0.0, 0.0), |(sx, sy), &v| (sx + positions[v].x, sy + positions[v].y));
                return Err(PlanarError::DegenerateFace {
                    x: sx / n,
                    y: sy / n,
                    vertices: cycle.len(),
                });
            }
            bounded.push(canonical_cycle(cycle));
        }
    }
    if outer_count != 1 {
        return Err(PlanarError::Internal("se esperaba exactamente una cara exterior"));
    }
    bounded.sort();

    // --- 6. Ensamblado canónico del CreasePattern. Los vértices que tocan
    // un CORTE también son de frontera: el papel está físicamente abierto
    // ahí y Kawasaki/Maekawa/cierre de lazos no aplican (Fase 6.2).
    let boundary: HashSet<usize> = edge_list
        .iter()
        .filter(|&&(_, _, a)| a == CreaseAssignment::Border || a == CreaseAssignment::Cut)
        .flat_map(|&(u, v, _)| [u, v])
        .collect();
    let vertices: Vec<Vertex> = positions
        .iter()
        .enumerate()
        .map(|(i, p)| Vertex { position: *p, is_boundary: boundary.contains(&i) })
        .collect();
    let creases: Vec<Crease> = edge_list
        .iter()
        .map(|&(v0, v1, assignment)| Crease {
            v0,
            v1,
            assignment,
            // Convención de signo del formato: valle +, montaña −, borde 0.
            target_fold_angle: match assignment {
                CreaseAssignment::Mountain => -DEFAULT_TARGET_MAGNITUDE,
                CreaseAssignment::Valley => DEFAULT_TARGET_MAGNITUDE,
                _ => 0.0,
            },
        })
        .collect();
    let faces: Vec<Face> = bounded.into_iter().map(|vs| Face { vertices: vs }).collect();
    // --- 7. Cirugía de cortes (Fase 6.2): duplica vértices a lo largo de
    // cada corte para que los labios sean fronteras libres reales. Sin
    // cortes es la identidad.
    apply_cuts(CreasePattern { vertices, creases, faces })
}

// ---------------------------------------------------------------------------
// 7. Cirugía de cortes kirigami (Fase 6.2)
// ---------------------------------------------------------------------------

/// Convierte cada crease `Cut` en un corte REAL del papel mediante cirugía
/// topológica, sin tocar el solver aguas abajo:
///
/// 1. En cada vértice tocado por un corte, las caras incidentes se agrupan en
///    componentes conectadas SOLO por creases no-corte. Si hay más de una
///    componente, el vértice se DUPLICA (una copia por componente): el papel
///    se separa ahí de verdad. Con una sola componente (la punta interior de
///    una ranura) el vértice se comparte — el papel sigue unido alrededor de
///    la punta — pero queda marcado de frontera.
/// 2. Cada crease `Cut` se reemplaza por DOS labios (uno por cara adyacente),
///    cada uno con los vértices de SU lado. Cada labio tiene así UNA sola
///    cara: el BFS de reconstrucción de `bar_hinge` no propaga nada a través
///    del corte y el cierre de lazos nunca se evalúa en sus vértices (son de
///    frontera) — el corte es una frontera libre SIN casos especiales en el
///    solver.
/// 3. Fronteras de tipo explícitas: un corte de un solo tramo con ambos
///    extremos sin duplicar actuaría como bisagra libre, no como corte →
///    [`PlanarError::CutTooShort`]; si los cortes parten el papel en piezas
///    sueltas → [`PlanarError::CutDisconnectsPaper`].
///
/// Determinismo: las copias se crean recorriendo vértices por índice y
/// componentes ordenadas por su cara de menor índice; las creases de salida
/// se renormalizan (v0 < v1) y reordenan canónicamente.
fn apply_cuts(mut cp: CreasePattern) -> Result<CreasePattern, PlanarError> {
    if !cp.creases.iter().any(|c| c.assignment == CreaseAssignment::Cut) {
        return Ok(cp);
    }

    // Caras adyacentes a cada crease (contienen ambos extremos).
    let mut crease_faces: Vec<Vec<usize>> = vec![Vec::new(); cp.creases.len()];
    for (fi, face) in cp.faces.iter().enumerate() {
        for (ci, cr) in cp.creases.iter().enumerate() {
            if face.vertices.contains(&cr.v0) && face.vertices.contains(&cr.v1) {
                crease_faces[ci].push(fi);
            }
        }
    }
    for (ci, cr) in cp.creases.iter().enumerate() {
        if cr.assignment == CreaseAssignment::Cut && crease_faces[ci].len() != 2 {
            // Un corte sobre el borde ya murió antes como ConflictingOverlap;
            // llegar aquí sería un invariante roto del arreglo.
            return Err(PlanarError::Internal("corte sin exactamente dos caras adyacentes"));
        }
    }

    // Creases incidentes a cada vértice.
    let mut vertex_creases: Vec<Vec<usize>> = vec![Vec::new(); cp.vertices.len()];
    for (ci, cr) in cp.creases.iter().enumerate() {
        vertex_creases[cr.v0].push(ci);
        vertex_creases[cr.v1].push(ci);
    }

    // Duplicación de vértices: (cara, vértice original) → vértice final.
    let mut remap: HashMap<(usize, usize), usize> = HashMap::new();
    // Se recorre `vertex_creases`, no un contador: su longitud ES el número de
    // vértices ORIGINALES, y el bucle añade vértices a `cp` sobre la marcha. Con
    // un rango habría que recordar no pasarse; así el tipo lo impide.
    for (v, creases) in vertex_creases.iter().enumerate() {
        let touches_cut =
            creases.iter().any(|&ci| cp.creases[ci].assignment == CreaseAssignment::Cut);
        if !touches_cut {
            continue;
        }
        cp.vertices[v].is_boundary = true;

        let incident_faces: Vec<usize> = cp
            .faces
            .iter()
            .enumerate()
            .filter(|(_, f)| f.vertices.contains(&v))
            .map(|(i, _)| i)
            .collect();
        // Union-find plano sobre las caras incidentes: una crease no-corte
        // incidente en `v` pega sus dos caras.
        let idx_of: HashMap<usize, usize> =
            incident_faces.iter().enumerate().map(|(i, &f)| (f, i)).collect();
        let mut parent: Vec<usize> = (0..incident_faces.len()).collect();
        fn find(parent: &mut [usize], mut a: usize) -> usize {
            while parent[a] != a {
                parent[a] = parent[parent[a]];
                a = parent[a];
            }
            a
        }
        for &ci in creases {
            if cp.creases[ci].assignment == CreaseAssignment::Cut {
                continue;
            }
            let fs = &crease_faces[ci];
            if fs.len() == 2 {
                if let (Some(&a), Some(&b)) = (idx_of.get(&fs[0]), idx_of.get(&fs[1])) {
                    let (ra, rb) = (find(&mut parent, a), find(&mut parent, b));
                    if ra != rb {
                        parent[ra] = rb;
                    }
                }
            }
        }
        // Componentes ordenadas por su cara de menor índice (determinismo).
        let mut components: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (i, &f) in incident_faces.iter().enumerate() {
            let root = find(&mut parent, i);
            let root_face = incident_faces[root];
            components.entry(root_face).or_default().push(f);
        }
        // Se re-agrupa por la cara MÍNIMA de cada componente (la raíz del
        // union-find no es necesariamente la mínima).
        let mut ordered: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (_, faces) in components {
            let min_face = *faces.iter().min().expect("componente no vacía");
            ordered.entry(min_face).or_default().extend(faces);
        }
        for (k, (_, faces)) in ordered.into_iter().enumerate() {
            let target = if k == 0 {
                v
            } else {
                cp.vertices.push(Vertex { position: cp.vertices[v].position, is_boundary: true });
                cp.vertices.len() - 1
            };
            for f in faces {
                remap.insert((f, v), target);
            }
        }
    }

    // Reescritura de caras con sus copias.
    for (fi, face) in cp.faces.iter_mut().enumerate() {
        for vv in face.vertices.iter_mut() {
            if let Some(&nv) = remap.get(&(fi, *vv)) {
                *vv = nv;
            }
        }
    }

    // Reconstrucción de creases: los cortes se duplican en dos labios (uno
    // por cara); el resto adopta las copias de cualquiera de sus caras (sus
    // caras comparten componente en ambos extremos, por construcción).
    let mut new_creases: Vec<Crease> = Vec::with_capacity(cp.creases.len());
    for (ci, cr) in cp.creases.iter().enumerate() {
        if cr.assignment == CreaseAssignment::Cut {
            let fs = &crease_faces[ci];
            let lip = |f: usize| {
                let a = remap.get(&(f, cr.v0)).copied().unwrap_or(cr.v0);
                let b = remap.get(&(f, cr.v1)).copied().unwrap_or(cr.v1);
                (a.min(b), a.max(b))
            };
            let (l0, l1) = (lip(fs[0]), lip(fs[1]));
            if l0 == l1 {
                let m = mid(&cp.vertices[cr.v0].position, &cp.vertices[cr.v1].position);
                return Err(PlanarError::CutTooShort { x: m.x, y: m.y });
            }
            for (v0, v1) in [l0, l1] {
                new_creases.push(Crease {
                    v0,
                    v1,
                    assignment: CreaseAssignment::Cut,
                    target_fold_angle: 0.0,
                });
            }
        } else {
            let f = crease_faces[ci].first().copied();
            let (v0, v1) = match f {
                Some(f) => (
                    remap.get(&(f, cr.v0)).copied().unwrap_or(cr.v0),
                    remap.get(&(f, cr.v1)).copied().unwrap_or(cr.v1),
                ),
                None => (cr.v0, cr.v1),
            };
            new_creases.push(Crease {
                v0: v0.min(v1),
                v1: v0.max(v1),
                assignment: cr.assignment,
                target_fold_angle: cr.target_fold_angle,
            });
        }
    }
    // Orden canónico restaurado (la cirugía lo perturba).
    new_creases.sort_by_key(|c| (c.v0, c.v1, assignment_rank(c.assignment)));
    let old_assignments: Vec<CreaseAssignment> = cp.creases.iter().map(|c| c.assignment).collect();
    cp.creases = new_creases;

    // Conectividad: el grafo de caras SOLO por creases no-corte debe ser
    // conexo — si no, los cortes sueltan una pieza. `crease_faces` se indexa
    // por las creases ANTIGUAS y sigue siendo válido: la cirugía cambió ids
    // de vértice, no qué caras eran adyacentes a qué crease.
    let n_faces = cp.faces.len();
    if n_faces > 0 {
        let mut face_adj: Vec<Vec<usize>> = vec![Vec::new(); n_faces];
        for (old_ci, fs) in crease_faces.iter().enumerate() {
            if old_assignments[old_ci] == CreaseAssignment::Cut {
                continue;
            }
            if fs.len() == 2 {
                face_adj[fs[0]].push(fs[1]);
                face_adj[fs[1]].push(fs[0]);
            }
        }
        let mut seen = vec![false; n_faces];
        seen[0] = true;
        let mut reached = 1usize;
        let mut queue = VecDeque::from([0usize]);
        while let Some(f) = queue.pop_front() {
            for &g in &face_adj[f] {
                if !seen[g] {
                    seen[g] = true;
                    reached += 1;
                    queue.push_back(g);
                }
            }
        }
        if reached < n_faces {
            return Err(PlanarError::CutDisconnectsPaper);
        }
    }

    Ok(cp)
}

/// Rango de ordenación canónica por asignación (solo para el orden estable de
/// las creases de salida de la cirugía).
fn assignment_rank(a: CreaseAssignment) -> u8 {
    match a {
        CreaseAssignment::Mountain => 0,
        CreaseAssignment::Valley => 1,
        CreaseAssignment::Border => 2,
        CreaseAssignment::Flat => 3,
        CreaseAssignment::Cut => 4,
    }
}

// ---------------------------------------------------------------------------
// Geometría auxiliar
// ---------------------------------------------------------------------------

fn cross2(a: &Vector2<f64>, b: &Vector2<f64>) -> f64 {
    a.x * b.y - a.y * b.x
}

fn angle_of(from: &Point2<f64>, to: &Point2<f64>) -> f64 {
    let d = to - from;
    d.y.atan2(d.x)
}

fn mid(a: &Point2<f64>, b: &Point2<f64>) -> Point2<f64> {
    Point2::from((a.coords + b.coords) * 0.5)
}

/// Doble del área con signo del polígono (shoelace). Positivo si es CCW.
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

fn shoelace2_ids(cycle: &[usize], positions: &[Point2<f64>]) -> f64 {
    let n = cycle.len();
    let mut s = 0.0;
    for i in 0..n {
        let a = &positions[cycle[i]];
        let b = &positions[cycle[(i + 1) % n]];
        s += a.x * b.y - b.x * a.y;
    }
    s
}

/// Rotación canónica de un ciclo: empieza en su vértice de menor índice
/// (único porque los ciclos de cara son simples). Conserva la orientación.
fn canonical_cycle(mut cycle: Vec<usize>) -> Vec<usize> {
    if let Some(k) = cycle.iter().enumerate().min_by_key(|&(_, &v)| v).map(|(i, _)| i) {
        cycle.rotate_left(k);
    }
    cycle
}

/// Distancia de `p` a la RECTA que pasa por `a` con dirección `dir` (`len` =
/// |dir| precalculado por el llamador).
fn point_line_distance(p: &Point2<f64>, a: &Point2<f64>, dir: &Vector2<f64>, len: f64) -> f64 {
    (cross2(dir, &(p - a)) / len).abs()
}

/// Distancia de `p` al segmento cerrado `[a, b]` y punto más cercano.
fn point_segment_projection(
    p: &Point2<f64>,
    a: &Point2<f64>,
    b: &Point2<f64>,
) -> (f64, Point2<f64>) {
    let d = b - a;
    let l2 = d.norm_squared();
    if l2 == 0.0 {
        return ((p - a).norm(), *a);
    }
    let t = ((p - a).dot(&d) / l2).clamp(0.0, 1.0);
    let proj = a + d * t;
    ((p - proj).norm(), proj)
}

/// Proyecta `p` sobre el contorno si está a menos de `eps` de alguna de sus
/// aristas. En los dos casos lo devuelve cuantizado.
fn snap_to_border(
    p: &Point2<f64>,
    corners: &[Point2<f64>],
    quant: &Quantizer,
    eps: f64,
) -> Point2<f64> {
    // La esquina manda: proyectado sobre uno de sus lados, un extremo que está EN ella caería en la
    // celda de al lado y saldrían dos vértices.
    if let Some(corner) = corners.iter().find(|c| (p - *c).norm() <= eps) {
        return *corner;
    }
    let n = corners.len();
    let mut best_d = f64::INFINITY;
    let mut best_p = *p;
    for i in 0..n {
        let (d, proj) = point_segment_projection(p, &corners[i], &corners[(i + 1) % n]);
        if d < best_d {
            best_d = d;
            best_p = proj;
        }
    }
    quant.snap(if best_d <= eps { &best_p } else { p })
}

/// ¿Está `p` dentro del polígono (o a menos de `eps` de su contorno)?
///
/// Primero se comprueba el contorno con tolerancia (los puntos "en el borde"
/// cuentan como dentro); lejos del contorno el ray-casting par/impar estándar
/// no tiene casos límite que temer.
fn point_in_polygon(p: &Point2<f64>, corners: &[Point2<f64>], eps: f64) -> bool {
    let n = corners.len();
    for i in 0..n {
        let (d, _) = point_segment_projection(p, &corners[i], &corners[(i + 1) % n]);
        if d <= eps {
            return true;
        }
    }
    let mut inside = false;
    for i in 0..n {
        let a = &corners[i];
        let b = &corners[(i + 1) % n];
        if (a.y > p.y) != (b.y > p.y) {
            let xi = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
            if p.x < xi {
                inside = !inside;
            }
        }
    }
    inside
}

// ---------------------------------------------------------------------------
// Tests de la canonicalización
// ---------------------------------------------------------------------------
//
// El determinismo end-to-end lo cubre `engine/tests/planar_test.rs`
// (`deterministic_under_permutation`, con su caso de regresión guardado). Lo
// que se prueba AQUÍ es la pieza concreta que lo sostiene, con la aritmética
// desnuda y comparando BIT A BIT: el fallo original era de un solo ULP, así
// que cualquier comparación con tolerancia lo dejaría pasar sin enterarse.

#[cfg(test)]
mod tests {
    use super::*;

    /// Geometría del caso mínimo que proptest encontró y dejó guardado en
    /// `engine/tests/planar_test.proptest-regressions`: dos montañas que se
    /// cruzan en y ≈ 0.909434601413, a un ULP de la frontera de una celda.
    const A1: (f64, f64) = (0.33600396312782815, 0.0);
    const A2: (f64, f64) = (0.8222111866085551, 1.0);
    const B1: (f64, f64) = (0.09186100563586667, 0.0);
    const B2: (f64, f64) = (0.8465239895560955, 1.0);

    const EPS: f64 = RELATIVE_EPSILON;

    fn pt(p: (f64, f64)) -> Point2<f64> {
        Point2::new(p.0, p.1)
    }

    fn seg(a: (f64, f64), b: (f64, f64)) -> RawSeg {
        RawSeg::new(pt(a), pt(b), CreaseAssignment::Mountain, Some(0))
    }

    /// GARANTIZA: la rejilla no se deja ningún par con cortes. Se compara con mirarlos TODOS, en
    /// trazos cortos, largos, verticales, colineales, casi paralelos y que solo se tocan.
    #[test]
    fn la_rejilla_no_pierde_ningun_par_que_se_toque() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        for round in 0..40 {
            let grid = [1.0, 7.0, 16.0, 0.0][round % 4];
            let mut snap = || {
                let v = next();
                if grid > 0.0 {
                    (v * grid).round() / grid
                } else {
                    v
                }
            };
            let mut raw = Vec::new();
            while raw.len() < 120 {
                let (a, b) = ((snap(), snap()), (snap(), snap()));
                if a != b {
                    raw.push(seg(a, b));
                }
            }
            let near: BTreeSet<(usize, usize)> = near_pairs(&raw, EPS).into_iter().collect();
            for i in 0..raw.len() {
                for j in i + 1..raw.len() {
                    let (on_i, on_j) = ordered_pair_split_points(&raw[i], &raw[j], EPS);
                    if !(on_i.is_empty() && on_j.is_empty()) {
                        assert!(near.contains(&(i, j)), "ronda {round}: par {i}, {j}");
                    }
                }
            }
        }
    }

    /// Comparación BIT A BIT: `==` sobre f64 bastaría aquí, pero deja el
    /// contrato explícito (y no trata +0.0 y −0.0 como iguales).
    fn bits(pts: &[Point2<f64>]) -> Vec<(u64, u64)> {
        pts.iter().map(|p| (p.x.to_bits(), p.y.to_bits())).collect()
    }

    #[test]
    fn raw_seg_se_orienta_canonicamente() {
        let directo = seg(A1, A2);
        let invertido = seg(A2, A1);
        assert_eq!(bits(&[directo.a, directo.b]), bits(&[invertido.a, invertido.b]));
        // Y la orientación elegida es la lexicográfica, no "la primera que llegó".
        assert_eq!(point_cmp(&directo.a, &directo.b), Ordering::Less);
    }

    /// El orden de los segmentos en la entrada no puede cambiar los puntos de
    /// corte. Con el código viejo (llamada directa a `pair_split_points`) el
    /// cruce se calcula desde el otro segmento y difiere en un ULP.
    #[test]
    fn el_orden_del_par_no_altera_los_puntos_de_corte() {
        let (si, sj) = (seg(A1, A2), seg(B1, B2));
        let (on_i, on_j) = ordered_pair_split_points(&si, &sj, EPS);
        let (on_j_rev, on_i_rev) = ordered_pair_split_points(&sj, &si, EPS);
        assert_eq!(bits(&on_i), bits(&on_i_rev));
        assert_eq!(bits(&on_j), bits(&on_j_rev));
        assert!(!on_i.is_empty(), "las dos montañas SÍ se cruzan dentro del papel");
    }

    /// Invertir los extremos de un segmento tampoco puede alterarlos: es lo que
    /// hace el caso de regresión guardado, y lo que rompía `p + r·t` con `r`
    /// negado. Falla con el código viejo (que construía `RawSeg` literal, sin
    /// orientar).
    #[test]
    fn invertir_los_extremos_no_altera_los_puntos_de_corte() {
        let (on_i, on_j) = ordered_pair_split_points(&seg(A1, A2), &seg(B1, B2), EPS);
        let (on_i_flip, on_j_flip) = ordered_pair_split_points(&seg(A2, A1), &seg(B2, B1), EPS);
        assert_eq!(bits(&on_i), bits(&on_i_flip));
        assert_eq!(bits(&on_j), bits(&on_j_flip));
    }

    /// La trampa de los duplicados: dos `RawSeg` geométricamente idénticos
    /// comparan `Equal`, así que `ordered_pair_split_points` NO los intercambia.
    /// Debe dar igual, y da igual: con argumentos del mismo valor la llamada es
    /// la misma. Se prueba también invirtiendo los extremos de uno de los dos,
    /// que es como un duplicado llega de verdad desde el editor.
    #[test]
    fn segmentos_duplicados_no_dependen_del_orden() {
        let (si, sj) = (seg(A1, A2), seg(A2, A1));
        assert_eq!(si.geom_cmp(&sj), Ordering::Equal, "orientar los vuelve idénticos");
        let (on_i, on_j) = ordered_pair_split_points(&si, &sj, EPS);
        let (on_j_rev, on_i_rev) = ordered_pair_split_points(&sj, &si, EPS);
        assert_eq!(bits(&on_i), bits(&on_i_rev));
        assert_eq!(bits(&on_j), bits(&on_j_rev));
    }

    /// Documenta con precisión lo que un duplicado SÍ hace, porque es
    /// contraintuitivo y es fácil "corregirlo" mal: se parte a sí mismo por su
    /// extremo lejano, porque `dot(r, r) / (lr·lr)` da 1 − 1 ULP en vez de 1 y
    /// pasa el test de interior estricto de la rama de colineales. Es inocuo
    /// porque el punto es el extremo EXACTO: cuantiza a su misma celda y el
    /// tramo de longitud cero se descarta en el dedupe.
    #[test]
    fn el_duplicado_se_parte_por_su_extremo_exacto_y_el_tramo_colapsa() {
        let (si, sj) = (seg(A1, A2), seg(A1, A2));
        let (on_i, _) = ordered_pair_split_points(&si, &sj, EPS);
        assert_eq!(bits(&on_i), bits(&[si.b]), "el corte es el extremo, bit a bit");
        let quant = Quantizer { step: EPS };
        assert_eq!(quant.key(&on_i[0]), quant.key(&si.b), "y cae en su misma celda");
    }

    /// 3.1: un tramo «sin plegar» entra al planarizado y sale como `Flat`
    /// (no-pliegue para el motor), conservando la geometría de un valle.
    #[test]
    fn planarize_unfolded_a_flat() {
        let segs = [
            Segment { p1: (0.0, 0.5), p2: (1.0, 0.5), assignment: SegmentAssignment::Unfolded },
            Segment::valley((0.5, 0.0), (0.5, 1.0)),
        ];
        let cp = planarize(1.0, &segs).expect("planariza");
        let flats: Vec<_> =
            cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Flat).collect();
        // La horizontal se parte en el cruce con el valle: dos tramos Flat.
        assert_eq!(flats.len(), 2, "el tramo sin plegar sale como Flat: {:?}", cp.creases);
        assert!(cp.creases.iter().all(|c| c.assignment != CreaseAssignment::Mountain));
        let valles = cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Valley).count();
        assert_eq!(valles, 2, "el valle vertical se parte igual y sigue siendo valle");
    }

    /// Un pliegue que llega RASANTE a un lado inclinado del papel. Cuantizar el extremo lo separa
    /// del lado menos de una celda, pero a lo largo del pliegue esa separación se multiplica por
    /// 1/sen(ángulo): el cruce caía fuera de tolerancia y el pliegue salía colgante.
    #[test]
    fn a_grazing_crease_still_reaches_a_slanted_border() {
        for k in 0..400 {
            let giro = 0.013 + k as f64 * 0.0157;
            let punto = |r: f64, a: f64| (1.0 + r * (a + giro).cos(), 1.0 + r * (a + giro).sin());
            let lados: Vec<(f64, f64)> =
                (0..5).map(|i| punto(1.0, i as f64 * std::f64::consts::TAU / 5.0)).collect();
            // De un lado a otro cortando una esquina: entra con ángulos de 2° a 50°.
            let en = |i: usize, t: f64| {
                let (a, b) = (lados[i], lados[(i + 1) % 5]);
                (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1))
            };
            let trazo = Segment {
                p1: en(0, 0.03 + 0.002 * k as f64),
                p2: en(1, 0.05),
                assignment: SegmentAssignment::Mountain,
            };
            let cp = planarize_with_border(&lados, &[trazo])
                .unwrap_or_else(|e| panic!("giro {giro}: {e:?}"));
            assert_eq!(cp.faces.len(), 2, "giro {giro}");
        }
    }

    /// Pliegues que acaban en mitad de otro, con coordenadas cualesquiera: ninguno queda colgando.
    #[test]
    fn a_crease_ending_on_another_one_always_holds() {
        let mut seed = 11u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 1_000_003) as f64 / 1_000_003.0
        };
        let border = [(0.0, 0.0), (3.0, 0.0), (3.0, 2.0), (0.0, 2.0)];
        for round in 0..20_000 {
            let (a, b) = ((0.0, 2.0 * next()), (3.0, 2.0 * next()));
            let t = 0.1 + 0.8 * next();
            let hit = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
            let from = (3.0 * next(), 0.0);
            let lines = [Segment::mountain(a, b), Segment::valley(from, hit)];
            let cp = planarize_with_border(&border, &lines);
            assert!(
                cp.as_ref().is_ok_and(|cp| cp.faces.len() == 3),
                "ronda {round}: {:?}, {lines:?}",
                cp.err()
            );
        }
    }

    /// Un extremo que está justo en una esquina es esa esquina. Encontrado por proptest en
    /// `molecule_test`: salían dos vértices a una celda de distancia.
    #[test]
    fn a_crease_ending_at_a_corner_uses_that_corner() {
        let t = [(0.0, 0.0), (-1.4022446700948894, 4.867029625727125), (0.0, -1.9251783848361224)];
        let centro = (-0.19385635292289322, -0.027369423278702235);
        let trazos =
            t.map(|p| Segment { p1: centro, p2: p, assignment: SegmentAssignment::Mountain });
        let cp = planarize_with_border(&t, &trazos).unwrap();
        assert_eq!((cp.vertices.len(), cp.creases.len(), cp.faces.len()), (4, 6, 3));
    }
}
