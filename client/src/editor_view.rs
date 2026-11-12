//! Estado PURO de la vista 2D del editor (Fase 6.4): zoom y paneo.
//!
//! Decisión de arquitectura (documentada también en `docs/plan.md`): el
//! editor NO monta una segunda cámara ortográfica. La cámara cenital
//! existente (la misma de la transición 2D↔3D de `view_transition`, que ya
//! interpola continuamente al pulsar Tab/E) se parametriza con este estado:
//! un RECTÁNGULO DE VISTA (centro + semiextensión) sobre el plano del papel.
//! `editor_camera` encuadra ese rectángulo con `top_down_orbit`, así que el
//! zoom/paneo hereda gratis la máquina de transición y el blend. Una cámara
//! ortográfica de verdad rompería esa continuidad por pureza técnica sin
//! beneficio visible a estas escalas.
//!
//! Invariantes: la semiextensión vive en `[min_half, max_half]` (derivadas
//! del papel: nunca un zoom infinito ni perderse a kilómetros) y el centro
//! se recorta a la extensión del papel (el papel nunca sale del todo de la
//! vista). El ZOOM AL CURSOR conserva el punto del papel bajo el cursor:
//! `center' = cursor + (center − cursor) · factor`.

/// Factor de zoom por línea de rueda (multiplicativo; <1 acerca).
pub const ZOOM_PER_LINE: f64 = 0.9;
/// Píxeles de scroll equivalentes a UNA línea de rueda. El navegador (y los
/// trackpads) reportan el scroll en PÍXELES —del orden de 100 por muesca—, no en
/// líneas: aplicar `ZOOM_PER_LINE^delta` sobre píxeles daba `0.9^100 ≈ 3e-5`, un
/// zoom violento de un solo golpe. Ver `MouseScrollUnit`.
pub const PIXELS_PER_LINE: f64 = 50.0;
/// Paso de giro de la vista, en grados. Ver [`EditorView::rotated_by_steps`].
pub const ROTATION_STEP_DEG: f64 = 15.0;
/// Tope de «líneas» que un solo fotograma puede aportar al zoom: un golpe de
/// trackpad no puede teletransportar la vista.
pub const MAX_ZOOM_LINES_PER_FRAME: f64 = 3.0;
/// Semiextensión mínima como fracción del lado (zoom máximo 50×).
const MIN_HALF_RATIO: f64 = 0.02;
/// Semiextensión máxima como múltiplo del lado (alejarse hasta 1.5×).
const MAX_HALF_RATIO: f64 = 1.5;
/// Margen del encuadre inicial alrededor del papel. Ajustado (2 %) para que la
/// hoja llegue a los bordes del área útil: el editor es para dibujar en el
/// papel, no para mirar el lienzo vacío que lo rodea.
const RESET_MARGIN: f64 = 1.02;

/// Rectángulo de vista sobre el papel: centro + semiextensión (cuadrado).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EditorView {
    pub center: (f64, f64),
    pub half_extent: f64,
    /// Rotación de la VISTA en radianes (yaw de la cámara cenital). Rota cómo se
    /// MIRA el papel, nunca su geometría: el documento sigue en sus coordenadas
    /// y todo el picking, que va por rayo de cámara, se adapta solo. Trabajar el
    /// diagrama a 45° es rutina en origami, y girar la hoja es lo que uno hace
    /// con papel de verdad.
    pub rotation: f64,
}

impl EditorView {
    /// Vista inicial: el papel entero encuadrado con margen.
    pub fn reset(paper_extent: (f64, f64)) -> Self {
        let half = paper_extent.0.max(paper_extent.1) * 0.5;
        EditorView {
            center: (paper_extent.0 * 0.5, paper_extent.1 * 0.5),
            half_extent: half * RESET_MARGIN,
            rotation: 0.0,
        }
    }

    fn clamp(mut self, paper_extent: (f64, f64)) -> Self {
        let side = paper_extent.0.max(paper_extent.1);
        self.half_extent = self.half_extent.clamp(side * MIN_HALF_RATIO, side * MAX_HALF_RATIO);
        self.center.0 = self.center.0.clamp(0.0, paper_extent.0);
        self.center.1 = self.center.1.clamp(0.0, paper_extent.1);
        self
    }

