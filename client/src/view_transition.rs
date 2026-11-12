//! Vista dual 2D/3D con transición interpolada (Fase 2.6): máquina de estados
//! PURA de la conmutación 3D↔2D, easing y mezcla de posiciones/cámara.
//!
//! Principios:
//! - La transición NUNCA toca el estado de verdad (`FoldState` + posición
//!   fraccional, selección, historial): solo produce un parámetro de mezcla
//!   `blend ∈ [0, 1]` (0 = 3D plegado, 1 = layout 2D del patrón) con el que
//!   los systems mezclan las posiciones de RENDER. Al volver a 3D todo es
//!   EXACTAMENTE lo que era.
//! - La vista 2D es de SOLO LECTURA del patrón: el layout plano son las
//!   coordenadas de papel de `cp.vertices[].position` (la edición 2D no está
//!   en el alcance de esta fase).
//! - Conmutar a mitad de transición simplemente invierte el objetivo: el
//!   avance continúa desde el punto actual, sin saltos ni corrupción del
//!   destino.
//!
//! Puro: sin ECS ni ventana, testeable headless.

use crate::camera_controller::{lerp_angle, OrbitState, TOP_DOWN_PITCH};
use bevy::math::Vec3;
use engine::cp::CreasePattern;

/// Duración por defecto de la transición completa 3D↔2D, en segundos.
pub const DEFAULT_DURATION: f64 = 0.35;

/// Vista lógica del visor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    /// Vista 3D plegada (interactiva: cámara, gestos, undo/redo).
    ThreeD,
    /// Vista 2D del patrón (solo lectura, cámara cenital).
    TwoD,
}

impl ViewMode {
    fn other(self) -> Self {
        match self {
            ViewMode::ThreeD => ViewMode::TwoD,
            ViewMode::TwoD => ViewMode::ThreeD,
        }
    }

    /// Valor del parámetro crudo en el que esta vista está "asentada".
    fn goal(self) -> f64 {
        match self {
            ViewMode::ThreeD => 0.0,
            ViewMode::TwoD => 1.0,
        }
    }
}

/// Máquina de estados de la transición 3D↔2D: un parámetro crudo `raw` que
/// avanza hacia el objetivo (`target`) a velocidad `1/duration`; el `blend`
/// visible aplica easing sobre `raw`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewTransition {
    target: ViewMode,
    /// Parámetro crudo SIN easing: 0 = 3D, 1 = 2D.
    raw: f64,
    /// Duración de la transición completa, en segundos (> 0).
    duration: f64,
}

impl Default for ViewTransition {
    fn default() -> Self {
        Self::new(DEFAULT_DURATION)
    }
}

impl ViewTransition {
    /// Arranca asentada en 3D. `duration` ≤ 0 conmuta instantáneamente.
    pub fn new(duration: f64) -> Self {
        Self { target: ViewMode::ThreeD, raw: 0.0, duration }
    }

    /// Arranca ya ASENTADA en 2D, sin animación de entrada. Es como abre la
    /// aplicación: el editor es lo primero que se usa, y verlo llegar con una
    /// transición desde una vista 3D que nadie pidió sería ruido.
    pub fn settled_2d(duration: f64) -> Self {
        Self { target: ViewMode::TwoD, raw: 1.0, duration }
    }

    /// Vista objetivo actual (hacia la que avanza — o en la que descansa —
    /// la transición).
    pub fn target(&self) -> ViewMode {
        self.target
    }

    /// Conmuta el objetivo (tecla Tab). A mitad de transición invierte el
    /// destino y el avance continúa desde el punto actual (sin saltos).
    pub fn toggle(&mut self) {
        self.target = self.target.other();
    }

    /// Avanza la transición `dt` segundos hacia el objetivo.
    pub fn advance(&mut self, dt: f64) {
        let goal = self.target.goal();
        if self.duration <= 0.0 {
            self.raw = goal;
            return;
        }
        let step = (dt / self.duration).max(0.0);
        if self.raw < goal {
            self.raw = (self.raw + step).min(goal);
        } else if self.raw > goal {
            self.raw = (self.raw - step).max(goal);
        }
    }

    /// `true` si está ASENTADA en la vista 3D (única situación en la que la
    /// interacción 3D — gestos, picking, cámara, undo/redo — está activa).
    pub fn is_settled_3d(&self) -> bool {
        self.target == ViewMode::ThreeD && self.raw == 0.0
    }

