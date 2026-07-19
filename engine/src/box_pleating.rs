//! Certificador de CLASE box pleating: vértices en rejilla y creases a
//! múltiplos de 45°.
//!
//! # Qué certifica este módulo (y qué NO)
//!
//! `Ok(())` de [`box_pleating_check`] certifica EXACTAMENTE esto: todos los
//! vértices caen en la rejilla de paso `pitch` y toda crease es horizontal,
//! vertical o diagonal a 45°. Es un predicado SINTÁCTICO de pertenencia a
//! la clase, barato y decidible sin teoría.
//!
//! Lo que NO certifica, y el nombre lo respeta: NADA sobre plegabilidad.
//! Restringir a la rejilla NO hace tratable la plano-plegabilidad global:
//! "Box Pleating is Hard" (Akitaya, Cheung, Demaine, Horiyama, Hull, Ku,
//! Tachi, Uehara — JCDCGG 2015) demuestra que el problema sigue siendo
//! NP-hard DENTRO de esta clase. Por eso no existe aquí ningún
//! `box_pleating_foldable`: la plegabilidad se pregunta donde siempre —
//! `kawasaki`/`maekawa`/`flat_fold` (locales), `validate` (pipeline) y
//! `layer_order` (exacto acotado).
//!
//! # Para qué sirve entonces la clase
//!
//! 1. El editor manual (Fase 4) ya snapea puntos a una rejilla n×n; este
//!    check cierra el lazo DIRECCIONAL: una línea con pendiente 1/2 tiene
//!    extremos en rejilla y aun así NO es box pleating. El editor puede
//!    señalar el trazo exacto que rompe la disciplina.
//! 2. Es el contrato de ENTRADA del diseño generativo sobre rejilla
//!    (5.7b): los gadgets clásicos de box pleating producen CPs de esta
//!    clase por construcción, y este check es el invariante que sus tests
//!    pueden exigir sin conocer el gadget.
//!
//! # Tolerancia: una cifra, dos lecturas (declaradas)
//!
//! `tolerance` se usa en unidades de PAPEL para la rejilla (distancia del
//! vértice al punto de rejilla más cercano) y ADIMENSIONAL para la
//! dirección (seno de la desviación angular: `min(|dx|,|dy|)/len` para
//! ejes, `||dx|−|dy||/len·` para diagonales). Con papel de escala O(1) y
//! el 1e-9 habitual del engine ambas lecturas son coherentes; si algún día
//! el papel deja de ser O(1), separar los dos epsilon es trabajo real, no
//! un ajuste (misma advertencia que `collision` hace con sus predicados).

use crate::cp::{Crease, CreaseAssignment, CreaseId, CreasePattern, Face, Vertex, VertexId};
use crate::fold_state::{FoldFrame, FoldState};
use nalgebra::{Point2, Point3};
use std::f64::consts::PI;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BoxPleatingError {
    /// `pitch` no finito o ≤ 0: no define rejilla.
    #[error("pitch de rejilla inutilizable: {pitch}")]
    InvalidPitch { pitch: f64 },
    /// El CP no pertenece a la clase; las violaciones explican dónde.
    #[error("el CP no pertenece a la clase box pleating: {} violación(es)", .0.len())]
    NotBoxPleated(Vec<BoxPleatingViolation>),
}

/// Violación de pertenencia a la clase. Datos para EXPLICAR, no booleanos
/// (la convención de `KawasakiViolation`/`FlatFoldViolation`): el editor
/// necesita señalar el vértice o el trazo exacto.
///
/// Orden de salida determinista: primero todas las de vértice (ascendente
/// por `VertexId`), después todas las de crease (ascendente por `CreaseId`).
#[derive(Debug, Clone, PartialEq)]
pub enum BoxPleatingViolation {
    /// Posición con coordenada no finita. Se reporta EXPLÍCITO en vez de
    /// dejar que `NaN > tolerance` (que es `false`) apruebe en silencio —
    /// la lección de NaN de la Fase 5.4.
    NonFiniteVertex { vertex: VertexId },
    /// El vértice no cae en la rejilla de paso `pitch`.
    VertexOffGrid {
        vertex: VertexId,
        /// Punto de rejilla más cercano (redondeo por componente).
        nearest: Point2<f64>,
        distance: f64,
    },
    /// Índice de vértice fuera de rango en la crease (CP estructuralmente
    /// roto; `cp::from_json_str` lo habría rechazado, pero aquí no se
    /// asume y no se hace panic).
    CreaseOutOfRange { crease: CreaseId },
    /// Crease de longitud ~0 entre vértices distintos que comparten
    /// posición: sin dirección no hay clase que decidir.
    DegenerateCrease { crease: CreaseId },
    /// La dirección no es horizontal, vertical ni diagonal a 45°.
    CreaseOffAxes {
        crease: CreaseId,
        /// Ángulo de la dirección plegado a [0°, 90°], para el mensaje del
        /// editor ("esta línea va a 26.6°").
        angle_degrees: f64,
    },
}

