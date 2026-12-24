//! Matemática PURA de la cámara 3D: girar, deslizar, zoom-to-cursor y encuadrar.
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

/// Pitch de la vista CENITAL: mirando el papel desde arriba, perpendicular.
///
/// Antes esto era `MAX_PITCH = π/2 − 1e-3`, un TOPE del que la vista cenital se
/// aprovechaba de rebote. Con el tope fuera (ver [`OrbitState::orbit`]) el valor
/// puede ser el exacto, así que la vista 2D dejó de estar 0.06° torcida.
pub const TOP_DOWN_PITCH: f32 = -std::f32::consts::FRAC_PI_2;

/// Cámara que mira siempre a `target` desde `distance`, con orientación LIBRE.
///
/// La orientación es un cuaternión y no un par (yaw, pitch): el papel no tiene «arriba», así que
/// se gira como en la mano, sobre los ejes de la PANTALLA. Con los dos ángulos el arrastre lateral
/// giraba siempre sobre la vertical del mundo: visto desde arriba el papel daba vueltas sobre sí
/// mismo, y visto por detrás se iba al lado contrario del ratón.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitState {
    pub target: Vec3,
    orientation: Quat,
    /// Distancia cámara→target, siempre ≥ [`MIN_DISTANCE`].
    pub distance: f32,
}

impl Default for OrbitState {
    fn default() -> Self {
        Self::looking(0.0, -0.5)
    }
}

