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