// ===========================================================================
// 5.7b — Gadget 1 del catálogo: acordeón (pleat strip)
// ===========================================================================

/// Error de construcción del gadget acordeón. El límite va en el tipo,
/// como siempre.
#[derive(Debug, Error)]
pub enum StripGadgetError {
    /// Sin paneles no hay tira.
    #[error("el acordeón necesita al menos 1 panel")]
    NoPanels,
    /// Un panel de anchura 0 no es un panel.
    #[error("panel {index} con anchura 0")]
    ZeroWidthPanel { index: usize },
    /// Altura 0: la tira no tiene papel.
    #[error("altura 0")]
    ZeroHeight,
    /// `pitch` no finito o ≤ 0 (mismo criterio que el check de clase).
    #[error("pitch de rejilla inutilizable: {pitch}")]
    InvalidPitch { pitch: f64 },
}

/// CP + estado plano-plegado de un ACORDEÓN: tira de `widths.len()`
/// paneles con pliegues verticales alternos V/M/V/… empezando en valle.
///
/// Es el GADGET 1 del catálogo de 5.7b, y fija el contrato de todo el
/// catálogo: el gadget es correcto POR CONSTRUCCIÓN, pero la prueba no es
/// este módulo — son los validadores de las OTRAS fases, que no saben nada
/// de gadgets. Sus tests exigen de la salida: `box_pleating_check` en la
/// rejilla `pitch` (invariante de clase), `local_flat_foldability_check`,
/// y `flat_state_check` + `exact_layer_order` sobre el frame devuelto
/// (certificado de capas REAL, no prometido). La lección de la
/// verificación de Lang & Demaine (OSME 2006) manda aquí: su algoritmo de
/// facet ordering para bases uniaxiales está testeado pero NO demostrado
/// ("we have not proven that the ROG satisfies the Justin conditions",
/// Discussion) — así que ningún gadget de este catálogo hereda garantías
/// de la literatura; las capas se certifican SIEMPRE con `layer_order`
/// (que solo alcanza hasta `layer_order::MAX_FACES_EXACT` caras: para
/// tiras más largas el gadget se construye igual pero SIN certificado de
/// capas, y esa frontera es del que llama, declarada aquí).
///
/// `widths` en UNIDADES DE REJILLA (u32 ≥ 1): la pertenencia a la clase es
/// por construcción, no por redondeo. El plegado plano deja el panel 0
/// fijo en `[0, w0]` y refleja cada crease alternadamente (el acordeón
/// clásico). Determinista: misma entrada, mismo CP y mismo frame.
pub fn accordion_strip(
    widths: &[u32],
    height: u32,
    pitch: f64,
) -> Result<(CreasePattern, FoldFrame), StripGadgetError> {
    if widths.is_empty() {
        return Err(StripGadgetError::NoPanels);
    }
    if let Some(index) = widths.iter().position(|&w| w == 0) {
        return Err(StripGadgetError::ZeroWidthPanel { index });
    }
    if height == 0 {
        return Err(StripGadgetError::ZeroHeight);
    }
    if !pitch.is_finite() || pitch <= 0.0 {
        return Err(StripGadgetError::InvalidPitch { pitch });
    }
    let n = widths.len();
    let h = height as f64 * pitch;
    // Abscisas de las fronteras de panel en el papel: x_0 = 0 .. x_n.
    let mut xs = Vec::with_capacity(n + 1);
    let mut acc = 0.0f64;
    xs.push(0.0);
    for &w in widths {
        acc += w as f64 * pitch;
        xs.push(acc);
    }
    // Filas de vértices: inferior (y=0) v_0..v_n, superior (y=h) v_{n+1}..
    let mut vertices = Vec::with_capacity(2 * (n + 1));
    for &x in &xs {
        vertices.push(Vertex {
            position: Point2::new(x, 0.0),
            is_boundary: true,
        });
    }
    for &x in &xs {
        vertices.push(Vertex {
            position: Point2::new(x, h),
            is_boundary: true,
        });
    }
    let top = n + 1;
    // Pliegues interiores verticales, alternos empezando en valle. La
    // convención de signo es la del engine: valle +, montaña −.
    let mut creases = Vec::new();
    for j in 1..n {
        let (assignment, angle) = if j % 2 == 1 {
            (CreaseAssignment::Valley, PI)
        } else {
            (CreaseAssignment::Mountain, -PI)
        };
        creases.push(Crease {
            v0: j,
            v1: top + j,
            assignment,
            target_fold_angle: angle,
        });
    }
    // Borde del papel: inferior, superior y los dos costados.
    for j in 0..n {
        creases.push(Crease {
            v0: j,
            v1: j + 1,
            assignment: CreaseAssignment::Border,
            target_fold_angle: 0.0,
        });
        creases.push(Crease {
            v0: top + j,
            v1: top + j + 1,
            assignment: CreaseAssignment::Border,
            target_fold_angle: 0.0,
        });
    }
    creases.push(Crease {
        v0: 0,
        v1: top,
        assignment: CreaseAssignment::Border,
        target_fold_angle: 0.0,
    });
    creases.push(Crease {
        v0: n,
        v1: top + n,
        assignment: CreaseAssignment::Border,
        target_fold_angle: 0.0,
    });
    let faces = (0..n)
        .map(|j| Face {
            vertices: vec![j, j + 1, top + j + 1, top + j],
        })
        .collect();
    // Un ángulo por crease, MISMO orden que `creases` (Border = 0.0): el
    // contrato de `FoldState` es posicional, no "solo los pliegues".
    let fold_angles: Vec<f64> = creases.iter().map(|c| c.target_fold_angle).collect();
    // Plegado plano del acordeón: isometría por trozos sobre x. El panel 0
    // queda fijo; cada crease refleja lo que viene detrás. `f(x)` se
    // construye llevando (origen plegado, dirección) panel a panel.
    let mut folded_at = Vec::with_capacity(n + 1);
    let mut fx = 0.0f64;
    let mut dir = 1.0f64;
    folded_at.push(fx);
    for &w in widths {
        fx += dir * (w as f64 * pitch);
        folded_at.push(fx);
        dir = -dir;
    }
    let positions: Vec<Point3<f64>> = (0..2 * (n + 1))
        .map(|v| {
            let j = v % (n + 1);
            let y = if v < n + 1 { 0.0 } else { h };
            Point3::new(folded_at[j], y, 0.0)
        })
        .collect();
    Ok((
        CreasePattern {
            vertices,
            creases,
            faces,
        },
        FoldFrame {
            state: FoldState { fold_angles },
            positions,
        },
    ))
}

