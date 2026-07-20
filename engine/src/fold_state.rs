//! Estado de plegado: vector de ángulos de pliegue con signo por crease.
//!
//! El undo/redo del cliente (Fase 2) opera sobre `FoldState`, nunca sobre
//! transforms de Bevy: el historial solo contiene estados físicamente válidos.
//!
//! Además del par de structs, este módulo construye el estado plano que una
//! ASIGNACIÓN implica: [`reflected_fold_frame`] desarrolla el CP por
//! reflexiones cara a cara (Fase 5.5b). Es el eslabón que faltaba para
//! certificar CPs cuyo constructor no trae el frame a mano: los gadgets de
//! 5.7b lo traían por derivación física; la molécula universal no puede, y
//! sin frame no hay `flat_state_check` ni certificado de capas.

use crate::cp::{CreaseAssignment, CreasePattern, VertexId};
use nalgebra::{Point2, Point3};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq)]
pub struct FoldState {
    /// Ángulo de pliegue por crease (mismo orden que `CreasePattern::creases`).
    /// Valle positivo, montaña negativo; `Border`/`Flat` siempre 0.
    pub fold_angles: Vec<f64>,
}

#[derive(Debug, Clone)]
pub struct FoldFrame {
    pub state: FoldState,
    /// Posiciones 3D de los vértices en este fotograma (mismo orden que
    /// `CreasePattern::vertices`). Insumo directo para Möller y para la
    /// animación en el cliente Bevy.
    pub positions: Vec<Point3<f64>>,
}

/// Error de [`reflected_fold_frame`]. Cada variante nombra la causa
/// estructural o geométrica; ninguna es un veredicto de plegabilidad.
#[derive(Debug, Error)]
pub enum ReflectedFrameError {
    /// `tolerance` no finita o negativa.
    #[error("tolerancia inutilizable: {tolerance}")]
    InvalidTolerance { tolerance: f64 },
    /// Sin caras no hay nada que desarrollar.
    #[error("el CP no tiene caras")]
    NoFaces,
    /// Un vértice referenciado (por cara o crease) no existe en el CP.
    #[error("vértice fuera de rango: {vertex}")]
    VertexOutOfRange { vertex: VertexId },
    /// Una arista de cara no tiene crease que la respalde: el CP está mal
    /// formado (en un CP de `planar` toda arista de cara ES una crease).
    #[error("arista de cara sin crease: cara {face}, tramo {v0}-{v1}")]
    FaceEdgeWithoutCrease {
        face: usize,
        v0: VertexId,
        v1: VertexId,
    },
    /// Una crease plegada de longitud ~0 no define recta de reflexión.
    #[error("crease degenerada: {crease}")]
    DegenerateCrease { crease: usize },
    /// El grafo de adyacencia de caras no es conexo: hay caras a las que
    /// ninguna cadena de reflexiones llega desde la cara 0.
    #[error("caras inalcanzables desde la cara 0: {reached} de {total}")]
    DisconnectedFaces { reached: usize, total: usize },
    /// La relación de plegado no se cumple en una crease compartida: el
    /// mapa de la cara vecina NO es el de la actual compuesto con la
    /// reflexión (o con la identidad, si la crease es `Flat`). La
    /// asignación no pliega el papel isométricamente, y este error lo dice
    /// con la crease y la desviación exactas. Se verifica sobre MAPAS y en
    /// TODAS las adyacencias, no solo sobre vértices en el árbol del
    /// desarrollo: hay cierres falsos donde los vértices coinciden pero la
    /// relación falla (dos creases colineales sobre la misma recta).
    #[error("la relación de plegado falla en la crease {crease}: desviación {distance}")]
    FoldMismatch { crease: usize, distance: f64 },
    /// Dos caras que solo comparten vértice (sin arista común verificable)
    /// discrepan en su posición.
    #[error("las reflexiones no cierran en el vértice {vertex}: distancia {distance}")]
    IsometryMismatch { vertex: VertexId, distance: f64 },
    /// Un vértice no pertenece a ninguna cara: no hay reflexión que lo
    /// posicione.
    #[error("vértice sin cara: {vertex}")]
    VertexWithoutFace { vertex: VertexId },
}

/// Isometría plana `q = m·p + t` para el desarrollo por reflexiones.
#[derive(Clone, Copy)]
struct PlaneIso {
    m: [[f64; 2]; 2],
    t: (f64, f64),
}

impl PlaneIso {
    const IDENTITY: PlaneIso = PlaneIso {
        m: [[1.0, 0.0], [0.0, 1.0]],
        t: (0.0, 0.0),
    };

    fn apply(&self, p: (f64, f64)) -> (f64, f64) {
        (
            self.m[0][0] * p.0 + self.m[0][1] * p.1 + self.t.0,
            self.m[1][0] * p.0 + self.m[1][1] * p.1 + self.t.1,
        )
    }

