//! Feedback visual de colisión inminente (Fase 2.5): estado PURO del
//! resaltado de las dos caras señaladas por `collision_warning` durante un
//! drag proyectado.
//!
//! El FRENADO suave ya viene resuelto del engine (Möller + margen blando
//! dentro de `project_to_valid_configuration`); aquí solo se VISUALIZA: cada
//! `ProjectionResult` observado actualiza qué par de caras debe pintarse en
//! rojo. Semántica:
//! - entra una advertencia → el par (normalizado) queda resaltado;
//! - la advertencia cambia de par → el resaltado se actualiza al instante;
//! - la advertencia desaparece → el resaltado se apaga tras una breve gracia
//!   anti-parpadeo (el cursor suele oscilar justo en el borde del margen de
//!   colisión, alternando warning/no-warning frame a frame);
//! - el gesto termina → limpieza inmediata, sin gracia.
//!
//! Puro: sin ECS ni ventana, testeable headless.

use bevy::math::Vec3;

/// Observaciones consecutivas SIN advertencia que se toleran antes de apagar
/// el resaltado (anti-parpadeo en el borde del margen de colisión).
pub const GRACE_STEPS: u8 = 6;

/// Estado del resaltado de caras en colisión inminente. Se alimenta con la
/// secuencia de `collision_warning` de los `ProjectionResult` de un gesto.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CollisionHighlight {
    /// Par de caras resaltado (normalizado con `normalize_pair`).
    pair: Option<(usize, usize)>,
    /// Observaciones sin advertencia que restan antes de apagar el resaltado.
    grace: u8,
}

/// Ordena el par de caras (el engine no garantiza un orden estable; así
/// `(3, 7)` y `(7, 3)` son la MISMA colisión y no re-disparan el resaltado).
pub fn normalize_pair(pair: (usize, usize)) -> (usize, usize) {
    if pair.0 <= pair.1 {
        pair
    } else {
        (pair.1, pair.0)
    }
}

impl CollisionHighlight {
    /// Observa el resultado de un paso de proyección del gesto en curso.
    pub fn observe(&mut self, warning: Option<(usize, usize)>) {
        match warning {
            Some(pair) => {
                self.pair = Some(normalize_pair(pair));
                self.grace = GRACE_STEPS;
            }
            None => {
                if self.grace > 0 {
                    self.grace -= 1;
                }
                if self.grace == 0 {
                    self.pair = None;
                }
            }
        }
    }

    /// Limpieza inmediata (fin del gesto): sin advertencia activa no hay nada
    /// que resaltar, gracia incluida.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Par de caras que la UI debe resaltar en este frame, si lo hay.
    pub fn highlighted(&self) -> Option<(usize, usize)> {
        self.pair
    }
}

/// Contorno CERRADO de una cara (polilínea que vuelve al primer vértice),
/// listo para `Gizmos::linestrip`. Puro: recibe posiciones ya resueltas.
pub fn face_outline(face_vertices: &[usize], positions: &[Vec3]) -> Vec<Vec3> {
    let mut outline: Vec<Vec3> = face_vertices.iter().map(|&v| positions[v]).collect();
    if let Some(&first) = outline.first() {
        outline.push(first);
    }
    outline
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA: una advertencia presente resalta el par de caras (en orden
    /// normalizado, sea cual sea el orden en que lo reporte el engine) y el
    /// estado inicial no resalta nada.
    #[test]
    fn warning_highlights_normalized_pair() {
        let mut h = CollisionHighlight::default();
        assert_eq!(h.highlighted(), None, "sin advertencia no hay resaltado");
        h.observe(Some((7, 3)));
        assert_eq!(h.highlighted(), Some((3, 7)), "el par se normaliza");
        // La misma colisión en el otro orden no cambia nada.
        h.observe(Some((3, 7)));
        assert_eq!(h.highlighted(), Some((3, 7)));
    }

    /// GARANTIZA: al desaparecer la advertencia el resaltado se mantiene
    /// durante la gracia anti-parpadeo y se apaga EXACTAMENTE al agotarla
    /// (una advertencia intermedia recarga la gracia completa).
    #[test]
    fn disappearance_clears_after_grace() {
        let mut h = CollisionHighlight::default();
        h.observe(Some((1, 2)));
        for i in 0..GRACE_STEPS - 1 {
            h.observe(None);
            assert_eq!(h.highlighted(), Some((1, 2)), "gracia activa en el paso {i}");
        }
        // Una advertencia en mitad de la gracia la recarga por completo.
        h.observe(Some((1, 2)));
        for _ in 0..GRACE_STEPS {
            assert_eq!(h.highlighted(), Some((1, 2)));
            h.observe(None);
        }
        assert_eq!(h.highlighted(), None, "gracia agotada ⇒ limpio");
        // Y se queda limpio ante más observaciones vacías.
        h.observe(None);
        assert_eq!(h.highlighted(), None);
    }

    /// GARANTIZA: un cambio de par de caras actualiza el resaltado AL INSTANTE
    /// (sin esperar la gracia del par anterior).
    #[test]
    fn pair_change_updates_immediately() {
        let mut h = CollisionHighlight::default();
        h.observe(Some((0, 5)));
        assert_eq!(h.highlighted(), Some((0, 5)));
        h.observe(Some((9, 2)));
        assert_eq!(h.highlighted(), Some((2, 9)), "el nuevo par sustituye al anterior");
    }

    /// GARANTIZA: `clear` (fin del gesto) apaga el resaltado inmediatamente,
    /// aunque quede gracia pendiente.
    #[test]
    fn gesture_end_clears_immediately() {
        let mut h = CollisionHighlight::default();
        h.observe(Some((4, 4)));
        assert_eq!(h.highlighted(), Some((4, 4)));
        h.clear();
        assert_eq!(h.highlighted(), None, "el fin del gesto no espera la gracia");
        assert_eq!(h, CollisionHighlight::default());
    }

    /// GARANTIZA: el contorno de cara es una polilínea CERRADA con las
    /// posiciones de sus vértices en orden (insumo directo de `linestrip`).
    #[test]
    fn face_outline_is_closed_loop() {
        let positions = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        let outline = face_outline(&[0, 1, 2], &positions);
        assert_eq!(outline.len(), 4, "3 vértices + cierre");
        assert_eq!(outline[0], outline[3], "la polilínea vuelve al inicio");
        assert_eq!(outline[1], positions[1]);
        assert!(face_outline(&[], &positions).is_empty(), "cara vacía ⇒ contorno vacío");
    }
}
