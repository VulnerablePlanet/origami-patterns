//! Defectos de plegado plano en el BORDE del papel, aparte de los validadores (decisión D4 de
//! `secuencia-plegado-3d`).
//!
//! # Por qué existe, y por qué NO está conectado a ningún validador
//!
//! `flat_fold::local_flat_foldability_check` solo mira vértices INTERIORES, así que un patrón
//! cuyo borde no pliega plano (Hu Tao: cuatro tiras del borde) no daba ningún culpable cuando la
//! figura falla. Este módulo los encuentra, pero **solo se consulta cuando YA no hay figura**
//! (`figure-protocol::run::report_verdict`) y desde los marcadores del editor: NO entra en
//! `flat_fold.rs` ni en `diagnose_flat`. `mv_assign` convierte todo `LocalFlatFold` en
//! `PinnedVertices` (rechaza), y `molecule`, `box_pleating`, `layer_order` y `validate` usan
//! `local_flat_foldability_check`: conectarlo allí vetaría patrones que hoy tienen figura. El
//! ADR-0009 manda avisar, no vetar.
//!
//! # Dos comprobaciones
//!
//! - [`BorderFan`] (abanico): un vértice del borde con varios pliegues. Es el problema 1D
//!   abierto de `border_assignment_foldable`, con la misma tolerancia que el interior. Un vértice
//!   que no se puede modelar (pellizco, corte, geometría degenerada) NO se acusa, y con más de
//!   [`MAX_FAN_DEGREE`] pliegues tampoco (la recursión es exponencial).
//! - [`BorderStrip`] (tira): dos vértices seguidos del mismo lado recto, cada uno con UN pliegue
//!   perpendicular, con la misma M/V, y con el tramo entre ellos ESTRICTAMENTE menor que sus dos
//!   vecinos. Es el Big-Little-Big en 1D sobre el borde: los dos tramos largos caen del mismo lado
//!   del corto y se cruzan. Es condición NECESARIA (un tramo estrictamente menor que sus vecinos
//!   no se puede doblar encima y el crimp pide pliegues opuestos), así que en geometría exacta no
//!   da falsos positivos.
//!
//! Lo que no se puede modelar se calla: mejor no acusar que acusar en falso.
use crate::cp::{CreaseAssignment, CreasePattern, VertexId};
use crate::flat_diagnosis::LOCAL_ANGLE_TOLERANCE;
use crate::flat_fold::{border_assignment_foldable, border_assignment_star};

/// Grado máximo del abanico que se comprueba (la recursión es exponencial en el grado).
pub const MAX_FAN_DEGREE: usize = 16;

/// Un vértice del borde cuyo abanico de pliegues no pliega plano.
#[derive(Debug, Clone, PartialEq)]
pub struct BorderFan {
    pub vertex: VertexId,
    /// Posición en el papel sin plegar.
    pub position: (f64, f64),
}

/// Una tira rota del borde: dos vértices consecutivos de un lado recto.
#[derive(Debug, Clone, PartialEq)]
pub struct BorderStrip {
    /// Los dos vértices, en el orden en que aparecen a lo largo del lado.
    pub vertices: [VertexId; 2],
    pub positions: [(f64, f64); 2],
    /// Tramo anterior, tramo entre los dos vértices y tramo posterior.
    pub lengths: [f64; 3],
}

/// Todo lo que falla en el borde.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BorderDefects {
    pub fans: Vec<BorderFan>,
    pub strips: Vec<BorderStrip>,
}

/// Los defectos de plegado plano del borde de `cp`.
pub fn border_defects(cp: &CreasePattern) -> BorderDefects {
    BorderDefects { fans: border_fans(cp), strips: border_strips(cp) }
}

fn position(cp: &CreasePattern, v: VertexId) -> (f64, f64) {
    (cp.vertices[v].position.x, cp.vertices[v].position.y)
}

