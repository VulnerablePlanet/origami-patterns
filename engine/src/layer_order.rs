//! Orden de capas de un estado plano-plegado: aproximado SIEMPRE, exacto
//! SOLO en instancias pequeñas y con certificado.
//!
//! # Qué certifica este módulo (y qué NO)
//!
//! Tres piezas con contratos DISTINTOS, y los nombres son el contrato:
//!
//! - [`approximate_layer_order`] — orden del pintor por profundidad media.
//!   Funciona SIEMPRE (cualquier frame, plano o no), no certifica NADA.
//!   Es para render/picking; jamás para afirmar plegabilidad.
//! - [`flat_state_check`] — puerta de PRECONDICIÓN: frame coplanar +
//!   condiciones locales por vértice. Produce el token [`FlatState`], y es
//!   el ÚNICO constructor de ese token. NO decide plano-plegabilidad
//!   global (NP-hard, ver abajo): se llama `flat_state_check` y no
//!   `flat_foldability_check` por la misma razón que `flat_fold` lleva
//!   `local` — un nombre que promete más de lo que certifica es un bug de
//!   diseño (lección de la Fase 4.2).
//! - [`exact_layer_order`] — backtracking sobre las condiciones de
//!   no-cruce. SOLO acepta un [`FlatState`]: el contrato "nunca pases un
//!   frame arbitrario al solver exacto" no es una comprobación en runtime,
//!   es el sistema de tipos (nadie más puede construir el token). Su `Ok`
//!   es un [`LayerCertificate`]. Su tope es [`MAX_FACES_EXACT`], declarado
//!   en el tipo de error — doctrina de `flat_fold::MAX_COUNT_DEGREE` y
//!   `packing::MAX_LEAVES`: colgarse no es "nunca panic".
//! - [`count_valid_layer_orders`] — cuenta TODOS los órdenes válidos
//!   (mismo tope). Existe por lo mismo que
//!   `flat_fold::count_flat_foldable_assignments`: los conteos son lo que
//!   los tests pueden contrastar contra la literatura.
//! - [`enumerate_valid_layer_orders`] — los órdenes en sí (mismo tope y
//!   mismas condiciones). El conteo dice CUÁNTOS plegados admite la
//!   isometría; para leer QUÉ hace cada uno hacen falta los órdenes.
//! - [`induced_assignment`] — la asignación M/V que un orden REALIZA. Es
//!   el puente declarado entre los dos certificados parciales: el
//!   certificado de capas es ciego a M/V (avala la isometría) y el check
//!   local es ciego a las capas (avala la asignación); leer la asignación
//!   inducida por cada orden válido es la única composición honesta de
//!   ambos que este módulo ofrece. La motivó el gadget clause de 5.7b: su
//!   teorema NAE es INVISIBLE para el check local (el estado all-equal
//!   pasa crimp en los tres vértices) y solo se observa aquí.
//!
//! Decidir plano-plegabilidad GLOBAL es NP-hard (Bern & Hayes, "The
//! complexity of flat origami", SODA '96) y el orden de capas hereda esa
//! dureza; ver el triaje de la Fase 5 en `docs/plan.md`. Por eso el exacto
//! tiene tope y el aproximado no certifica.
//!
//! # Las condiciones de no-cruce (Justin)
//!
//! Formalización de Justin (1997) del orden de capas como función λ sobre
//! pares solapados; exposición moderna en Hull & Zakharevich, "Flat
//! origami is Turing complete" (arXiv:2309.07932) y en Demaine &
//! O'Rourke, *Geometric Folding Algorithms*, cap. 11. La implementación de
//! referencia con la que se contrastan los CONTEOS es el solver
//! *flat-folder* de Jason Ku (github.com/origamimagiro/flat-folder):
//! taco-taco 16 asignaciones válidas de 64, taco-tortilla 4 de 8,
//! tortilla-tortilla 2 de 4, transitividad 6 de 8.
//!
//! Una crease interior está PLEGADA en el estado si sus dos caras caen al
//! MISMO lado de su recta en la proyección (taco), y NO PLEGADA si caen a
//! lados opuestos (tortilla: papel continuo que sigue de largo). Se decide
//! por GEOMETRÍA, no por asignación: una M/V a ángulo 0 es tortilla en
//! este estado, y una arista `Flat` de triangulación lo es siempre.
//!
//! Sobre un orden TOTAL de caras (`capa[f] < capa[g]` ⇔ "f debajo de g"),
//! las condiciones se reparten así:
//!
//! - **Consistencia por par y transitividad**: gratis POR REPRESENTACIÓN
//!   (un orden total no tiene ciclos y da un único orden por par).
//! - **"Nadie atraviesa una crease"** (cubre taco-tortilla y los cruces
//!   transversales de taco-taco y tortilla-tortilla): si una cara `c`
//!   solapa el interior del segmento de una crease con caras `(a, b)`,
//!   `c` no puede quedar ESTRICTAMENTE entre `a` y `b` — en el taco
//!   atravesaría el pliegue; en la tortilla atravesaría papel continuo.
//!   Para dos creases plegadas que se CRUZAN, imponer esto en ambos
//!   sentidos equivale a la condición clásica de tacos anidados/disjuntos.
//! - **Taco-taco COLINEAL**: dos creases plegadas que se solapan sobre la
//!   misma recta con sus tacos al MISMO lado: los intervalos de capas de
//!   los dos tacos deben ser anidados o disjuntos (16/64 de flat-folder).
//!   Al lado opuesto no hay interacción. El caso colineal necesita regla
//!   propia porque los interiores de las caras NO cruzan la otra crease
//!   (solo la tocan por el borde) y la regla general no dispara.
//! - **Taco-tortilla COLINEAL**: crease plegada y no plegada solapadas
//!   sobre la misma recta: la cara de la tortilla que queda al lado del
//!   taco no puede quedar entre las dos caras del taco (4/8).
//! - **Tortilla-tortilla COLINEAL**: dos creases no plegadas solapadas
//!   sobre la misma recta: las dos hojas continuas no pueden atravesarse —
//!   el orden relativo de las caras de un mismo lado debe coincidir en
//!   ambos lados (2/4).
//!
//! # Límite declarado de la geometría
//!
//! Los disparadores geométricos usan predicados con el MISMO epsilon con
//! el que se certificó la coplanaridad (punto-en-triángulo estricto, cruce
//! propio, solape colineal). Una crease que atraviesa una cara EXACTAMENTE
//! por uno de sus vértices puede no disparar el cruce propio; el punto
//! medio dentro lo recoge en los casos con solape real de longitud. Es el
//! mismo compromiso epsilon que `collision` declara en su cabecera.

use crate::cp::{CreaseAssignment, CreasePattern, FaceId, VertexId};
use crate::flat_fold::{local_flat_foldability_check, FlatFoldViolation};
use crate::fold_state::FoldFrame;
use nalgebra::{Point2, Point3};
use thiserror::Error;

/// Número máximo de caras que intentan el solver exacto y el contador.
///
/// El backtracking explora hasta `n!` prefijos en el peor caso: 10! ≈ 3.6M
/// es rápido con poda; 12! ya son cientos de millones. Sin tope no da
/// error, se CUELGA (doctrina de `flat_fold::MAX_COUNT_DEGREE` y
/// `packing::MAX_LEAVES`: el límite se declara en el tipo, no se esconde).
pub const MAX_FACES_EXACT: usize = 10;