    /// Reflexión respecto de la recta por `a` con dirección unitaria `d`.
    fn reflection(a: (f64, f64), d: (f64, f64)) -> PlaneIso {
        let m = [
            [d.0 * d.0 - d.1 * d.1, 2.0 * d.0 * d.1],
            [2.0 * d.0 * d.1, d.1 * d.1 - d.0 * d.0],
        ];
        let t = (
            a.0 - (m[0][0] * a.0 + m[0][1] * a.1),
            a.1 - (m[1][0] * a.0 + m[1][1] * a.1),
        );
        PlaneIso { m, t }
    }

    /// `self ∘ other`: primero `other`, después `self`.
    fn compose(&self, other: &PlaneIso) -> PlaneIso {
        let m = [
            [
                self.m[0][0] * other.m[0][0] + self.m[0][1] * other.m[1][0],
                self.m[0][0] * other.m[0][1] + self.m[0][1] * other.m[1][1],
            ],
            [
                self.m[1][0] * other.m[0][0] + self.m[1][1] * other.m[1][0],
                self.m[1][0] * other.m[0][1] + self.m[1][1] * other.m[1][1],
            ],
        ];
        let t = self.apply(other.t);
        PlaneIso { m, t }
    }
}

/// Construye el estado plano que la ASIGNACIÓN del CP implica, desarrollando
/// las caras por reflexiones: la cara 0 se queda quieta y cada vecina se
/// obtiene reflejando la actual en la recta de la crease compartida (si la
/// crease es `Flat`, la vecina hereda el mapa sin reflejar; `Border` no
/// conecta caras).
///
/// # Qué garantiza, y qué no — el nombre es el contrato
///
/// El frame que sale es el que las reflexiones IMPLICAN, nada más:
///
/// - **Garantiza cierre isométrico**: la relación de plegado se verifica
///   como MAPAS en todas las creases compartidas — no solo en el árbol del
///   desarrollo ni solo sobre vértices, que dejan pasar cierres falsos
///   colineales — y su fallo sale como [`ReflectedFrameError::FoldMismatch`]
///   con la crease y la desviación; nunca un frame incoherente en silencio.
///   El desarrollo es determinista: BFS desde la cara 0 en orden de índice,
///   y la pose global (cara 0 = identidad) es parte del contrato.
/// - **NO certifica plegabilidad**: un frame devuelto puede autointersecar
///   el papel. El veredicto es de los validadores de siempre —
///   `layer_order::flat_state_check` acepta o rechaza el frame, y el
///   certificado de capas decide si ALGÚN orden lo realiza. Es el mismo
///   protocolo en dos pasos de los gadgets de 5.7b, con el frame derivado en
///   vez de escrito a mano.
///
/// Los `fold_angles` del frame copian `target_fold_angle` posicionalmente
/// (contrato de `FoldState`).
pub fn reflected_fold_frame(
    cp: &CreasePattern,
    tolerance: f64,
) -> Result<FoldFrame, ReflectedFrameError> {
    if !tolerance.is_finite() || tolerance < 0.0 {
        return Err(ReflectedFrameError::InvalidTolerance { tolerance });
    }
    let n_faces = cp.faces.len();
    if n_faces == 0 {
        return Err(ReflectedFrameError::NoFaces);
    }
    let n_vertices = cp.vertices.len();
    for face in &cp.faces {
        if let Some(&v) = face.vertices.iter().find(|&&v| v >= n_vertices) {
            return Err(ReflectedFrameError::VertexOutOfRange { vertex: v });
        }
    }
    for crease in &cp.creases {
        if crease.v0 >= n_vertices || crease.v1 >= n_vertices {
            return Err(ReflectedFrameError::VertexOutOfRange {
                vertex: crease.v0.max(crease.v1),
            });
        }
    }

    // Crease por par de extremos, para resolver las aristas de cada cara.
    let key = |a: VertexId, b: VertexId| (a.min(b), a.max(b));
    let mut crease_of: std::collections::HashMap<(VertexId, VertexId), usize> =
        std::collections::HashMap::new();
    for (ci, crease) in cp.creases.iter().enumerate() {
        crease_of.insert(key(crease.v0, crease.v1), ci);
    }

    // Adyacencia: por cada crease, las caras que la comparten como arista.
    let mut faces_of_crease: Vec<Vec<usize>> = vec![Vec::new(); cp.creases.len()];
    for (fi, face) in cp.faces.iter().enumerate() {
        let vs = &face.vertices;
        for k in 0..vs.len() {
            let (a, b) = (vs[k], vs[(k + 1) % vs.len()]);
            match crease_of.get(&key(a, b)) {
                Some(&ci) => faces_of_crease[ci].push(fi),
                None => {
                    return Err(ReflectedFrameError::FaceEdgeWithoutCrease {
                        face: fi,
                        v0: a,
                        v1: b,
                    })
                }
            }
        }
    }

    // Reflexión de una crease plegada, o su error si no define recta.
    let reflection_of = |ci: usize| -> Result<PlaneIso, ReflectedFrameError> {
        let crease = &cp.creases[ci];
        let a = cp.vertices[crease.v0].position;
        let b = cp.vertices[crease.v1].position;
        let d = b - a;
        let len = d.norm();
        if !len.is_finite() || len <= tolerance {
            return Err(ReflectedFrameError::DegenerateCrease { crease: ci });
        }
        Ok(PlaneIso::reflection((a.x, a.y), (d.x / len, d.y / len)))
    };

    // BFS de desarrollo: cara 0 = identidad; vecina = actual ∘ reflexión.
    let mut maps: Vec<Option<PlaneIso>> = vec![None; n_faces];
    maps[0] = Some(PlaneIso::IDENTITY);
    let mut queue = std::collections::VecDeque::from([0_usize]);
    let mut reached = 1_usize;
    while let Some(fi) = queue.pop_front() {
        let current = maps[fi].expect("las caras encoladas tienen mapa");
        for (ci, crease) in cp.creases.iter().enumerate() {
            if crease.assignment == CreaseAssignment::Border {
                continue;
            }
            let shared = &faces_of_crease[ci];
            if !shared.contains(&fi) {
                continue;
            }
            for &gi in shared {
                if gi == fi || maps[gi].is_some() {
                    continue;
                }
                let map = if crease.assignment.is_fold() {
                    current.compose(&reflection_of(ci)?)
                } else {
                    current
                };
                maps[gi] = Some(map);
                reached += 1;
                queue.push_back(gi);
            }
        }
    }
    if reached < n_faces {
        return Err(ReflectedFrameError::DisconnectedFaces {
            reached,
            total: n_faces,
        });
    }

    // La relación de plegado, verificada en TODAS las creases compartidas
    // (no solo las del árbol del BFS): vecina = actual ∘ reflexión para
    // M/V, vecina = actual para Flat. Verificar solo vértices no basta —
    // hay cierres FALSOS donde dos creases colineales comparten recta y
    // los extremos de la crease discrepante caen sobre ella (el ciclo del
    // waterbomb con un pliegue quitado los produce). Los mapas se comparan
    // sobre los vértices de la cara vecina: en una cara de área no nula
    // hay siempre un punto fuera de la recta, donde la discrepancia es
    // visible.
    for (ci, crease) in cp.creases.iter().enumerate() {
        if crease.assignment == CreaseAssignment::Border {
            continue;
        }
        let shared = &faces_of_crease[ci];
        if shared.len() < 2 {
            continue;
        }
        let base = maps[shared[0]].expect("todas las caras alcanzadas");
        let expected = if crease.assignment.is_fold() {
            base.compose(&reflection_of(ci)?)
        } else {
            base
        };
        for &gi in &shared[1..] {
            let got = maps[gi].expect("todas las caras alcanzadas");
            let mut worst = 0.0_f64;
            for &v in &cp.faces[gi].vertices {
                let p = cp.vertices[v].position;
                let e = expected.apply((p.x, p.y));
                let g = got.apply((p.x, p.y));
                let d = ((e.0 - g.0).powi(2) + (e.1 - g.1).powi(2)).sqrt();
                if !d.is_finite() || d > worst {
                    worst = d;
                }
            }
            if !worst.is_finite() || worst > tolerance {
                return Err(ReflectedFrameError::FoldMismatch {
                    crease: ci,
                    distance: worst,
                });
            }
        }
    }

    // Posiciones: cada vértice desde TODAS sus caras, exigiendo acuerdo. El
    // desacuerdo es información (la asignación no pliega isométricamente),
    // no ruido que promediar.
    let mut positions: Vec<Option<Point2<f64>>> = vec![None; n_vertices];
    for (fi, face) in cp.faces.iter().enumerate() {
        let map = maps[fi].expect("todas las caras alcanzadas");
        for &v in &face.vertices {
            let p = cp.vertices[v].position;
            let (x, y) = map.apply((p.x, p.y));
            match positions[v] {
                None => positions[v] = Some(Point2::new(x, y)),
                Some(q) => {
                    let distance = ((q.x - x).powi(2) + (q.y - y).powi(2)).sqrt();
                    if !distance.is_finite() || distance > tolerance {
                        return Err(ReflectedFrameError::IsometryMismatch {
                            vertex: v,
                            distance,
                        });
                    }
                }
            }
        }
    }
    let positions: Vec<Point3<f64>> = positions
        .iter()
        .enumerate()
        .map(|(v, p)| match p {
            Some(q) => Ok(Point3::new(q.x, q.y, 0.0)),
            None => Err(ReflectedFrameError::VertexWithoutFace { vertex: v }),
        })
        .collect::<Result<_, _>>()?;

    let fold_angles = cp.creases.iter().map(|c| c.target_fold_angle).collect();
    Ok(FoldFrame {
        state: FoldState { fold_angles },
        positions,
    })
}
