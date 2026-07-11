//! Matemática PURA de la cámara orbital: orbit, pan, zoom-to-cursor y frame.
//!
//! Este módulo no conoce el ECS de Bevy ni la ventana: opera sobre
//! [`OrbitState`] con tipos de `bevy::math` (glam), de modo que toda la lógica
//! es testeable headless. Los systems de Bevy son adaptadores finos que
//! traducen el input a llamadas de este módulo y vuelcan el estado resultante
//! en el `Transform` de la cámara (nunca al revés: el estado de verdad vive
//! aquí, no en los transforms).

use bevy::math::{EulerRot, Mat4, Quat, Vec2, Vec3};

/// Distancia mínima cámara→target: evita la degeneración del zoom (distancia
/// cero haría singular la matriz de vista y explotaría el pan proporcional).
pub const MIN_DISTANCE: f32 = 1e-3;

/// Pitch máximo en valor absoluto, justo por debajo de ±90° para evitar el
/// flip de gimbal en los polos (con YXZ, en ±90° el yaw y el roll se alinean).
pub const MAX_PITCH: f32 = std::f32::consts::FRAC_PI_2 - 1e-3;

/// Estado de una cámara orbital clásica: la cámara mira siempre a `target`
/// desde una distancia `distance`, con orientación dada por yaw (giro
/// alrededor del eje Y global) y pitch (elevación; NEGATIVO = cámara por
/// encima del target mirando hacia abajo).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitState {
    pub target: Vec3,
    /// Giro alrededor del eje Y global, en radianes.
    pub yaw: f32,
    /// Elevación alrededor del eje X local, en radianes, acotada a ±[`MAX_PITCH`].
    pub pitch: f32,
    /// Distancia cámara→target, siempre ≥ [`MIN_DISTANCE`].
    pub distance: f32,
}

impl Default for OrbitState {
    fn default() -> Self {
        Self { target: Vec3::ZERO, yaw: 0.0, pitch: -0.5, distance: 5.0 }
    }
}

impl OrbitState {
    /// Orientación de la cámara (los ejes locales de la cámara en mundo).
    /// El −Z local apunta de la cámara hacia el target.
    pub fn rotation(&self) -> Quat {
        Quat::from_euler(EulerRot::YXZ, self.yaw, self.pitch, 0.0)
    }

    /// Posición del ojo en mundo: el target desplazado `distance` unidades a
    /// lo largo del +Z local de la cámara.
    pub fn eye(&self) -> Vec3 {
        self.target + self.rotation() * Vec3::new(0.0, 0.0, self.distance)
    }

    /// Matriz mundo←vista (el "transform" de la cámara).
    pub fn world_from_view(&self) -> Mat4 {
        Mat4::from_rotation_translation(self.rotation(), self.eye())
    }

    /// Matriz vista←mundo (la "view matrix" clásica).
    pub fn view_matrix(&self) -> Mat4 {
        self.world_from_view().inverse()
    }

    /// Orbita alrededor del target. `delta` es el desplazamiento del ratón en
    /// píxeles (x → yaw, y → pitch); la distancia al target se conserva.
    pub fn orbit(&mut self, delta: Vec2, sensitivity: f32) {
        self.yaw -= delta.x * sensitivity;
        self.pitch = (self.pitch - delta.y * sensitivity).clamp(-MAX_PITCH, MAX_PITCH);
    }

    /// Paneo en el plano de la vista. Convierte píxeles a unidades de mundo a
    /// la profundidad del target (así el punto bajo el cursor "acompaña" al
    /// ratón), y desplaza el target; la distancia y la orientación se conservan.
    pub fn pan(&mut self, delta_px: Vec2, viewport_height_px: f32, fov_y: f32) {
        if viewport_height_px <= 0.0 {
            return;
        }
        let world_per_px = 2.0 * self.distance * (fov_y * 0.5).tan() / viewport_height_px;
        // Arrastrar a la derecha mueve la escena a la derecha → el target va
        // a la izquierda (convención estándar de Blender/Maya/CAD).
        let local = Vec3::new(-delta_px.x * world_per_px, delta_px.y * world_per_px, 0.0);
        self.target += self.rotation() * local;
    }