/// Token que certifica: "este frame es un ESTADO PLANO utilizable" — todas
/// las posiciones finitas y coplanares (banda `tolerance`) y todos los
/// vértices interiores pasan las condiciones locales de plano-plegabilidad.
///
/// SOLO [`flat_state_check`] lo construye (campos privados a propósito):
/// que [`exact_layer_order`] lo exija es el contrato en el sistema de
/// tipos. NO certifica plano-plegabilidad global — el certificado global,
/// si existe, EMERGE de que el solver exacto encuentre un orden válido.
#[derive(Debug, Clone)]
pub struct FlatState {
    /// Proyección 2D de cada vértice sobre el plano del frame (mismo orden
    /// que `CreasePattern::vertices`). Toda la geometría del solver exacto
    /// se hace sobre esta proyección: el eje normal ya no informa nada.
    positions_2d: Vec<Point2<f64>>,
    /// Tolerancia con la que se certificó la coplanaridad; el solver la
    /// reutiliza como epsilon geométrico (misma escala, misma promesa).
    tolerance: f64,
}

/// Orden del pintor: caras de atrás hacia delante por profundidad media.
///
/// NO es un certificado y el nombre no deja fingir que lo sea: dos caras
/// pueden solaparse con este orden violando taco-taco y esta función no lo
/// sabrá nunca. Es el orden correcto para pintar/picking mientras el frame
/// se mueve; nada más.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApproximateLayerOrder {
    /// `face_order[0]` es la cara más al fondo (menor profundidad media a
    /// lo largo de la normal media del frame).
    pub face_order: Vec<FaceId>,
}

/// Orden total de capas que satisface las condiciones de no-cruce sobre
/// TODOS los pares/tríos/cuartetos de caras implicados del estado plano.
///
/// Solo lo emite [`exact_layer_order`] al TERMINAR con éxito: existir es
/// la prueba. `layer_of_face[f] = k` significa "la cara `f` ocupa la capa
/// `k`", con 0 la capa de abajo; las capas son una permutación de
/// `0..n_caras`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayerCertificate {
    pub layer_of_face: Vec<usize>,
}

#[derive(Debug, Error)]
pub enum LayerOrderError {
    /// El solver exacto no se intenta por encima de [`MAX_FACES_EXACT`].
    #[error("demasiadas caras para el solver exacto: {count} > {limit}")]
    TooManyFaces { count: usize, limit: usize },
    /// El frame no es un estado plano: posiciones no finitas, fuera de la
    /// banda de coplanaridad, o el número de posiciones no cuadra con el CP.
    #[error("el frame no es un estado plano: {reason:?}")]
    NotFlatState { reason: NotFlatReason },
    /// Algún vértice interior no pasa las condiciones locales de
    /// plano-plegabilidad (las violaciones explican cuáles y por qué).
    #[error("condiciones locales de plano-plegabilidad violadas en {} vértice(s)", .0.len())]
    LocalConditions(Vec<FlatFoldViolation>),
    /// El backtracking agotó TODOS los órdenes sin satisfacer las
    /// condiciones de no-cruce: este estado plano no admite orden de capas
    /// con la geometría dada. No es un fallo del solver: es el veredicto.
    #[error("ningún orden de capas satisface las condiciones de no-cruce")]
    NoValidOrder,
    /// El certificado no es de este CP: `layer_of_face` no cuadra con el
    /// número de caras. Un certificado del CP correcto pero de OTRO estado
    /// plano no es detectable — el contrato de [`induced_assignment`] lo
    /// declara.
    #[error("certificado de otro CP: {layers} capas para {faces} caras")]
    CertificateMismatch { layers: usize, faces: usize },
}

/// Por qué el frame no es un estado plano. Datos para EXPLICAR, no un
/// booleano (la convención de `KawasakiViolation`/`MaekawaViolation`).
#[derive(Debug, Clone, PartialEq)]
pub enum NotFlatReason {
    /// `positions.len() != vertices.len()`: el frame no es de este CP.
    PositionCountMismatch { positions: usize, vertices: usize },
    /// Alguna posición tiene una coordenada no finita.
    NonFinitePosition { vertex: VertexId },
    /// Menos de 3 vértices no colineales: no hay plano que ajustar.
    DegenerateGeometry,
    /// Un vértice se sale de la banda de coplanaridad.
    NotCoplanar { vertex: VertexId, distance: f64 },
}

// ===========================================================================
// Aproximado: orden del pintor
// ===========================================================================

/// Ordena las caras de atrás hacia delante por profundidad media a lo largo
/// de la normal media de las caras del frame.
///
/// SIEMPRE devuelve un orden (frames no planos, en pleno plegado, incluso
/// geometría degenerada): profundidades no finitas van al fondo, empates
/// se rompen por `FaceId` — salida determinista, función solo del frame.
/// NO certifica nada; ver el doc del módulo.
pub fn approximate_layer_order(cp: &CreasePattern, frame: &FoldFrame) -> ApproximateLayerOrder {
    let axis = mean_face_normal(cp, frame);
    let depth_of = |face: &crate::cp::Face| -> f64 {
        let mut acc = 0.0;
        let mut n = 0usize;
        for &v in &face.vertices {
            if let Some(p) = frame.positions.get(v) {
                acc += axis.0 * p.x + axis.1 * p.y + axis.2 * p.z;
                n += 1;
            }
        }
        if n == 0 {
            f64::NEG_INFINITY
        } else {
            acc / n as f64
        }
    };
    let mut order: Vec<(f64, FaceId)> = cp
        .faces
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let d = depth_of(f);
            // No finito → al fondo: el orden queda definido para CUALQUIER frame.
            (if d.is_finite() { d } else { f64::NEG_INFINITY }, i)
        })
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    ApproximateLayerOrder {
        face_order: order.into_iter().map(|(_, i)| i).collect(),
    }
}

/// Normal media de las caras (suma de normales de Newell por cara, sin
/// normalizar por cara: las caras grandes pesan más, que es lo que quiere
/// una dirección de "profundidad" estable). Si todo degenera, +Z.
fn mean_face_normal(cp: &CreasePattern, frame: &FoldFrame) -> (f64, f64, f64) {
    let mut acc = (0.0f64, 0.0f64, 0.0f64);
    for face in &cp.faces {
        let vs = &face.vertices;
        if vs.len() < 3 || vs.iter().any(|&v| v >= frame.positions.len()) {
            continue;
        }
        // Normal de Newell: robusta para polígonos casi planos.
        let mut n = (0.0f64, 0.0f64, 0.0f64);
        for i in 0..vs.len() {
            let a = &frame.positions[vs[i]];
            let b = &frame.positions[vs[(i + 1) % vs.len()]];
            n.0 += (a.y - b.y) * (a.z + b.z);
            n.1 += (a.z - b.z) * (a.x + b.x);
            n.2 += (a.x - b.x) * (a.y + b.y);
        }
        if n.0.is_finite() && n.1.is_finite() && n.2.is_finite() {
            acc.0 += n.0;
            acc.1 += n.1;
            acc.2 += n.2;
        }
    }
    let len = (acc.0 * acc.0 + acc.1 * acc.1 + acc.2 * acc.2).sqrt();
    if len.is_finite() && len > 0.0 {
        (acc.0 / len, acc.1 / len, acc.2 / len)
    } else {
        (0.0, 0.0, 1.0)
    }
}

