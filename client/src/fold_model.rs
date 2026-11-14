//! Modelo de plegado del cliente: crease pattern + trayectoria resuelta +
//! posición fraccional sobre ella, más la construcción PURA de buffers de malla.
//!
//! El estado de verdad es siempre `FoldState` + posición en la trayectoria
//! (preparando el undo/redo de 2.7); las posiciones 3D salen de
//! `engine::bar_hinge::reconstruct_positions` y los transforms de Bevy son
//! SOLO salida de render.
//!
//! Procedencia del estado: un estado puede ser (a) un frame EXACTO de la
//! trayectoria, (b) una interpolación lineal entre frames (scrubbing del
//! gizmo/slider; aproximación de render, ligeramente fuera de la variedad) o
//! (c) el resultado de `project_to_valid_configuration` (válido < 1e-9). El
//! flag `interpolated` distingue (b), porque el engine RECHAZA estados de
//! partida con residuo > 1e-9: antes de un drag de vértice hay que hacer snap
//! al frame exacto más cercano (`ensure_exact_drag_start`).

use crate::fold_fraction;
use crate::gizmo_arc;
use bevy::math::Vec3;
use engine::bar_hinge::{bar_hinge_solve, reconstruct_positions, BarHingeConfig, FoldTrajectory};
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::fold_state::FoldState;
use nalgebra::Point3;

/// Fixture Miura 3×3 embebido en el binario (WASM-compatible: sin filesystem).
pub const MIURA_3X3_JSON: &str = include_str!("../../engine/tests/fixtures/miura_3x3.json");

/// Convierte coordenadas del engine (papel en el plano XY, pliegue en Z) a
/// coordenadas de render de Bevy (Y hacia arriba): (x, y, z) → (x, z, −y).
///
/// Es una ROTACIÓN (determinante +1), no el intercambio (x, z, y) de antes: ese
/// era un reflejo y el modelo se veía en espejo respecto a su patrón. La y del
/// papel va a −Z, el «arriba» de la cámara cenital, igual que en
/// `editor::paper_point_to_render`.
pub fn engine_to_render(p: &Point3<f64>) -> Vec3 {
    Vec3::new(p.x as f32, p.z as f32, -p.y as f32)
}

/// Fracción del camino punto→ojo que se adelantan las líneas de pliegue para
/// ganar el desempate de profundidad. Ver [`toward_eye`].
pub const DEPTH_OFFSET_RATIO: f32 = 0.002;

/// Adelanta un punto hacia el OJO una fracción de su distancia a la cámara.
///
/// # El problema que resuelve
///
/// Las líneas de pliegue se dibujan EXACTAMENTE sobre la superficie del papel:
/// son coplanares con los triángulos de la malla. En un buffer de profundidad
/// de precisión finita eso es un empate, y quién gana depende del ángulo de
/// vista — así que al girar el papel los pliegues parpadean y desaparecen a
/// trozos. No es la luz ni el material: es z-fighting.
///
/// # Por qué hacia el ojo y no a lo largo de la normal
///
/// Desplazar por la normal de la superficie funcionaría por una cara y METERÍA
/// la línea DENTRO del papel por la otra, y este papel se mira por los dos
/// lados. Hacia el ojo es correcto se mire desde donde se mire.
///
/// # Por qué una fracción y no una distancia
///
/// El desplazamiento es RELATIVO a la distancia a la cámara, así que su efecto
/// en pantalla es el mismo de cerca que de lejos. Una constante en unidades de
/// mundo tendría que valer a la vez para un papel de 2 unidades visto desde
/// medio metro y para uno encuadrado entero: no existe tal número. Es el mismo
/// criterio de tolerancias RELATIVAS que usa el engine en `planar` y `molecule`.
pub fn toward_eye(p: Vec3, eye: Vec3) -> Vec3 {
    p + (eye - p) * DEPTH_OFFSET_RATIO
}

