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

/// Pitch de la vista CENITAL: mirando el papel desde arriba, perpendicular.
///
/// Antes esto era `MAX_PITCH = π/2 − 1e-3`, un TOPE del que la vista cenital se
/// aprovechaba de rebote. Con el tope fuera (ver [`OrbitState::orbit`]) el valor
/// puede ser el exacto, así que la vista 2D dejó de estar 0.06° torcida.
pub const TOP_DOWN_PITCH: f32 = -std::f32::consts::FRAC_PI_2;

/// Envuelve un ángulo al rango `(−π, π]`.
///
/// Es lo que permite girar SIN TOPE: el pitch da la vuelta entera en vez de
/// chocar contra un límite, y su representación no crece sin control tras
/// muchas vueltas.
pub fn wrap_pi(angle: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    let wrapped = angle.rem_euclid(TAU);
    if wrapped > PI {
        wrapped - TAU
    } else {
        wrapped
    }
}

/// Interpolación de ángulos por el camino CORTO.
///
/// Con el pitch envuelto, dos orientaciones vecinas pueden quedar en extremos
/// opuestos del rango (`+3.13` y `−3.13` son casi la misma). Interpolar
/// linealmente entre ellas daría una vuelta completa gratis en las transiciones
/// 2D↔3D; por el arco corto es un pelo, que es lo que uno ve.
pub fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    wrap_pi(a + wrap_pi(b - a) * t)
}