// ===========================================================================
// Puerta: flat_state_check
// ===========================================================================

/// Certifica que `frame` es un ESTADO PLANO utilizable y produce el token
/// [`FlatState`] — el único camino hacia [`exact_layer_order`].
///
/// Comprueba, en este orden (primer fallo gana, explicado en el error):
/// 1. `positions` cuadra con los vértices del CP y todo es finito.
/// 2. Coplanaridad: ajusta un plano (centroide + mejor normal por pares) y
///    exige distancia `≤ tolerance` para TODOS los vértices.
/// 3. Condiciones LOCALES por vértice ([`local_flat_foldability_check`],
///    con la misma `tolerance` angular que usa el resto del engine).
///
/// Lo que NO comprueba, a propósito: plano-plegabilidad GLOBAL (NP-hard).
/// El token dice "tiene sentido preguntarse por capas", no "pliega plano".
pub fn flat_state_check(
    cp: &CreasePattern,
    frame: &FoldFrame,
    tolerance: f64,
) -> Result<FlatState, LayerOrderError> {
    if frame.positions.len() != cp.vertices.len() {
        return Err(LayerOrderError::NotFlatState {
            reason: NotFlatReason::PositionCountMismatch {
                positions: frame.positions.len(),
                vertices: cp.vertices.len(),
            },
        });
    }
    for (v, p) in frame.positions.iter().enumerate() {
        if !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
            return Err(LayerOrderError::NotFlatState {
                reason: NotFlatReason::NonFinitePosition { vertex: v },
            });
        }
    }
    let (origin, normal) = fit_plane(&frame.positions).ok_or(LayerOrderError::NotFlatState {
        reason: NotFlatReason::DegenerateGeometry,
    })?;
    for (v, p) in frame.positions.iter().enumerate() {
        let d =
            normal.0 * (p.x - origin.x) + normal.1 * (p.y - origin.y) + normal.2 * (p.z - origin.z);
        if d.abs() > tolerance {
            return Err(LayerOrderError::NotFlatState {
                reason: NotFlatReason::NotCoplanar {
                    vertex: v,
                    distance: d.abs(),
                },
            });
        }
    }
    local_flat_foldability_check(cp, tolerance).map_err(LayerOrderError::LocalConditions)?;

    // Base ortonormal del plano (el eje canónico menos alineado con la
    // normal, ortogonalizado): la proyección 2D es la geometría del solver.
    let u = plane_basis_u(normal);
    let w = cross(normal, u);
    let positions_2d = frame
        .positions
        .iter()
        .map(|p| {
            let d = (p.x - origin.x, p.y - origin.y, p.z - origin.z);
            Point2::new(dot(u, d), dot(w, d))
        })
        .collect();
    Ok(FlatState {
        positions_2d,
        tolerance,
    })
}

/// Plano por centroide + la normal de mayor módulo entre todos los pares de
/// diferencias al centroide: `None` si los puntos no definen plano (menos
/// de 3, o todos colineales). O(n²), como el resto de predicados por pares
/// del engine: escala de editor, no de malla masiva.
fn fit_plane(points: &[Point3<f64>]) -> Option<(Point3<f64>, (f64, f64, f64))> {
    if points.len() < 3 {
        return None;
    }
    let n = points.len() as f64;
    let mut c = (0.0, 0.0, 0.0);
    for p in points {
        c.0 += p.x;
        c.1 += p.y;
        c.2 += p.z;
    }
    let centroid = Point3::new(c.0 / n, c.1 / n, c.2 / n);
    let mut best = (0.0, 0.0, 0.0);
    let mut best_len = 0.0f64;
    for i in 0..points.len() {
        for j in (i + 1)..points.len() {
            let a = points[i] - centroid;
            let b = points[j] - centroid;
            let cr = (
                a.y * b.z - a.z * b.y,
                a.z * b.x - a.x * b.z,
                a.x * b.y - a.y * b.x,
            );
            let l = (cr.0 * cr.0 + cr.1 * cr.1 + cr.2 * cr.2).sqrt();
            if l > best_len {
                best_len = l;
                best = cr;
            }
        }
    }
    if best_len == 0.0 {
        return None;
    }
    Some((
        centroid,
        (best.0 / best_len, best.1 / best_len, best.2 / best_len),
    ))
}

fn plane_basis_u(n: (f64, f64, f64)) -> (f64, f64, f64) {
    // Eje canónico menos alineado con la normal, ortogonalizado contra ella.
    let (ax, ay, az) = (n.0.abs(), n.1.abs(), n.2.abs());
    let e = if ax <= ay && ax <= az {
        (1.0, 0.0, 0.0)
    } else if ay <= az {
        (0.0, 1.0, 0.0)
    } else {
        (0.0, 0.0, 1.0)
    };
    let d = dot(n, e);
    let u = (e.0 - d * n.0, e.1 - d * n.1, e.2 - d * n.2);
    let l = (u.0 * u.0 + u.1 * u.1 + u.2 * u.2).sqrt();
    (u.0 / l, u.1 / l, u.2 / l)
}

fn dot(a: (f64, f64, f64), b: (f64, f64, f64)) -> f64 {
    a.0 * b.0 + a.1 * b.1 + a.2 * b.2
}

fn cross(a: (f64, f64, f64), b: (f64, f64, f64)) -> (f64, f64, f64) {
    (
        a.1 * b.2 - a.2 * b.1,
        a.2 * b.0 - a.0 * b.2,
        a.0 * b.1 - a.1 * b.0,
    )
}

// ===========================================================================
// Exacto: backtracking sobre las condiciones de no-cruce
// ===========================================================================

/// Busca un orden total de capas que satisfaga las condiciones de no-cruce
/// (ver el doc del módulo) sobre el estado plano certificado por `flat`.
///
/// `Ok(cert)` ⇒ el orden devuelto satisface TODAS las condiciones sobre
/// todas las instancias que la geometría dispara. `Err(NoValidOrder)` ⇒ se
/// agotaron TODOS los órdenes: es un veredicto, no un fallo. Determinista:
/// devuelve el primer orden válido en orden lexicográfico de `FaceId` por
/// capa (de abajo hacia arriba).
pub fn exact_layer_order(
    cp: &CreasePattern,
    flat: &FlatState,
) -> Result<LayerCertificate, LayerOrderError> {
    let n = cp.faces.len();
    if n > MAX_FACES_EXACT {
        return Err(LayerOrderError::TooManyFaces {
            count: n,
            limit: MAX_FACES_EXACT,
        });
    }
    if n == 0 {
        return Ok(LayerCertificate {
            layer_of_face: Vec::new(),
        });
    }
    let geometry = ConstraintSet::build(cp, flat);
    let mut stack: Vec<FaceId> = Vec::with_capacity(n);
    let mut used = vec![false; n];
    if find_order(&geometry, &mut stack, &mut used, n) {
        let mut layer_of_face = vec![0usize; n];
        for (layer, &f) in stack.iter().enumerate() {
            layer_of_face[f] = layer;
        }
        Ok(LayerCertificate { layer_of_face })
    } else {
        Err(LayerOrderError::NoValidOrder)
    }
}