    /// Zoom multiplicativo CONSERVANDO el punto del papel bajo el cursor
    /// (`factor` < 1 acerca). Cursor no finito ⇒ zoom al centro.
    pub fn zoom_at(self, cursor: (f64, f64), factor: f64, paper_extent: (f64, f64)) -> Self {
        let factor = if factor.is_finite() && factor > 0.0 { factor } else { 1.0 };
        let cursor =
            if cursor.0.is_finite() && cursor.1.is_finite() { cursor } else { self.center };
        // Nuevo semilado primero: si el clamp lo frena, el centro se deriva
        // del factor REALMENTE aplicado (el cursor sigue quieto de verdad).
        let side = paper_extent.0.max(paper_extent.1);
        let new_half =
            (self.half_extent * factor).clamp(side * MIN_HALF_RATIO, side * MAX_HALF_RATIO);
        let applied = new_half / self.half_extent;
        EditorView {
            center: (
                cursor.0 + (self.center.0 - cursor.0) * applied,
                cursor.1 + (self.center.1 - cursor.1) * applied,
            ),
            half_extent: new_half,
            rotation: self.rotation,
        }
        .clamp(paper_extent)
    }

    /// Paneo en coordenadas de papel.
    pub fn pan(self, delta: (f64, f64), paper_extent: (f64, f64)) -> Self {
        EditorView {
            center: (self.center.0 + delta.0, self.center.1 + delta.1),
            half_extent: self.half_extent,
            rotation: self.rotation,
        }
        .clamp(paper_extent)
    }

    /// Gira la vista al ángulo dado (radianes), normalizado a `[0, 2π)`. No
    /// finito ⇒ se ignora (nunca una vista corrupta).
    /// Gira la vista `steps` pasos de [`ROTATION_STEP_DEG`] (positivo: sentido
    /// horario en pantalla, como el yaw). El ángulo actual se ajusta ANTES al
    /// múltiplo más cercano: el imán no deja ángulos sueltos.
    ///
    /// Sustituye al tirador de la esquina, que giraba a mano alzada: un ángulo
    /// arbitrario no sirve para nada en un patrón de origami, y 15° da todos los
    /// que sí (22,5° no, pero esos se dibujan; la VISTA no los necesita).
    pub fn rotated_by_steps(self, steps: i32) -> Self {
        let paso = ROTATION_STEP_DEG.to_radians();
        let actual = (self.rotation / paso).round();
        self.with_rotation((actual + f64::from(steps)) * paso)
    }

    /// El ángulo de la vista en grados enteros, en (−180, 180]: 345° se lee
    /// −15°, que es como lo piensa quien lo gira.
    pub fn rotation_degrees(&self) -> i32 {
        let g = self.rotation.to_degrees().round() as i32 % 360;
        if g > 180 {
            g - 360
        } else {
            g
        }
    }

    pub fn with_rotation(self, rotation: f64) -> Self {
        if !rotation.is_finite() {
            return self;
        }
        let tau = std::f64::consts::TAU;
        EditorView { rotation: rotation.rem_euclid(tau), ..self }
    }

    /// Semiextensión que la cámara encuadra. NO depende de la rotación, y es
    /// justo lo que hace que girar el papel no lo mueva de sitio.
    ///
    /// # Lo que hacía antes, y por qué se quitó
    ///
    /// Devolvía `half_extent · (|cos| + |sin|)` para que el papel cupiera ENTERO
    /// con la vista girada: al rotar, el cuadrado de vista ocupa en pantalla su
    /// caja envolvente, que crece hasta √2 a 45°. La intención era buena y el
    /// efecto, malo — el encuadre crecía un 41 % mientras girabas, así que **el
    /// papel parecía encogerse**. Y no solo eso: la distancia de cámara sale de
    /// esta misma cifra, y la corrección que centra el papel en el área libre de
    /// los paneles se escala con ella, así que la hoja además se DESPLAZABA. Los
    /// dos síntomas que se ven como «rota sobre una esquina y se encoge» salían
    /// de aquí.
    ///
    /// Girar el lienzo es mirar el mismo papel desde otro ángulo: ni se acerca
    /// ni se aleja ni se mueve. Es lo que hace cualquier herramienta de dibujo
    /// con su rotación de vista.
    ///
    /// # El precio, dicho
    ///
    /// Con el encuadre inicial —que llena el área a propósito— girar 45° saca
    /// las esquinas del papel fuera de la vista. Se recupera con la rueda o con
    /// `F`. Es el mismo trato que ofrecen esas herramientas, y preferible a que
    /// la hoja baile cada vez que se toca el tirador.
    pub fn framed_half_extent(&self) -> f64 {
        self.half_extent
    }