/// Modelo cargado: patrón, trayectoria de plegado y estado actual.
pub struct FoldModel {
    pub cp: CreasePattern,
    pub trajectory: FoldTrajectory,
    /// Posición fraccional sobre la trayectoria, en `[0, frames−1]`. Junto con
    /// `state` es el estado de verdad (los transforms de Bevy nunca lo son).
    position: f64,
    /// Estado de verdad físico actual (ver la nota de procedencia del módulo).
    state: FoldState,
    /// `true` si `state` proviene de interpolación lineal entre frames (no
    /// exactamente sobre la variedad de cierre de lazos).
    interpolated: bool,
    /// `true` si `state` proviene de `project_to_valid_configuration` (válido
    /// sobre la variedad, pero NO derivable de la posición fraccional): su
    /// snapshot debe guardar los ángulos exactos (ver [`FoldSnapshot`]).
    projected: bool,
    /// Crease de mayor recorrido angular en la trayectoria: parametriza el
    /// lookup inverso posición↔ángulo tras una proyección (es monótona por
    /// construcción: el solver la conduce por continuación).
    driving_crease: usize,
}

/// Instantánea EXACTA del estado de plegado para el undo/redo de 2.7 (siempre
/// sobre `FoldState` + posición fraccional, NUNCA sobre transforms de Bevy).
///
/// Política de snapshots (la misma política de snap del inicio de drag): los
/// estados de trayectoria/scrubbing NO guardan ángulos interpolados crudos —
/// violarían el gate 1e-9 del engine como estado de partida — sino la posición
/// fraccional, y la restauración los re-deriva por el MISMO camino validado
/// (`set_position`), preservando la procedencia exacto/interpolado. Los
/// estados proyectados se guardan con sus ángulos EXACTOS (ya válidos < 1e-9).
#[derive(Debug, Clone, PartialEq)]
pub enum FoldSnapshot {
    /// Estado derivable de la trayectoria (frame exacto o scrubbing).
    Trajectory { position: f64 },
    /// Estado proyectado por el engine: ángulos exactos + posición fraccional
    /// re-sincronizada (la que dejó `adopt_projected_state`).
    Projected { state: FoldState, position: f64 },
}

impl FoldModel {
    /// Carga un CP desde JSON y resuelve su trayectoria de plegado completa.
    pub fn from_json(json: &str) -> Result<Self, String> {
        let cp = CreasePattern::from_json_str(json).map_err(|e| e.to_string())?;
        Self::from_cp(cp)
    }

    /// Monta el modelo desde un CP ya parseado (candidatos de 2.8: llegan
    /// validados de `candidates`), resolviendo su trayectoria completa. Un
    /// documento nuevo SIEMPRE arranca plano (posición 0 de la trayectoria).
    pub fn from_cp(cp: CreasePattern) -> Result<Self, String> {
        let trajectory =
            bar_hinge_solve(&cp, &BarHingeConfig::default()).map_err(|e| e.to_string())?;
        Self::from_trajectory(cp, trajectory)
    }

    /// Monta el modelo con una trayectoria YA resuelta para `cp` (la que
    /// devuelve `engine::validate::validate_and_solve`): resolverla otra vez
    /// cuesta lo mismo que validar, y con un patrón grande son minutos.
    pub fn from_trajectory(cp: CreasePattern, trajectory: FoldTrajectory) -> Result<Self, String> {
        if trajectory.frames.is_empty() {
            return Err("la trayectoria no contiene frames".into());
        }
        let driving_crease = driving_crease_of(&trajectory);
        let state = trajectory.frames[0].state.clone();
        Ok(Self {
            cp,
            trajectory,
            position: 0.0,
            state,
            interpolated: false,
            projected: false,
            driving_crease,
        })
    }

    pub fn frame_count(&self) -> usize {
        self.trajectory.frames.len()
    }

    fn last_index(&self) -> usize {
        self.frame_count() - 1
    }

    /// Posición fraccional actual sobre la trayectoria.
    pub fn position(&self) -> f64 {
        self.position
    }