/// Cuenta TODOS los órdenes totales de capas válidos del estado plano.
///
/// Mismo tope y misma semántica de condiciones que [`exact_layer_order`].
/// `Ok(0)` es el mismo veredicto que `NoValidOrder` allí, en forma de
/// número. Es la API que permite contrastar contra conteos publicados
/// (flat-folder), igual que `count_flat_foldable_assignments` en 5.1.
pub fn count_valid_layer_orders(
    cp: &CreasePattern,
    flat: &FlatState,
) -> Result<usize, LayerOrderError> {
    let n = cp.faces.len();
    if n > MAX_FACES_EXACT {
        return Err(LayerOrderError::TooManyFaces {
            count: n,
            limit: MAX_FACES_EXACT,
        });
    }
    if n == 0 {
        return Ok(1);
    }
    let geometry = ConstraintSet::build(cp, flat);
    let mut stack: Vec<FaceId> = Vec::with_capacity(n);
    let mut used = vec![false; n];
    Ok(count_orders(&geometry, &mut stack, &mut used, n))
}

/// Enumera TODOS los órdenes totales de capas válidos del estado plano.
///
/// Mismo tope y mismas condiciones que [`count_valid_layer_orders`] (la
/// longitud del resultado ES ese conteo); recorre el mismo árbol podado,
/// así que el coste en tiempo es el del contador y la memoria queda
/// acotada por `count · n_caras` (con el tope de caras declarado). El
/// orden de la lista es determinista: lexicográfico por `FaceId` de abajo
/// hacia arriba, con el testigo de [`exact_layer_order`] siempre primero.
///
/// El conjunto es cerrado bajo inversión (leer el modelo desde el otro
/// lado del papel también es un plegado); la asignación inducida del orden
/// invertido es la negación M↔V — ver [`induced_assignment`].
pub fn enumerate_valid_layer_orders(
    cp: &CreasePattern,
    flat: &FlatState,
) -> Result<Vec<LayerCertificate>, LayerOrderError> {
    let n = cp.faces.len();
    if n > MAX_FACES_EXACT {
        return Err(LayerOrderError::TooManyFaces {
            count: n,
            limit: MAX_FACES_EXACT,
        });
    }
    if n == 0 {
        return Ok(vec![LayerCertificate {
            layer_of_face: Vec::new(),
        }]);
    }
    let geometry = ConstraintSet::build(cp, flat);
    let mut stack: Vec<FaceId> = Vec::with_capacity(n);
    let mut used = vec![false; n];
    let mut out = Vec::new();
    collect_orders(&geometry, &mut stack, &mut used, n, &mut out);
    Ok(out)
}

/// Asignación M/V INDUCIDA por un orden de capas sobre un estado plano.
///
/// El puente entre los dos certificados parciales de la fase: el
/// certificado de capas avala la ISOMETRÍA y es ciego a M/V; el check
/// local avala la asignación y es ciego a las capas. Esta función lee del
/// orden la única asignación que ese plegado realiza físicamente: una
/// crease plegada (taco) es VALLE si su cara boca arriba (la que conserva
/// la orientación CCW en la proyección del estado) queda DEBAJO de la
/// otra, y MONTAÑA si queda encima. "Arriba" es el lado positivo del plano
/// que ajustó [`flat_state_check`]: mirar el modelo desde el otro lado
/// invierte el orden Y niega la asignación a la vez — solo la pareja
/// {asignación, negación} es intrínseca, igual que en el papel real.
///
/// Salida posicional con `cp.creases`. `Border` queda `Border`. Queda
/// `Flat` lo que este estado NO pliega: crease con las dos caras a lados
/// opuestos de su recta (tortilla — una M/V a ángulo 0 cae aquí),
/// degenerada en la proyección (sin área que leer) o sin exactamente dos
/// caras adyacentes; fingir una M/V ahí sería mentir.
///
/// El único error detectable es un certificado de otro CP (longitud). Un
/// certificado del CP correcto pero inválido para ESTE estado produce una
/// lectura consistente pero sin significado físico: la función confía en
/// que el certificado venga de [`exact_layer_order`] o de
/// [`enumerate_valid_layer_orders`] sobre el mismo estado.
pub fn induced_assignment(
    cp: &CreasePattern,
    flat: &FlatState,
    cert: &LayerCertificate,
) -> Result<Vec<CreaseAssignment>, LayerOrderError> {
    if cert.layer_of_face.len() != cp.faces.len() {
        return Err(LayerOrderError::CertificateMismatch {
            layers: cert.layer_of_face.len(),
            faces: cp.faces.len(),
        });
    }
    let eps = flat.tolerance;
    let induced = cp
        .creases
        .iter()
        .map(|crease| {
            if crease.assignment == CreaseAssignment::Border {
                return CreaseAssignment::Border;
            }
            let adjacent = faces_adjacent_to_edge(cp, crease.v0, crease.v1);
            let [a, b] = adjacent[..] else {
                return CreaseAssignment::Flat;
            };
            let s0 = flat.positions_2d[crease.v0];
            let s1 = flat.positions_2d[crease.v1];
            let da = dominant_side(cp, flat, a, &s0, &s1);
            let db = dominant_side(cp, flat, b, &s0, &s1);
            if da.abs() <= eps || db.abs() <= eps || da.signum() != db.signum() {
                return CreaseAssignment::Flat;
            }
            let (oa, ob) = (
                folded_signed_area(cp, flat, a),
                folded_signed_area(cp, flat, b),
            );
            if oa == 0.0 || ob == 0.0 || oa.signum() == ob.signum() {
                // Dos caras del mismo lado de la crease con la MISMA
                // orientación no salen de ninguna reflexión: geometría que
                // un estado plano de verdad no produce.
                return CreaseAssignment::Flat;
            }
            let (up, down) = if oa > 0.0 { (a, b) } else { (b, a) };
            if cert.layer_of_face[up] < cert.layer_of_face[down] {
                CreaseAssignment::Valley
            } else {
                CreaseAssignment::Mountain
            }
        })
        .collect();
    Ok(induced)
}

/// Área con signo del polígono de la cara en la proyección del estado:
/// positiva = conserva la orientación CCW del CP (cara boca arriba en la
/// proyección), negativa = la cara quedó volteada por un número impar de
/// reflexiones.
fn folded_signed_area(cp: &CreasePattern, flat: &FlatState, face: FaceId) -> f64 {
    let vs = &cp.faces[face].vertices;
    let mut acc = 0.0;
    for k in 0..vs.len() {
        let a = flat.positions_2d[vs[k]];
        let b = flat.positions_2d[vs[(k + 1) % vs.len()]];
        acc += a.x * b.y - a.y * b.x;
    }
    acc / 2.0
}

