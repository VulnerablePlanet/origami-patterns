//! Modelo de plegado del cliente: crease pattern + trayectoria resuelta +
//! índice de frame, más la construcción PURA de buffers de malla.
//!
//! El estado de verdad es siempre `FoldState` + índice de frame (preparando el
//! undo/redo de 2.7); las posiciones 3D salen de
//! `engine::bar_hinge::reconstruct_positions` (vía los frames de la
//! trayectoria) y los transforms de Bevy son SOLO salida de render.

use bevy::math::Vec3;
use engine::bar_hinge::{bar_hinge_solve, BarHingeConfig, FoldTrajectory};
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::fold_state::FoldState;
use nalgebra::Point3;

/// Fixture Miura 3×3 embebido en el binario (WASM-compatible: sin filesystem).
pub const MIURA_3X3_JSON: &str = include_str!("../../engine/tests/fixtures/miura_3x3.json");

/// Convierte coordenadas del engine (papel en el plano XY, pliegue en Z) a
/// coordenadas de render de Bevy (Y hacia arriba): (x, y, z) → (x, z, y).
/// El cambio de quiralidad no afecta al render (material de doble cara) y las
/// normales se calculan DESPUÉS de la conversión.
pub fn engine_to_render(p: &Point3<f64>) -> Vec3 {
    Vec3::new(p.x as f32, p.z as f32, p.y as f32)
}

/// Modelo cargado: patrón, trayectoria de plegado y frame actual.
pub struct FoldModel {
    pub cp: CreasePattern,
    pub trajectory: FoldTrajectory,
    /// Índice del frame actual dentro de `trajectory.frames` (el estado de
    /// verdad junto con el `FoldState` de ese frame).
    pub frame_index: usize,
}

impl FoldModel {
    /// Carga un CP desde JSON y resuelve su trayectoria de plegado completa.
    pub fn from_json(json: &str) -> Result<Self, String> {
        let cp = CreasePattern::from_json_str(json).map_err(|e| e.to_string())?;
        let trajectory =
            bar_hinge_solve(&cp, &BarHingeConfig::default()).map_err(|e| e.to_string())?;
        if trajectory.frames.is_empty() {
            return Err("la trayectoria no contiene frames".into());
        }
        Ok(Self { cp, trajectory, frame_index: 0 })
    }

    pub fn frame_count(&self) -> usize {
        self.trajectory.frames.len()
    }

    /// Avanza (`+`) o retrocede (`−`) el frame actual, saturando en los extremos.
    pub fn step(&mut self, delta: isize) {
        let last = self.frame_count() as isize - 1;
        self.frame_index = (self.frame_index as isize + delta).clamp(0, last) as usize;
    }

    /// `FoldState` del frame actual (la fuente de verdad física).
    pub fn current_fold_state(&self) -> &FoldState {
        &self.trajectory.frames[self.frame_index].state
    }

    /// Posiciones de los vértices del frame actual, ya en coordenadas de render.
    pub fn current_positions(&self) -> Vec<Vec3> {
        self.trajectory.frames[self.frame_index]
            .positions
            .iter()
            .map(engine_to_render)
            .collect()
    }

    /// Pares (v0, v1) de las creases PLEGABLES (montaña/valle), con su índice
    /// de crease original; las `Border`/`Flat` no son objetivo de interacción.
    pub fn foldable_creases(&self) -> Vec<(usize, (usize, usize))> {
        self.cp
            .creases
            .iter()
            .enumerate()
            .filter(|(_, c)| c.assignment.is_fold())
            .map(|(i, c)| (i, (c.v0, c.v1)))
            .collect()
    }
}

/// Triangulación en abanico de las caras (los polígonos del CP son convexos y
/// CCW por contrato del formato; ver `docs/cp-format.md`).
pub fn triangulate_fan(cp: &CreasePattern) -> Vec<[usize; 3]> {
    let mut triangles = Vec::new();
    for face in &cp.faces {
        for i in 1..face.vertices.len().saturating_sub(1) {
            triangles.push([face.vertices[0], face.vertices[i], face.vertices[i + 1]]);
        }
    }
    triangles
}