    /// `true` si está asentada en la vista 2D.
    pub fn is_settled_2d(&self) -> bool {
        self.target == ViewMode::TwoD && self.raw == 1.0
    }

    /// `true` si hay una transición en curso (ni asentada en 3D ni en 2D).
    pub fn is_transitioning(&self) -> bool {
        !self.is_settled_3d() && !self.is_settled_2d()
    }

    /// Factor de mezcla CON easing: 0 = posiciones 3D actuales, 1 = layout 2D.
    pub fn blend(&self) -> f64 {
        ease_smoothstep(self.raw)
    }
}

/// Easing smoothstep `3t² − 2t³`: monótono en [0, 1], con arranque y llegada
/// suaves; fija los extremos (`ease(0) = 0`, `ease(1) = 1`).
pub fn ease_smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Layout 2D del patrón: las coordenadas de PAPEL de `cp.vertices[].position`
/// llevadas al convenio de render (papel sobre el "suelo" XZ de Bevy, misma
/// frontera que el editor: `editor::paper_point_to_render`, que coincide con
/// `fold_model::engine_to_render` con z = 0).
pub fn flat_layout_positions(cp: &CreasePattern) -> Vec<Vec3> {
    cp.vertices
        .iter()
        .map(|v| crate::editor::paper_point_to_render((v.position.x, v.position.y)))
        .collect()
}

/// Mezcla las posiciones de render entre el 3D actual y el layout 2D.
/// En los extremos devuelve EXACTAMENTE la fuente correspondiente (sin error
/// de redondeo del lerp): al terminar la transición no hay deriva visual.
pub fn blend_positions(three_d: &[Vec3], two_d: &[Vec3], blend: f64) -> Vec<Vec3> {
    debug_assert_eq!(three_d.len(), two_d.len());
    if blend <= 0.0 {
        return three_d.to_vec();
    }
    if blend >= 1.0 {
        return two_d.to_vec();
    }
    let t = blend as f32;
    three_d.iter().zip(two_d).map(|(a, b)| a.lerp(*b, t)).collect()
}

/// Cámara cenital que encuadra el layout 2D (equivalente top-down: pitch en
/// el tope, mirando el papel desde arriba), conservando el yaw dado para que
/// la transición no dé un giro innecesario.
pub fn top_down_orbit(layout: &[Vec3], yaw: f32, fov_y: f32, aspect: f32) -> OrbitState {
    let mut orbit = OrbitState { yaw, pitch: TOP_DOWN_PITCH, ..OrbitState::default() };
    orbit.frame_points(layout, fov_y, aspect, 0.5);
    orbit
}

/// Área del viewport que NO tapan los paneles de egui, en FRACCIONES del
/// viewport completo. La cámara renderiza a la ventana entera (los paneles se
/// pintan encima), así que encuadrar contra el viewport completo deja el papel
/// descentrado y comido por el panel lateral; con esto se encuadra contra lo que
/// el usuario ve de verdad.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FreeArea {
    /// Tamaño del área libre como fracción del viewport: `(ancho, alto)`.
    pub size: (f32, f32),
    /// Desplazamiento del centro del área libre respecto al centro del viewport,
    /// en fracciones del viewport. Positivos: x hacia la DERECHA, y hacia ABAJO
    /// (convenio de pantalla de egui).
    pub center_offset: (f32, f32),
}

impl Default for FreeArea {
    /// Sin paneles: el área libre es el viewport entero.
    fn default() -> Self {
        FreeArea { size: (1.0, 1.0), center_offset: (0.0, 0.0) }
    }
}