    /// Índice de la crease conductora (la de mayor recorrido angular).
    pub fn driving_crease(&self) -> usize {
        self.driving_crease
    }

    /// Fracción de plegado actual en [0, 1]: 0 = plano, 1 = target (slider 2.4).
    pub fn fraction(&self) -> f64 {
        fold_fraction::position_to_fraction(self.position, self.last_index())
    }

    /// Coloca el modelo en una fracción de plegado (0 = plano, 1 = target),
    /// saturando fuera de rango. Coherente con ←/→: ambos mutan la MISMA
    /// posición fraccional subyacente.
    pub fn set_fraction(&mut self, fraction: f64) {
        self.set_position(fold_fraction::fraction_to_position(fraction, self.last_index()));
    }

    /// Coloca el modelo en una posición fraccional de la trayectoria: frame
    /// exacto si `position` es (casi) entera, interpolación lineal si no.
    pub fn set_position(&mut self, position: f64) {
        let p = fold_fraction::clamp_position(position, self.last_index());
        let nearest = p.round();
        if (p - nearest).abs() < fold_fraction::INTEGER_SNAP_EPS {
            self.position = nearest;
            self.state = self.trajectory.frames[nearest as usize].state.clone();
            self.interpolated = false;
        } else {
            self.position = p;
            self.state = FoldState {
                fold_angles: fold_fraction::interpolate_fold_angles(&self.trajectory.frames, p),
            };
            self.interpolated = true;
        }
        self.projected = false;
    }

    /// Avanza (`+`) o retrocede (`−`) frames enteros, saturando en los extremos
    /// (desde una posición fraccional re-alinea con la rejilla de frames).
    pub fn step(&mut self, delta: isize) {
        self.set_position(fold_fraction::step_position(self.position, delta, self.last_index()));
    }

    /// `FoldState` del estado actual (la fuente de verdad física).
    pub fn current_fold_state(&self) -> &FoldState {
        &self.state
    }

    /// Posiciones de los vértices del estado actual, ya en coordenadas de
    /// render. Siempre reconstruidas desde `state` (mismo gauge — cara 0
    /// anclada — que los frames de la trayectoria, que el solver construye con
    /// la misma `reconstruct_positions`).
    pub fn current_positions(&self) -> Vec<Vec3> {
        reconstruct_positions(&self.cp, &self.state.fold_angles)
            .iter()
            .map(engine_to_render)
            .collect()
    }

    /// Posiciones 3D actuales en coordenadas del ENGINE (`Point3`, no render):
    /// las que consume `engine::physics` para arrancar una `PhysicsSession`
    /// desde la forma plegada actual (8.7).
    pub fn engine_positions(&self) -> Vec<Point3<f64>> {
        reconstruct_positions(&self.cp, &self.state.fold_angles)
    }

    /// Adopta un estado devuelto por `project_to_valid_configuration` (válido
    /// sobre la variedad) y re-sincroniza la posición fraccional vía lookup
    /// inverso del ángulo de la crease conductora (mantiene coherentes las
    /// flechas ←/→ y el slider tras un drag).
    pub fn adopt_projected_state(&mut self, state: FoldState) {
        self.position = gizmo_arc::position_for_crease_angle(
            &self.trajectory.frames,
            self.driving_crease,
            state.fold_angles[self.driving_crease],
        );
        self.state = state;
        self.interpolated = false;
        self.projected = true;
    }

    /// Instantánea del estado actual para el historial (2.7), según la
    /// política de procedencia de [`FoldSnapshot`].
    pub fn snapshot(&self) -> FoldSnapshot {
        if self.projected {
            FoldSnapshot::Projected { state: self.state.clone(), position: self.position }
        } else {
            FoldSnapshot::Trajectory { position: self.position }
        }
    }