/// Los vértices del borde cuyo abanico de pliegues no pliega plano.
pub fn border_fans(cp: &CreasePattern) -> Vec<BorderFan> {
    let mut con_pliegues = vec![false; cp.vertices.len()];
    for c in cp.creases.iter().filter(|c| c.assignment.is_fold()) {
        for v in [c.v0, c.v1] {
            if let Some(f) = con_pliegues.get_mut(v) {
                *f = true;
            }
        }
    }
    (0..cp.vertices.len())
        .filter(|&v| cp.vertices[v].is_boundary && con_pliegues[v])
        .filter(|&v| {
            let Ok((ids, mountain, sectors)) = border_assignment_star(cp, v) else {
                return false;
            };
            let d = ids.len();
            if d == 0 || d > MAX_FAN_DEGREE {
                return false;
            }
            let mask = mountain.iter().enumerate().fold(0u32, |m, (i, &b)| m | ((b as u32) << i));
            !border_assignment_foldable(&sectors, mask, LOCAL_ANGLE_TOLERANCE)
        })
        .map(|vertex| BorderFan { vertex, position: position(cp, vertex) })
        .collect()
}

/// Márgenes relativos de «estrictamente menor».
const STRICT_REL: f64 = 1e-9;

/// Las tiras rotas del borde.
pub fn border_strips(cp: &CreasePattern) -> Vec<BorderStrip> {
    let n = cp.vertices.len();
    // Vecinos por aristas de borde y pliegues incidentes de cada vértice.
    let mut border_nb: Vec<Vec<VertexId>> = vec![Vec::new(); n];
    let mut folds: Vec<Vec<(VertexId, CreaseAssignment)>> = vec![Vec::new(); n];
    for c in &cp.creases {
        if c.v0 >= n || c.v1 >= n {
            continue;
        }
        match c.assignment {
            CreaseAssignment::Border => {
                border_nb[c.v0].push(c.v1);
                border_nb[c.v1].push(c.v0);
            }
            a if a.is_fold() => {
                folds[c.v0].push((c.v1, a));
                folds[c.v1].push((c.v0, a));
            }
            _ => {}
        }
    }
    let dir = |a: VertexId, b: VertexId| {
        let d = cp.vertices[b].position - cp.vertices[a].position;
        let l = d.norm();
        (l > 0.0).then(|| d / l)
    };
    // ¿Sigue recto el borde en `v` viniendo de `from` y yendo a `to`?
    let recto = |from: VertexId, v: VertexId, to: VertexId| match (dir(from, v), dir(v, to)) {
        (Some(a), Some(b)) => {
            a.dot(&b) > 0.0 && (a.x * b.y - a.y * b.x).abs() <= LOCAL_ANGLE_TOLERANCE
        }
        _ => false,
    };
    // Lados rectos: cadenas maximales de aristas de borde colineales.
    let mut visto = std::collections::HashSet::new();
    let mut lados: Vec<Vec<VertexId>> = Vec::new();
    for c in cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Border) {
        if c.v0 >= n || c.v1 >= n || visto.contains(&(c.v0.min(c.v1), c.v0.max(c.v1))) {
            continue;
        }
        let mut cadena = vec![c.v0, c.v1];
        visto.insert((c.v0.min(c.v1), c.v0.max(c.v1)));
        // Hacia delante y hacia atrás, mientras el vértice tenga exactamente dos vecinos de borde
        // y la arista siga recta.
        for sentido in 0..2 {
            loop {
                let l = cadena.len();
                let (prev, cur) = if sentido == 0 {
                    (cadena[l - 2], cadena[l - 1])
                } else {
                    (cadena[1], cadena[0])
                };
                if border_nb[cur].len() != 2 {
                    break;
                }
                let Some(&sig) = border_nb[cur].iter().find(|&&w| w != prev) else { break };
                if !recto(prev, cur, sig) || cadena.contains(&sig) {
                    break;
                }
                visto.insert((cur.min(sig), cur.max(sig)));
                if sentido == 0 {
                    cadena.push(sig);
                } else {
                    cadena.insert(0, sig);
                }
            }
        }
        lados.push(cadena);
    }
    let mut tiras = Vec::new();
    for lado in &lados {
        let (a, z) = (lado[0], lado[lado.len() - 1]);
        let Some(eje) = dir(a, z) else { continue };
        let pos = |v: VertexId| (cp.vertices[v].position - cp.vertices[a].position).dot(&eje);
        // Puntos de pliegue del lado: vértices interiores a la cadena con algún pliegue.
        let puntos: Vec<VertexId> =
            lado[1..lado.len() - 1].iter().copied().filter(|&v| !folds[v].is_empty()).collect();
        // Candidato: UN solo pliegue y perpendicular al lado.
        let candidato = |v: VertexId| -> Option<CreaseAssignment> {
            let [(otro, asign)] = folds[v][..] else { return None };
            let d = dir(v, otro)?;
            (d.dot(&eje).abs() <= LOCAL_ANGLE_TOLERANCE).then_some(asign)
        };
        for i in 0..puntos.len().saturating_sub(1) {
            let (p, q) = (puntos[i], puntos[i + 1]);
            let (Some(ap), Some(aq)) = (candidato(p), candidato(q)) else { continue };
            if ap != aq {
                continue;
            }
            let antes = if i == 0 { pos(a) } else { pos(puntos[i - 1]) };
            let despues = if i + 2 < puntos.len() { pos(puntos[i + 2]) } else { pos(z) };
            let (izq, medio, der) = (pos(p) - antes, pos(q) - pos(p), despues - pos(q));
            let menor = |x: f64, y: f64| x < y * (1.0 - STRICT_REL);
            if menor(medio, izq) && menor(medio, der) {
                tiras.push(BorderStrip {
                    vertices: [p, q],
                    positions: [position(cp, p), position(cp, q)],
                    lengths: [izq, medio, der],
                });
            }
        }
    }
    tiras
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cp::{Crease, CreaseAssignment, CreasePattern, Vertex};
    use nalgebra::Point2;

    fn v(x: f64, y: f64, borde: bool) -> Vertex {
        Vertex { position: Point2::new(x, y), is_boundary: borde }
    }

    fn c(a: usize, b: usize, asignacion: CreaseAssignment) -> Crease {
        let objetivo = match asignacion {
            CreaseAssignment::Mountain => -1.0,
            CreaseAssignment::Valley => 1.0,
            _ => 0.0,
        };
        Crease { v0: a, v1: b, assignment: asignacion, target_fold_angle: objetivo }
    }

    /// Un vértice del borde en el origen con el borde recto (a izquierda y derecha) y un pliegue
    /// por cada ángulo de `angulos` (grados, entre 0 y 180), con la asignación dada.
    fn abanico(angulos: &[f64], asignacion: CreaseAssignment) -> CreasePattern {
        let mut vertices = vec![v(0.0, 0.0, true), v(-1.0, 0.0, true), v(1.0, 0.0, true)];
        let mut creases =
            vec![c(0, 1, CreaseAssignment::Border), c(0, 2, CreaseAssignment::Border)];
        for (i, a) in angulos.iter().enumerate() {
            let r = a.to_radians();
            vertices.push(v(r.cos(), r.sin(), false));
            creases.push(c(0, 3 + i, asignacion));
        }
        CreasePattern { vertices, creases, faces: vec![] }
    }

    #[test]
    fn fan_60_30_30_60_mmm_falla() {
        // Sectores 60, 30, 30, 60 con tres montes: el pequeño del medio queda entre dos grandes
        // con el mismo signo (Big-Little-Big), y no se pliega plano.
        let cp = abanico(&[60.0, 90.0, 120.0], CreaseAssignment::Mountain);
        let defectos = border_defects(&cp);
        assert_eq!(defectos.fans.len(), 1, "{defectos:?}");
        assert_eq!(defectos.fans[0].vertex, 0);
        assert_eq!(defectos.fans[0].position, (0.0, 0.0));
        assert!(defectos.strips.is_empty());
    }

    #[test]
    fn fan_45x4_mmm_pliega() {
        // Con sectores iguales todo pliega.
        let cp = abanico(&[45.0, 90.0, 135.0], CreaseAssignment::Mountain);
        assert!(border_defects(&cp).fans.is_empty());
        // Y el mismo abanico desigual con M/V alternados (crimp) también.
        let mut cp = abanico(&[60.0, 90.0, 120.0], CreaseAssignment::Mountain);
        cp.creases[3].assignment = CreaseAssignment::Valley;
        assert!(border_defects(&cp).fans.is_empty());
    }

    /// Un lado inferior de longitud `ancho` con dos pliegues perpendiculares que salen de él en
    /// `xa` y `xb` (terminan dentro del papel). Devuelve el patrón y los ids de los dos vértices.
    fn tira(
        xa: f64,
        xb: f64,
        ancho: f64,
        a: CreaseAssignment,
        b: CreaseAssignment,
    ) -> (CreasePattern, [usize; 2]) {
        let alto = 4.0;
        let vertices = vec![
            v(0.0, 0.0, true),
            v(xa, 0.0, true),
            v(xb, 0.0, true),
            v(ancho, 0.0, true),
            v(ancho, alto, true),
            v(0.0, alto, true),
            v(xa, alto / 2.0, false),
            v(xb, alto / 2.0, false),
        ];
        let creases = vec![
            c(0, 1, CreaseAssignment::Border),
            c(1, 2, CreaseAssignment::Border),
            c(2, 3, CreaseAssignment::Border),
            c(3, 4, CreaseAssignment::Border),
            c(4, 5, CreaseAssignment::Border),
            c(5, 0, CreaseAssignment::Border),
            c(1, 6, a),
            c(2, 7, b),
        ];
        (CreasePattern { vertices, creases, faces: vec![] }, [1, 2])
    }

    #[test]
    fn strip_5_1_3_vv_falla() {
        let (cp, ids) = tira(5.0, 6.0, 9.0, CreaseAssignment::Valley, CreaseAssignment::Valley);
        let defectos = border_defects(&cp);
        assert_eq!(defectos.strips.len(), 1, "{defectos:?}");
        assert_eq!(defectos.strips[0].vertices, ids);
        assert_eq!(defectos.strips[0].lengths, [5.0, 1.0, 3.0]);
        assert_eq!(defectos.strips[0].positions, [(5.0, 0.0), (6.0, 0.0)]);
        assert!(defectos.fans.is_empty(), "un vértice con un solo pliegue siempre pliega");
        // Con montes en vez de valles, lo mismo.
        let (cp, _) = tira(5.0, 6.0, 9.0, CreaseAssignment::Mountain, CreaseAssignment::Mountain);
        assert_eq!(border_defects(&cp).strips.len(), 1);
    }

    #[test]
    fn strip_vm_pliega() {
        // Mismas longitudes, pliegues OPUESTOS: un crimp lo resuelve.
        let (cp, _) = tira(5.0, 6.0, 9.0, CreaseAssignment::Valley, CreaseAssignment::Mountain);
        assert!(border_defects(&cp).strips.is_empty());
    }

    #[test]
    fn strip_3_3_5_vv_no_se_acusa() {
        // El tramo del medio (3) no es ESTRICTAMENTE menor que su vecino (3): el vecino cabe
        // doblado encima. Nada que acusar.
        let (cp, _) = tira(3.0, 6.0, 11.0, CreaseAssignment::Valley, CreaseAssignment::Valley);
        assert!(border_defects(&cp).strips.is_empty());
        // Y uno mayor que sus vecinos tampoco.
        let (cp, _) = tira(1.0, 4.0, 5.0, CreaseAssignment::Valley, CreaseAssignment::Valley);
        assert!(border_defects(&cp).strips.is_empty());
    }

    /// GARANTIZA que el módulo NO está conectado a ningún validador ni a ningún asignador: si
    /// alguno lo llamara, un patrón con figura podría pasar a rechazado (ADR-0009: avisar, no
    /// vetar). Solo lo consultan `figure-protocol` y el editor, cuando YA no hay figura.
    #[test]
    fn no_esta_conectado_a_los_validadores() {
        for (nombre, fuente) in [
            ("flat_fold.rs", include_str!("flat_fold.rs")),
            ("flat_diagnosis.rs", include_str!("flat_diagnosis.rs")),
            ("validate.rs", include_str!("validate.rs")),
            ("mv_assign.rs", include_str!("mv_assign.rs")),
            ("molecule.rs", include_str!("molecule.rs")),
            ("box_pleating.rs", include_str!("box_pleating.rs")),
            ("layer_order.rs", include_str!("layer_order.rs")),
        ] {
            assert!(!fuente.contains("border_fold"), "{nombre} no debe llamar a border_fold");
        }
    }
}