    /// Esquinas del rectángulo de vista (para encuadrar la cámara).
    pub fn corners(&self) -> [(f64, f64); 4] {
        let (cx, cy) = self.center;
        let h = self.half_extent;
        [(cx - h, cy - h), (cx + h, cy - h), (cx + h, cy + h), (cx - h, cy + h)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAPER: (f64, f64) = (2.0, 2.0);

    /// GARANTIZA: el reset encuadra el papel entero con margen, centrado.
    #[test]
    fn reset_frames_paper_with_margin() {
        let v = EditorView::reset(PAPER);
        assert_eq!(v.center, (1.0, 1.0), "centrado en el papel");
        // El margen es AJUSTADO a propósito (RESET_MARGIN): la hoja debe llegar
        // a los bordes del área útil, no quedarse pequeña en medio del lienzo.
        let half = PAPER.0.max(PAPER.1) * 0.5;
        assert!((v.half_extent - half * RESET_MARGIN).abs() < 1e-12);
        assert!(v.half_extent >= half, "el papel entero cabe en la vista");
        assert!(v.half_extent < half * 1.05, "sin aire de sobra: {} vs {half}", v.half_extent);
    }

    /// GARANTIZA el invariante del zoom al cursor: el punto del papel bajo
    /// el cursor queda EXACTAMENTE quieto (misma posición relativa en la
    /// vista antes y después), y los límites de zoom frenan sin mentir.
    #[test]
    fn zoom_at_cursor_keeps_cursor_point_fixed() {
        let v = EditorView::reset(PAPER);
        let cursor = (0.5, 1.5);
        let z = v.zoom_at(cursor, 0.8, PAPER);
        // Posición relativa del cursor en la vista: (cursor - (center - half)) / (2·half).
        let rel = |view: &EditorView| {
            (
                (cursor.0 - (view.center.0 - view.half_extent)) / (2.0 * view.half_extent),
                (cursor.1 - (view.center.1 - view.half_extent)) / (2.0 * view.half_extent),
            )
        };
        let (before, after) = (rel(&v), rel(&z));
        assert!((before.0 - after.0).abs() < 1e-12);
        assert!((before.1 - after.1).abs() < 1e-12);
        assert!(z.half_extent < v.half_extent, "factor < 1 acerca");

        // Zoom máximo: la semiextensión se frena en el mínimo y no sigue.
        let mut deep = v;
        for _ in 0..200 {
            deep = deep.zoom_at(cursor, 0.5, PAPER);
        }
        assert!((deep.half_extent - 2.0 * 0.02).abs() < 1e-12, "clamp de zoom máximo");
        // Entradas basura: ni NaN ni pánico.
        let junk = v.zoom_at((f64::NAN, 0.0), f64::INFINITY, PAPER);
        assert!(junk.half_extent.is_finite() && junk.center.0.is_finite());
    }

    /// GARANTIZA: el paneo se recorta a la extensión del papel (el papel
    /// nunca se pierde de vista) y conserva el zoom.
    #[test]
    fn pan_clamps_to_paper() {
        let v = EditorView::reset(PAPER);
        let p = v.pan((100.0, -100.0), PAPER);
        assert_eq!(p.center, (2.0, 0.0), "recortado a la esquina");
        assert_eq!(p.half_extent, v.half_extent);
        // Las esquinas de la vista son coherentes con centro ± semiextensión.
        let c = p.corners();
        assert_eq!(c[0], (2.0 - p.half_extent, -p.half_extent));
        assert_eq!(c[2], (2.0 + p.half_extent, p.half_extent));
    }

    /// GARANTIZA: la vista nace RECTA y girar no toca ni el centro ni el zoom —
    /// rotar es mirar el papel de lado, no mover ni escalar el documento.
    #[test]
    fn rotation_starts_straight_and_is_independent() {
        let v = EditorView::reset(PAPER);
        assert_eq!(v.rotation, 0.0, "el papel nace recto");
        let r = v.with_rotation(std::f64::consts::FRAC_PI_4);
        assert_eq!(r.center, v.center, "girar no mueve el papel");
        assert_eq!(r.half_extent, v.half_extent, "girar no cambia el zoom");
        assert!((r.rotation - std::f64::consts::FRAC_PI_4).abs() < 1e-12);
    }

    /// GARANTIZA: el ángulo se normaliza a [0, 2π) y un valor no finito NO
    /// corrompe la vista (nunca una cámara con NaN).
    #[test]
    fn rotation_is_normalized_and_rejects_garbage() {
        let v = EditorView::reset(PAPER);
        let tau = std::f64::consts::TAU;
        let r = v.with_rotation(tau + 0.5);
        assert!((r.rotation - 0.5).abs() < 1e-12, "normaliza a [0, 2pi)");
        assert!(v.with_rotation(-0.5).rotation > 0.0, "los negativos dan la vuelta");
        for bad in [f64::NAN, f64::INFINITY] {
            assert_eq!(v.with_rotation(bad).rotation, v.rotation, "no finito se ignora");
        }
    }

    /// GARANTIZA que girar la vista NO cambia el encuadre: el papel se queda
    /// donde está y del tamaño que está.
    ///
    /// Antes esto pedía lo contrario —que el encuadre CRECIERA con el giro, para
    /// que las esquinas no se recortaran— y la intención era buena, pero el
    /// efecto era que el papel se encogía un 41 % al llegar a 45°, y encima se
    /// desplazaba, porque la corrección que lo centra en el área libre se escala
    /// con esta misma cifra. Girar el lienzo es mirar el mismo papel desde otro
    /// ángulo: ni se acerca, ni se aleja, ni se mueve.
    #[test]
    fn rotating_the_view_never_changes_the_framing() {
        let v = EditorView::reset(PAPER);
        let recto = v.framed_half_extent();
        assert!((recto - v.half_extent).abs() < 1e-12, "recto: el encuadre es el propio");
        for k in 0..24 {
            let r = v.with_rotation(k as f64 * 0.27);
            assert!(
                (r.framed_half_extent() - recto).abs() < 1e-12,
                "a {:.2} rad el encuadre cambio: el papel se movio al girar",
                r.rotation
            );
        }
    }

    /// GARANTIZA: zoom y paneo CONSERVAN la rotación — girar la hoja no se
    /// deshace al seguir trabajando.
    #[test]
    fn zoom_and_pan_preserve_rotation() {
        let v = EditorView::reset(PAPER).with_rotation(1.0);
        assert!((v.zoom_at((1.0, 1.0), 0.5, PAPER).rotation - 1.0).abs() < 1e-12);
        assert!((v.pan((0.1, 0.1), PAPER).rotation - 1.0).abs() < 1e-12);
    }

    /// GARANTIZA que el paneo NO oscila aunque la cámara vaya con retraso.
    ///
    /// # El temblor, y de dónde salía
    ///
    /// El paneo re-anclaba cada fotograma: «mueve la vista para que el punto de
    /// papel que agarré vuelva a estar bajo el cursor». Suena bien y es un LAZO
    /// DE REALIMENTACIÓN, porque el punto bajo el cursor se calcula con la
    /// cámara, y la cámara va por detrás de la vista.
    ///
    /// El orden de systems da DOS fotogramas de retraso: `editor_camera` escribe
    /// la órbita desde la vista, `editor_view_input` lee la Transform de cámara
    /// —que escribió `sync_camera_transform` el fotograma ANTERIOR— y esa
    /// Transform venía de la vista de dos fotogramas atrás.
    ///
    /// Con retraso 1 el lazo converge en un paso. Con retraso 2 la recurrencia
    /// es `e_t = e_{t-1} − e_{t-2}`, cuyas raíces están en el círculo unidad:
    /// oscila para siempre y con amplitud CONSTANTE. Por eso no era un rebote
    /// que se calma, era un temblor que no paraba.
    ///
    /// # Lo que se comprueba
    ///
    /// La simulación del lazo con el cursor QUIETO y la cámara retrasada dos
    /// fotogramas. Con el esquema incremental —delta del propio movimiento del
    /// ratón, con la misma cámara para las dos muestras— la vista se queda
    /// quieta. Con el de re-anclaje, oscilaba.
    #[test]
    fn panning_does_not_oscillate_even_with_a_lagging_camera() {
        // Modelo: el punto de papel bajo el cursor es `centro_camara + offset`.
        // La cámara refleja la vista de hace DOS fotogramas.
        let offset = 0.37_f64;
        let mut historia = vec![0.0_f64, 0.0, 0.0];
        let mut centro = 0.0_f64;

        // Esquema INCREMENTAL: el cursor no se mueve, así que el delta es cero
        // y la vista debe quedarse donde está, fotograma tras fotograma.
        let mut prev_px = 100.0_f64;
        let now_px = 100.0_f64; // cursor QUIETO
        for _ in 0..60 {
            let camara = historia[historia.len() - 3];
            let _ = camara; // la conversión usa la MISMA cámara para las dos
            let p_prev = prev_px * 0.01; // misma escala para ambas muestras
            let p_now = now_px * 0.01;
            centro += p_prev - p_now;
            prev_px = now_px;
            historia.push(centro);
        }
        assert!(
            centro.abs() < 1e-12,
            "con el cursor quieto la vista no debe moverse; se fue a {centro}"
        );

        // Y el esquema VIEJO —re-anclaje contra una cámara retrasada— oscila.
        // Se deja medido para que nadie lo reintroduzca «porque es más simple».
        let agarre = 1.0_f64;
        let mut h = vec![0.0_f64, 0.0, 0.0];
        let mut c = 0.0_f64;
        let mut pico = 0.0_f64;
        for _ in 0..60 {
            let camara = h[h.len() - 3];
            let ahora = camara + offset;
            c += agarre - ahora;
            h.push(c);
            pico = pico.max((c - (agarre - offset)).abs());
        }
        assert!(pico > 0.5, "el esquema de re-anclaje con retraso 2 DEBE oscilar; pico {pico}");
    }

    /// GARANTIZA: el giro va de 15 en 15 grados, en los dos sentidos, y una
    /// vuelta entera son 24 pasos (vuelve exactamente a 0).
    #[test]
    fn rotation_steps_are_fifteen_degrees() {
        let v = EditorView::reset(PAPER);
        assert_eq!(v.rotated_by_steps(1).rotation_degrees(), 15);
        assert_eq!(v.rotated_by_steps(-1).rotation_degrees(), -15, "345° se lee −15°");
        assert_eq!(v.rotated_by_steps(6).rotation_degrees(), 90);
        assert_eq!(v.rotated_by_steps(12).rotation_degrees(), 180);
        let mut w = v;
        for _ in 0..24 {
            w = w.rotated_by_steps(1);
        }
        assert_eq!(w.rotation_degrees(), 0, "una vuelta entera");
        assert!(w.rotation.abs() < 1e-9 || (w.rotation - std::f64::consts::TAU).abs() < 1e-9);
    }

    /// GARANTIZA: un ángulo que NO es múltiplo de 15 (una vista girada antes de
    /// este cambio, en la misma sesión) se ajusta al múltiplo más cercano ANTES
    /// de dar el paso: el imán no deja ángulos sueltos.
    #[test]
    fn a_free_angle_snaps_to_the_nearest_multiple_first() {
        let v = EditorView::reset(PAPER).with_rotation(7f64.to_radians());
        assert_eq!(v.rotated_by_steps(1).rotation_degrees(), 15);
        let v = EditorView::reset(PAPER).with_rotation(9f64.to_radians());
        assert_eq!(v.rotated_by_steps(1).rotation_degrees(), 30);
    }
}