/// Órbita cenital del EDITOR 2D: mira el rectángulo de vista desde arriba.
///
/// Se diferencia de [`top_down_orbit`] en tres cosas, y las tres son requisitos
/// del editor (no del visor 3D):
///
/// 1. **Yaw EXPLÍCITO de la vista** (`rotation`), no heredado de la órbita 3D:
///    por defecto 0 —el papel se ve RECTO—, y solo cambia si el usuario gira la
///    hoja con el tirador de la esquina. `top_down_orbit` hereda el yaw del
///    visor 3D, que en un editor CAD deja el papel torcido sin pedirlo.
/// 2. **Encuadre AJUSTADO al rectángulo**, no a su esfera circunscrita:
///    `frame_points` usa la semidiagonal (garantía para cualquier orientación de
///    cámara), que en una vista cenital fija desperdicia un factor √2 de
///    pantalla. Aquí la orientación es conocida, así que el ajuste es exacto.
/// 3. **Centrado en el ÁREA LIBRE** (`free`), no en el viewport completo.
///
/// Mapeo (con yaw 0 y pitch −90°): pantalla-horizontal ↔ mundo **X**,
/// pantalla-vertical ↔ mundo **−Z**; y el papel entra como `(px, py) → (x, −z)`
/// (ver `editor::paper_point_to_render`), así que su y SUBE en pantalla.
pub fn editor_top_down_orbit(
    center: Vec3,
    half_extent: f32,
    rotation: f32,
    fov_y: f32,
    aspect: f32,
    free: FreeArea,
) -> OrbitState {
    let tan_v = (fov_y * 0.5).tan().max(1e-6);
    let tan_h = (tan_v * aspect).max(1e-6);
    let (sx, sy) = (free.size.0.max(1e-3), free.size.1.max(1e-3));
    // Distancia mínima para que el rectángulo quepa DENTRO del área libre por
    // ambos ejes (el eje limitante manda).
    let distance = (half_extent / (tan_h * sx))
        .max(half_extent / (tan_v * sy))
        .max(crate::camera_controller::MIN_DISTANCE);
    // El target siempre se pinta en el centro del VIEWPORT, así que para que el
    // papel caiga en el centro del ÁREA LIBRE hay que desplazarlo en sentido
    // CONTRARIO al offset de esa área.
    let (world_w, world_h) = (distance * tan_h, distance * tan_v);
    let target = center
        - Vec3::new(
            free.center_offset.0 * 2.0 * world_w,
            0.0,
            free.center_offset.1 * 2.0 * world_h,
        );
    OrbitState { target, yaw: rotation, pitch: TOP_DOWN_PITCH, distance }
}