/// Caras que tienen el segmento `v0`-`v1` como arista (en cualquier
/// sentido). Criterio compartido por [`ConstraintSet::build`] y
/// [`induced_assignment`]: la adyacencia es del CP, no del estado.
fn faces_adjacent_to_edge(cp: &CreasePattern, v0: VertexId, v1: VertexId) -> Vec<FaceId> {
    let mut adjacent = Vec::new();
    for (fi, face) in cp.faces.iter().enumerate() {
        let vs = &face.vertices;
        let has_edge = (0..vs.len()).any(|k| {
            let a = vs[k];
            let b = vs[(k + 1) % vs.len()];
            (a == v0 && b == v1) || (a == v1 && b == v0)
        });
        if has_edge {
            adjacent.push(fi);
        }
    }
    adjacent
}

/// Lado de la cara respecto de la recta orientada `s0 → s1` en la
/// proyección: el voto lo da su vértice de mayor |distancia con signo|
/// (los vértices sobre la crease no votan). |resultado| ≤ eps ⇒ la cara es
/// degenerada respecto de esa recta.
fn dominant_side(
    cp: &CreasePattern,
    flat: &FlatState,
    face: FaceId,
    s0: &Point2<f64>,
    s1: &Point2<f64>,
) -> f64 {
    let mut best = 0.0f64;
    for &v in &cp.faces[face].vertices {
        let d = orient2(s0, s1, &flat.positions_2d[v]);
        if d.abs() > best.abs() {
            best = d;
        }
    }
    best
}

fn find_order(g: &ConstraintSet, stack: &mut Vec<FaceId>, used: &mut [bool], n: usize) -> bool {
    if stack.len() == n {
        return true;
    }
    for f in 0..n {
        if used[f] {
            continue;
        }
        stack.push(f);
        used[f] = true;
        if prefix_consistent(g, stack) && find_order(g, stack, used, n) {
            return true;
        }
        used[f] = false;
        stack.pop();
    }
    false
}

fn count_orders(g: &ConstraintSet, stack: &mut Vec<FaceId>, used: &mut [bool], n: usize) -> usize {
    if stack.len() == n {
        return 1;
    }
    let mut total = 0usize;
    for f in 0..n {
        if used[f] {
            continue;
        }
        stack.push(f);
        used[f] = true;
        if prefix_consistent(g, stack) {
            total += count_orders(g, stack, used, n);
        }
        used[f] = false;
        stack.pop();
    }
    total
}

fn collect_orders(
    g: &ConstraintSet,
    stack: &mut Vec<FaceId>,
    used: &mut [bool],
    n: usize,
    out: &mut Vec<LayerCertificate>,
) {
    if stack.len() == n {
        let mut layer_of_face = vec![0usize; n];
        for (layer, &f) in stack.iter().enumerate() {
            layer_of_face[f] = layer;
        }
        out.push(LayerCertificate { layer_of_face });
        return;
    }
    for f in 0..n {
        if used[f] {
            continue;
        }
        stack.push(f);
        used[f] = true;
        if prefix_consistent(g, stack) {
            collect_orders(g, stack, used, n, out);
        }
        used[f] = false;
        stack.pop();
    }
}

/// Comprueba las condiciones que la ÚLTIMA cara colocada puede haber roto.
/// Solo evalúa instancias que la involucran y cuyas caras ya están todas
/// colocadas: las demás se comprobarán al colocar su última cara
/// (invariante del prefijo; las condiciones solo dependen de posiciones
/// RELATIVAS de caras colocadas, así que la poda es segura).
fn prefix_consistent(g: &ConstraintSet, stack: &[FaceId]) -> bool {
    // Prefijo vacío: nada colocado, nada que violar (y sin panic posible).
    let Some(&last) = stack.last() else {
        return true;
    };
    let pos_of = |f: FaceId| stack.iter().position(|&x| x == f);

    // "Nadie atraviesa una crease": c fuera del intervalo abierto (a, b).
    for &(a, b, c) in &g.not_between {
        if a != last && b != last && c != last {
            continue;
        }
        let (Some(pa), Some(pb), Some(pc)) = (pos_of(a), pos_of(b), pos_of(c)) else {
            continue;
        };
        let (lo, hi) = (pa.min(pb), pa.max(pb));
        if lo < pc && pc < hi {
            return false;
        }
    }
    // Taco-taco colineal mismo lado: intervalos anidados o disjuntos.
    for &(a1, b1, a2, b2) in &g.taco_taco {
        if a1 != last && b1 != last && a2 != last && b2 != last {
            continue;
        }
        let (Some(p1), Some(q1), Some(p2), Some(q2)) =
            (pos_of(a1), pos_of(b1), pos_of(a2), pos_of(b2))
        else {
            continue;
        };
        let (lo1, hi1) = (p1.min(q1), p1.max(q1));
        let (lo2, hi2) = (p2.min(q2), p2.max(q2));
        let disjoint = hi1 < lo2 || hi2 < lo1;
        let nested = (lo1 < lo2 && hi2 < hi1) || (lo2 < lo1 && hi1 < hi2);
        if !(disjoint || nested) {
            return false;
        }
    }
    // Tortilla-tortilla colineal: (f_plus vs g_plus) y (f_minus vs g_minus)
    // deben ordenar IGUAL — las hojas continuas no se atraviesan.
    for &(fp, gp, fm, gm) in &g.tortilla_tortilla {
        if fp != last && gp != last && fm != last && gm != last {
            continue;
        }
        let (Some(pfp), Some(pgp), Some(pfm), Some(pgm)) =
            (pos_of(fp), pos_of(gp), pos_of(fm), pos_of(gm))
        else {
            continue;
        };
        if (pfp < pgp) != (pfm < pgm) {
            return false;
        }
    }
    true
}

/// Crease interior clasificada por la geometría del estado plano.
struct StateCrease {
    /// Índice de la crease en `cp.creases`.
    crease: usize,
    /// Cara al lado POSITIVO de la recta orientada `v0 → v1` (proyección).
    face_plus: FaceId,
    /// Cara al lado negativo.
    face_minus: FaceId,
    /// `true` = plegada (ambas caras al mismo lado: taco). En ese caso
    /// `face_plus`/`face_minus` son simplemente las dos caras del taco.
    folded: bool,
}

/// Instancias de condición precalculadas UNA vez antes del backtracking.
struct ConstraintSet {
    /// (a, b, c): la cara c solapa el interior del segmento de una crease
    /// de caras (a, b) — c no puede quedar estrictamente entre a y b.
    not_between: Vec<(FaceId, FaceId, FaceId)>,
    /// (a1, b1, a2, b2): tacos colineales al mismo lado — intervalos de
    /// capas anidados o disjuntos.
    taco_taco: Vec<(FaceId, FaceId, FaceId, FaceId)>,
    /// (f_plus, g_plus, f_minus, g_minus): hojas continuas colineales —
    /// mismo orden relativo a ambos lados de la recta común.
    tortilla_tortilla: Vec<(FaceId, FaceId, FaceId, FaceId)>,
}