impl OrbitState {
    /// Con el horizonte nivelado: `yaw` alrededor de la vertical y `pitch` de elevación (NEGATIVO
    /// = desde arriba).
    pub fn looking(yaw: f32, pitch: f32) -> Self {
        let orientation = Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0);
        Self { target: Vec3::ZERO, orientation, distance: 5.0 }
    }

    /// La misma cámara (target y distancia) con otra orientación nivelada.
    pub fn turned_to(self, yaw: f32, pitch: f32) -> Self {
        Self { orientation: Self::looking(yaw, pitch).orientation, ..self }
    }

    /// Orientación de la cámara (los ejes locales de la cámara en mundo).
    /// El −Z local apunta de la cámara hacia el target.
    pub fn rotation(&self) -> Quat {
        self.orientation
    }

    /// Hacia dónde mira en planta. A plomo no hay «hacia delante»: lo dice su derecha.
    pub fn yaw(&self) -> f32 {
        let forward = self.orientation * Vec3::NEG_Z;
        if forward.x.hypot(forward.z) > 1e-2 {
            return (-forward.x).atan2(-forward.z);
        }
        let right = self.orientation * Vec3::X;
        (-right.z).atan2(right.x)
    }

    /// Endereza el horizonte sin dejar de mirar en la misma dirección.
    pub fn level(&mut self) {
        let forward = self.orientation * Vec3::NEG_Z;
        *self = self.turned_to(self.yaw(), forward.y.clamp(-1.0, 1.0).asin());
    }

    /// Lo que hay entre dos cámaras, con la orientación por el arco CORTO.
    pub fn blend(a: &OrbitState, b: &OrbitState, t: f32) -> OrbitState {
        OrbitState {
            target: a.target.lerp(b.target, t),
            orientation: a.orientation.slerp(b.orientation, t),
            distance: a.distance + (b.distance - a.distance) * t,
        }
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

    /// Gira el papel como si se tuviera cogido: su parte de delante sigue al ratón, se mire desde
    /// donde se mire, y `pivot` no se mueve de su sitio en la pantalla. No hay topes ni polos.
    ///
    /// `delta_px` es el recorrido del cursor (y hacia abajo). Lo que se mueve es la cámara, así
    /// que hace el giro contrario.
    pub fn turn(&mut self, delta_px: Vec2, pivot: Vec3, radians_per_px: f32) {
        let Some(axis) = Vec3::new(delta_px.y, delta_px.x, 0.0).try_normalize() else { return };
        let angle = delta_px.length() * radians_per_px;
        let turn = Quat::from_axis_angle(self.orientation * axis, -angle);
        self.target = pivot + turn * (self.target - pivot);
        self.orientation = (turn * self.orientation).normalize();
    }

    /// Lo que mide un píxel de pantalla en el mundo, a la profundidad de `point`.
    pub fn world_per_px(&self, point: Vec3, viewport_height_px: f32, fov_y: f32) -> f32 {
        let forward = self.orientation * Vec3::NEG_Z;
        let depth = (point - self.eye()).dot(forward).max(MIN_DISTANCE);
        2.0 * depth * (fov_y * 0.5).tan() / viewport_height_px.max(1.0)
    }

    /// Desliza el papel por la pantalla: el punto `grabbed` se queda bajo el cursor. La distancia
    /// y la orientación se conservan.
    pub fn pan(&mut self, delta_px: Vec2, grabbed: Vec3, viewport_height_px: f32, fov_y: f32) {
        let k = self.world_per_px(grabbed, viewport_height_px, fov_y);
        // Mover la escena a la derecha es llevar la cámara a la izquierda.
        self.target += self.orientation * Vec3::new(-delta_px.x * k, delta_px.y * k, 0.0);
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

    fn looking_from(yaw: f32, pitch: f32) -> OrbitState {
        let mut s = OrbitState::looking(yaw, pitch);
        (s.target, s.distance) = (Vec3::new(1.0, 2.0, -0.5), 6.0);
        s
    }

    fn state() -> OrbitState {
        looking_from(0.7, -0.4)
    }

    /// Proyección de un punto de mundo a NDC con la vista del estado dado.
    fn ndc_of(s: &OrbitState, p: Vec3) -> Vec3 {
        let proj = Mat4::perspective_rh(FOV, ASPECT, 0.01, 100.0);
        let clip = proj * s.view_matrix() * p.extend(1.0);
        clip.truncate() / clip.w
    }

    /// Desde dónde se mira el papel: normal, a plomo, por detrás y desde abajo.
    fn views() -> [OrbitState; 5] {
        [(0.7, -0.4), (0.0, TOP_DOWN_PITCH), (0.3, 2.6), (2.0, 0.9), (-1.2, -1.5)]
            .map(|(yaw, pitch)| looking_from(yaw, pitch))
    }

    /// Dónde se ve `p`, en píxeles (y hacia abajo) de una ventana de 900 de alto.
    fn px_of(s: &OrbitState, p: Vec3) -> Vec2 {
        let ndc = ndc_of(s, p);
        Vec2::new(ndc.x * ASPECT, -ndc.y) * 450.0
    }

    /// GARANTIZA que el papel SIGUE AL RATÓN se mire desde donde se mire: la parte de delante se
    /// mueve hacia donde va el arrastre, y no hacia otro lado.
    ///
    /// Sustituye a `the_model_follows_the_mouse_even_upside_down`, que daba por bueno el fallo:
    /// seguía un punto fijo del mundo, que con la cámara a un lado del papel quedaba delante y
    /// con la cámara al otro quedaba DETRÁS. Medido con el giro de antes y mirando por detrás:
    /// arrastrar 60 px a la derecha llevaba lo de delante 91 px a la IZQUIERDA.
    #[test]
    fn the_front_of_the_paper_follows_the_mouse_from_any_side() {
        for before in views() {
            let front = before.target + (before.eye() - before.target).normalize();
            for drag in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y, Vec2::new(0.6, -0.8)] {
                let mut s = before;
                s.turn(drag * 20.0, s.target, 0.003);
                let moved = px_of(&s, front) - px_of(&before, front);
                assert!(moved.length() > 1.0, "{before:?}: el arrastre debe mover algo");
                assert!(
                    moved.normalize().dot(drag) > 0.99,
                    "{before:?}: arrastre hacia {drag}, papel hacia {moved}"
                );
            }
        }
    }

    /// GARANTIZA: el papel gira SOBRE SU CENTRO: el pivote no se mueve de su sitio en la pantalla
    /// aunque no sea el punto al que mira la cámara, que es lo que pasa al plegarse hacia un lado.
    /// Antes, con el papel en una esquina, 200 px de arrastre lo desplazaban 213.
    #[test]
    fn the_paper_turns_on_itself_not_around_an_empty_point() {
        for before in views() {
            let pivot = before.target + Vec3::new(-0.75, 0.1, 0.75);
            let mut s = before;
            for _ in 0..40 {
                s.turn(Vec2::new(17.0, -9.0), pivot, 0.01);
                let drift = px_of(&s, pivot).distance(px_of(&before, pivot));
                assert!(drift < 0.5, "el centro del papel se fue {drift} px");
                assert!((s.eye().distance(s.target) - before.distance).abs() < 1e-3);
            }
        }
    }

    /// GARANTIZA: al deslizar, el punto agarrado sigue bajo el cursor esté a la profundidad que
    /// esté.
    #[test]
    fn panning_keeps_the_grabbed_point_under_the_cursor() {
        for before in views() {
            for offset in [Vec3::ZERO, Vec3::new(0.9, -0.4, 1.1), Vec3::new(-1.0, 0.8, -0.7)] {
                let grabbed = before.target + offset;
                let drag = Vec2::new(80.0, -35.0);
                let mut s = before;
                s.pan(drag, grabbed, 900.0, FOV);
                let moved = px_of(&s, grabbed) - px_of(&before, grabbed);
                assert!(moved.distance(drag) < 0.1, "arrastre {drag}, punto {moved}");
            }
        }
    }

    /// GARANTIZA: enderezar quita la inclinación sin cambiar hacia dónde se mira, también a plomo.
    #[test]
    fn leveling_keeps_the_direction_and_drops_the_tilt() {
        for mut s in views() {
            s.turn(Vec2::new(130.0, 75.0), s.target, 0.01);
            let forward = s.rotation() * Vec3::NEG_Z;
            s.level();
            assert!((s.rotation() * Vec3::NEG_Z).dot(forward) > 0.999);
            assert!((s.rotation() * Vec3::X).y.abs() < 1e-3, "el horizonte queda recto");
            assert!((s.rotation() * Vec3::Y).y > -1e-3, "y no boca abajo");
        }
        let top = looking_from(0.6, TOP_DOWN_PITCH);
        assert!((top.yaw() - 0.6).abs() < 1e-3, "a plomo se conserva el giro en planta");
        assert!((looking_from(0.6, -0.5).yaw() - 0.6).abs() < 1e-3);
    }

    /// GARANTIZA: entre dos cámaras se va por el arco CORTO y con extremos exactos.
    #[test]
    fn blending_takes_the_short_way() {
        let (a, b) = (looking_from(3.1, -0.4), looking_from(-3.1, -0.4));
        let mid = OrbitState::blend(&a, &b, 0.5);
        assert!(mid.rotation().angle_between(a.rotation()) < 0.05);
        assert!(OrbitState::blend(&a, &b, 1.0).rotation().angle_between(b.rotation()) < 1e-3);
    }

    /// GARANTIZA: el paneo conserva distancia y orientación, y desplaza el
    /// target dentro del plano de la vista (perpendicular a la dirección de
    /// mirada), que es la semántica estándar de pan en DCC/CAD.
    #[test]
    fn pan_moves_target_in_view_plane_and_preserves_distance() {
        let mut s = state();
        let before = s;
        let view_dir = (before.target - before.eye()).normalize();
        s.pan(Vec2::new(120.0, -45.0), before.target, 900.0, FOV);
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
            assert!(
                ndc.x.abs() <= 1.0 + EPS && ndc.y.abs() <= 1.0 + EPS,
                "esquina {corner} fuera: {ndc}"
            );
            // Con perspective_rh (convención wgpu) el rango de profundidad
            // visible es z ∈ [0, 1].
            assert!(ndc.z > 0.0 && ndc.z <= 1.0, "esquina {corner} fuera en z: {ndc}");
        }
        // Y conserva la orientación de la vista.
        assert_eq!(s.rotation(), state().rotation());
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
