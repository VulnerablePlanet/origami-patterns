//! Undo/redo sobre `FoldState` (Fase 2.7): pila PURA de snapshots con
//! granularidad de GESTO, nunca sobre transforms de Bevy.
//!
//! Semántica (estándar de los DCC):
//! - una entrada por gesto COMPLETADO (drag de vértice, arrastre del gizmo,
//!   arrastre del slider, pulsación de flecha), no por frame de mouse;
//! - undo retrocede al snapshot anterior; redo avanza al siguiente;
//! - una acción nueva tras un undo INVALIDA la rama de redo;
//! - el historial está acotado a [`DEFAULT_CAPACITY`] entradas: al superarlo
//!   se expulsa la MÁS VIEJA (el fondo de la pila de undo);
//! - undo con el historial en el fondo (o redo en la cima) es un no-op.
//!
//! La política de snapshots vive en `fold_model::FoldSnapshot`: los estados
//! interpolados del scrubbing NO se guardan crudos (violarían el gate 1e-9
//! del engine como estado de partida); se guarda la posición fraccional y la
//! restauración los re-deriva por el mismo camino validado, preservando la
//! procedencia. Los estados proyectados se guardan EXACTOS (ya válidos).
//!
//! Puro y genérico: sin ECS ni ventana, testeable headless con cualquier `T`.

/// Límite de entradas del historial (documentado en el módulo): con una
/// entrada por gesto, 100 pasos de undo cubren de sobra una sesión de edición.
pub const DEFAULT_CAPACITY: usize = 100;

/// Pila de undo/redo genérica sobre snapshots. `entries[cursor]` es SIEMPRE
/// el estado actual; a su izquierda la rama de undo, a su derecha la de redo.
#[derive(Debug, Clone)]
pub struct History<T> {
    entries: Vec<T>,
    cursor: usize,
    capacity: usize,
}

impl<T> History<T> {
    /// Crea el historial sembrado con el estado inicial (siempre hay un
    /// "actual"). `capacity` se acota a un mínimo de 1.
    pub fn new(initial: T, capacity: usize) -> Self {
        Self { entries: vec![initial], cursor: 0, capacity: capacity.max(1) }
    }

    /// Snapshot del estado actual.
    pub fn current(&self) -> &T {
        &self.entries[self.cursor]
    }

    /// Registra un gesto completado. Trunca la rama de redo (una acción nueva
    /// tras undo la invalida) y expulsa la entrada más vieja si se supera la
    /// capacidad.
    pub fn push(&mut self, entry: T) {
        self.entries.truncate(self.cursor + 1);
        self.entries.push(entry);
        if self.entries.len() > self.capacity {
            self.entries.remove(0);
        }
        self.cursor = self.entries.len() - 1;
    }

    /// Retrocede un paso y devuelve el snapshot a restaurar; `None` (no-op)
    /// si no hay nada que deshacer.
    pub fn undo(&mut self) -> Option<&T> {
        if self.cursor == 0 {
            return None;
        }
        self.cursor -= 1;
        Some(&self.entries[self.cursor])
    }

    /// Avanza un paso por la rama de redo y devuelve el snapshot a restaurar;
    /// `None` (no-op) si no hay rama de redo.
    pub fn redo(&mut self) -> Option<&T> {
        if self.cursor + 1 >= self.entries.len() {
            return None;
        }
        self.cursor += 1;
        Some(&self.entries[self.cursor])
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor + 1 < self.entries.len()
    }

