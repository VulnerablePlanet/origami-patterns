//! Straight skeleton de un polígono simple (Fase 5.2, ver `docs/plan.md`).
//!
//! El straight skeleton se define por un proceso, no por una fórmula: se encoge
//! el polígono hacia dentro moviendo cada arista PARALELAMENTE a sí misma, en
//! la dirección de su normal interior y a velocidad unidad. Ese polígono que
//! encoge es el *wavefront*; en el instante `t` cada una de sus aristas vive
//! sobre la recta soporte de la arista original desplazada `t` hacia dentro.
//! Las trazas que dibujan los vértices del wavefront al moverse SON el
//! esqueleto. Ojo con el matiz que se confunde siempre: cada vértice del
//! wavefront se mueve por la bisectriz de sus dos aristas, pero NO a velocidad
//! unidad — su velocidad es la que mantiene la distancia `t` a AMBAS rectas
//! soporte, y en un vértice reflejo esa velocidad es mayor que 1.
//!
//! La topología del wavefront cambia solo en dos tipos de evento (Aichholzer,
//! Aurenhammer, Alberts, Gärtner 1995; formulación por cola de eventos de
//! Felkel–Obdržálek 1998):
//!
//! 1. *Edge event*: una arista del wavefront se contrae a longitud cero — sus
//!    dos vértices chocan y se fusionan en uno.
//! 2. *Split event*: un vértice REFLEJO alcanza una arista opuesta del
//!    wavefront y la parte en dos, dividiendo el frente en dos frentes
//!    independientes. Es lo que hace que el esqueleto de un polígono cóncavo
//!    no sea el de sus bisectrices ingenuas, y lo que este módulo implementa
//!    de verdad (ver `skeleton_test.rs`, test de la L).
//!
//! POR QUÉ está aquí: el straight skeleton es el andamio de la *universal
//! molecule* de Lang (Fase 5.5) y de la reducción de Origamizer. La Fase 5.5
//! no necesita solo la geometría del esqueleto: necesita el TIEMPO de cada
//! nodo (la distancia de offset a la que nació), porque la molécula se
//! construye sobre los polígonos de offset. Por eso [`SkeletonNode::time`] es
//! parte del contrato público y no un detalle interno.
//!
//! DIFERENCIA con el eje medio (medial axis), que se confunde a menudo: el eje
//! medio de un polígono cóncavo tiene arcos PARABÓLICOS (los puntos
//! equidistantes de un vértice reflejo y de una arista); el straight skeleton
//! es siempre una red de SEGMENTOS rectos, porque un vértice reflejo no
//! "irradia" — simplemente viaja por su bisectriz hasta partir una arista.
//! Para polígonos convexos ambos coinciden.
//!
//! PRINCIPIO NO NEGOCIABLE del proyecto: la entrada viene del usuario, así que
//! este módulo NUNCA hace panic. Toda entrada patológica termina en un
//! [`SkeletonError`] explicable, incluido el caso defensivo de que el bucle de
//! eventos no converja ([`SkeletonError::IterationLimit`]).
//!
//! # Límites conocidos (léelos antes de construir la Fase 5.5 encima)
//!
//! 1. SOLO polígonos simples SIN AGUJEROS. El straight skeleton está definido
//!    también para polígonos con agujeros (y entonces no es un árbol, tiene
//!    ciclos), pero ni el algoritmo ni los tests de aquí lo cubren: un agujero
//!    entra como `NotSimple`. Si 5.4 llega a empaquetar ríos que produzcan
//!    agujeros, esto hay que ampliarlo — no es un ajuste, es trabajo real.
//! 2. Coste O(n³) por la decisión de recalcular eventos (ver [`Wavefront::run`]).
//!    Correcto y determinista a escala de editor/empaquetado; no es un motor
//!    para mallas de millones de aristas.
//! 3. Los *vertex events* (un vértice reflejo que alcanza EXACTAMENTE un
//!    vértice del wavefront, no el interior de una arista) se resuelven de
//!    forma conservadora: se procesan antes los edge events y el split se
//!    recalcula contra el frente ya fusionado. Funciona en los casos probados
//!    (la T de la batería ES exactamente esto, con TODO el wavefront degenerando
//!    en el mismo instante), pero no hay demostración de que la regla sea
//!    correcta para toda configuración degenerada imaginable.
//! 4. `offset_at` no cachea: cada llamada resimula desde t=0.
//!
//! # Evidencia de que los split events están completos
//!
//! No basta con "pasa el test de la L" (un solo vértice reflejo demuestra poco).
//! `skeleton_test.rs` verifica, sobre peines de hasta 12 vértices reflejos
//! enfrentados, ranuras de anchura 0.1 y profundidad 9.9, escaleras, estrellas
//! afiladas y polígonos aleatorios, el TEOREMA de Aichholzer et al.: el straight
//! skeleton de un polígono simple es un ÁRBOL cuyas hojas son exactamente los
//! vértices del polígono. Un split que falte deja un ciclo; uno que sobre
//! desconecta el grafo. Es la red de seguridad estructural del módulo.

use crate::planar::RELATIVE_EPSILON;
use nalgebra::{Point2, Vector2};
use std::collections::BTreeSet;
use thiserror::Error;

// ---------------------------------------------------------------------------
// Constantes numéricas
// ---------------------------------------------------------------------------

/// Tolerancia RELATIVA (× extensión del polígono) para agrupar eventos
/// SIMULTÁNEOS y para las pruebas de contención en la zona de una arista.
///
/// POR QUÉ no reutilizar el 1e-12 de `planar::RELATIVE_EPSILON` también aquí:
/// son dos preguntas distintas. Aquel epsilon responde "¿son estos dos puntos
/// el MISMO punto salvo ruido de f64?" sobre coordenadas que el usuario dibujó
/// (una cuantización, ~4 órdenes sobre el ruido de f64). Este responde "¿estos
/// dos eventos ocurren en el MISMO instante y lugar?" sobre tiempos que salen
/// de una CADENA de resoluciones lineales 2×2: el tiempo de un nodo profundo
/// se calcula a partir de posiciones y velocidades que ya eran resultado de
/// otras divisiones. Los eventos simultáneos son el caso NORMAL aquí, no el
/// raro: en un cuadrado las cuatro aristas colapsan a la vez, en un polígono
/// regular las n aristas también. Si dos eventos matemáticamente simultáneos
/// no se agrupan, el esqueleto crece micro-arcos espurios de longitud ~1e-14 y
/// nodos duplicados — es decir, MIENTE sobre su topología, que es justo lo que
/// la Fase 5.5 va a leer.
///
/// 1e-9 relativo es además la tolerancia con la que el engine ya valida aguas
/// abajo (`kawasaki_tolerance`, residuo de cierre de lazos): dos eventos más
/// próximos que eso no son distinguibles por nada de lo que este repo hace
/// después con ellos.
pub const EVENT_RELATIVE_EPSILON: f64 = 1e-9;