/// Buffers listos para volcar en un `Mesh` de Bevy (sombreado plano:
/// vértices duplicados por triángulo, con la normal de su cara).
pub struct MeshBuffers {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

/// Construye los buffers de render a partir de la triangulación y las
/// posiciones actuales. Puro: no toca assets ni ECS.
pub fn build_mesh_buffers(triangles: &[[usize; 3]], positions: &[Vec3]) -> MeshBuffers {
    let mut buffers = MeshBuffers {
        positions: Vec::with_capacity(triangles.len() * 3),
        normals: Vec::with_capacity(triangles.len() * 3),
        indices: Vec::with_capacity(triangles.len() * 3),
    };
    for tri in triangles {
        let [a, b, c] = [positions[tri[0]], positions[tri[1]], positions[tri[2]]];
        let normal = (b - a).cross(c - a).normalize_or_zero();
        for p in [a, b, c] {
            buffers.indices.push(buffers.positions.len() as u32);
            buffers.positions.push(p.to_array());
            buffers.normals.push(normal.to_array());
        }
    }
    buffers
}

/// Color de referencia por asignación de crease (montaña/valle bien
/// diferenciadas; la vista 2D de 2.6 reutilizará esta convención).
pub fn crease_base_color(assignment: CreaseAssignment) -> Option<[f32; 3]> {
    match assignment {
        CreaseAssignment::Mountain => Some([0.85, 0.25, 0.20]),
        CreaseAssignment::Valley => Some([0.20, 0.45, 0.90]),
        CreaseAssignment::Border => Some([0.30, 0.30, 0.32]),
        // Las aristas auxiliares de triangulación no se dibujan.
        CreaseAssignment::Flat => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA: el fixture Miura 3×3 carga, la trayectoria resuelve con
    /// frames no vacíos y el stepping satura en ambos extremos sin panic.
    #[test]
    fn fixture_loads_solves_and_step_saturates() {
        let mut model = FoldModel::from_json(MIURA_3X3_JSON).expect("el fixture debe resolver");
        assert!(model.frame_count() > 1, "se esperan varios frames de continuación");
        assert_eq!(model.frame_index, 0);
        model.step(-5);
        assert_eq!(model.frame_index, 0, "debe saturar en el frame 0");
        model.step(3);
        assert_eq!(model.frame_index, 3);
        model.step(isize::MAX - 10);
        assert_eq!(model.frame_index, model.frame_count() - 1, "debe saturar en el último frame");
        // El estado de verdad acompaña al índice: en el último frame los
        // ángulos de pliegue no son todos cero.
        assert!(model.current_fold_state().fold_angles.iter().any(|a| a.abs() > 1e-3));
    }

    /// GARANTIZA: los buffers de malla son consistentes — un vértice por
    /// esquina de triángulo, normales unitarias y todos los índices en rango.
    #[test]
    fn mesh_buffers_are_consistent() {
        let model = FoldModel::from_json(MIURA_3X3_JSON).unwrap();
        let triangles = triangulate_fan(&model.cp);
        assert!(!triangles.is_empty());
        for tri in &triangles {
            assert!(tri.iter().all(|&v| v < model.cp.vertices.len()), "índice fuera de rango");
        }
        let buffers = build_mesh_buffers(&triangles, &model.current_positions());
        assert_eq!(buffers.positions.len(), triangles.len() * 3);
        assert_eq!(buffers.normals.len(), buffers.positions.len());
        assert_eq!(buffers.indices.len(), buffers.positions.len());
        for n in &buffers.normals {
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            assert!((len - 1.0).abs() < 1e-4, "normal no unitaria: {n:?}");
        }
    }

    /// GARANTIZA: la conversión engine→render intercambia Y y Z (papel plano
    /// sobre el "suelo" XZ de Bevy, pliegue hacia arriba en Y).
    #[test]
    fn engine_to_render_swaps_up_axis() {
        let p = Point3::new(1.0, 2.0, 3.0);
        assert_eq!(engine_to_render(&p), Vec3::new(1.0, 3.0, 2.0));
    }
}