// ===========================================================================
// 5.7b — Gadget 2 del catálogo: crossover (cruce de dos pliegues)
// ===========================================================================

/// Error de construcción del gadget crossover.
#[derive(Debug, Error)]
pub enum CrossoverGadgetError {
    /// Columna de anchura 0: el pliegue vertical degenera.
    #[error("columna {index} con anchura 0")]
    ZeroWidthColumn { index: usize },
    /// Fila de altura 0: el pliegue horizontal degenera.
    #[error("fila {index} con altura 0")]
    ZeroWidthRow { index: usize },
    /// `pitch` no finito o ≤ 0 (mismo criterio que el check de clase).
    #[error("pitch de rejilla inutilizable: {pitch}")]
    InvalidPitch { pitch: f64 },
}

/// CP + estado plano-plegado de un CROSSOVER: un pliegue vertical (pleat de
/// 2 creases) y uno horizontal que se CRUZAN. Es el gadget de "cruce de
/// cables" de la reducción NAE3-SAT de Akitaya et al. (JCDCGG 2015), y el
/// primero del catálogo con VÉRTICES INTERIORES: aquí
/// `local_flat_foldability_check` deja de pasar trivialmente y empieza a
/// trabajar.
///
/// El teorema del cruce (Akitaya et al. — probado, no empírico): el
/// crossover pliega plano SI Y SOLO SI cada crease conserva su asignación
/// M/V al otro lado del cruce (la señal entra y sale igual). En este
/// engine el teorema no se cita: se OBSERVA — romper la conservación deja
/// 4 creases del mismo tipo en un vértice de 4×90° y Maekawa (|M−V|=2)
/// falla en `local_flat_foldability_check`. El test negativo del gadget es
/// exactamente eso.
///
/// La asignación canónica sale del plegado físico (vertical primero,
/// horizontal a través de las 3 capas): las creases verticales son
/// UNIFORMES (V,V,V y M,M,M por segmento de fila), y las horizontales
/// INVIERTEN su segmento central (V,M,V y M,V,M) porque la columna central
/// queda boca abajo en la pila — la inversión central ES la conservación
/// de la señal vista desde el papel.
///
/// Qué certifica cada validador sobre la salida — declarado, porque no es
/// lo mismo: `box_pleating_check` la clase; `local_flat_foldability_check`
/// la asignación M/V en los 4 vértices interiores (Maekawa/Kawasaki/crimp);
/// `flat_state_check` + `exact_layer_order` que la GEOMETRÍA plegada admite
/// un orden de capas sin autointersección. Este último es CIEGO a M/V
/// (`layer_order` solo usa la asignación para filtrar `Border`): el
/// certificado de capas avala la isometría, no la asignación — la
/// asignación la avala el check local. Decir que "el gadget está
/// demostrado" sería sumar dos certificados parciales en uno total que
/// ningún módulo emite; aquí se declaran los dos por separado.
///
/// `x_widths`/`y_widths` en UNIDADES DE REJILLA, longitud 3 EN EL TIPO: un
/// crossover es exactamente 3×3 paneles (9 caras ≤ `MAX_FACES_EXACT`), así
/// que este gadget SIEMPRE alcanza certificado de capas. Anchuras
/// DISTINTAS producen solapes estrictos (la lección de la espiral de 5.6:
/// con anchuras iguales nada se solapa en interior y el certificado sale
/// gratis, que es no testear nada). Determinista: misma entrada, mismo CP
/// y mismo frame.
pub fn pleat_crossover(
    x_widths: [u32; 3],
    y_widths: [u32; 3],
    pitch: f64,
) -> Result<(CreasePattern, FoldFrame), CrossoverGadgetError> {
    if let Some(index) = x_widths.iter().position(|&w| w == 0) {
        return Err(CrossoverGadgetError::ZeroWidthColumn { index });
    }
    if let Some(index) = y_widths.iter().position(|&w| w == 0) {
        return Err(CrossoverGadgetError::ZeroWidthRow { index });
    }
    if !pitch.is_finite() || pitch <= 0.0 {
        return Err(CrossoverGadgetError::InvalidPitch { pitch });
    }
    // Abscisas/ordenadas de la rejilla 4×4 de vértices (fronteras de panel).
    let cuts = |widths: [u32; 3]| -> [f64; 4] {
        let mut out = [0.0f64; 4];
        for i in 0..3 {
            out[i + 1] = out[i] + widths[i] as f64 * pitch;
        }
        out
    };
    let xs = cuts(x_widths);
    let ys = cuts(y_widths);
    let vid = |r: usize, c: usize| 4 * r + c;
    let mut vertices = Vec::with_capacity(16);
    for (r, &y) in ys.iter().enumerate() {
        for (c, &x) in xs.iter().enumerate() {
            vertices.push(Vertex {
                position: Point2::new(x, y),
                is_boundary: r == 0 || r == 3 || c == 0 || c == 3,
            });
        }
    }
    let fold = |assignment: CreaseAssignment| match assignment {
        CreaseAssignment::Valley => PI,
        CreaseAssignment::Mountain => -PI,
        _ => 0.0,
    };
    let mut creases = Vec::with_capacity(24);
    // Interiores verticales: columna c, segmento de fila j. Uniformes por
    // columna (la asignación canónica derivada arriba).
    for (c, assignment) in [
        (1, CreaseAssignment::Valley),
        (2, CreaseAssignment::Mountain),
    ] {
        for j in 0..3 {
            creases.push(Crease {
                v0: vid(j, c),
                v1: vid(j + 1, c),
                assignment,
                target_fold_angle: fold(assignment),
            });
        }
    }
    // Interiores horizontales: fila r, segmento de columna i. El segmento
    // central (i == 1) va INVERTIDO: conservación de la señal.
    use CreaseAssignment::{Mountain, Valley};
    for (r, per_column) in [
        (1, [Valley, Mountain, Valley]),
        (2, [Mountain, Valley, Mountain]),
    ] {
        for (i, &assignment) in per_column.iter().enumerate() {
            creases.push(Crease {
                v0: vid(r, i),
                v1: vid(r, i + 1),
                assignment,
                target_fold_angle: fold(assignment),
            });
        }
    }
    // Borde del papel: inferior, superior, izquierdo, derecho.
    for i in 0..3 {
        for (v0, v1) in [
            (vid(0, i), vid(0, i + 1)),
            (vid(3, i), vid(3, i + 1)),
            (vid(i, 0), vid(i + 1, 0)),
            (vid(i, 3), vid(i + 1, 3)),
        ] {
            creases.push(Crease {
                v0,
                v1,
                assignment: CreaseAssignment::Border,
                target_fold_angle: 0.0,
            });
        }
    }
    // Caras 3×3 en orden fila-mayor (id = 3*fila + columna), CCW.
    let faces = (0..3)
        .flat_map(|j| {
            (0..3).map(move |i| Face {
                vertices: vec![vid(j, i), vid(j, i + 1), vid(j + 1, i + 1), vid(j + 1, i)],
            })
        })
        .collect();
    // Un ángulo por crease, MISMO orden que `creases` (contrato posicional).
    let fold_angles: Vec<f64> = creases.iter().map(|c| c.target_fold_angle).collect();
    // Plegado plano: producto de los dos acordeones 1D (f(x,y) = (g(x),h(y));
    // cada cara compone ≤ 2 reflexiones ortogonales — isometría por trozos).
    let folded = |widths: [u32; 3]| -> [f64; 4] {
        let mut out = [0.0f64; 4];
        let mut dir = 1.0f64;
        for i in 0..3 {
            out[i + 1] = out[i] + dir * (widths[i] as f64 * pitch);
            dir = -dir;
        }
        out
    };
    let fx = folded(x_widths);
    let fy = folded(y_widths);
    let positions: Vec<Point3<f64>> = (0..16)
        .map(|v| Point3::new(fx[v % 4], fy[v / 4], 0.0))
        .collect();
    Ok((
        CreasePattern {
            vertices,
            creases,
            faces,
        },
        FoldFrame {
            state: FoldState { fold_angles },
            positions,
        },
    ))
}