impl ConstraintSet {
    fn build(cp: &CreasePattern, flat: &FlatState) -> Self {
        let eps = flat.tolerance;

        // Polígono plegado por cara (la triangulación en abanico se hace
        // DENTRO del test de solape: testear triángulos sueltos dejaba
        // ciegos los segmentos sobre la costura del abanico — el bug que
        // destapó el gadget split de 5.7b).
        let face_polys: Vec<Vec<Point2<f64>>> = cp
            .faces
            .iter()
            .map(|face| {
                face.vertices
                    .iter()
                    .map(|&v| flat.positions_2d[v])
                    .collect()
            })
            .collect();

        // Clasificación de cada crease interior POR GEOMETRÍA del estado
        // (no por asignación): mismo lado de su recta → plegada (taco);
        // lados opuestos → no plegada (tortilla). Una M/V a ángulo 0 es
        // tortilla en ESTE estado; `Flat` de triangulación, siempre. El
        // lado de una cara lo decide su vértice de mayor |distancia con
        // signo| a la recta (los vértices sobre la crease no votan);
        // todo |d| ≤ eps → degenerada, se ignora (sin área no hay
        // condición que imponer).
        let mut state_creases: Vec<StateCrease> = Vec::new();
        for (ci, crease) in cp.creases.iter().enumerate() {
            if crease.assignment == CreaseAssignment::Border {
                continue;
            }
            let adjacent = faces_adjacent_to_edge(cp, crease.v0, crease.v1);
            if adjacent.len() != 2 {
                continue;
            }
            let s0 = flat.positions_2d[crease.v0];
            let s1 = flat.positions_2d[crease.v1];
            let da = dominant_side(cp, flat, adjacent[0], &s0, &s1);
            let db = dominant_side(cp, flat, adjacent[1], &s0, &s1);
            if da.abs() <= eps || db.abs() <= eps {
                continue;
            }
            let folded = da.signum() == db.signum();
            let (face_plus, face_minus) = if folded {
                // En un taco los dos están al mismo lado; el orden aquí es
                // solo determinista (menor FaceId primero), no significa lado.
                (adjacent[0].min(adjacent[1]), adjacent[0].max(adjacent[1]))
            } else if da > 0.0 {
                (adjacent[0], adjacent[1])
            } else {
                (adjacent[1], adjacent[0])
            };
            state_creases.push(StateCrease {
                crease: ci,
                face_plus,
                face_minus,
                folded,
            });
        }

        // Regla general: cara c cuyo interior solapa el segmento de una
        // crease (cruce propio o punto medio dentro) → c no entre (a, b).
        // Cubre taco-tortilla transversal y, aplicada en ambos sentidos,
        // los cruces transversales taco-taco y tortilla-tortilla.
        let mut not_between = Vec::new();
        for sc in &state_creases {
            let s0 = flat.positions_2d[cp.creases[sc.crease].v0];
            let s1 = flat.positions_2d[cp.creases[sc.crease].v1];
            for (c, poly) in face_polys.iter().enumerate() {
                if c == sc.face_plus || c == sc.face_minus {
                    continue;
                }
                if segment_overlaps_face(&s0, &s1, poly, eps) {
                    not_between.push((sc.face_plus, sc.face_minus, c));
                }
            }
        }

        // Casos COLINEALES entre pares de creases (los interiores no cruzan
        // la otra recta; la regla general no dispara y hace falta la regla
        // propia de cada pareja — ver doc del módulo).
        let mut taco_taco = Vec::new();
        let mut tortilla_tortilla = Vec::new();
        for i in 0..state_creases.len() {
            for j in (i + 1)..state_creases.len() {
                let (a, b) = (&state_creases[i], &state_creases[j]);
                let p0 = flat.positions_2d[cp.creases[a.crease].v0];
                let p1 = flat.positions_2d[cp.creases[a.crease].v1];
                let q0 = flat.positions_2d[cp.creases[b.crease].v0];
                let q1 = flat.positions_2d[cp.creases[b.crease].v1];
                if !segments_colinear_overlap(&p0, &p1, &q0, &q1, eps) {
                    continue;
                }
                match (a.folded, b.folded) {
                    (true, true) => {
                        // Mismo lado → tacos anidados o disjuntos. Lado del
                        // taco: signo de cualquiera de sus caras respecto a
                        // la recta común (la de `a`).
                        let sa = dominant_side(cp, flat, a.face_plus, &p0, &p1);
                        let sb = dominant_side(cp, flat, b.face_plus, &p0, &p1);
                        if sa.signum() == sb.signum() {
                            taco_taco.push((a.face_plus, a.face_minus, b.face_plus, b.face_minus));
                        }
                        // Lados opuestos: se pliegan alejándose; sin condición.
                    }
                    (true, false) | (false, true) => {
                        // La cara de la tortilla al lado del taco no puede
                        // quedar entre las dos caras del taco.
                        let (taco, tort) = if a.folded { (a, b) } else { (b, a) };
                        let taco_side = dominant_side(cp, flat, taco.face_plus, &p0, &p1);
                        let tort_face_on_taco_side =
                            if dominant_side(cp, flat, tort.face_plus, &p0, &p1).signum()
                                == taco_side.signum()
                            {
                                tort.face_plus
                            } else {
                                tort.face_minus
                            };
                        not_between.push((taco.face_plus, taco.face_minus, tort_face_on_taco_side));
                    }
                    (false, false) => {
                        // Hojas continuas: emparejar por lado RESPECTO A LA
                        // MISMA recta orientada (la de `a`).
                        let (bp, bm) = if dominant_side(cp, flat, b.face_plus, &p0, &p1) > 0.0 {
                            (b.face_plus, b.face_minus)
                        } else {
                            (b.face_minus, b.face_plus)
                        };
                        tortilla_tortilla.push((a.face_plus, bp, a.face_minus, bm));
                    }
                }
            }
        }
        ConstraintSet {
            not_between,
            taco_taco,
            tortilla_tortilla,
        }
    }
}

/// ¿El segmento (s0, s1) atraviesa el INTERIOR del polígono de la cara?
///
/// Algoritmo por CORTES, no por muestreo ingenuo: se recogen los
/// parámetros `t` donde el segmento cruza la recta de alguna arista del
/// polígono (o donde un vértice del polígono cae sobre el segmento, que
/// cubre los tramos colineales), se ordena, y se testea el punto medio de
/// cada subtramo con longitud real contra el polígono. Historia: la
/// versión anterior testeaba "punto medio estrictamente dentro de algún
/// TRIÁNGULO del abanico o cruce propio con sus aristas", y tenía dos
/// puntos ciegos que el gadget split de 5.7b destapó — (1) un segmento
/// COLINEAL con la costura del abanico está dentro del polígono pero no
/// es estrictamente interior a ningún triángulo; (2) un segmento con un
/// extremo estrictamente dentro que sale por un VÉRTICE no produce cruce
/// propio y su punto medio puede caer fuera. Ambos dejaban de generar
/// instancias `not_between` y `count_valid_layer_orders` aceptaba órdenes
/// con papel atravesando papel.
fn segment_overlaps_face(
    s0: &Point2<f64>,
    s1: &Point2<f64>,
    poly: &[Point2<f64>],
    eps: f64,
) -> bool {
    let dx = s1.x - s0.x;
    let dy = s1.y - s0.y;
    let len2 = dx * dx + dy * dy;
    if len2 <= eps * eps {
        return false;
    }
    let n = poly.len();
    let mut ts = vec![0.0f64, 1.0];
    for i in 0..n {
        let a = &poly[i];
        let b = &poly[(i + 1) % n];
        // Cruce del segmento con la RECTA de la arista (si no son ~paralelas).
        let d0 = orient2(a, b, s0);
        let d1 = orient2(a, b, s1);
        if (d0 - d1).abs() > eps {
            let t = d0 / (d0 - d1);
            if t > 0.0 && t < 1.0 {
                ts.push(t);
            }
        }
        // Vértice del polígono sobre la recta del segmento: cubre aristas
        // colineales (los cortes son los extremos de la arista).
        if orient2(s0, s1, a).abs() <= eps {
            let t = ((a.x - s0.x) * dx + (a.y - s0.y) * dy) / len2;
            if t > 0.0 && t < 1.0 {
                ts.push(t);
            }
        }
    }
    ts.sort_by(f64::total_cmp);
    let len = len2.sqrt();
    for w in ts.windows(2) {
        // Subtramos sin longitud real no aportan solape.
        if (w[1] - w[0]) * len <= eps {
            continue;
        }
        let tm = (w[0] + w[1]) / 2.0;
        let mid = Point2::new(s0.x + dx * tm, s0.y + dy * tm);
        if point_in_face_strict(&mid, poly, eps) {
            return true;
        }
    }
    false
}