/// Umbral de |sin θ| bajo el cual dos direcciones unitarias se consideran
/// paralelas. Mismo criterio y mismo valor que `planar::PARALLEL_SIN_EPS`:
/// por debajo de este ángulo la intersección está tan mal condicionada que
/// calcularla no significa nada.
const PARALLEL_SIN_EPS: f64 = 1e-12;

/// Cota de |coordenada| / extensión: protege de polígonos desproporcionadamente
/// lejos del origen, donde la cancelación catastrófica destruiría la geometría.
/// Misma cota y mismo motivo que `planar::MAX_OFFSET_RATIO`.
const MAX_OFFSET_RATIO: f64 = 1e6;

// ---------------------------------------------------------------------------
// Tipos públicos
// ---------------------------------------------------------------------------

/// Errores estructurados. Cada variante es explicable en términos del polígono
/// que entró; `Internal` señala invariantes del algoritmo que no deberían
/// romperse jamás (se devuelve como error en vez de assert para respetar el
/// principio de "nunca panic").
#[derive(Debug, Error, PartialEq)]
pub enum SkeletonError {
    #[error("se requieren al menos 3 vértices, se recibieron {0}")]
    TooFewVertices(usize),
    #[error("el vértice {vertex} tiene coordenadas no finitas")]
    NonFiniteCoordinate { vertex: usize },
    #[error("el polígono está desproporcionadamente lejos del origen")]
    FarFromOrigin,
    #[error("polígono degenerado: extensión o área nula")]
    Degenerate,
    #[error("la arista {edge} es degenerada (longitud menor que la tolerancia)")]
    DegenerateEdge { edge: usize },
    #[error(
        "el polígono no es simple: las aristas {a} y {b} se cortan. \
         El straight skeleton solo está definido sobre polígonos simples"
    )]
    NotSimple { a: usize, b: usize },
    #[error("el polígono debe estar en orden antihorario (CCW); se recibió horario")]
    NotCounterClockwise,
    #[error(
        "el vértice {vertex} es una púa degenerada (ángulo interior 0 o 2π): \
         sus dos aristas son antiparalelas y no definen bisectriz"
    )]
    Spike { vertex: usize },
    #[error("tiempo de offset inválido: {0} (debe ser finito y >= 0)")]
    InvalidOffsetTime(f64),
    #[error(
        "el bucle de eventos superó el límite de {0} iteraciones: \
         entrada numéricamente patológica (salvaguarda contra bucle infinito)"
    )]
    IterationLimit(usize),
    #[error(
        "el frente de onda no se resolvió: quedaron {0} vértices activos sin \
         eventos calculables (configuración numéricamente degenerada)"
    )]
    Unresolved(usize),
    #[error("inconsistencia interna del esqueleto: {0}")]
    Internal(&'static str),
}

/// Nodo del esqueleto: un punto donde el wavefront cambió de topología.
///
/// El INVARIANTE DEFINITORIO del straight skeleton vive aquí: `position` está a
/// distancia exactamente `time` de la recta soporte de CADA arista de
/// `generating_edges`. Los tests lo verifican sobre todos los nodos de todos
/// los polígonos de la batería; si esto no se cumple, el esqueleto es falso.
#[derive(Debug, Clone, PartialEq)]
pub struct SkeletonNode {
    /// Posición del nodo en el plano del papel.
    pub position: Point2<f64>,
    /// Distancia de offset a la que nació el nodo. Los vértices del polígono
    /// original son nodos a tiempo 0. Es el dato que la Fase 5.5 necesita para
    /// construir la universal molecule sobre los polígonos de offset.
    pub time: f64,
    /// Índices (en el polígono de entrada) de las aristas que generaron el
    /// nodo. La arista `i` va del vértice `i` al vértice `(i + 1) % n`.
    /// Siempre ordenados ascendentemente y sin repetidos: la salida es estable.
    pub generating_edges: Vec<usize>,
}

/// Arco del esqueleto: un segmento recto entre dos nodos. Los arcos que salen
/// de un nodo con `time == 0` son las trazas de los vértices originales.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SkeletonArc {
    pub a: usize,
    pub b: usize,
}

/// Straight skeleton completo de un polígono simple.
///
/// CONVENCIÓN de índices (parte del contrato, la Fase 5.5 depende de ella):
/// los nodos `0..polygon.len()` son EXACTAMENTE los vértices del polígono de
/// entrada, en su orden original y con `time == 0`. Los nodos posteriores son
/// los interiores, ordenados por instante de creación. Así un arco nunca
/// necesita distinguir "vértice" de "nodo": todo es un nodo.
#[derive(Debug, Clone, PartialEq)]
pub struct StraightSkeleton {
    /// El polígono de entrada tal cual (CCW, ya validado como simple).
    pub polygon: Vec<Point2<f64>>,
    pub nodes: Vec<SkeletonNode>,
    /// Arcos deduplicados y en orden canónico (`a < b`, ordenados
    /// lexicográficamente): mismo input → misma lista, bit a bit.
    pub arcs: Vec<SkeletonArc>,
}

impl StraightSkeleton {
    /// Nodos interiores (los que el proceso creó, `time > 0`), con su índice.
    pub fn interior_nodes(&self) -> impl Iterator<Item = (usize, &SkeletonNode)> {
        let n = self.polygon.len();
        self.nodes.iter().enumerate().skip(n)
    }

    /// Extremos geométricos de un arco. `None` si el arco referencia nodos
    /// fuera de rango (imposible en un esqueleto devuelto por este módulo).
    pub fn arc_segment(&self, arc: &SkeletonArc) -> Option<(Point2<f64>, Point2<f64>)> {
        Some((self.nodes.get(arc.a)?.position, self.nodes.get(arc.b)?.position))
    }
}

// ---------------------------------------------------------------------------
// API pública
// ---------------------------------------------------------------------------

/// Calcula el straight skeleton de un polígono SIMPLE dado en orden
/// antihorario (CCW).
///
/// PRECONDICIONES, todas COMPROBADAS (a diferencia de
/// `planar::planarize_with_border`, que delega la simplicidad al llamador
/// porque solo la invoca con bordes que ella misma construye; aquí la entrada
/// vendrá del empaquetado de la Fase 5.4 y de tests de propiedad, así que la
/// precondición se comprueba y se explica):
///
/// 1. Al menos 3 vértices, todos con coordenadas finitas.
/// 2. Sin aristas degeneradas (longitud bajo la tolerancia).
/// 3. SIMPLE: ninguna pareja de aristas no adyacentes se corta, y las
///    adyacentes solo se tocan en su vértice común.
/// 4. Orientación CCW. No se normaliza en silencio: una entrada CW es un
///    error del llamador (invertirla cambiaría qué lado es "el interior" y por
///    tanto el esqueleto entero), así que devuelve
///    [`SkeletonError::NotCounterClockwise`] en vez de adivinar.
/// 5. Ningún vértice con ángulo interior 0 o 2π (púa).
///
/// GARANTÍAS: determinista (mismo input → mismo output, bit a bit, con los
/// nodos y arcos en orden canónico) y sin panic para NINGUNA entrada.
///
/// COSTE: O(n³) en el peor caso — ver el comentario de [`Wavefront::run`]. Es
/// una decisión consciente a favor de la robustez, y está dentro del rango de
/// tamaños de este repo (los polígonos son del editor o del empaquetado, no
/// mallas de millones de aristas). `planar` ya es O(n²) por el mismo motivo.
pub fn straight_skeleton(polygon: &[Point2<f64>]) -> Result<StraightSkeleton, SkeletonError> {
    let mut w = Wavefront::new(polygon)?;
    w.run(f64::INFINITY)?;
    let alive = w.verts.iter().filter(|v| v.alive).count();
    if alive > 0 {
        return Err(SkeletonError::Unresolved(alive));
    }
    Ok(w.into_skeleton())
}