// ===========================================================================
// 5.7b — Gadget 3 del catálogo: split (bifurcación de un pliegue)
// ===========================================================================

/// Error de construcción del gadget split.
#[derive(Debug, Error)]
pub enum SplitGadgetError {
    /// `half_width` 0: sin anchura no hay pliegue que bifurcar.
    #[error("half_width 0: el pliegue entrante no existe")]
    ZeroHalfWidth,
    /// `pitch` no finito o ≤ 0 (mismo criterio que el check de clase).
    #[error("pitch de rejilla inutilizable: {pitch}")]
    InvalidPitch { pitch: f64 },
}

/// CP + estado plano-plegado de un SPLIT: un pliegue horizontal entra por
/// la izquierda y se BIFURCA en dos pliegues diagonales a 45° que salen
/// hacia arriba-derecha y abajo-derecha. Es el gadget de grado 3 de la
/// reducción NAE3-SAT de Akitaya et al. (JCDCGG 2015, Fig. 4),
/// transcrito de la figura del paper y verificado aquí por derivación
/// completa del mapa de plegado (los ciclos alrededor de los vértices
/// interiores cierran con la misma isometría por ambos caminos).
///
/// Primer gadget del catálogo con DIAGONALES: ejercita el brazo de 45° de
/// `box_pleating_check`, y sus vértices interiores tienen sectores mixtos
/// (135°/90°/45°/90° en `U` y `L`) donde Big-Little-Big dispara de
/// verdad: el sector de 45° obliga a que la crease vertical del triángulo
/// y el chevrón adyacente tengan asignación OPUESTA — una restricción que
/// el crossover (todo sectores de 90°) nunca ejercitó.
///
/// El teorema del split (Lemma 4 del paper, verificado sobre el PDF):
/// pliega plano SI Y SOLO SI sus tres variables (pliegue entrante y dos
/// salientes) son IGUALES. Como en el crossover, aquí el teorema se
/// OBSERVA: invertir UNA variable rompe Maekawa en exactamente los dos
/// vértices interiores donde esa variable toca el núcleo (entrante →
/// {L,U}, NE → {U,M}, SE → {L,M}); invertir las TRES a la vez (con las
/// creases internas) da el segundo estado válido — los DOS estados
/// all-equal del teorema.
///
/// Geometría (en unidades de rejilla, `s = half_width`): papel `[0,6s]²`;
/// la anchura del pliegue es `2s` — SIEMPRE PAR, porque el cruce de los
/// chevrones cae en `M = (3s,3s)` y con anchura impar caería fuera de la
/// rejilla; el tipo lo impone en vez de documentarlo. Unión: `L=(2s,2s)`,
/// `U=(2s,4s)`, triángulo `L-U-M`. La física de la bifurcación, derivada
/// y comprobada: el pliegue entrante desplaza `(0,−4s)` y los salientes
/// `(±2s,∓...)` — la suma de los desplazamientos diagonales reproduce el
/// vertical (conservación de señal en forma de isometría). 7 caras ≤
/// `MAX_FACES_EXACT`: el split SIEMPRE alcanza certificado de capas.
///
/// La asignación canónica transcribe los colores de la Fig. 4 del paper
/// (azul ↦ valle, rojo ↦ montaña). Vale lo declarado en
/// [`pleat_crossover`]: el certificado de capas avala la ISOMETRÍA (es
/// ciego a M/V) y la asignación la avala el check local — dos
/// certificados parciales, nunca uno total.
pub fn pleat_split(
    half_width: u32,
    pitch: f64,
) -> Result<(CreasePattern, FoldFrame), SplitGadgetError> {
    if half_width == 0 {
        return Err(SplitGadgetError::ZeroHalfWidth);
    }
    if !pitch.is_finite() || pitch <= 0.0 {
        return Err(SplitGadgetError::InvalidPitch { pitch });
    }
    let s = half_width as f64 * pitch;
    let p2 = |x: f64, y: f64| Point2::new(x, y);
    // Vértices en orden fila-mayor por (y, x). Interiores: L(4), M(5), U(7).
    let raw = [
        (0.0, 0.0, true),  // 0
        (4.0, 0.0, true),  // 1  salida SE exterior
        (6.0, 0.0, true),  // 2  esquina: salida SE interior
        (0.0, 2.0, true),  // 3  entrada H inferior
        (2.0, 2.0, false), // 4  L
        (3.0, 3.0, false), // 5  M (cruce de chevrones)
        (0.0, 4.0, true),  // 6  entrada H superior
        (2.0, 4.0, false), // 7  U
        (0.0, 6.0, true),  // 8
        (4.0, 6.0, true),  // 9  salida NE exterior
        (6.0, 6.0, true),  // 10 esquina: salida NE interior
    ];
    let vertices: Vec<Vertex> = raw
        .iter()
        .map(|&(x, y, boundary)| Vertex {
            position: p2(x * s, y * s),
            is_boundary: boundary,
        })
        .collect();
    use CreaseAssignment::{Border, Mountain, Valley};
    // Interiores primero (la Fig. 4 del paper: azul=V, rojo=M), borde después.
    let interior: [(usize, usize, CreaseAssignment); 9] = [
        (6, 7, Valley),    // 0 H superior (variable entrante)
        (3, 4, Mountain),  // 1 H inferior (variable entrante)
        (4, 7, Valley),    // 2 L-U: lado vertical del triángulo
        (7, 5, Mountain),  // 3 chevrón U-M
        (4, 5, Mountain),  // 4 chevrón L-M
        (7, 9, Valley),    // 5 variable NE, crease exterior
        (5, 10, Mountain), // 6 variable NE, crease interior
        (4, 1, Mountain),  // 7 variable SE, crease exterior
        (5, 2, Valley),    // 8 variable SE, crease interior
    ];
    let border: [(usize, usize); 8] = [
        (0, 1),
        (1, 2),
        (2, 10),
        (8, 9),
        (9, 10),
        (0, 3),
        (3, 6),
        (6, 8),
    ];
    let mut creases: Vec<Crease> = interior
        .iter()
        .map(|&(v0, v1, assignment)| Crease {
            v0,
            v1,
            assignment,
            target_fold_angle: match assignment {
                Valley => PI,
                Mountain => -PI,
                _ => 0.0,
            },
        })
        .collect();
    creases.extend(border.iter().map(|&(v0, v1)| Crease {
        v0,
        v1,
        assignment: Border,
        target_fold_angle: 0.0,
    }));
    // Caras CCW: b, pleat, a, triángulo, NE, SE, cuña este (c).
    let faces = [
        vec![0, 1, 4, 3],
        vec![3, 4, 7, 6],
        vec![6, 7, 9, 8],
        vec![4, 5, 7],
        vec![7, 5, 10, 9],
        vec![4, 1, 2, 5],
        vec![5, 2, 10],
    ]
    .into_iter()
    .map(|vertices| Face { vertices })
    .collect();
    let fold_angles: Vec<f64> = creases.iter().map(|c| c.target_fold_angle).collect();
    // Posiciones plegadas: derivadas del mapa por caras (F_b identidad;
    // cada vecina compone la reflexión de su crease). Los ciclos alrededor
    // de U y M cierran — verificado en la derivación, y `flat_state_check`
    // lo re-verifica sin fiarse.
    let folded = [
        (0.0, 0.0),  // 0
        (4.0, 0.0),  // 1
        (4.0, -2.0), // 2  la solapa SE sobresale bajo el papel
        (0.0, 2.0),  // 3
        (2.0, 2.0),  // 4  L (fijo)
        (1.0, 1.0),  // 5  M
        (0.0, 0.0),  // 6  cae sobre v0
        (2.0, 0.0),  // 7  U
        (0.0, 2.0),  // 8  cae sobre v3
        (4.0, 2.0),  // 9
        (4.0, 4.0),  // 10
    ];
    let positions: Vec<Point3<f64>> = folded
        .iter()
        .map(|&(x, y)| Point3::new(x * s, y * s, 0.0))
        .collect();
    Ok((
        CreasePattern {
            vertices,
            creases,
            faces,
        },
        FoldFrame {
            state: FoldState { fold_angles },
            positions,
        },
    ))
}