/// ¿El punto está ESTRICTAMENTE dentro del polígono de la cara?
///
/// Dos condiciones: dentro (no estricto) de algún triángulo del abanico —
/// lo que incluye estar sobre una costura interna, que SÍ es interior del
/// polígono — y a distancia > `eps` de toda arista EXTERIOR. La convención
/// del abanico es la de siempre (cara en estrella desde su primer
/// vértice, como `projection`/`bar_hinge`). Epsilon con dos lecturas
/// declaradas: área para los `orient2`, longitud para la distancia al
/// borde (el mismo compromiso heredado de `collision`).
fn point_in_face_strict(p: &Point2<f64>, poly: &[Point2<f64>], eps: f64) -> bool {
    let n = poly.len();
    let mut inside = false;
    for i in 1..n.saturating_sub(1) {
        let d0 = orient2(&poly[0], &poly[i], p);
        let d1 = orient2(&poly[i], &poly[i + 1], p);
        let d2 = orient2(&poly[i + 1], &poly[0], p);
        if (d0 >= -eps && d1 >= -eps && d2 >= -eps) || (d0 <= eps && d1 <= eps && d2 <= eps) {
            inside = true;
            break;
        }
    }
    if !inside {
        return false;
    }
    for i in 0..n {
        if dist_point_segment(p, &poly[i], &poly[(i + 1) % n]) <= eps {
            return false;
        }
    }
    true
}

/// Distancia del punto al SEGMENTO (no a la recta).
fn dist_point_segment(p: &Point2<f64>, a: &Point2<f64>, b: &Point2<f64>) -> f64 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = a.x + t * dx - p.x;
    let cy = a.y + t * dy - p.y;
    (cx * cx + cy * cy).sqrt()
}

/// ¿Los dos segmentos son COLINEALES y se solapan con longitud > eps?
/// El contacto puntual (extremo compartido) NO cuenta: dos creases que solo
/// se tocan en un vértice no interactúan como pareja colineal.
fn segments_colinear_overlap(
    p0: &Point2<f64>,
    p1: &Point2<f64>,
    q0: &Point2<f64>,
    q1: &Point2<f64>,
    eps: f64,
) -> bool {
    let d = (p1.x - p0.x, p1.y - p0.y);
    let len = (d.0 * d.0 + d.1 * d.1).sqrt();
    if len <= eps {
        return false;
    }
    let dir = (d.0 / len, d.1 / len);
    let off = |p: &Point2<f64>| (p.x - p0.x) * (-dir.1) + (p.y - p0.y) * dir.0;
    if off(q0).abs() > eps || off(q1).abs() > eps {
        return false;
    }
    let along = |p: &Point2<f64>| (p.x - p0.x) * dir.0 + (p.y - p0.y) * dir.1;
    let (b0, b1) = {
        let (x, y) = (along(q0), along(q1));
        (x.min(y), x.max(y))
    };
    len.min(b1) - 0.0f64.max(b0) > eps
}