/// Estado de una cámara orbital clásica: la cámara mira siempre a `target`
/// desde una distancia `distance`, con orientación dada por yaw (giro
/// alrededor del eje Y global) y pitch (elevación; NEGATIVO = cámara por
/// encima del target mirando hacia abajo).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitState {
    pub target: Vec3,
    /// Giro alrededor del eje Y global, en radianes, envuelto a `(−π, π]`.
    pub yaw: f32,
    /// Elevación alrededor del eje X local, en radianes, envuelta a `(−π, π]`.
    /// SIN tope: la cámara puede pasar por encima del papel y seguir hasta verlo
    /// por el otro lado. Ver [`OrbitState::orbit`].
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
    ///
    /// # Sin tope: la vuelta ENTERA
    ///
    /// El pitch se ENVUELVE, no se recorta. Antes estaba acotado a ±(π/2 − 1e-3)
    /// «para evitar el flip de gimbal en los polos», y el precio era que no se
    /// podía dar la vuelta al papel para verlo por detrás: el arrastre chocaba
    /// contra un muro a medio camino.
    ///
    /// Ese tope no hacía falta. El gimbal lock es un problema de la
    /// PARAMETRIZACIÓN: en pitch = ±π/2 hay infinitos pares (yaw, roll) que dan
    /// la misma orientación, así que EXTRAER ángulos de una rotación es
    /// ambiguo. Pero aquí los ángulos son el estado de verdad y solo se
    /// CONSTRUYE la rotación a partir de ellos —`Quat::from_euler` está
    /// perfectamente definida en el polo y en cualquier otro sitio—, así que no
    /// hay ninguna ambigüedad que resolver. El tope protegía de un problema que
    /// este código no tiene.
    ///
    /// Pasado el polo la cámara queda boca abajo, y eso es lo correcto: es lo
    /// que le pasa a tu cabeza si sigues mirando hacia arriba y hacia atrás.
    pub fn orbit(&mut self, delta: Vec2, sensitivity: f32) {
        self.yaw = wrap_pi(self.yaw - delta.x * sensitivity);
        self.pitch = wrap_pi(self.pitch - delta.y * sensitivity);
    }

    /// ¿La cámara ha pasado por encima (o por debajo) del papel y está mirando
    /// del revés? Es exactamente `|pitch| > π/2`, y con el pitch envuelto a
    /// `(−π, π]` eso se lee directo.
    pub fn is_upside_down(&self) -> bool {
        self.pitch.abs() > std::f32::consts::FRAC_PI_2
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

    /// GARANTIZA **la vuelta entera**: arrastrando en vertical la cámara pasa
    /// por encima del papel y sigue hasta verlo por el otro lado, en vez de
    /// chocar contra un tope a medio camino.
    ///
    /// Este test sustituye a `orbit_clamps_pitch`, que fijaba justo lo
    /// contrario. El tope existía «para evitar el flip de gimbal», pero el
    /// gimbal lock solo afecta a EXTRAER ángulos de una rotación, y aquí los
    /// ángulos son el estado de verdad y solo se construye desde ellos. Lo que
    /// sí se comprueba es que la cámara siga mirando al target y conservando la
    /// distancia EN TODO el recorrido, incluido el polo — que es el invariante
    /// que de verdad importa.
    #[test]
    fn orbit_goes_all_the_way_around_without_a_stop() {
        let mut s = state();
        let (target, distance) = (s.target, s.distance);
        let mut alturas: Vec<f32> = Vec::new();
        // La vuelta ENTERA en pasos de 1°. Tienen que ser 360 y no 180: media
        // vuelta cruza UN polo, y aquí se afirma que se cruzan los DOS — que es
        // lo que significa «darle la vuelta al papel».
        for _ in 0..360 {
            s.orbit(Vec2::new(0.0, -std::f32::consts::PI / 180.0 / 0.01), 0.01);
            alturas.push(s.eye().y - target.y);
            assert!(
                ((s.eye() - target).length() - distance).abs() < EPS,
                "la cámara debe seguir a la misma distancia del target en todo el giro"
            );
        }
        // El ojo tiene que haber pasado por ARRIBA y por ABAJO del target: eso es
        // «darle la vuelta al papel», y con el tope antiguo era imposible.
        let (mut arriba, mut abajo) = (false, false);
        for h in &alturas {
            arriba |= *h > distance * 0.9;
            abajo |= *h < -distance * 0.9;
        }
        assert!(arriba && abajo, "el ojo debe pasar por encima Y por debajo del target");
        // Y el pitch no crece sin control por muchas vueltas que se den.
        for _ in 0..50 {
            s.orbit(Vec2::new(0.0, 1e4), 0.01);
            assert!(s.pitch.abs() <= std::f32::consts::PI + EPS, "pitch sin envolver: {}", s.pitch);
            assert!(s.yaw.abs() <= std::f32::consts::PI + EPS, "yaw sin envolver: {}", s.yaw);
        }
    }

    /// GARANTIZA que el modelo SIGUE AL RATÓN también con la cámara boca abajo.
    ///
    /// Pasado el polo el mundo se ve del revés, así que un yaw en el mismo
    /// sentido mueve el modelo al contrario en pantalla: se sentía como
    /// «arrastro a la derecha y el papel se va a la izquierda». Es un efecto que
    /// solo pudo aparecer al quitar el tope de pitch, y se compensa invirtiendo
    /// el arrastre horizontal cuando la cámara está invertida.
    ///
    /// Se comprueba sobre la PANTALLA (NDC), que es donde vive la queja, no
    /// sobre el yaw — el signo del yaw es un detalle interno.
    /// No se fija CUÁL es el sentido —esa convención ya existe y nadie se queja
    /// de ella—, sino que sea EL MISMO en los dos casos. Invertirse al pasar el
    /// polo es lo que rompe la sensación de estar agarrando el objeto.
    #[test]
    fn the_model_follows_the_mouse_even_upside_down() {
        let marca = Vec3::new(1.6, 2.0, -0.5); // un punto del modelo, junto al target
        let desplazamiento = |pitch: f32| -> f32 {
            let mut s = OrbitState { pitch, ..state() };
            let antes = ndc_of(&s, marca).x;
            s.orbit(Vec2::new(60.0, 0.0), 0.005); // arrastre a la DERECHA
            ndc_of(&s, marca).x - antes
        };

        let derecha = OrbitState { pitch: -0.4, ..state() };
        let invertida = OrbitState { pitch: 2.6, ..state() };
        assert!(!derecha.is_upside_down(), "pitch -0.4 no es boca abajo");
        assert!(invertida.is_upside_down(), "pitch 2.6 SÍ es boca abajo");

        let a = desplazamiento(-0.4);
        let b = desplazamiento(2.6);
        assert!(a.abs() > 1e-4 && b.abs() > 1e-4, "el arrastre debe mover algo: {a} y {b}");
        assert!(
            a.signum() == b.signum(),
            "el modelo se mueve en sentidos OPUESTOS según la cámara esté derecha o boca \
             abajo: {a:+.4} contra {b:+.4}. Arrastrar a la derecha tiene que hacer siempre \
             lo mismo."
        );
    }

    /// GARANTIZA lo mismo para el PANEO, que es lo que se hace con la «manito»:
    /// arrastrar en una dirección mueve el modelo en esa dirección de la
    /// pantalla, esté la cámara derecha o boca abajo.
    ///
    /// Va aparte del orbit porque son gestos distintos con matemáticas
    /// distintas: `orbit` gira alrededor del eje Y GLOBAL, y `pan` desplaza el
    /// target por los ejes LOCALES de la cámara. Que uno aguante pasar el polo no
    /// dice nada del otro, y este test existe justamente para no suponerlo.
    #[test]
    fn panning_follows_the_mouse_even_upside_down() {
        let marca = Vec3::new(1.6, 2.0, -0.5);
        let arrastre = |pitch: f32, delta: Vec2| -> Vec2 {
            let mut s = OrbitState { pitch, ..state() };
            let antes = ndc_of(&s, marca).truncate();
            s.pan(delta, 900.0, FOV);
            ndc_of(&s, marca).truncate() - antes
        };
        for (eje, delta) in
            [("horizontal", Vec2::new(80.0, 0.0)), ("vertical", Vec2::new(0.0, 80.0))]
        {
            let derecha = arrastre(-0.4, delta);
            let invertida = arrastre(2.6, delta);
            let (a, b) = if eje == "horizontal" {
                (derecha.x, invertida.x)
            } else {
                (derecha.y, invertida.y)
            };
            assert!(a.abs() > 1e-4 && b.abs() > 1e-4, "{eje}: el paneo debe mover algo");
            assert!(
                a.signum() == b.signum(),
                "paneo {eje}: el modelo se va en sentidos OPUESTOS según la cámara esté \
                 derecha o boca abajo ({a:+.4} contra {b:+.4}). Es el «lo muevo a la derecha \
                 y se va a la izquierda»."
            );
        }
    }

    /// GARANTIZA que el envoltorio y la interpolación corta son coherentes: dos
    /// ángulos casi iguales en extremos opuestos del rango se interpolan por el
    /// arco CORTO, no dando una vuelta entera.
    #[test]
    fn angles_wrap_and_interpolate_the_short_way() {
        use std::f32::consts::PI;
        assert!((wrap_pi(0.5) - 0.5).abs() < EPS);
        assert!((wrap_pi(PI + 0.1) - (-PI + 0.1)).abs() < EPS, "envuelve por arriba");
        assert!((wrap_pi(-PI - 0.1) - (PI - 0.1)).abs() < EPS, "envuelve por abajo");
        assert!(wrap_pi(7.0 * PI).abs() <= PI + EPS, "muchas vueltas siguen en rango");

        // El caso que motiva `lerp_angle`: +3.1 y −3.1 distan 0.083, no 6.2.
        let mid = lerp_angle(3.1, -3.1, 0.5);
        assert!(mid.abs() > PI - 0.1, "el punto medio cruza π, no pasa por cero: {mid}");
        // Y los extremos son exactos, que es lo que la transición 2D↔3D exige.
        assert!((lerp_angle(0.3, 1.2, 0.0) - 0.3).abs() < EPS);
        assert!((lerp_angle(0.3, 1.2, 1.0) - 1.2).abs() < EPS);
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
            assert!(
                ndc.x.abs() <= 1.0 + EPS && ndc.y.abs() <= 1.0 + EPS,
                "esquina {corner} fuera: {ndc}"
            );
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