// ===========================================================================
// 5.7b — Gadget 4 del catálogo: clause (NAE, la negación exacta del split)
// ===========================================================================

/// Error de construcción del gadget clause.
#[derive(Debug, Error)]
pub enum ClauseGadgetError {
    /// `width` 0: sin anchura no hay pliegues que unir.
    #[error("width 0: los pliegues de la cláusula no existen")]
    ZeroWidth,
    /// `pitch` no finito o ≤ 0 (mismo criterio que el check de clase).
    #[error("pitch de rejilla inutilizable: {pitch}")]
    InvalidPitch { pitch: f64 },
}

/// CP + estado plano-plegado de una CLÁUSULA: tres pliegues — diagonal
/// entrando por la esquina `(0,0)`, horizontal saliendo por la derecha,
/// vertical saliendo por arriba — unidos en un núcleo con triángulo
/// `L-X-M`. Es el gadget NAE (not-all-equal) de la reducción NAE3-SAT de
/// Akitaya et al. (JCDCGG 2015, Fig. 4), transcrito de la figura (colores:
/// azul ↦ valle, rojo ↦ montaña; la figura se lee con el eje y del motor,
/// y la validez es invariante bajo esa reflexión: plegar desde el reverso
/// niega y refleja a la vez) y verificado por derivación completa del mapa
/// de plegado: los ciclos alrededor de `L`, `X` y `M` cierran.
///
/// El teorema del clause (Lemma 5 del paper, verificado sobre el PDF):
/// pliega plano SI Y SOLO SI sus tres variables NO son todas iguales — 6
/// de las 8 combinaciones, la negación exacta del split. Y aquí está el
/// hallazgo que este gadget deja en el catálogo: ese teorema es INVISIBLE
/// para el check local. El estado all-equal admite una asignación de las
/// creases del núcleo que pasa la caracterización completa por vértice
/// (crimp) en `L`, `X` y `M` — derivado a mano por crimping y confirmado
/// por el engine en tests. La prueba del paper usa consistencia,
/// transitividad y antisimetría de λ entre las TRES caras grandes, que se
/// solapan mutuamente plegadas: all-equal = orden cíclico = contradicción
/// GLOBAL de capas acoplada a M/V, que ningún vértice ve por sí solo.
///
/// Por eso el teorema se OBSERVA con el puente de 5.6 que este gadget
/// motivó: `enumerate_valid_layer_orders` + `induced_assignment`. La
/// isometría admite exactamente 8 órdenes, que inducen 8 asignaciones
/// distintas cerradas bajo negación: 6 con las tres variables en forma de
/// pliegue (M/V opuestas) que proyectan sobre EXACTAMENTE los 6 estados
/// NAE — los 2 all-equal no los induce ningún orden, aunque el check
/// local los acepte — y 2 plegados WRAP (diagonal y horizontal enrollan
/// en espiral en vez de zigzag): plegados legítimos del CP suelto, fuera
/// de la codificación de variables del paper (allí la forma de pliegue la
/// imponen los gadgets variable vecinos). Dos certificados parciales, y
/// la única composición honesta pasa por leer los órdenes.
///
/// Geometría (unidades de rejilla, `w = width`): papel `[0,4w]²`; unión
/// `L=(w,w)`, `X=(3w,w)`, `M=(2w,2w)`; los pliegues horizontal y vertical
/// tienen anchura `w` y el diagonal `√2·w` — el factor `√2` con el que el
/// Teorema 2 del paper conecta variables de cláusulas, visible aquí como
/// conservación del desplazamiento: el horizontal desplaza `(0,2w)`, el
/// vertical `(2w,0)` y el diagonal la diferencia `(−2w,2w)`, de módulo
/// `2·√2·w`. 7 caras ≤ `MAX_FACES_EXACT`: siempre alcanza certificado.
pub fn pleat_clause(
    width: u32,
    pitch: f64,
) -> Result<(CreasePattern, FoldFrame), ClauseGadgetError> {
    if width == 0 {
        return Err(ClauseGadgetError::ZeroWidth);
    }
    if !pitch.is_finite() || pitch <= 0.0 {
        return Err(ClauseGadgetError::InvalidPitch { pitch });
    }
    let s = width as f64 * pitch;
    // Vértices en orden fila-mayor por (y, x). Interiores: L(3), X(4), M(6).
    let raw = [
        (0.0, 0.0, true),  // 0  esquina: entrada diagonal
        (2.0, 0.0, true),  // 1  diagonal interior
        (4.0, 0.0, true),  // 2
        (1.0, 1.0, false), // 3  L
        (3.0, 1.0, false), // 4  X
        (4.0, 1.0, true),  // 5  salida H inferior
        (2.0, 2.0, false), // 6  M
        (4.0, 2.0, true),  // 7  salida H superior
        (0.0, 4.0, true),  // 8
        (1.0, 4.0, true),  // 9  salida V izquierda
        (2.0, 4.0, true),  // 10 salida V derecha
        (4.0, 4.0, true),  // 11
    ];
    let vertices: Vec<Vertex> = raw
        .iter()
        .map(|&(x, y, boundary)| Vertex {
            position: Point2::new(x * s, y * s),
            is_boundary: boundary,
        })
        .collect();
    use CreaseAssignment::{Border, Mountain, Valley};
    // Interiores primero (colores de la Fig. 4), borde después.
    let interior: [(usize, usize, CreaseAssignment); 9] = [
        (0, 3, Valley),   // 0 variable diagonal, crease exterior (esquina)
        (1, 4, Mountain), // 1 variable diagonal, crease interior
        (3, 4, Valley),   // 2 L-X: techo del triángulo
        (4, 5, Mountain), // 3 variable horizontal, crease inferior
        (3, 6, Valley),   // 4 chevrón L-M
        (4, 6, Mountain), // 5 chevrón X-M
        (6, 7, Valley),   // 6 variable horizontal, crease superior
        (3, 9, Mountain), // 7 variable vertical, crease izquierda
        (6, 10, Valley),  // 8 variable vertical, crease derecha
    ];
    let border: [(usize, usize); 9] = [
        (0, 1),
        (1, 2),
        (2, 5),
        (5, 7),
        (7, 11),
        (11, 10),
        (10, 9),
        (9, 8),
        (8, 0),
    ];
    let mut creases: Vec<Crease> = interior
        .iter()
        .map(|&(v0, v1, assignment)| Crease {
            v0,
            v1,
            assignment,
            target_fold_angle: match assignment {
                Valley => PI,
                Mountain => -PI,
                _ => 0.0,
            },
        })
        .collect();
    creases.extend(border.iter().map(|&(v0, v1)| Crease {
        v0,
        v1,
        assignment: Border,
        target_fold_angle: 0.0,
    }));
    // Caras CCW: oeste, pliegue diagonal, sur, triángulo, este, norte, NE.
    let faces = [
        vec![0, 3, 9, 8],
        vec![0, 1, 4, 3],
        vec![1, 2, 5, 4],
        vec![3, 4, 6],
        vec![4, 5, 7, 6],
        vec![3, 6, 10, 9],
        vec![6, 7, 11, 10],
    ]
    .into_iter()
    .map(|vertices| Face { vertices })
    .collect();
    let fold_angles: Vec<f64> = creases.iter().map(|c| c.target_fold_angle).collect();
    // Posiciones plegadas del mapa por caras (F_NE identidad; oeste
    // traslada (2w,0), sur (0,2w), este refleja en y=2w, norte en x=2w,
    // triángulo (x,y) ↦ (4w−y,x), diagonal (x,y) ↦ (2w+y,x)). Los ciclos
    // alrededor de L, X y M cierran — y `flat_state_check` lo re-verifica.
    let folded = [
        (2.0, 0.0), // 0
        (2.0, 2.0), // 1  cae sobre M
        (4.0, 2.0), // 2  cae sobre v7
        (3.0, 1.0), // 3  L
        (3.0, 3.0), // 4  X
        (4.0, 3.0), // 5
        (2.0, 2.0), // 6  M (fijo)
        (4.0, 2.0), // 7  (fijo)
        (2.0, 4.0), // 8  cae sobre v10
        (3.0, 4.0), // 9
        (2.0, 4.0), // 10 (fijo)
        (4.0, 4.0), // 11 (fijo)
    ];
    let positions: Vec<Point3<f64>> = folded
        .iter()
        .map(|&(x, y)| Point3::new(x * s, y * s, 0.0))
        .collect();
    Ok((
        CreasePattern {
            vertices,
            creases,
            faces,
        },
        FoldFrame {
            state: FoldState { fold_angles },
            positions,
        },
    ))
}