fn orient2(a: &Point2<f64>, b: &Point2<f64>, c: &Point2<f64>) -> f64 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cp::{Crease, Face, Vertex};
    use crate::fold_state::FoldState;

    /// Pliegue de libro: papel [0,2]×[0,1] con una crease vertical en x=1,
    /// la mitad derecha plegada sobre la izquierda. Sin vértices
    /// interiores: la puerta local es trivial y el fixture aísla el
    /// contrato de capas.
    fn book_fold() -> (CreasePattern, FoldFrame) {
        let v = |x: f64, y: f64| Vertex {
            position: Point2::new(x, y),
            is_boundary: true,
        };
        let vertices = vec![
            v(0.0, 0.0),
            v(1.0, 0.0),
            v(2.0, 0.0),
            v(0.0, 1.0),
            v(1.0, 1.0),
            v(2.0, 1.0),
        ];
        let crease = |v0: usize, v1: usize, assignment: CreaseAssignment| Crease {
            v0,
            v1,
            assignment,
            target_fold_angle: 0.0,
        };
        let mut creases = vec![crease(1, 4, CreaseAssignment::Valley)];
        for (v0, v1) in [(0, 1), (1, 2), (2, 5), (5, 4), (4, 3), (3, 0)] {
            creases.push(crease(v0, v1, CreaseAssignment::Border));
        }
        let faces = vec![
            Face {
                vertices: vec![0, 1, 4, 3],
            },
            Face {
                vertices: vec![1, 2, 5, 4],
            },
        ];
        let fold_angles = creases.iter().map(|_| 0.0).collect();
        // Plegado: la mitad derecha refleja sobre x=1 (x' = 2 - x).
        let folded = [
            (0.0, 0.0),
            (1.0, 0.0),
            (0.0, 0.0),
            (0.0, 1.0),
            (1.0, 1.0),
            (0.0, 1.0),
        ];
        let positions = folded
            .iter()
            .map(|&(x, y)| Point3::new(x, y, 0.0))
            .collect();
        (
            CreasePattern {
                vertices,
                creases,
                faces,
            },
            FoldFrame {
                state: FoldState { fold_angles },
                positions,
            },
        )
    }

    /// La enumeración ES el conteo, con el testigo del solver el primero:
    /// el pliegue de libro admite exactamente los 2 órdenes (f1 encima o
    /// debajo de f0).
    #[test]
    fn enumerate_matches_count_and_contains_witness() {
        let (cp, frame) = book_fold();
        let flat = flat_state_check(&cp, &frame, 1e-9).expect("estado plano");
        let orders = enumerate_valid_layer_orders(&cp, &flat).expect("bajo el tope");
        assert_eq!(
            orders.len(),
            count_valid_layer_orders(&cp, &flat).expect("bajo el tope")
        );
        assert_eq!(orders.len(), 2);
        let witness = exact_layer_order(&cp, &flat).expect("hay orden");
        assert_eq!(orders[0], witness);
    }

    /// El puente orden → asignación: un orden induce el valle (cara boca
    /// arriba debajo), el orden invertido induce la negación (montaña), y
    /// las Border quedan Border. Que la pareja {V, M} aparezca completa es
    /// lo intrínseco; cuál es cuál depende del lado desde el que se mira.
    #[test]
    fn induced_assignment_reads_book_fold_as_valley_and_mountain() {
        let (cp, frame) = book_fold();
        let flat = flat_state_check(&cp, &frame, 1e-9).expect("estado plano");
        let orders = enumerate_valid_layer_orders(&cp, &flat).expect("bajo el tope");
        let induced: Vec<CreaseAssignment> = orders
            .iter()
            .map(|cert| induced_assignment(&cp, &flat, cert).expect("mismo CP")[0])
            .collect();
        let mut sorted = induced.clone();
        sorted.sort_by_key(|a| format!("{a:?}"));
        assert_eq!(
            sorted,
            vec![CreaseAssignment::Mountain, CreaseAssignment::Valley]
        );
        for cert in &orders {
            let full = induced_assignment(&cp, &flat, cert).expect("mismo CP");
            for (crease, assignment) in cp.creases.iter().zip(&full).skip(1) {
                assert_eq!(crease.assignment, CreaseAssignment::Border);
                assert_eq!(*assignment, CreaseAssignment::Border);
            }
        }
    }

    /// Un certificado de otro CP se detecta por longitud; es el ÚNICO caso
    /// detectable y el contrato lo declara.
    #[test]
    fn induced_assignment_rejects_foreign_certificate() {
        let (cp, frame) = book_fold();
        let flat = flat_state_check(&cp, &frame, 1e-9).expect("estado plano");
        let foreign = LayerCertificate {
            layer_of_face: vec![0, 1, 2],
        };
        assert!(matches!(
            induced_assignment(&cp, &flat, &foreign),
            Err(LayerOrderError::CertificateMismatch {
                layers: 3,
                faces: 2
            })
        ));
    }

    /// Regresión del bug destapado por el gadget split (5.7b): un segmento
    /// COLINEAL con la costura del abanico está dentro del polígono, pero
    /// la versión por-triángulos de `segment_overlaps_face` no lo veía y
    /// `count_valid_layer_orders` aceptaba órdenes con papel atravesando
    /// papel. Cuadrado [0,2]² con abanico desde (0,2): costura (0,2)-(2,0).
    #[test]
    fn segment_on_fan_seam_overlaps_face() {
        let poly = vec![
            Point2::new(0.0, 2.0),
            Point2::new(2.0, 2.0),
            Point2::new(2.0, 0.0),
            Point2::new(0.0, 0.0),
        ];
        assert!(segment_overlaps_face(
            &Point2::new(1.5, 0.5),
            &Point2::new(0.5, 1.5),
            &poly,
            1e-9,
        ));
    }

    /// Regresión del segundo punto ciego: extremo del segmento
    /// estrictamente DENTRO de la cara, saliendo por un vértice — sin
    /// cruce propio y con el punto medio global fuera.
    #[test]
    fn segment_from_interior_through_vertex_overlaps_face() {
        let poly = vec![
            Point2::new(0.0, 2.0),
            Point2::new(2.0, 2.0),
            Point2::new(2.0, 0.0),
            Point2::new(0.0, 0.0),
        ];
        assert!(segment_overlaps_face(
            &Point2::new(1.0, 1.0),
            &Point2::new(4.0, 4.0),
            &poly,
            1e-9,
        ));
    }

    /// El contrato negativo sigue en pie: correr POR el borde o por fuera
    /// no es solapar el interior.
    #[test]
    fn segment_along_border_or_outside_does_not_overlap() {
        let poly = vec![
            Point2::new(0.0, 2.0),
            Point2::new(2.0, 2.0),
            Point2::new(2.0, 0.0),
            Point2::new(0.0, 0.0),
        ];
        assert!(!segment_overlaps_face(
            &Point2::new(0.0, 0.0),
            &Point2::new(2.0, 0.0),
            &poly,
            1e-9,
        ));
        assert!(!segment_overlaps_face(
            &Point2::new(3.0, 0.0),
            &Point2::new(3.0, 2.0),
            &poly,
            1e-9,
        ));
    }

    /// Tres instancias cíclicas de "no entre": en cualquier orden de tres
    /// caras alguien queda en medio, así que NINGÚN orden es válido. Es el
    /// camino `NoValidOrder` ejercitado directamente sobre la maquinaria
    /// privada (construir una geometría real globalmente imposible con ≤ 3
    /// caras no se puede: hace falta la contradicción sintética).
    #[test]
    fn cyclic_not_between_has_no_valid_order() {
        let g = ConstraintSet {
            not_between: vec![(0, 1, 2), (1, 2, 0), (2, 0, 1)],
            taco_taco: Vec::new(),
            tortilla_tortilla: Vec::new(),
        };
        let mut stack = Vec::new();
        let mut used = vec![false; 3];
        assert!(!find_order(&g, &mut stack, &mut used, 3));
        let mut stack = Vec::new();
        let mut used = vec![false; 3];
        assert_eq!(count_orders(&g, &mut stack, &mut used, 3), 0);
    }

    /// Oráculo combinatorio del taco-taco: dos tacos de 4 caras admiten
    /// exactamente 16 de los 4! = 24 órdenes (anidados o disjuntos; los
    /// entrelazados caen). El 16 coincide con el conteo del solver
    /// flat-folder para la condición taco-taco.
    #[test]
    fn taco_taco_allows_16_of_24_orders() {
        let g = ConstraintSet {
            not_between: Vec::new(),
            taco_taco: vec![(0, 1, 2, 3)],
            tortilla_tortilla: Vec::new(),
        };
        let mut stack = Vec::new();
        let mut used = vec![false; 4];
        assert_eq!(count_orders(&g, &mut stack, &mut used, 4), 16);
    }

    /// Oráculo del tortilla-tortilla: dos hojas continuas de 4 caras deben
    /// ordenar igual a ambos lados — exactamente la mitad de los órdenes
    /// (12 de 24), el 2-de-4 de flat-folder elevado a órdenes totales.
    #[test]
    fn tortilla_tortilla_allows_half_of_orders() {
        let g = ConstraintSet {
            not_between: Vec::new(),
            taco_taco: Vec::new(),
            tortilla_tortilla: vec![(0, 1, 2, 3)],
        };
        let mut stack = Vec::new();
        let mut used = vec![false; 4];
        assert_eq!(count_orders(&g, &mut stack, &mut used, 4), 12);
    }

    /// Oráculo del taco-tortilla: c fuera del intervalo (a, b) deja 4 de
    /// los 3! = 6 órdenes (el 4-de-8 de flat-folder elevado a órdenes).
    #[test]
    fn not_between_allows_4_of_6_orders() {
        let g = ConstraintSet {
            not_between: vec![(0, 1, 2)],
            taco_taco: Vec::new(),
            tortilla_tortilla: Vec::new(),
        };
        let mut stack = Vec::new();
        let mut used = vec![false; 3];
        assert_eq!(count_orders(&g, &mut stack, &mut used, 3), 4);
    }
}