    /// Zoom-to-cursor: dolly exponencial ESCALANDO la cámara alrededor de
    /// `anchor` (el punto de mundo bajo el cursor). Como el ojo se mueve sobre
    /// la recta ojo→anchor y la orientación no cambia, el anchor se proyecta
    /// exactamente al mismo píxel antes y después (invariante testeada).
    /// `scroll` > 0 acerca; el factor es `exp(−scroll·speed)`.
    pub fn zoom_about(&mut self, anchor: Vec3, scroll: f32, speed: f32) {
        let raw = (-scroll * speed).exp();
        let new_distance = (self.distance * raw).max(MIN_DISTANCE);
        // Reajusta el factor tras el clamp para mantener la coherencia
        // target/distance (el invariante del anchor se degrada con gracia).
        let factor = new_distance / self.distance;
        self.target = anchor + (self.target - anchor) * factor;
        self.distance = new_distance;
    }

    /// Frame selection: recoloca target y distancia para que el AABB de
    /// `points` quepa COMPLETO en el frustum (fov vertical `fov_y`, aspecto
    /// `aspect`), conservando yaw/pitch. `min_radius` evita acercarse
    /// infinitamente al encuadrar un único punto. No hace nada sin puntos.
    pub fn frame_points(&mut self, points: &[Vec3], fov_y: f32, aspect: f32, min_radius: f32) {
        let Some((min, max)) = aabb(points) else {
            return;
        };
        let center = (min + max) * 0.5;
        // Radio = semidiagonal del AABB: la esfera resultante contiene el AABB
        // entero (garantía del encuadre para CUALQUIER orientación de cámara),
        // no solo la nube de puntos.
        let radius = ((max - min).length() * 0.5).max(min_radius);
        // Semiángulo limitante: el menor entre el vertical y el horizontal.
        let half_v = fov_y * 0.5;
        let half_h = (half_v.tan() * aspect).atan();
        let half_min = half_v.min(half_h);
        self.target = center;
        // distance = r/sin(θ) es la distancia exacta a la que la esfera es
        // tangente al frustum; el margen del 5 % la deja holgadamente dentro.
        self.distance = (radius / half_min.sin() * 1.05).max(MIN_DISTANCE);
    }
}