    /// Número de entradas almacenadas (undo + actual + redo).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl<T: PartialEq> History<T> {
    /// Registra el gesto solo si cambió algo respecto al estado actual
    /// (un click sin arrastre no debe consumir una entrada de historial).
    /// Devuelve `true` si se registró.
    pub fn push_if_changed(&mut self, entry: T) -> bool {
        if *self.current() == entry {
            return false;
        }
        self.push(entry);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA: una entrada POR GESTO — cada push registra un estado, el
    /// actual es siempre el último y `push_if_changed` descarta los gestos
    /// que no cambiaron nada (sin entradas basura por click).
    #[test]
    fn push_per_gesture_and_skip_unchanged() {
        let mut h = History::new(0, DEFAULT_CAPACITY);
        assert_eq!(*h.current(), 0);
        assert!(h.push_if_changed(1));
        assert!(h.push_if_changed(2));
        assert!(!h.push_if_changed(2), "gesto sin cambio ⇒ no se registra");
        assert_eq!(h.len(), 3);
        assert_eq!(*h.current(), 2);
    }

    /// GARANTIZA: undo restaura EXACTAMENTE el snapshot anterior, en orden
    /// inverso de registro, y con el historial en el fondo es un no-op que
    /// no toca el estado actual.
    #[test]
    fn undo_restores_exact_snapshots_and_bottoms_out() {
        let mut h = History::new(10, DEFAULT_CAPACITY);
        h.push(20);
        h.push(30);
        assert_eq!(h.undo(), Some(&20));
        assert_eq!(h.undo(), Some(&10));
        assert_eq!(h.undo(), None, "fondo del historial ⇒ no-op");
        assert_eq!(*h.current(), 10, "el no-op no mueve el estado actual");
        assert!(!h.can_undo());
    }

    /// GARANTIZA: redo tras undo re-aplica los snapshots en orden y en la
    /// cima es un no-op.
    #[test]
    fn redo_after_undo_walks_forward() {
        let mut h = History::new(1, DEFAULT_CAPACITY);
        h.push(2);
        h.push(3);
        h.undo();
        h.undo();
        assert_eq!(h.redo(), Some(&2));
        assert_eq!(h.redo(), Some(&3));
        assert_eq!(h.redo(), None, "cima del historial ⇒ no-op");
        assert_eq!(*h.current(), 3);
        assert!(!h.can_redo());
    }

    /// GARANTIZA: una acción nueva tras undo INVALIDA la rama de redo.
    #[test]
    fn new_action_invalidates_redo_branch() {
        let mut h = History::new(1, DEFAULT_CAPACITY);
        h.push(2);
        h.push(3);
        h.undo(); // actual: 2, redo disponible: 3
        assert!(h.can_redo());
        h.push(99);
        assert!(!h.can_redo(), "la rama de redo quedó invalidada");
        assert_eq!(h.redo(), None);
        assert_eq!(*h.current(), 99);
        assert_eq!(h.undo(), Some(&2), "el undo sigue la nueva rama");
    }

    /// GARANTIZA: el límite de tamaño expulsa lo MÁS VIEJO — tras superar la
    /// capacidad, el undo toca fondo en la entrada superviviente más antigua.
    #[test]
    fn capacity_evicts_oldest() {
        let mut h = History::new(0, 3);
        for i in 1..=5 {
            h.push(i);
        }
        assert_eq!(h.len(), 3, "nunca supera la capacidad");
        assert_eq!(*h.current(), 5);
        assert_eq!(h.undo(), Some(&4));
        assert_eq!(h.undo(), Some(&3));
        assert_eq!(h.undo(), None, "0, 1 y 2 fueron expulsados");
        // Capacidad mínima 1: siempre conserva el estado actual.
        let mut tiny = History::new(0, 0);
        tiny.push(7);
        assert_eq!(*tiny.current(), 7);
        assert_eq!(tiny.undo(), None);
    }

    /// GARANTIZA (integración con el engine real, fixture Miura 3×3): tras una
    /// secuencia drag → undo → redo, el estado ACTIVO siempre tiene residuo de
    /// lazo < 1e-9. El residuo se certifica con el propio engine: el estado
    /// tras el drag lo reporta `ProjectionResult.loop_residual`, y los estados
    /// restaurados se validan usándolos como estado de PARTIDA de una nueva
    /// proyección (el engine RECHAZA partidas con residuo > 1e-9, así que la
    /// aceptación es la medición).
    #[test]
    fn drag_undo_redo_always_stays_on_manifold() {
        use crate::drag::apply_vertex_drag;
        use crate::fold_model::{FoldModel, FoldSnapshot, MIURA_3X3_JSON};
        use bevy::math::Vec3;
        use engine::projection::ProjectionConfig;

        let mut model = FoldModel::from_json(MIURA_3X3_JSON).expect("el fixture debe resolver");
        let config = ProjectionConfig::default();
        let vertex = 4; // vértice interior del Miura 3×3
        let probe = Vec3::new(0.01, 0.005, 0.0);

        // Estado base: frame exacto a media trayectoria, sembrado en la historia.
        model.set_position(40.0);
        let mut history = History::new(model.snapshot(), DEFAULT_CAPACITY);
        let frame_40_angles = model.current_fold_state().fold_angles.clone();

        // GESTO de drag (varios pasos de mouse = UNA entrada al soltar).
        for delta in [Vec3::new(0.0, 0.06, 0.0), Vec3::new(0.04, 0.02, 0.0)] {
            let fb = apply_vertex_drag(&mut model, vertex, delta, &config)
                .expect("estado de partida válido")
                .expect("delta no despreciable");
            assert!(fb.loop_residual < 1e-9, "residuo tras el drag: {}", fb.loop_residual);
        }
        assert!(history.push_if_changed(model.snapshot()), "el gesto completado se registra");
        let dragged = model.snapshot();
        assert!(
            matches!(dragged, FoldSnapshot::Projected { .. }),
            "un drag proyectado produce un snapshot de procedencia Projected"
        );
        let dragged_angles = model.current_fold_state().fold_angles.clone();
        let dragged_position = model.position();

        // UNDO: restaura EXACTAMENTE el frame 40 (estado de trayectoria).
        let snap = history.undo().expect("hay algo que deshacer").clone();
        model.restore(&snap);
        assert_eq!(model.position(), 40.0);
        assert_eq!(
            model.current_fold_state().fold_angles,
            frame_40_angles,
            "undo restaura el snapshot EXACTO"
        );
        // Certificación de residuo: el engine acepta el estado como partida.
        apply_vertex_drag(&mut model, vertex, probe, &config)
            .expect("el estado tras undo está sobre la variedad (gate 1e-9 del engine)");
        model.restore(history.current()); // deshace la sonda

        // REDO: recupera el estado proyectado bit a bit.
        let snap = history.redo().expect("hay rama de redo").clone();
        model.restore(&snap);
        assert_eq!(
            model.current_fold_state().fold_angles,
            dragged_angles,
            "redo restaura los ángulos EXACTOS del estado proyectado"
        );
        assert_eq!(model.position(), dragged_position, "y su posición fraccional");
        // Certificación de residuo del estado tras redo, por el mismo gate.
        apply_vertex_drag(&mut model, vertex, probe, &config)
            .expect("el estado tras redo está sobre la variedad (gate 1e-9 del engine)");
    }

    /// GARANTIZA: la política de snapshots preserva la PROCEDENCIA — el
    /// scrubbing interpolado NO guarda ángulos crudos (guarda la posición y la
    /// restauración re-deriva el estado por el camino validado) y un frame
    /// exacto restaurado es bit a bit el del solver.
    #[test]
    fn snapshots_preserve_provenance_policy() {
        use crate::fold_model::{FoldModel, FoldSnapshot, MIURA_3X3_JSON};

        let mut model = FoldModel::from_json(MIURA_3X3_JSON).unwrap();

        // Scrubbing interpolado: snapshot por posición, no por ángulos crudos.
        model.set_position(10.6);
        let snap = model.snapshot();
        assert_eq!(
            snap,
            FoldSnapshot::Trajectory { position: 10.6 },
            "el estado interpolado se snapshotea como posición (política anti gate 1e-9)"
        );
        let angles = model.current_fold_state().fold_angles.clone();
        model.set_position(0.0);
        model.restore(&snap);
        assert_eq!(model.position(), 10.6);
        assert_eq!(
            model.current_fold_state().fold_angles,
            angles,
            "la restauración re-deriva el MISMO estado interpolado"
        );
        // Y conserva la política de inicio de drag: snap al frame exacto.
        model.ensure_exact_drag_start();
        assert_eq!(model.position(), 11.0, "la procedencia interpolada sobrevive al ciclo");

        // Frame exacto: la restauración devuelve el estado del solver bit a bit.
        model.set_position(25.0);
        let snap = model.snapshot();
        model.set_position(3.0);
        model.restore(&snap);
        assert_eq!(
            model.current_fold_state().fold_angles,
            model.trajectory.frames[25].state.fold_angles,
            "frame exacto restaurado bit a bit"
        );
    }
}
