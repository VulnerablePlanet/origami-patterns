//! Malla de la FIGURA FINAL lista para pintar (cambio `estado-plano-con-capas`, F3-C2).
//!
//! Puro: de un `FigureMesh` (f64 exactos del motor) a buffers `f32` de Bevy, sin ECS ni assets.
//!
//! # Convenio de z que pinta el visor
//!
//! El visor pinta la z de la figura TAL CUAL: `z = k * grosor` con `k` el escalón de capa que
//! calculó el motor (`flat_figure`), pasada a render con `engine_to_render` (x, z, -y). La
//! FÍSICA (barra de plegado) usa el convenio de z OPUESTO: la figura queda espejada en z respecto
//! a ella (medido en la exploración de la transición: 0/N bisagras M/V con su signo, N/N
//! espejada). Aquí NO se unifican (es la tarea F4-T0): solo se documenta cuál se pinta.

use bevy::prelude::Vec3;
use figure_protocol::FigureMesh;
use nalgebra::Point3;

use crate::fold_model::engine_to_render;

/// Factor con que se exagera la altura de capa en el modo «Capas separadas».
pub const SEPARATION_FACTOR: f64 = 20.0;

/// Cómo se pinta la altura de las capas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayerMode {
    /// El grosor real del papel (las capas casi se tocan).
    #[default]
    RealThickness,
    /// La altura de capa ×[`SEPARATION_FACTOR`], para ver el orden de las capas.
    Separated,
}

impl LayerMode {
    /// Multiplicador de la altura de capa.
    pub fn z_scale(self) -> f64 {
        match self {
            LayerMode::RealThickness => 1.0,
            LayerMode::Separated => SEPARATION_FACTOR,
        }
    }
}