/// AABB de un conjunto de puntos; `None` si está vacío.
pub fn aabb(points: &[Vec3]) -> Option<(Vec3, Vec3)> {
    let first = *points.first()?;
    let (mut min, mut max) = (first, first);
    for p in &points[1..] {
        min = min.min(*p);
        max = max.max(*p);
    }
    Some((min, max))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-4;
    const FOV: f32 = std::f32::consts::FRAC_PI_4;
    const ASPECT: f32 = 16.0 / 9.0;

    fn state() -> OrbitState {
        OrbitState { target: Vec3::new(1.0, 2.0, -0.5), yaw: 0.7, pitch: -0.4, distance: 6.0 }
    }

    /// Proyección de un punto de mundo a NDC con la vista del estado dado.
    fn ndc_of(s: &OrbitState, p: Vec3) -> Vec3 {
        let proj = Mat4::perspective_rh(FOV, ASPECT, 0.01, 100.0);
        let clip = proj * s.view_matrix() * p.extend(1.0);
        clip.truncate() / clip.w
    }

    /// GARANTIZA: orbitar conserva la distancia de la cámara al target
    /// (invariante definitorio de una cámara orbital).
    #[test]
    fn orbit_preserves_distance_to_target() {
        let mut s = state();
        let target = s.target;
        for delta in [Vec2::new(35.0, -12.0), Vec2::new(-140.0, 80.0), Vec2::new(3.0, 400.0)] {
            s.orbit(delta, 0.01);
            assert!(((s.eye() - target).length() - 6.0).abs() < EPS);
            assert_eq!(s.target, target, "orbit no debe mover el target");
        }
    }

    /// GARANTIZA: el pitch queda acotado a ±MAX_PITCH (sin flip de gimbal
    /// aunque el usuario arrastre verticalmente sin límite).
    #[test]
    fn orbit_clamps_pitch() {
        let mut s = state();
        s.orbit(Vec2::new(0.0, -1e6), 0.01);
        assert!(s.pitch <= MAX_PITCH + EPS);
        s.orbit(Vec2::new(0.0, 1e6), 0.01);
        assert!(s.pitch >= -MAX_PITCH - EPS);
    }

    /// GARANTIZA: el paneo conserva distancia y orientación, y desplaza el
    /// target dentro del plano de la vista (perpendicular a la dirección de
    /// mirada), que es la semántica estándar de pan en DCC/CAD.
    #[test]
    fn pan_moves_target_in_view_plane_and_preserves_distance() {
        let mut s = state();
        let before = s;
        let view_dir = (before.target - before.eye()).normalize();
        s.pan(Vec2::new(120.0, -45.0), 900.0, FOV);
        let displacement = s.target - before.target;
        assert!(displacement.length() > EPS, "el pan debe mover el target");
        assert!(displacement.dot(view_dir).abs() < EPS, "el pan no debe acercar ni alejar");
        assert!((s.distance - before.distance).abs() < EPS);
        assert_eq!(s.rotation(), before.rotation());
    }

    /// GARANTIZA: zoom-to-cursor — el punto de mundo bajo el cursor (anchor)
    /// se proyecta al MISMO NDC antes y después del zoom, acercando y alejando.
    #[test]
    fn zoom_to_cursor_keeps_anchor_under_cursor() {
        for scroll in [1.0, -1.0, 3.5] {
            let mut s = state();
            // Un anchor descentrado cualquiera, delante de la cámara.
            let anchor = s.target + Vec3::new(0.8, -0.3, 0.4);
            let ndc_before = ndc_of(&s, anchor);
            s.zoom_about(anchor, scroll, 0.2);
            let ndc_after = ndc_of(&s, anchor);
            assert!(
                (ndc_before.truncate() - ndc_after.truncate()).length() < 1e-3,
                "anchor se movió en pantalla: {ndc_before} → {ndc_after} (scroll {scroll})"
            );
        }
    }

    /// GARANTIZA: la distancia nunca baja de MIN_DISTANCE por mucho scroll
    /// que se acumule (sin atravesar el modelo por zoom infinito).
    #[test]
    fn zoom_clamps_min_distance() {
        let mut s = state();
        for _ in 0..200 {
            s.zoom_about(s.target, 5.0, 0.5);
        }
        assert!(s.distance >= MIN_DISTANCE);
    }

    /// GARANTIZA: frame selection — tras encuadrar, las 8 esquinas del AABB
    /// caen dentro del frustum (NDC en [−1,1]² y por delante del plano near).
    #[test]
    fn frame_points_fits_aabb_in_frustum() {
        let mut s = state();
        let points = [
            Vec3::new(-2.0, 0.0, -1.5),
            Vec3::new(3.0, 1.2, 0.5),
            Vec3::new(0.5, -1.0, 2.0),
            Vec3::new(1.0, 4.0, -0.3),
        ];
        s.frame_points(&points, FOV, ASPECT, 0.01);
        let (min, max) = aabb(&points).unwrap();
        for i in 0..8 {
            let corner = Vec3::new(
                if i & 1 == 0 { min.x } else { max.x },
                if i & 2 == 0 { min.y } else { max.y },
                if i & 4 == 0 { min.z } else { max.z },
            );
            let ndc = ndc_of(&s, corner);
            assert!(ndc.x.abs() <= 1.0 + EPS && ndc.y.abs() <= 1.0 + EPS, "esquina {corner} fuera: {ndc}");
            // Con perspective_rh (convención wgpu) el rango de profundidad
            // visible es z ∈ [0, 1].
            assert!(ndc.z > 0.0 && ndc.z <= 1.0, "esquina {corner} fuera en z: {ndc}");
        }
        // Y conserva la orientación de la vista.
        assert!((s.yaw - state().yaw).abs() < EPS && (s.pitch - state().pitch).abs() < EPS);
    }

    /// GARANTIZA: encuadrar un único punto respeta el radio mínimo (no colapsa
    /// la distancia a MIN_DISTANCE pegándose al vértice seleccionado).
    #[test]
    fn frame_single_point_respects_min_radius() {
        let mut s = state();
        s.frame_points(&[Vec3::splat(1.0)], FOV, ASPECT, 0.5);
        assert!(s.distance >= 0.5 / (FOV * 0.5).sin());
        assert_eq!(s.target, Vec3::splat(1.0));
    }
}