/// Polígonos de offset del wavefront al tiempo `t`: el polígono encogido `t`
/// unidades hacia dentro.
///
/// POR QUÉ vive en 5.2 y no en 5.5: el wavefront NO es un subproducto del
/// esqueleto, es su DEFINICIÓN — el esqueleto son las trazas del wavefront.
/// Reconstruir los offsets desde fuera (a partir de nodos y arcos) obligaría a
/// reimplementar la lógica de eventos que ya vive aquí, y esa copia se
/// desincronizaría. Además es lo que hace VISUALMENTE evidente que el
/// esqueleto es correcto, y los tests lo usan como oráculo independiente.
///
/// Devuelve una lista de polígonos porque un split event PARTE el frente: la L
/// del test produce dos frentes independientes. Lista vacía = el wavefront ya
/// se había extinguido a ese tiempo (t >= radio de la mayor circunferencia
/// inscrita).
///
/// LÍMITE HONESTO: recorre la simulación desde t=0 en cada llamada (no hay
/// caché). Es O(n³) por llamada, igual que [`straight_skeleton`]. Para animar
/// una secuencia de offsets conviene llamar una vez por fotograma sobre
/// polígonos de escala de editor, no barrer miles de tiempos.
pub fn offset_at(polygon: &[Point2<f64>], t: f64) -> Result<Vec<Vec<Point2<f64>>>, SkeletonError> {
    if !t.is_finite() || t < 0.0 {
        return Err(SkeletonError::InvalidOffsetTime(t));
    }
    let mut w = Wavefront::new(polygon)?;
    w.run(t)?;
    Ok(w.snapshot(t))
}

// ---------------------------------------------------------------------------
// Geometría de las aristas originales
// ---------------------------------------------------------------------------

/// Geometría INMUTABLE de una arista del polígono. Las rectas soporte no
/// cambian nunca durante la simulación: el wavefront de la arista `i` al tiempo
/// `t` vive siempre sobre la recta `{p : (p - q)·n = t}`. Todo el algoritmo se
/// apoya en ese hecho, y por eso no se acumulan posiciones desplazadas (que
/// derivarían numéricamente): cada tiempo se resuelve contra la recta original.
#[derive(Debug, Clone, Copy)]
struct EdgeGeom {
    /// Un punto de la recta (el vértice inicial de la arista).
    q: Point2<f64>,
    /// Dirección unitaria del vértice inicial al final.
    dir: Vector2<f64>,
    /// Normal unitaria INTERIOR. Con el polígono en CCW el interior queda a la
    /// izquierda de `dir`, así que la normal interior es `(-dir.y, dir.x)`.
    n: Vector2<f64>,
}

// ---------------------------------------------------------------------------
// Vértices del wavefront (LAV / SLAV de Felkel–Obdržálek)
// ---------------------------------------------------------------------------

/// Vértice ACTIVO del wavefront. Los vértices viven en una arena (`Vec`) y se
/// enlazan en listas circulares dobles (las LAV, *list of active vertices*); el
/// conjunto de LAVs es la SLAV. Un split event parte una LAV en dos.
#[derive(Debug, Clone)]
struct WVertex {
    /// Posición en el instante `time` (su nacimiento).
    pos: Point2<f64>,
    /// Instante en que nació este vértice del wavefront.
    time: f64,
    /// Nodo del esqueleto donde nació (para emitir el arco al morir).
    node: usize,
    prev_edge: usize,
    next_edge: usize,
    prev: usize,
    next: usize,
    alive: bool,
    /// LAV a la que pertenece. Un vértice reflejo solo puede partir aristas de
    /// SU PROPIA LAV: esta es la corrección conocida al algoritmo original de
    /// Felkel–Obdržálek, que sin ella parte frentes que ya no se tocan.
    lav: usize,
    /// Velocidad: el vector `b` con `b·n_prev = 1` y `b·n_next = 1`, es decir,
    /// el que mantiene la distancia `t` a AMBAS rectas soporte. `None` cuando
    /// las dos normales son ANTIPARALELAS: el vértice está en la mediatriz de
    /// dos rectas paralelas opuestas y no tiene bisectriz — es el vértice
    /// degenerado que aparece cuando el frente se aplasta a un segmento (la
    /// cumbre del tejado de un rectángulo). No genera eventos; su LAV se
    /// resuelve por la limpieza de LAV de tamaño 2 (ver `cleanup_lav`).
    vel: Option<Vector2<f64>>,
    reflex: bool,
}

// ---------------------------------------------------------------------------
// Eventos
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EventKind {
    /// La arista del wavefront entre `a` y `a.next` se contrae a cero.
    Edge { a: usize, b: usize },
    /// El vértice reflejo `v` alcanza la arista `edge`, cuyo tramo activo va
    /// de `va` a `vb`.
    Split { v: usize, edge: usize, va: usize, vb: usize },
}

impl EventKind {
    /// Discriminante para el desempate determinista. Los edge events van antes
    /// que los split events (ver `pick_group`).
    fn rank(&self) -> u8 {
        match self {
            EventKind::Edge { .. } => 0,
            EventKind::Split { .. } => 1,
        }
    }