/// Comprueba la pertenencia del CP a la clase box pleating sobre la
/// rejilla de paso `pitch`.
///
/// Se comprueban TODAS las creases, incluidas `Border` y `Flat`: la clase
/// es del DIBUJO completo — un borde de papel torcido o una arista de
/// triangulación fuera de eje sacan el CP de la clase igual que un
/// pliegue. Vértices no finitos se reportan una vez y sus creases
/// incidentes se saltan (la violación de vértice ya explica el problema).
pub fn box_pleating_check(
    cp: &CreasePattern,
    pitch: f64,
    tolerance: f64,
) -> Result<(), BoxPleatingError> {
    if !pitch.is_finite() || pitch <= 0.0 {
        return Err(BoxPleatingError::InvalidPitch { pitch });
    }
    let mut violations = Vec::new();
    let mut finite = vec![true; cp.vertices.len()];
    for (v, vert) in cp.vertices.iter().enumerate() {
        let p = vert.position;
        if !p.x.is_finite() || !p.y.is_finite() {
            finite[v] = false;
            violations.push(BoxPleatingViolation::NonFiniteVertex { vertex: v });
            continue;
        }
        let nearest = Point2::new((p.x / pitch).round() * pitch, (p.y / pitch).round() * pitch);
        let distance = ((p.x - nearest.x).powi(2) + (p.y - nearest.y).powi(2)).sqrt();
        if distance > tolerance {
            violations.push(BoxPleatingViolation::VertexOffGrid {
                vertex: v,
                nearest,
                distance,
            });
        }
    }
    for (c, crease) in cp.creases.iter().enumerate() {
        if crease.v0 >= cp.vertices.len() || crease.v1 >= cp.vertices.len() {
            violations.push(BoxPleatingViolation::CreaseOutOfRange { crease: c });
            continue;
        }
        if !finite[crease.v0] || !finite[crease.v1] {
            continue;
        }
        let a = cp.vertices[crease.v0].position;
        let b = cp.vertices[crease.v1].position;
        let dx = (b.x - a.x).abs();
        let dy = (b.y - a.y).abs();
        let len = dx.hypot(dy);
        if len <= tolerance {
            violations.push(BoxPleatingViolation::DegenerateCrease { crease: c });
            continue;
        }
        let axis = dx.min(dy) / len <= tolerance;
        let diagonal = (dx - dy).abs() / len <= tolerance;
        if !(axis || diagonal) {
            violations.push(BoxPleatingViolation::CreaseOffAxes {
                crease: c,
                angle_degrees: dy.atan2(dx).to_degrees(),
            });
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(BoxPleatingError::NotBoxPleated(violations))
    }
}