/// Buffers de render de la figura (sombreado plano: vértices duplicados por triángulo).
#[derive(Debug, Default, PartialEq)]
pub struct FigureBuffers {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Color por vértice (multiplica al color base del material).
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

/// Construye los buffers de `mesh` con la altura de capa de `mode`. Un triángulo con un nodo
/// fuera de rango se OMITE (la malla viene de un cable: nunca debe hacer entrar en pánico).
pub fn figure_buffers(mesh: &FigureMesh, mode: LayerMode) -> FigureBuffers {
    let max_k = mesh.nodes.iter().map(|n| n[1]).max().unwrap_or(0).max(1) as f32;
    let mut out = FigureBuffers::default();
    for tri in &mesh.triangles {
        let corners = [tri[1], tri[2], tri[3]];
        let Some(p) = corners
            .map(|n| node_render_position(mesh, n, mode))
            .into_iter()
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        for (corner, pos) in corners.iter().zip(&p) {
            out.indices.push(out.positions.len() as u32);
            out.positions.push(pos.to_array());
            out.normals.push(normal.to_array());
            out.colors.push(match mode {
                LayerMode::RealThickness => [1.0, 1.0, 1.0, 1.0],
                LayerMode::Separated => {
                    // Mas clara cuanto mas alta la capa: se lee el orden de apilado.
                    let k = mesh.nodes[*corner as usize][1] as f32;
                    let c = 0.55 + 0.45 * (k / max_k);
                    [c, c, c, 1.0]
                }
            });
        }
    }
    out
}

/// Posición de render del nodo `node` (índice en `mesh.nodes`), si existe.
pub fn node_render_position(mesh: &FigureMesh, node: u32, mode: LayerMode) -> Option<Vec3> {
    let [point, k] = *mesh.nodes.get(node as usize)?;
    let [x, y] = *mesh.points.get(point as usize)?;
    let z = f64::from(k) * mesh.thickness * mode.z_scale();
    Some(engine_to_render(&Point3::new(x, y, z)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::generators;
    use figure_protocol::{run_job, FigureRequest, FigureVerdict, MeshStats, PROTOCOL};

    /// Un triángulo a mano: nodos a alturas k = 0, 1, 2 con grosor 0.5.
    fn tiny() -> FigureMesh {
        FigureMesh {
            thickness: 0.5,
            points: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            nodes: vec![[0, 0], [1, 1], [2, 2]],
            triangles: vec![[0, 0, 1, 2]],
            face_flipped: vec![false],
            notes: vec![],
            stats: MeshStats::default(),
            bar_strain: None,
        }
    }

    fn waterbomb3() -> FigureMesh {
        let cp = generators::waterbomb(3, 1.0).unwrap().to_crease_pattern().unwrap();
        let req = FigureRequest { protocol: PROTOCOL, job: 1, cp, work_cap: None, thickness: None };
        match run_job(&req, |_, _| {}, || true).unwrap().verdict {
            FigureVerdict::Figure(m) => *m,
            other => panic!("el waterbomb 3 debe dar figura: {other:?}"),
        }
    }

    /// GARANTIZA: la z de un nodo es k·grosor, y al render va a Y (x, z, -y).
    #[test]
    fn real_thickness_paints_z_as_k_times_thickness() {
        let m = tiny();
        let p = node_render_position(&m, 2, LayerMode::RealThickness).unwrap();
        assert_eq!(p, Vec3::new(0.0, 1.0, -1.0), "k=2, grosor 0.5 -> altura 1.0");
    }

    /// GARANTIZA: «Capas separadas» multiplica la altura por 20 y NO toca x ni y.
    #[test]
    fn separated_layers_multiply_the_height_by_twenty() {
        let m = tiny();
        let real = node_render_position(&m, 2, LayerMode::RealThickness).unwrap();
        let sep = node_render_position(&m, 2, LayerMode::Separated).unwrap();
        assert_eq!(sep.y, real.y * 20.0);
        assert_eq!((sep.x, sep.z), (real.x, real.z));
    }

    /// GARANTIZA: tres vértices e índices por triángulo, normales unitarias y un color por vértice.
    #[test]
    fn buffers_have_three_vertices_per_triangle_with_unit_normals() {
        let b = figure_buffers(&tiny(), LayerMode::RealThickness);
        assert_eq!(b.positions.len(), 3);
        assert_eq!(b.indices, vec![0, 1, 2]);
        assert_eq!(b.colors.len(), 3);
        let n = Vec3::from_array(b.normals[0]);
        assert!((n.length() - 1.0).abs() < 1e-5, "normal unitaria, no {n:?}");
    }

    /// GARANTIZA: un nodo o un triángulo fuera de rango se omite sin entrar en pánico.
    #[test]
    fn a_triangle_with_a_bad_node_is_skipped() {
        let mut m = tiny();
        m.triangles.push([0, 0, 1, 99]);
        m.nodes.push([42, 0]); // punto inexistente
        m.triangles.push([0, 0, 1, 3]);
        let b = figure_buffers(&m, LayerMode::RealThickness);
        assert_eq!(b.indices.len(), 3, "solo sobrevive el triángulo válido");
        assert!(node_render_position(&m, 3, LayerMode::RealThickness).is_none());
        assert!(node_render_position(&m, 99, LayerMode::RealThickness).is_none());
    }

    /// GARANTIZA, sobre una figura REAL del motor: todo finito, 3 índices por triángulo y la
    /// altura separada es exactamente 20× la real.
    #[test]
    fn a_real_figure_gives_finite_buffers_and_scales_by_twenty() {
        let m = waterbomb3();
        let real = figure_buffers(&m, LayerMode::RealThickness);
        let sep = figure_buffers(&m, LayerMode::Separated);
        assert_eq!(real.indices.len(), m.triangles.len() * 3);
        assert!(real.positions.iter().flatten().all(|c| c.is_finite()));
        let max_y = |b: &FigureBuffers| b.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!(max_y(&real) > 0.0, "la figura tiene varias capas");
        assert!((max_y(&sep) - max_y(&real) * 20.0).abs() < 1e-4);
    }

    /// GARANTIZA: en «Capas separadas» las capas altas son más claras que las bajas (para leer
    /// el orden); en grosor real el color es uniforme.
    #[test]
    fn separated_layers_are_shaded_by_height() {
        let m = tiny();
        let sep = figure_buffers(&m, LayerMode::Separated);
        let real = figure_buffers(&m, LayerMode::RealThickness);
        assert!(real.colors.windows(2).all(|w| w[0] == w[1]));
        assert!(sep.colors[2][0] > sep.colors[0][0], "la capa alta es mas clara");
    }
}