/// Mezcla dos estados de cámara orbital con el mismo contrato de extremos
/// exactos que `blend_positions` (blend 0 ⇒ `a` EXACTO, blend 1 ⇒ `b` EXACTO:
/// al volver a 3D la cámara se restaura bit a bit).
pub fn blend_orbit(a: &OrbitState, b: &OrbitState, blend: f64) -> OrbitState {
    if blend <= 0.0 {
        return *a;
    }
    if blend >= 1.0 {
        return *b;
    }
    let t = blend as f32;
    OrbitState {
        target: a.target.lerp(b.target, t),
        // Por el arco CORTO. Desde que el pitch se envuelve en vez de recortarse
        // (la cámara da la vuelta entera), dos orientaciones vecinas pueden caer
        // en extremos opuestos del rango: interpolarlas linealmente metería una
        // vuelta completa gratis en la transición 2D↔3D.
        yaw: lerp_angle(a.yaw, b.yaw, t),
        pitch: lerp_angle(a.pitch, b.pitch, t),
        distance: a.distance + (b.distance - a.distance) * t,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold_model::{FoldModel, MIURA_3X3_JSON};
    use crate::picking::PickTarget;
    use crate::selection::SelectionState;

    /// GARANTIZA: blend 0 y blend 1 reproducen EXACTAMENTE los extremos (las
    /// posiciones 3D actuales y el layout 2D, sin error de redondeo), y en
    /// puntos intermedios la mezcla queda entre ambos.
    #[test]
    fn blend_endpoints_are_exact() {
        let three = vec![Vec3::new(0.3, 0.7, -0.2), Vec3::new(-1.1, 0.0, 2.4)];
        let two = vec![Vec3::new(0.0, 0.0, 0.0), Vec3::new(-1.0, 0.0, 2.0)];
        assert_eq!(blend_positions(&three, &two, 0.0), three, "blend 0 ⇒ 3D exacto");
        assert_eq!(blend_positions(&three, &two, 1.0), two, "blend 1 ⇒ 2D exacto");
        let mid = blend_positions(&three, &two, 0.5);
        for ((a, b), m) in three.iter().zip(&two).zip(&mid) {
            assert!((*m - (*a + *b) * 0.5).length() < 1e-6);
        }
        // El mismo contrato para la cámara.
        let a = OrbitState { yaw: 0.7, pitch: -0.4, distance: 6.0, ..OrbitState::default() };
        let b =
            OrbitState { yaw: 0.0, pitch: TOP_DOWN_PITCH, distance: 4.0, ..OrbitState::default() };
        assert_eq!(blend_orbit(&a, &b, 0.0), a, "la cámara 3D se restaura bit a bit");
        assert_eq!(blend_orbit(&a, &b, 1.0), b);
    }

    /// GARANTIZA: el easing es MONÓTONO no decreciente en [0, 1], fija los
    /// extremos y satura fuera de rango.
    #[test]
    fn easing_is_monotone_with_fixed_endpoints() {
        assert_eq!(ease_smoothstep(0.0), 0.0);
        assert_eq!(ease_smoothstep(1.0), 1.0);
        assert_eq!(ease_smoothstep(-2.0), 0.0, "satura por debajo");
        assert_eq!(ease_smoothstep(3.0), 1.0, "satura por encima");
        let mut prev = 0.0;
        for i in 0..=100 {
            let e = ease_smoothstep(i as f64 / 100.0);
            assert!(e >= prev, "easing no monótono en t = {}", i as f64 / 100.0);
            prev = e;
        }
    }

    /// GARANTIZA: la máquina de estados — arranca asentada en 3D, Tab inicia
    /// la transición hacia 2D, avanza hasta asentarse en 2D (blend = 1) y el
    /// ciclo inverso vuelve a asentarse en 3D (blend = 0).
    #[test]
    fn state_machine_full_cycle() {
        let mut t = ViewTransition::new(0.3);
        assert!(t.is_settled_3d() && !t.is_transitioning());
        assert_eq!(t.blend(), 0.0);

        t.toggle();
        assert_eq!(t.target(), ViewMode::TwoD);
        t.advance(0.1);
        assert!(t.is_transitioning());
        assert!(t.blend() > 0.0 && t.blend() < 1.0);
        for _ in 0..10 {
            t.advance(0.1);
        }
        assert!(t.is_settled_2d(), "duración cumplida ⇒ asentada en 2D");
        assert_eq!(t.blend(), 1.0);
        t.advance(1.0);
        assert!(t.is_settled_2d(), "asentada: avanzar más no la mueve");

        t.toggle();
        for _ in 0..10 {
            t.advance(0.1);
        }
        assert!(t.is_settled_3d(), "el ciclo inverso vuelve a 3D");
        assert_eq!(t.blend(), 0.0);
    }

    /// GARANTIZA: conmutar A MITAD de transición no corrompe el destino — el
    /// avance se invierte desde el punto actual (sin saltos: el blend queda
    /// donde estaba) y termina asentado en la vista original.
    #[test]
    fn toggle_mid_transition_reverses_without_jump() {
        let mut t = ViewTransition::new(1.0);
        t.toggle(); // 3D → 2D
        t.advance(0.4);
        let blend_before = t.blend();
        assert!(blend_before > 0.0 && blend_before < 1.0);

        t.toggle(); // invierte a mitad: 2D → 3D
        assert_eq!(t.blend(), blend_before, "invertir no salta el blend");
        t.advance(0.1);
        assert!(t.blend() < blend_before, "ahora retrocede hacia 3D");
        for _ in 0..10 {
            t.advance(0.2);
        }
        assert!(t.is_settled_3d(), "termina asentada en 3D, no en un destino corrupto");
        assert_eq!(t.blend(), 0.0);
        // Duración no positiva: conmutación instantánea sin NaN.
        let mut instant = ViewTransition::new(0.0);
        instant.toggle();
        instant.advance(0.0);
        assert!(instant.is_settled_2d());
    }

    /// GARANTIZA: el estado de verdad SOBREVIVE un ciclo completo 3D→2D→3D —
    /// la transición no toca el modelo (posición fraccional y FoldState
    /// idénticos) ni la selección/hover, y el blend final reproduce las
    /// posiciones 3D exactas.
    #[test]
    fn full_cycle_preserves_selection_and_fold_state() {
        let mut model = FoldModel::from_json(MIURA_3X3_JSON).unwrap();
        model.set_fraction(0.37);
        let fraction = model.fraction();
        let position = model.position();
        let angles = model.current_fold_state().fold_angles.clone();
        let positions_3d = model.current_positions();

        let mut selection = SelectionState::default();
        selection.click(Some(PickTarget::Vertex(4)), false);
        selection.click(Some(PickTarget::Crease(2)), true);
        selection.set_hover(Some(PickTarget::Vertex(1)));
        let selection_before = selection.clone();

        // Ciclo completo 3D→2D→3D: la transición SOLO produce blends; ni el
        // modelo ni la selección participan.
        let mut t = ViewTransition::new(0.2);
        t.toggle();
        while !t.is_settled_2d() {
            t.advance(0.05);
            let _ = blend_positions(
                &model.current_positions(),
                &flat_layout_positions(&model.cp),
                t.blend(),
            );
        }
        // En 2D el render es el layout de papel, de solo lectura.
        let layout = flat_layout_positions(&model.cp);
        assert_eq!(
            blend_positions(&model.current_positions(), &layout, t.blend()),
            layout,
            "asentada en 2D ⇒ layout de papel exacto"
        );
        assert!(layout.iter().all(|p| p.y == 0.0), "el patrón 2D vive en el plano del papel");
        t.toggle();
        while !t.is_settled_3d() {
            t.advance(0.05);
        }

        assert_eq!(model.fraction(), fraction, "la posición fraccional sobrevive");
        assert_eq!(model.position(), position);
        assert_eq!(model.current_fold_state().fold_angles, angles, "FoldState intacto");
        assert_eq!(
            blend_positions(&model.current_positions(), &layout, t.blend()),
            positions_3d,
            "de vuelta en 3D las posiciones son EXACTAMENTE las de antes"
        );
        assert_eq!(selection, selection_before, "selección y hover intactos");
    }

    /// GARANTIZA: la cámara cenital encuadra el layout 2D mirando desde
    /// arriba (pitch en el tope) y conserva el yaw pedido.
    #[test]
    fn top_down_orbit_frames_layout() {
        let model = FoldModel::from_json(MIURA_3X3_JSON).unwrap();
        let layout = flat_layout_positions(&model.cp);
        let orbit = top_down_orbit(&layout, 0.6, std::f32::consts::FRAC_PI_4, 16.0 / 9.0);
        assert_eq!(orbit.pitch, TOP_DOWN_PITCH, "vista cenital, ahora perpendicular EXACTA");
        assert_eq!(orbit.yaw, 0.6, "conserva el yaw para no girar de más");
        let (min, max) = crate::camera_controller::aabb(&layout).unwrap();
        let center = (min + max) * 0.5;
        assert!((orbit.target - center).length() < 1e-5, "encuadra el centro del patrón");
        assert!(orbit.eye().y > 0.0, "la cámara queda por encima del papel");
    }

    /// GARANTIZA (orientación): con la vista del editor recta, la y del
    /// DOCUMENTO sube en PANTALLA y la x va a la derecha, que es como la dibujan
    /// los tres exports y como la lee el import de PNG. Antes la y bajaba: el
    /// patrón se veía en espejo respecto a sus propios ficheros.
    #[test]
    fn document_y_points_up_on_screen() {
        let orbit = editor_top_down_orbit(Vec3::ZERO, 1.0, 0.0, FOV, 1.0, FreeArea::default());
        let (right, up) = (orbit.rotation() * Vec3::X, orbit.rotation() * Vec3::Y);
        let o = crate::editor::paper_point_to_render((0.0, 0.0));
        let doc_x = crate::editor::paper_point_to_render((1.0, 0.0)) - o;
        let doc_y = crate::editor::paper_point_to_render((0.0, 1.0)) - o;
        assert!(doc_y.dot(up) > 0.99, "y del documento hacia ARRIBA: {}", doc_y.dot(up));
        assert!(doc_x.dot(right) > 0.99, "x del documento a la DERECHA: {}", doc_x.dot(right));
    }

    /// GARANTIZA: el layout plano del 3D coincide con el del editor y con
    /// `engine_to_render` en z = 0 (la transición 2D↔3D no voltea el patrón).
    #[test]
    fn flat_layout_matches_editor_and_engine() {
        let model = FoldModel::from_json(MIURA_3X3_JSON).unwrap();
        let layout = flat_layout_positions(&model.cp);
        for (v, p) in model.cp.vertices.iter().zip(&layout) {
            let (x, y) = (v.position.x, v.position.y);
            assert_eq!(*p, crate::editor::paper_point_to_render((x, y)));
            let e = crate::fold_model::engine_to_render(&nalgebra::Point3::new(x, y, 0.0));
            assert_eq!(*p, e);
        }
    }

    // --- Cámara del editor 2D (papel recto, ajustado y centrado) -------------

    const FOV: f32 = std::f32::consts::FRAC_PI_4;

    /// Semiextensión del papel visible en el plano, a la distancia dada.
    fn visible_half(distance: f32, fov_y: f32, aspect: f32) -> (f32, f32) {
        let tan_v = (fov_y * 0.5).tan();
        (distance * tan_v * aspect, distance * tan_v)
    }

    /// GARANTIZA: el papel se ve RECTO (yaw 0) y desde arriba, sea cual sea el
    /// yaw con el que se venía orbitando en 3D — el editor es CAD, no visor.
    #[test]
    fn editor_orbit_is_axis_aligned_and_top_down() {
        let orbit = editor_top_down_orbit(
            Vec3::new(1.0, 0.0, 1.0),
            1.1,
            0.0,
            FOV,
            16.0 / 9.0,
            FreeArea::default(),
        );
        assert_eq!(orbit.yaw, 0.0, "por defecto el papel no sale girado");
        assert_eq!(orbit.pitch, TOP_DOWN_PITCH, "vista cenital, ahora perpendicular EXACTA");
        assert!(orbit.eye().y > 0.0, "la cámara mira desde arriba");
    }

    /// GARANTIZA: sin paneles, el papel queda CENTRADO y el encuadre es AJUSTADO
    /// — cabe entero y ocupa el eje limitante casi por completo (nada del factor
    /// √2 que desperdiciaba la esfera circunscrita de `frame_points`).
    #[test]
    fn editor_orbit_fits_tightly_and_centers() {
        let center = Vec3::new(1.0, 0.0, 1.0);
        let half = 1.1;
        let aspect = 16.0 / 9.0;
        let orbit = editor_top_down_orbit(center, half, 0.0, FOV, aspect, FreeArea::default());
        assert!((orbit.target - center).length() < 1e-5, "centrado en el papel");
        let (vw, vh) = visible_half(orbit.distance, FOV, aspect);
        assert!(vw >= half - 1e-4 && vh >= half - 1e-4, "el papel cabe entero");
        // El eje limitante (el más estrecho) queda ajustado, no sobrado.
        assert!((vw.min(vh) - half).abs() < 1e-4, "encuadre ajustado al papel");
    }

    /// GARANTIZA: con un panel lateral a la izquierda, el papel se centra en el
    /// ÁREA LIBRE (se desplaza a la derecha) y sigue cabiendo dentro de ella.
    #[test]
    fn editor_orbit_centers_on_the_free_area() {
        let center = Vec3::new(1.0, 0.0, 1.0);
        let half = 1.1;
        let aspect = 16.0 / 9.0;
        // Panel izquierdo que ocupa el 30 %: el área libre es el 70 % derecho.
        let free = FreeArea { size: (0.7, 1.0), center_offset: (0.15, 0.0) };
        let orbit = editor_top_down_orbit(center, half, 0.0, FOV, aspect, free);
        assert!(orbit.target.x < center.x, "el target se desplaza para dejar sitio al panel");
        let (vw, vh) = visible_half(orbit.distance, FOV, aspect);
        // El papel debe caber en la FRACCIÓN libre, no en el viewport entero.
        assert!(vw * free.size.0 >= half - 1e-4, "cabe en el ancho libre");
        assert!(vh * free.size.1 >= half - 1e-4, "cabe en el alto libre");
        // Y el centro del papel cae exactamente en el centro del área libre.
        let paper_screen_x = (center.x - orbit.target.x) / vw; // fracción desde el centro
        assert!(
            (paper_screen_x / 2.0 - free.center_offset.0).abs() < 1e-4,
            "el papel cae en el centro del área libre"
        );
    }

    /// GARANTIZA: la vista de arranque de la aplicación está ASENTADA en 2D —
    /// ni a medio camino ni animándose— para que el editor sea usable en el
    /// primer fotograma.
    #[test]
    fn settled_2d_starts_ready_for_the_editor() {
        let v = ViewTransition::settled_2d(DEFAULT_DURATION);
        assert!(v.is_settled_2d(), "asentada en 2D desde el primer frame");
        assert!(!v.is_transitioning(), "sin transicion de entrada");
        assert_eq!(v.blend(), 1.0, "mezcla completa en el layout 2D");
    }
}