    fn tiebreak(&self) -> (usize, usize) {
        match *self {
            EventKind::Edge { a, b } => (a, b),
            EventKind::Split { v, edge, .. } => (v, edge),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Event {
    time: f64,
    point: Point2<f64>,
    lav: usize,
    kind: EventKind,
}

// ---------------------------------------------------------------------------
// Simulación
// ---------------------------------------------------------------------------

struct Wavefront {
    polygon: Vec<Point2<f64>>,
    edges: Vec<EdgeGeom>,
    verts: Vec<WVertex>,
    nodes: Vec<SkeletonNode>,
    /// Arcos como pares canónicos `(min, max)`: el `BTreeSet` deduplica y
    /// ordena, que es la mitad del determinismo de la salida.
    arcs: BTreeSet<(usize, usize)>,
    lav_counter: usize,
    /// Tolerancia de simultaneidad (`EVENT_RELATIVE_EPSILON` × extensión).
    eps_ev: f64,
    now: f64,
}

impl Wavefront {
    // -----------------------------------------------------------------------
    // Construcción y validación de precondiciones
    // -----------------------------------------------------------------------

    fn new(polygon: &[Point2<f64>]) -> Result<Self, SkeletonError> {
        let n = polygon.len();
        if n < 3 {
            return Err(SkeletonError::TooFewVertices(n));
        }
        let (mut lo, mut hi) = (
            Point2::new(f64::INFINITY, f64::INFINITY),
            Point2::new(f64::NEG_INFINITY, f64::NEG_INFINITY),
        );
        let mut far = 0.0_f64;
        for (i, p) in polygon.iter().enumerate() {
            if !p.x.is_finite() || !p.y.is_finite() {
                return Err(SkeletonError::NonFiniteCoordinate { vertex: i });
            }
            lo = Point2::new(lo.x.min(p.x), lo.y.min(p.y));
            hi = Point2::new(hi.x.max(p.x), hi.y.max(p.y));
            far = far.max(p.x.abs()).max(p.y.abs());
        }
        // La ESCALA del problema es la extensión del polígono: de ella derivan
        // todas las tolerancias absolutas. Misma convención que `planar`.
        let extent = (hi.x - lo.x).max(hi.y - lo.y);
        if !extent.is_finite() || extent <= 0.0 {
            return Err(SkeletonError::Degenerate);
        }
        if far > extent * MAX_OFFSET_RATIO {
            return Err(SkeletonError::FarFromOrigin);
        }
        let eps = extent * RELATIVE_EPSILON;
        let eps_ev = extent * EVENT_RELATIVE_EPSILON;

        // --- Aristas y sus rectas soporte.
        let mut edges = Vec::with_capacity(n);
        for i in 0..n {
            let a = polygon[i];
            let b = polygon[(i + 1) % n];
            let d = b - a;
            let len = d.norm();
            if len <= eps {
                return Err(SkeletonError::DegenerateEdge { edge: i });
            }
            let dir = d / len;
            edges.push(EdgeGeom { q: a, dir, n: Vector2::new(-dir.y, dir.x) });
        }

        // --- Simplicidad ANTES que el área: un "lazo" (bowtie) tiene área con
        // signo NULA, así que comprobar el área primero lo reportaría como
        // `Degenerate` y le mentiría al llamador sobre lo que le pasa a su
        // polígono. El error debe nombrar la causa, no el síntoma.
        //
        // O(n²) por pares, igual que `planar`: a escala de editor es
        // irrelevante y el criterio (distancia mínima entre segmentos <= eps)
        // es mucho más robusto que encadenar tests de orientación, que fallan
        // justo en los casos colineales, que son los que hay que cazar.
        check_simple(polygon, eps)?;

        // --- Área con signo: degenerada u orientación incorrecta.
        let area2 = shoelace2(polygon);
        if area2.abs() <= eps * extent {
            return Err(SkeletonError::Degenerate);
        }
        if area2 < 0.0 {
            return Err(SkeletonError::NotCounterClockwise);
        }

        // --- LAV inicial: el propio polígono.
        let mut nodes = Vec::with_capacity(n);
        let mut verts = Vec::with_capacity(n);
        for (i, &pos) in polygon.iter().enumerate() {
            let prev_edge = (i + n - 1) % n;
            let next_edge = i;
            let (vel, reflex) = bisector(&edges[prev_edge], &edges[next_edge]);
            // Sin bisectriz en el polígono ORIGINAL solo puede significar
            // aristas antiparalelas: una púa de ángulo 0 o 2π. Aquí sí es un
            // error de entrada (durante la simulación, en cambio, es una
            // configuración legítima y transitoria; ver `WVertex::vel`).
            if vel.is_none() {
                return Err(SkeletonError::Spike { vertex: i });
            }
            nodes.push(SkeletonNode {
                position: pos,
                time: 0.0,
                generating_edges: sorted_unique(&[prev_edge, next_edge]),
            });
            verts.push(WVertex {
                pos,
                time: 0.0,
                node: i,
                prev_edge,
                next_edge,
                prev: (i + n - 1) % n,
                next: (i + 1) % n,
                alive: true,
                lav: 0,
                vel,
                reflex,
            });
        }

        Ok(Wavefront {
            polygon: polygon.to_vec(),
            edges,
            verts,
            nodes,
            arcs: BTreeSet::new(),
            lav_counter: 1,
            eps_ev,
            now: 0.0,
        })
    }

    // -----------------------------------------------------------------------
    // Bucle de eventos
    // -----------------------------------------------------------------------

    /// Propaga el wavefront procesando eventos hasta `until` (inclusive, con
    /// tolerancia de simultaneidad).
    ///
    /// DECISIÓN DE DISEÑO — por qué NO hay cola de prioridad con invalidación
    /// perezosa (que es lo que describe Felkel–Obdržálek): esa estructura es la
    /// fuente clásica de bugs del algoritmo. Un evento encolado guarda una foto
    /// del wavefront; cuando otro evento cambia la LAV, esa foto envejece —
    /// unos eventos quedan inválidos, otros SIGUEN siendo válidos pero con la
    /// zona de la arista ya encogida, y otros que se habían descartado pasarían
    /// a ser válidos. Distinguir esos tres casos correctamente es exactamente
    /// donde las implementaciones se rompen en polígonos reflejos.
    ///
    /// Aquí se RECALCULAN todos los eventos desde el estado actual en cada
    /// iteración. Es O(n²) por iteración y O(n) iteraciones (el straight
    /// skeleton de un n-gono tiene O(n) nodos), o sea O(n³) — a cambio, no
    /// existe el concepto de "evento obsoleto" y el resultado es correcto por
    /// construcción. Es el mismo intercambio que ya hizo `planar` (O(n²) por
    /// pares) y responde al principio 4 del plan: la garantía matemática manda
    /// sobre la constante asintótica.
    fn run(&mut self, until: f64) -> Result<(), SkeletonError> {
        let cap = 8 * self.verts.len() + 64;
        for _ in 0..cap {
            let events = self.collect_events();
            let Some(group) = self.pick_group(&events, until) else {
                return Ok(());
            };
            self.process_group(&group)?;
        }
        // Salvaguarda: si el bucle no converge, la entrada es numéricamente
        // patológica. Error explícito, jamás un bucle infinito.
        Err(SkeletonError::IterationLimit(cap))
    }

    /// Todos los eventos posibles desde el estado actual.
    fn collect_events(&self) -> Vec<Event> {
        let mut out = Vec::new();
        for i in 0..self.verts.len() {
            if !self.verts[i].alive {
                continue;
            }
            self.push_edge_event(i, &mut out);
            if self.verts[i].reflex {
                self.push_split_events(i, &mut out);
            }
        }
        out
    }

    /// Edge event de la arista del wavefront entre `i` e `i.next`.
    fn push_edge_event(&self, i: usize, out: &mut Vec<Event>) {
        let u = &self.verts[i];
        let j = u.next;
        if j == i {
            return;
        }
        let w = &self.verts[j];
        if !w.alive || w.prev_edge != u.next_edge {
            return;
        }
        let (Some(bu), Some(bw)) = (u.vel, w.vel) else {
            return;
        };
        let e = &self.edges[u.next_edge];
        // Ambos vértices viven sobre la recta soporte de `e` desplazada `t`.
        // Basta con igualar su coordenada A LO LARGO de la arista: una sola
        // ecuación escalar, exacta y bien condicionada, en vez de intersectar
        // dos rayos (sistema 2×2 sobredeterminado que hay que "reconciliar").
        let ku = bu.dot(&e.dir);
        let kw = bw.dot(&e.dir);
        let den = ku - kw;
        if den.abs() < PARALLEL_SIN_EPS {
            // Los dos extremos se desplazan a la misma velocidad a lo largo de
            // la arista: nunca chocan (aristas paralelas del wavefront).
            return;
        }
        let au = (u.pos - e.q).dot(&e.dir) - u.time * ku;
        let aw = (w.pos - e.q).dot(&e.dir) - w.time * kw;
        let t = (aw - au) / den;
        if !t.is_finite() || t < self.now - self.eps_ev || t < u.time.max(w.time) - self.eps_ev {
            return;
        }
        let point = u.pos + bu * (t - u.time);
        if !point.x.is_finite() || !point.y.is_finite() {
            return;
        }
        out.push(Event { time: t, point, lav: u.lav, kind: EventKind::Edge { a: i, b: j } });
    }

    /// Split events del vértice reflejo `i` contra cada arista de SU LAV.
    fn push_split_events(&self, i: usize, out: &mut Vec<Event>) {
        let v = self.verts[i].clone();
        let Some(bv) = v.vel else {
            return;
        };
        // Solo aristas de la propia LAV: un frente ya separado por un split
        // anterior no puede ser alcanzado (corrección conocida al algoritmo
        // original). Se recorre la LAV en vez de mirar todas las aristas.
        for a in self.lav_members(i) {
            let va = &self.verts[a];
            let e_id = va.next_edge;
            if e_id == v.prev_edge || e_id == v.next_edge {
                continue;
            }
            let b = va.next;
            let e = &self.edges[e_id];
            // El vértice v(t) toca el wavefront de `e` cuando su distancia a la
            // recta soporte de `e` es exactamente t:
            //   (v.pos - q)·n + (t - v.time)(bv·n) = t
            let k = bv.dot(&e.n);
            let den = 1.0 - k;
            if den.abs() < PARALLEL_SIN_EPS {
                // v se mueve paralelo al frente de `e`: nunca lo alcanza.
                continue;
            }
            let aa = (v.pos - e.q).dot(&e.n);
            let t = (aa - v.time * k) / den;
            if !t.is_finite() || t < self.now - self.eps_ev || t < v.time - self.eps_ev {
                continue;
            }
            let point = v.pos + bv * (t - v.time);
            if !point.x.is_finite() || !point.y.is_finite() {
                continue;
            }
            // El impacto debe caer DENTRO del tramo vivo de `e` al tiempo t
            // (entre las trazas de sus dos extremos actuales). Sin esta prueba
            // el vértice "partiría" una arista que a esas alturas ya no está
            // debajo de él: es el corazón del split event.
            let (Some(pa), Some(pb)) = (self.pos_at(a, t), self.pos_at(b, t)) else {
                continue;
            };
            let sa = (pa - e.q).dot(&e.dir);
            let sb = (pb - e.q).dot(&e.dir);
            let sp = (point - e.q).dot(&e.dir);
            if sp < sa - self.eps_ev || sp > sb + self.eps_ev {
                continue;
            }
            out.push(Event {
                time: t,
                point,
                lav: v.lav,
                kind: EventKind::Split { v: i, edge: e_id, va: a, vb: b },
            });
        }
    }

    /// Elige el grupo de eventos SIMULTÁNEOS y COINCIDENTES a procesar.
    ///
    /// DESEMPATES (todos deterministas, y documentados porque los polígonos
    /// regulares y simétricos —el caso normal de este repo— producen eventos
    /// simultáneos constantemente):
    ///
    /// 1. Menor tiempo, con tolerancia `eps_ev`: los eventos matemáticamente
    ///    simultáneos deben caer en la misma ventana.
    /// 2. Dentro de esa ventana, orden lexicográfico del punto (x, luego y),
    ///    luego id de LAV, luego tipo (edge antes que split), luego ids.
    /// 3. El grupo devuelto son TODOS los eventos con el mismo punto (a menos
    ///    de `eps_ev`) y la misma LAV que el primero. Esto es lo que hace que
    ///    el cuadrado produzca UN nodo central con cuatro arcos, en vez de dos
    ///    nodos a distancia 1e-16 unidos por un arco fantasma.
    /// 4. Si el grupo mezcla edge y split events (un vértice reflejo que
    ///    alcanza exactamente un vértice del wavefront, el llamado *vertex
    ///    event*), se procesan SOLO los edge events; el split se recalcula
    ///    después contra el frente ya fusionado. Es la resolución conservadora:
    ///    fusionar primero nunca inventa topología.
    fn pick_group(&self, events: &[Event], until: f64) -> Option<Vec<Event>> {
        let mut best: Option<&Event> = None;
        let mut t_min = f64::INFINITY;
        for e in events {
            if e.time > until + self.eps_ev {
                continue;
            }
            if e.time < t_min - self.eps_ev {
                t_min = e.time;
                best = Some(e);
            } else if e.time <= t_min + self.eps_ev {
                t_min = t_min.min(e.time);
                if let Some(b) = best {
                    if event_order(e) < event_order(b) {
                        best = Some(e);
                    }
                }
            }
        }
        let best = best?;
        let mut group: Vec<Event> = events
            .iter()
            .filter(|e| {
                e.time <= t_min + self.eps_ev
                    && e.lav == best.lav
                    && (e.point - best.point).norm() <= self.eps_ev
            })
            .copied()
            .collect();
        // Regla 4: vertex event → los edge events mandan.
        if group.iter().any(|e| matches!(e.kind, EventKind::Edge { .. })) {
            group.retain(|e| matches!(e.kind, EventKind::Edge { .. }));
        } else {
            // Un solo split por iteración: partir es una operación estructural
            // y dos splits en el mismo punto son configuraciones degeneradas
            // que se resuelven mejor de una en una.
            group.sort_by_key(event_order);
            group.truncate(1);
        }
        group.sort_by_key(event_order);
        Some(group)
    }

    fn process_group(&mut self, group: &[Event]) -> Result<(), SkeletonError> {
        let Some(first) = group.first() else {
            return Err(SkeletonError::Internal("grupo de eventos vacío"));
        };
        self.now = first.time;
        match first.kind {
            EventKind::Edge { .. } => self.process_edge_events(group),
            EventKind::Split { v, edge, va, vb } => {
                self.process_split(v, edge, va, vb, first.point, first.time)
            }
        }
    }

    // -----------------------------------------------------------------------
    // Edge events
    // -----------------------------------------------------------------------

    /// Procesa un conjunto de edge events simultáneos en el MISMO punto y la
    /// MISMA LAV.
    ///
    /// Los vértices implicados forman cadenas contiguas de la LAV (dos vértices
    /// por arista colapsada, y las aristas colapsadas pueden ser consecutivas).
    /// Si las cadenas cubren la LAV entera es un *peak event*: todo el frente
    /// se extingue en un punto (el cuadrado y el triángulo son exactamente
    /// esto). Si no, cada cadena se fusiona en un vértice nuevo.
    fn process_edge_events(&mut self, group: &[Event]) -> Result<(), SkeletonError> {
        let t = group[0].time;
        let x = group[0].point;

        // Aristas del wavefront que colapsan, identificadas por su vértice de
        // arranque. BTreeSet: recorrido determinista.
        let mut collapsing: BTreeSet<usize> = BTreeSet::new();
        for e in group {
            if let EventKind::Edge { a, b } = e.kind {
                if self.verts[a].alive && self.verts[b].alive && self.verts[a].next == b {
                    collapsing.insert(a);
                }
            }
        }
        if collapsing.is_empty() {
            return Err(SkeletonError::Internal("edge event sin aristas vivas"));
        }
        let seed = *collapsing.iter().next().ok_or(SkeletonError::Internal("cadena vacía"))?;
        let members = self.lav_members(seed);

        let mut involved: BTreeSet<usize> = BTreeSet::new();
        for &a in &collapsing {
            involved.insert(a);
            involved.insert(self.verts[a].next);
        }

        // El nodo del grupo se crea UNA vez: todos los arcos del evento
        // convergen en él aunque haya varias cadenas.
        let gen: Vec<usize> = involved
            .iter()
            .flat_map(|&i| [self.verts[i].prev_edge, self.verts[i].next_edge])
            .collect();
        let node = self.new_node(x, t, &gen);

        // --- Peak event: la LAV entera se extingue en el punto.
        if collapsing.len() == members.len() && involved.len() == members.len() {
            let gen_all: Vec<usize> = members
                .iter()
                .flat_map(|&i| [self.verts[i].prev_edge, self.verts[i].next_edge])
                .collect();
            self.extend_node_edges(node, &gen_all);
            for &i in &members {
                self.emit_arc(self.verts[i].node, node);
                self.verts[i].alive = false;
            }
            return Ok(());
        }

        // --- Cadenas maximales de vértices que se fusionan.
        let starts: Vec<usize> = involved
            .iter()
            .copied()
            .filter(|&i| !collapsing.contains(&self.verts[i].prev))
            .collect();
        if starts.is_empty() {
            return Err(SkeletonError::Internal("cadena de colapso sin inicio"));
        }
        let mut survivor = None;
        for start in starts {
            let mut chain = vec![start];
            let mut c = start;
            let mut guard = 0usize;
            while collapsing.contains(&c) {
                c = self.verts[c].next;
                chain.push(c);
                guard += 1;
                if guard > members.len() {
                    return Err(SkeletonError::Internal("cadena de colapso no terminó"));
                }
            }
            let head = chain[0];
            let tail = chain[chain.len() - 1];
            let before = self.verts[head].prev;
            let after = self.verts[tail].next;
            let prev_edge = self.verts[head].prev_edge;
            let next_edge = self.verts[tail].next_edge;
            for &i in &chain {
                self.emit_arc(self.verts[i].node, node);
                self.verts[i].alive = false;
            }
            let (vel, reflex) = bisector(&self.edges[prev_edge], &self.edges[next_edge]);
            let lav = self.verts[head].lav;
            let nv = self.verts.len();
            self.verts.push(WVertex {
                pos: x,
                time: t,
                node,
                prev_edge,
                next_edge,
                prev: before,
                next: after,
                alive: true,
                lav,
                vel,
                reflex,
            });
            self.verts[before].next = nv;
            self.verts[after].prev = nv;
            survivor = Some(nv);
        }
        if let Some(s) = survivor {
            self.cleanup_lav(s);
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Split events
    // -----------------------------------------------------------------------

    /// El vértice reflejo `v` alcanza la arista `edge` (tramo vivo `va → vb`)
    /// en `x` al tiempo `t`: la LAV se parte en DOS.
    ///
    /// Reenlazado (con la LAV en orden `… va, vb, …, v.prev, v, v.next, …`):
    ///
    /// * LAV izquierda: `v1(x)` con `prev_edge = v.prev_edge`, `next_edge =
    ///   edge`, enlazado entre `v.prev` y `vb`.
    /// * LAV derecha: `v2(x)` con `prev_edge = edge`, `next_edge =
    ///   v.next_edge`, enlazado entre `va` y `v.next`.
    ///
    /// La arista `edge` queda partida: su tramo vivo pasa a existir en las DOS
    /// LAVs, cada una con su porción. Eso es exactamente lo que hace el
    /// wavefront real cuando el frente se rompe.
    fn process_split(
        &mut self,
        v: usize,
        edge: usize,
        va: usize,
        vb: usize,
        x: Point2<f64>,
        t: f64,
    ) -> Result<(), SkeletonError> {
        if !self.verts[v].alive || !self.verts[va].alive || !self.verts[vb].alive {
            return Err(SkeletonError::Internal("split sobre vértices muertos"));
        }
        if self.verts[va].next != vb || self.verts[va].next_edge != edge {
            return Err(SkeletonError::Internal("split sobre una arista obsoleta"));
        }
        let v_prev = self.verts[v].prev;
        let v_next = self.verts[v].next;
        let prev_edge = self.verts[v].prev_edge;
        let next_edge = self.verts[v].next_edge;

        let gen = [prev_edge, next_edge, edge];
        let node = self.new_node(x, t, &gen);
        self.emit_arc(self.verts[v].node, node);
        self.verts[v].alive = false;

        let (vel1, reflex1) = bisector(&self.edges[prev_edge], &self.edges[edge]);
        let v1 = self.verts.len();
        self.verts.push(WVertex {
            pos: x,
            time: t,
            node,
            prev_edge,
            next_edge: edge,
            prev: v_prev,
            next: vb,
            alive: true,
            lav: 0,
            vel: vel1,
            reflex: reflex1,
        });
        let (vel2, reflex2) = bisector(&self.edges[edge], &self.edges[next_edge]);
        let v2 = self.verts.len();
        self.verts.push(WVertex {
            pos: x,
            time: t,
            node,
            prev_edge: edge,
            next_edge,
            prev: va,
            next: v_next,
            alive: true,
            lav: 0,
            vel: vel2,
            reflex: reflex2,
        });
        self.verts[v_prev].next = v1;
        self.verts[vb].prev = v1;
        self.verts[va].next = v2;
        self.verts[v_next].prev = v2;

        // Identidades de LAV frescas para las dos mitades: sin esto un vértice
        // reflejo de una mitad podría partir aristas de la otra, que ya no
        // están conectadas con él.
        let l1 = self.lav_counter;
        let l2 = self.lav_counter + 1;
        self.lav_counter += 2;
        for i in self.lav_members(v1) {
            self.verts[i].lav = l1;
        }
        for i in self.lav_members(v2) {
            self.verts[i].lav = l2;
        }
        self.cleanup_lav(v1);
        if self.verts[v2].alive {
            self.cleanup_lav(v2);
        }
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Limpieza de LAVs degeneradas
    // -----------------------------------------------------------------------

    /// Resuelve las LAVs que ya no pueden generar eventos.
    ///
    /// LAV de tamaño 2: dos vértices unidos por DOS aristas del wavefront. Es
    /// la "cumbre del tejado" (rectángulo). Demostración de que basta con unir
    /// sus nodos: un vértice del wavefront al tiempo `t` está por definición a
    /// distancia `t` de sus dos rectas soporte, y aquí ambos vértices tienen el
    /// MISMO par de rectas. Si son paralelas a distancia `d`, ambos están
    /// forzosamente en la mediatriz y a tiempo `d/2` — el arco entre ellos es
    /// la cumbre, y ambos nodos comparten tiempo. Si NO son paralelas, sus
    /// rectas desplazadas al tiempo `t` son distintas y solo pueden compartir
    /// dos extremos si ambos coinciden: el arco sale de longitud cero y lo
    /// filtra `emit_arc`. En ambos casos la LAV se extingue aquí.
    ///
    /// LAV de tamaño 1: no puede existir en un wavefront bien formado; se cierra
    /// sin emitir nada (defensivo, jamás un panic).
    fn cleanup_lav(&mut self, seed: usize) {
        if !self.verts[seed].alive {
            return;
        }
        let members = self.lav_members(seed);
        match members.len() {
            2 => {
                let (a, b) = (members[0], members[1]);
                self.emit_arc(self.verts[a].node, self.verts[b].node);
                self.verts[a].alive = false;
                self.verts[b].alive = false;
            }
            0 | 1 => {
                for i in members {
                    self.verts[i].alive = false;
                }
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------
    // Utilidades sobre la arena
    // -----------------------------------------------------------------------

    /// Vértices vivos de la LAV que contiene `seed`, en orden de recorrido
    /// desde `seed`. Acotado por el tamaño de la arena: nunca cicla infinito ni
    /// aunque los enlaces estuvieran corruptos.
    fn lav_members(&self, seed: usize) -> Vec<usize> {
        let mut out = Vec::new();
        if !self.verts[seed].alive {
            return out;
        }
        let mut c = seed;
        for _ in 0..=self.verts.len() {
            out.push(c);
            c = self.verts[c].next;
            if c == seed {
                return out;
            }
            if !self.verts[c].alive {
                break;
            }
        }
        out
    }

    /// Posición del vértice `i` al tiempo `t`.
    ///
    /// El caso sutil es el vértice SIN bisectriz. No es un vértice "roto" al
    /// que haya que ignorar: es un vértice legítimo del wavefront cuyas dos
    /// rectas soporte son paralelas y opuestas, y por tanto solo existe en un
    /// ÚNICO instante — el de su nacimiento, cuando ambas rectas desplazadas se
    /// tocan. Ahí está quieto; fuera de ahí no existe (`None`), no está "en
    /// otro sitio". Tratarlo como inexistente en vez de como congelado era el
    /// bug que impedía que un vértice reflejo partiera una arista cuyo tramo
    /// vivo termina en uno de estos vértices — el caso de la T, donde TODO el
    /// wavefront degenera en el mismo instante.
    fn pos_at(&self, i: usize, t: f64) -> Option<Point2<f64>> {
        let v = &self.verts[i];
        match v.vel {
            Some(b) => Some(v.pos + b * (t - v.time)),
            None if (t - v.time).abs() <= self.eps_ev => Some(v.pos),
            None => None,
        }
    }

    /// Crea un nodo, o REUTILIZA el que ya haya en ese punto y ese instante.
    ///
    /// POR QUÉ deduplicar es correcto y no un parche: el wavefront barre cada
    /// punto del interior EXACTAMENTE una vez (es lo que hace que las caras del
    /// esqueleto particionen el polígono). Así que dos nodos en la misma
    /// posición y el mismo tiempo no son dos nodos: son el mismo, visto desde
    /// dos eventos distintos. Pasa de verdad — en la T los DOS vértices
    /// reflejos aterrizan en el mismo punto (3,1) al mismo tiempo, cada uno con
    /// su split event. Sin esta fusión el nodo saldría duplicado, con sus
    /// aristas generadoras repartidas entre las dos copias, y la Fase 5.5
    /// leería dos vértices donde hay uno.
    ///
    /// La comparación incluye el tiempo por prudencia: si dos nodos
    /// coincidieran en posición pero no en instante, la geometría de entrada
    /// sería contradictoria y fundirlos escondería el problema.
    fn new_node(&mut self, position: Point2<f64>, time: f64, gen: &[usize]) -> usize {
        if let Some(id) = self.nodes.iter().position(|n| {
            (n.position - position).norm() <= self.eps_ev && (n.time - time).abs() <= self.eps_ev
        }) {
            self.extend_node_edges(id, gen);
            return id;
        }
        let id = self.nodes.len();
        self.nodes.push(SkeletonNode {
            position,
            time,
            generating_edges: sorted_unique(gen),
        });
        id
    }

    fn extend_node_edges(&mut self, node: usize, gen: &[usize]) {
        let mut all = self.nodes[node].generating_edges.clone();
        all.extend_from_slice(gen);
        self.nodes[node].generating_edges = sorted_unique(&all);
    }

    /// Emite un arco, filtrando los degenerados: mismo nodo, o dos nodos
    /// geométricamente indistinguibles (un arco de longitud ~0 no es
    /// estructura, es ruido — y la Fase 5.5 lo leería como topología real).
    fn emit_arc(&mut self, a: usize, b: usize) {
        if a == b {
            return;
        }
        let (pa, pb) = (self.nodes[a].position, self.nodes[b].position);
        if (pb - pa).norm() <= self.eps_ev {
            return;
        }
        self.arcs.insert(if a < b { (a, b) } else { (b, a) });
    }

    // -----------------------------------------------------------------------
    // Salidas
    // -----------------------------------------------------------------------

    fn into_skeleton(self) -> StraightSkeleton {
        let arcs = self.arcs.iter().map(|&(a, b)| SkeletonArc { a, b }).collect();
        StraightSkeleton { polygon: self.polygon, nodes: self.nodes, arcs }
    }

    /// Frentes vivos al tiempo `t`. Se descartan las LAVs que contengan algún
    /// vértice sin bisectriz: ese vértice solo aparece cuando el frente ya se
    /// aplastó a un segmento de área nula, que no es un polígono de offset.
    fn snapshot(&self, t: f64) -> Vec<Vec<Point2<f64>>> {
        let mut seen: BTreeSet<usize> = BTreeSet::new();
        let mut out: Vec<Vec<Point2<f64>>> = Vec::new();
        for i in 0..self.verts.len() {
            if !self.verts[i].alive || seen.contains(&i) {
                continue;
            }
            let members = self.lav_members(i);
            for &m in &members {
                seen.insert(m);
            }
            if members.len() < 3 {
                continue;
            }
            let mut poly = Vec::with_capacity(members.len());
            let mut ok = true;
            for &m in &members {
                match self.verts[m].vel {
                    Some(b) => poly.push(self.verts[m].pos + b * (t - self.verts[m].time)),
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                out.push(poly);
            }
        }
        // Orden estable: por el primer vértice de cada frente.
        out.sort_by(|a, b| {
            a[0].x.total_cmp(&b[0].x).then(a[0].y.total_cmp(&b[0].y))
        });
        out
    }
}

// ---------------------------------------------------------------------------
// Geometría auxiliar
// ---------------------------------------------------------------------------

/// Velocidad del vértice del wavefront formado por `prev` y `next`, y si es
/// reflejo.
///
/// El vértice debe mantenerse a distancia `t` de AMBAS rectas soporte, así que
/// su velocidad `b` cumple `b·n_prev = 1` y `b·n_next = 1`: un sistema 2×2
/// exacto. Resolverlo así (y no "normalizar la suma de bisectrices y escalar
/// por 1/sin(θ/2)") evita el error clásico de dar velocidad unidad al vértice.
///
/// Casos límite:
///
/// * Normales paralelas y del mismo sentido → vértice de 180° (aristas
///   colineales que continúan): la velocidad es la propia normal. Es legítimo
///   y hay que soportarlo (`planar` no rechaza vértices colineales).
/// * Normales antiparalelas → no hay solución: devuelve `None`. Ver
///   [`WVertex::vel`] para qué significa durante la simulación.
fn bisector(prev: &EdgeGeom, next: &EdgeGeom) -> (Option<Vector2<f64>>, bool) {
    let det = cross2(&prev.n, &next.n);
    if det.abs() < PARALLEL_SIN_EPS {
        if prev.n.dot(&next.n) > 0.0 {
            return (Some(prev.n), false);
        }
        return (None, false);
    }
    let b = Vector2::new(
        (next.n.y - prev.n.y) / det,
        (prev.n.x - next.n.x) / det,
    );
    if !b.x.is_finite() || !b.y.is_finite() {
        return (None, false);
    }
    // Con el polígono en CCW el interior queda a la izquierda: un giro a
    // derechas (producto vectorial negativo entre las direcciones) es un
    // vértice reflejo, y es el único que puede provocar un split event.
    let reflex = cross2(&prev.dir, &next.dir) < 0.0;
    (Some(b), reflex)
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

fn sorted_unique(v: &[usize]) -> Vec<usize> {
    let s: BTreeSet<usize> = v.iter().copied().collect();
    s.into_iter().collect()
}

/// Clave de orden total de un evento: el desempate determinista documentado en
/// [`Wavefront::pick_group`]. Los `f64` van por `total_cmp` vía bits ordenados
/// para poder usar `Ord`.
fn event_order(e: &Event) -> (u64, u64, usize, u8, usize, usize) {
    let (a, b) = e.kind.tiebreak();
    (order_key(e.point.x), order_key(e.point.y), e.lav, e.kind.rank(), a, b)
}

/// Proyección de un `f64` a un `u64` que preserva el orden (el mismo truco que
/// `f64::total_cmp`), para poder derivar `Ord` sobre tuplas.
fn order_key(x: f64) -> u64 {
    let bits = x.to_bits() as i64;
    let mapped = bits ^ (((bits >> 63) as u64 >> 1) as i64);
    (mapped as u64) ^ (1u64 << 63)
}

/// Comprueba que el polígono es SIMPLE.
///
/// Criterio: la distancia mínima entre dos aristas NO adyacentes debe superar
/// `eps`, y dos aristas adyacentes solo pueden tocarse en su vértice común. Se
/// usa distancia y no una cadena de tests de orientación porque los tests de
/// orientación se rompen justo en los casos colineales, que son los que hay que
/// cazar.
fn check_simple(poly: &[Point2<f64>], eps: f64) -> Result<(), SkeletonError> {
    let n = poly.len();
    for i in 0..n {
        let (a1, a2) = (poly[i], poly[(i + 1) % n]);
        for j in (i + 1)..n {
            let (b1, b2) = (poly[j], poly[(j + 1) % n]);
            let adjacent = j == i + 1 || (i == 0 && j == n - 1);
            if adjacent {
                // Solo pueden tocarse en el vértice común: los extremos NO
                // compartidos deben estar lejos de la otra arista. Un vértice
                // de 180° pasa (el extremo no compartido está a la distancia
                // de la arista entera, en el lado opuesto); una púa que se
                // dobla sobre sí misma no pasa, que es lo que se busca.
                let (fa, fb) = if j == i + 1 { (a1, b2) } else { (a2, b1) };
                if point_segment_distance(&fa, &b1, &b2) <= eps
                    || point_segment_distance(&fb, &a1, &a2) <= eps
                {
                    return Err(SkeletonError::NotSimple { a: i, b: j });
                }
            } else if segment_distance(&a1, &a2, &b1, &b2) <= eps {
                return Err(SkeletonError::NotSimple { a: i, b: j });
            }
        }
    }
    Ok(())
}

fn point_segment_distance(p: &Point2<f64>, a: &Point2<f64>, b: &Point2<f64>) -> f64 {
    let d = b - a;
    let l2 = d.norm_squared();
    if l2 == 0.0 {
        return (p - a).norm();
    }
    let t = ((p - a).dot(&d) / l2).clamp(0.0, 1.0);
    (p - (a + d * t)).norm()
}

/// Distancia mínima entre dos segmentos cerrados. 0 si se cortan.
fn segment_distance(
    p1: &Point2<f64>,
    p2: &Point2<f64>,
    q1: &Point2<f64>,
    q2: &Point2<f64>,
) -> f64 {
    let r = p2 - p1;
    let s = q2 - q1;
    let den = cross2(&r, &s);
    if den != 0.0 {
        let pq = q1 - p1;
        let t = cross2(&pq, &s) / den;
        let u = cross2(&pq, &r) / den;
        if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
            return 0.0;
        }
    }
    point_segment_distance(p1, q1, q2)
        .min(point_segment_distance(p2, q1, q2))
        .min(point_segment_distance(q1, p1, p2))
        .min(point_segment_distance(q2, p1, p2))
}