    /// Restaura una instantánea del historial: los snapshots de trayectoria se
    /// re-derivan por `set_position` (misma procedencia exacto/interpolado);
    /// los proyectados recuperan sus ángulos EXACTOS y su posición, sin pasar
    /// otra vez por el lookup inverso (restauración bit a bit).
    pub fn restore(&mut self, snapshot: &FoldSnapshot) {
        match snapshot {
            FoldSnapshot::Trajectory { position } => self.set_position(*position),
            FoldSnapshot::Projected { state, position } => {
                self.state = state.clone();
                self.position = *position;
                self.interpolated = false;
                self.projected = true;
            }
        }
    }

    /// Garantiza un estado de partida VÁLIDO para un drag de vértice: si el
    /// estado actual proviene de interpolación (fuera de la variedad), hace
    /// snap al frame exacto más cercano. Los frames exactos y los estados
    /// proyectados ya son válidos y no se tocan.
    pub fn ensure_exact_drag_start(&mut self) {
        if self.interpolated {
            self.set_position(self.position.round());
        }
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

/// Crease plegable con mayor recorrido angular entre el primer y último frame.
fn driving_crease_of(trajectory: &FoldTrajectory) -> usize {
    let first = &trajectory.frames[0].state.fold_angles;
    let last = &trajectory.frames[trajectory.frames.len() - 1].state.fold_angles;
    (0..first.len())
        .max_by(|&a, &b| {
            let da = (last[a] - first[a]).abs();
            let db = (last[b] - first[b]).abs();
            da.total_cmp(&db)
        })
        .unwrap_or(0)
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

/// Como [`build_mesh_buffers`] pero ESCRIBIENDO en `out_positions` y `out_normals` (se vacían y se
/// rellenan, reusando su capacidad): mover la barra de la pista no reserva memoria por fotograma.
/// Los índices de `build_mesh_buffers` son siempre `0..3·triángulos` y no se repiten aquí.
pub fn fill_flat_shaded(
    triangles: &[[usize; 3]],
    positions: &[Vec3],
    out_positions: &mut Vec<[f32; 3]>,
    out_normals: &mut Vec<[f32; 3]>,
) {
    out_positions.clear();
    out_normals.clear();
    out_positions.reserve(triangles.len() * 3);
    out_normals.reserve(triangles.len() * 3);
    for tri in triangles {
        let [a, b, c] = [positions[tri[0]], positions[tri[1]], positions[tri[2]]];
        let normal = (b - a).cross(c - a).normalize_or_zero().to_array();
        for p in [a, b, c] {
            out_positions.push(p.to_array());
            out_normals.push(normal);
        }
    }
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
        // Corte kirigami (6.2): borde abierto — ámbar oscuro, distinguible
        // de montaña/valle y del borde del papel.
        CreaseAssignment::Cut => Some([0.80, 0.55, 0.15]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA: `fill_flat_shaded` da EXACTAMENTE las posiciones y normales de
    /// `build_mesh_buffers` (con los índices siendo `0..3n`), y al repetirse REUSA los búferes
    /// (sin reservar memoria nueva).
    #[test]
    fn fill_flat_shaded_matches_build_mesh_buffers_and_reuses_the_buffers() {
        let positions = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.0, 1.0, 0.5),
        ];
        let tris = [[0, 1, 2], [1, 3, 2]];
        let expect = build_mesh_buffers(&tris, &positions);
        assert_eq!(expect.indices, (0..6).collect::<Vec<u32>>());
        let (mut p, mut n) = (Vec::new(), Vec::new());
        fill_flat_shaded(&tris, &positions, &mut p, &mut n);
        assert_eq!((&p, &n), (&expect.positions, &expect.normals));
        let (pp, np) = (p.as_ptr(), n.as_ptr());
        let moved = [positions[0] + Vec3::Y, positions[1], positions[2], positions[3]];
        fill_flat_shaded(&tris, &moved, &mut p, &mut n);
        let again = build_mesh_buffers(&tris, &moved);
        assert_eq!((&p, &n), (&again.positions, &again.normals));
        assert_eq!((p.as_ptr(), n.as_ptr()), (pp, np), "sin reservar de nuevo");
        fill_flat_shaded(&[], &moved, &mut p, &mut n);
        assert!(p.is_empty() && n.is_empty());
    }

    /// GARANTIZA: el fixture Miura 3×3 carga, la trayectoria resuelve con
    /// frames no vacíos y el stepping satura en ambos extremos sin panic.
    #[test]
    fn fixture_loads_solves_and_step_saturates() {
        let mut model = FoldModel::from_json(MIURA_3X3_JSON).expect("el fixture debe resolver");
        assert!(model.frame_count() > 1, "se esperan varios frames de continuación");
        assert_eq!(model.position(), 0.0);
        model.step(-5);
        assert_eq!(model.position(), 0.0, "debe saturar en el frame 0");
        model.step(3);
        assert_eq!(model.position(), 3.0);
        model.step(isize::MAX - 10);
        assert_eq!(
            model.position(),
            (model.frame_count() - 1) as f64,
            "debe saturar en el último frame"
        );
        // El estado de verdad acompaña a la posición: en el último frame los
        // ángulos de pliegue no son todos cero.
        assert!(model.current_fold_state().fold_angles.iter().any(|a| a.abs() > 1e-3));
    }

    /// GARANTIZA: en posiciones fraccionales el estado es la interpolación
    /// entre frames adyacentes; en posiciones enteras es EXACTAMENTE el frame
    /// almacenado; y `ensure_exact_drag_start` hace snap del estado
    /// interpolado al frame más cercano (política de inicio de drag válido).
    #[test]
    fn fractional_positions_interpolate_and_snap_for_drag() {
        let mut model = FoldModel::from_json(MIURA_3X3_JSON).unwrap();
        let crease = model.driving_crease();

        model.set_position(10.0);
        assert_eq!(
            model.current_fold_state().fold_angles,
            model.trajectory.frames[10].state.fold_angles,
            "posición entera ⇒ frame exacto"
        );
        model.ensure_exact_drag_start();
        assert_eq!(model.position(), 10.0, "un frame exacto no se toca");

        model.set_position(10.6);
        let a10 = model.trajectory.frames[10].state.fold_angles[crease];
        let a11 = model.trajectory.frames[11].state.fold_angles[crease];
        let expected = a10 + (a11 - a10) * 0.6;
        let got = model.current_fold_state().fold_angles[crease];
        assert!((got - expected).abs() < 1e-12, "interpolación lineal: {expected} vs {got}");

        model.ensure_exact_drag_start();
        assert_eq!(model.position(), 11.0, "snap al frame más cercano");
        assert_eq!(
            model.current_fold_state().fold_angles,
            model.trajectory.frames[11].state.fold_angles,
            "tras el snap el estado es EXACTAMENTE el del frame"
        );
    }

    /// GARANTIZA: el slider (%) y las flechas ←/→ mutan la MISMA posición
    /// fraccional y quedan coherentes: fijar la fracción mueve la posición
    /// proporcionalmente, un paso de flecha re-alinea con la rejilla sin
    /// retroceder, y los extremos saturan (0 % = plano, 100 % = target).
    #[test]
    fn fraction_and_arrow_keys_stay_coherent() {
        let mut model = FoldModel::from_json(MIURA_3X3_JSON).unwrap();
        let last = (model.frame_count() - 1) as f64;

        model.set_fraction(0.5);
        assert!((model.fraction() - 0.5).abs() < 1e-9, "round-trip del 50 %");
        assert!((model.position() - last * 0.5).abs() < 1e-9);

        let before = model.fraction();
        model.step(1);
        assert!(model.fraction() >= before, "→ nunca retrocede la fracción");
        assert!(
            (model.position() - model.position().round()).abs() < 1e-9,
            "→ re-alinea con la rejilla de frames"
        );

        model.set_fraction(7.0);
        assert_eq!(model.fraction(), 1.0, "satura en el 100 %");
        assert_eq!(model.position(), last);
        model.step(3);
        assert_eq!(model.position(), last, "→ satura en el último frame");
        model.set_fraction(-2.0);
        assert_eq!(model.fraction(), 0.0, "satura en el 0 %");
        assert_eq!(model.position(), 0.0);
    }

    /// GARANTIZA (4.3): el plegado por RUEDA comparte camino con las flechas —
    /// las líneas acumuladas se convierten en pasos enteros
    /// (`input_map::fold_scroll_steps`) que van por `step`, con idénticos
    /// invariantes: una línea = un frame, clamp en ambos extremos de la
    /// trayectoria y re-alineación con la rejilla desde una posición
    /// fraccional del slider/gizmo.
    #[test]
    fn wheel_steps_share_arrow_invariants() {
        let mut model = FoldModel::from_json(MIURA_3X3_JSON).unwrap();
        let last = (model.frame_count() - 1) as f64;
        // Desplegar desde plano: satura en el frame 0.
        let (steps, _) = crate::input_map::fold_scroll_steps(-3.0);
        model.step(steps);
        assert_eq!(model.position(), 0.0, "la rueda satura en el frame 0");
        // Una línea de rueda = exactamente un frame.
        let (steps, _) = crate::input_map::fold_scroll_steps(1.0);
        model.step(steps);
        assert_eq!(model.position(), 1.0);
        // Desde una posición fraccional, el tick re-alinea con la rejilla
        // (misma semántica de scrubbing que ←/→).
        model.set_position(1.4);
        let (steps, _) = crate::input_map::fold_scroll_steps(1.0);
        model.step(steps);
        assert_eq!(model.position(), 2.0, "re-alineación con la rejilla de frames");
        // Un giro enorme hacia plegar satura en el último frame.
        let (steps, _) = crate::input_map::fold_scroll_steps(1e6);
        model.step(steps);
        assert_eq!(model.position(), last, "la rueda satura en el último frame");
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

    /// GARANTIZA: la conversión engine→render lleva el papel al "suelo" XZ de
    /// Bevy (pliegue hacia arriba en Y) y la y del papel a −Z, que es el
    /// «arriba» de la cámara cenital.
    #[test]
    fn engine_to_render_lays_paper_on_the_floor() {
        let p = Point3::new(1.0, 2.0, 3.0);
        assert_eq!(engine_to_render(&p), Vec3::new(1.0, 3.0, -2.0));
    }

    /// GARANTIZA: la conversión es una ROTACIÓN, no un reflejo (determinante
    /// +1). Con un reflejo el modelo 3D se ve en espejo respecto al patrón, y
    /// ninguna cámara lo deshace: una cámara solo rota.
    #[test]
    fn engine_to_render_is_a_proper_rotation() {
        let e = |x, y, z| engine_to_render(&Point3::new(x, y, z));
        let (ex, ey, ez) = (e(1.0, 0.0, 0.0), e(0.0, 1.0, 0.0), e(0.0, 0.0, 1.0));
        assert!((ex.cross(ey) - ez).length() < 1e-6, "x × y = z también en render");
    }

    /// GARANTIZA: `current_positions` reconstruidas desde el estado coinciden
    /// con las posiciones almacenadas del frame (mismo gauge, cara 0 anclada):
    /// no hay salto visual al pasar de frames a estados reconstruidos.
    #[test]
    fn reconstructed_positions_match_stored_frames() {
        let mut model = FoldModel::from_json(MIURA_3X3_JSON).unwrap();
        model.set_position(25.0);
        let reconstructed = model.current_positions();
        let stored: Vec<Vec3> =
            model.trajectory.frames[25].positions.iter().map(engine_to_render).collect();
        for (a, b) in reconstructed.iter().zip(&stored) {
            assert!((*a - *b).length() < 1e-6, "gauge distinto: {a} vs {b}");
        }
    }
}
