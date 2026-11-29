//! Animación de plegado (Fase 3.3): máquina de estados PURA que avanza una
//! posición fraccional en `[0, 1]` en el tiempo, al estilo de
//! `view_transition::ViewTransition`.
//!
//! Principios (idénticos a `view_transition`):
//! - Produce SOLO un número: la fracción de plegado `position ∈ [0, 1]`. El
//!   render sale de `FoldModel::set_fraction` con ese valor (0 = plano, 1 =
//!   target, la misma convención del slider de 2.4); la animación NUNCA toca
//!   `FoldState` directamente ni construye posiciones 3D.
//! - Extremos EXACTOS por early-return: `tick` en 0.0 o 1.0 (según la
//!   dirección) devuelve el valor exacto, nunca `a + (b - a) * 1.0` (lección
//!   de 2.6: esa expresión no es bit-idéntica a `b` por redondeo de floats).
//!
//! Comportamiento en los extremos (elegido y testeado aquí): la animación se
//! DETIENE en el extremo alcanzado (no rebota ni hace loop) y se pausa sola
//! (`playing = false`), igual que un reproductor de vídeo al llegar al final.
//! `reset()` vuelve a 0.0 sin tocar `playing` (permite "reiniciar y seguir
//! reproduciendo" con un solo `play()` adicional si `playing` ya era `true`,
//! o dejarla pausada en el origen).
//!
//! Puro: sin ECS ni ventana, testeable headless.

/// Dirección de avance de la animación sobre la fracción de plegado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// Avanza hacia 1.0 (plegando).
    Forward,
    /// Avanza hacia 0.0 (desplegando).
    Backward,
}

impl Direction {
    fn goal(self) -> f64 {
        match self {
            Direction::Forward => 1.0,
            Direction::Backward => 0.0,
        }
    }

    /// Dirección opuesta (para invertir el sentido de reproducción).
    pub fn reversed(self) -> Self {
        match self {
            Direction::Forward => Direction::Backward,
            Direction::Backward => Direction::Forward,
        }
    }
}

/// Velocidad por defecto: fracción completa de plegado por segundo.
pub const DEFAULT_SPEED: f64 = 0.4;

/// Máquina de estados de la animación de plegado: posición fraccional en
/// `[0, 1]`, reproducción con velocidad y dirección configurables.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FoldAnimation {
    position: f64,
    playing: bool,
    /// Fracción de plegado por segundo (> 0).
    speed: f64,
    direction: Direction,
}

impl Default for FoldAnimation {
    fn default() -> Self {
        Self::new(DEFAULT_SPEED)
    }
}

impl FoldAnimation {
    /// Arranca detenida en 0.0 (plano), avanzando hacia adelante.
    pub fn new(speed: f64) -> Self {
        Self { position: 0.0, playing: false, speed: speed.max(0.0), direction: Direction::Forward }
    }

    pub fn position(&self) -> f64 {
        self.position
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn direction(&self) -> Direction {
        self.direction
    }

    pub fn speed(&self) -> f64 {
        self.speed
    }

    /// Cambia la velocidad de reproducción (fracción/segundo); se acota a
    /// valores no negativos.
    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed.max(0.0);
    }

    /// Inicia (o reanuda) la reproducción. No-op si ya está en el extremo
    /// hacia el que apunta la dirección actual (evita un `play` fantasma que
    /// nunca avanza).
    pub fn play(&mut self) {
        if (self.position - self.direction.goal()).abs() > f64::EPSILON {
            self.playing = true;
        }
    }

    pub fn pause(&mut self) {
        self.playing = false;
    }

    /// Alterna play/pause (tecla Space).
    pub fn toggle(&mut self) {
        if self.playing {
            self.pause();
        } else {
            self.play();
        }
    }

    /// Política 4.3 (el control MANUAL manda): un tick de rueda de plegado
    /// durante la reproducción PAUSA la animación en su posición actual — el
    /// scroll y la animación nunca compiten por la fracción. Devuelve `true`
    /// si la animación estaba reproduciéndose (el llamador registra entonces
    /// el gesto en el historial, igual que una pausa manual con Espacio).
    /// Posición, dirección y velocidad no se tocan; ya en pausa es no-op.
    pub fn interrupt_for_manual_control(&mut self) -> bool {
        let was_playing = self.playing;
        self.playing = false;
        was_playing
    }

    /// Invierte la dirección de reproducción (conserva el estado play/pause y
    /// la posición actual: sin saltos, igual que `ViewTransition::toggle`).
    pub fn reverse(&mut self) {
        self.direction = self.direction.reversed();
    }

    /// Salta a `position` (acotada a `[0, 1]`) sin tocar `playing` ni la dirección: la
    /// reproducción CONTINÚA desde donde está la barra aunque la hayan movido a mano.
    pub fn seek(&mut self, position: f64) {
        self.position = position.clamp(0.0, 1.0);
    }

    /// Vuelve al origen de la trayectoria (posición 0.0, plano). No cambia
    /// `playing` ni `direction`: reiniciar no implica ni reproducir ni
    /// cambiar de sentido.
    pub fn reset(&mut self) {
        self.position = 0.0;
    }

    /// Avanza `dt` segundos hacia el objetivo de la dirección actual. Al
    /// alcanzar el extremo, satura la posición EXACTAMENTE en él (early
    /// return: nunca una interpolación que redondee a un valor distinto del
    /// extremo) y pausa la animación.
    pub fn tick(&mut self, dt: f64) -> f64 {
        if !self.playing {
            return self.position;
        }
        let goal = self.direction.goal();
        if self.position == goal {
            // Ya asentada en el extremo: no hay nada que avanzar (evita
            // recomputar y sirve de guarda si `play()` se llamó a destiempo).
            self.playing = false;
            return self.position;
        }
        let step = (dt.max(0.0)) * self.speed;
        self.position = if self.direction == Direction::Forward {
            (self.position + step).min(goal)
        } else {
            (self.position - step).max(goal)
        };
        if self.position == goal {
            self.playing = false;
        }
        self.position
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GARANTIZA: arranca detenida en 0.0, hacia adelante, sin reproducir; un
    /// `tick` sin `play()` no mueve la posición.
    #[test]
    fn starts_paused_at_zero() {
        let mut anim = FoldAnimation::default();
        assert_eq!(anim.position(), 0.0);
        assert!(!anim.is_playing());
        assert_eq!(anim.direction(), Direction::Forward);
        assert_eq!(anim.tick(1.0), 0.0, "sin play(), tick no avanza");
    }

    /// GARANTIZA: `play()` + `tick()` avanza la posición proporcionalmente a
    /// `dt * speed`, y el clamp a `[0, 1]` no se excede.
    #[test]
    fn tick_advances_and_clamps() {
        let mut anim = FoldAnimation::new(0.5); // 0.5 fracción/segundo
        anim.play();
        assert!(anim.is_playing());
        assert!((anim.tick(1.0) - 0.5).abs() < 1e-12);
        assert!((anim.tick(1.0) - 1.0).abs() < 1e-12);
        // Al llegar al extremo, se auto-pausa.
        assert!(!anim.is_playing());
        // Un tick adicional no se pasa de 1.0 ni reanuda sola.
        assert_eq!(anim.tick(10.0), 1.0);
    }

    /// GARANTIZA (lección de 2.6): los extremos son EXACTOS bit a bit — llegar
    /// a 1.0 con un paso que "se pasaría" (dt grande) da EXACTAMENTE 1.0, no
    /// una aproximación por redondeo; igual en 0.0 reproduciendo hacia atrás.
    #[test]
    fn endpoints_are_bit_exact() {
        let mut anim = FoldAnimation::new(0.3);
        anim.play();
        assert_eq!(anim.tick(1000.0), 1.0, "un paso enorme satura EXACTAMENTE en 1.0");

        let mut back = FoldAnimation::new(0.3);
        back.reverse();
        // Arranca en 0.0 con dirección Backward: ya está en el objetivo, así
        // que play() es no-op (nada que reproducir) — se fuerza la posición a
        // mitad de camino para probar el extremo real.
        back.reset();
        back.play();
        assert!(!back.is_playing(), "en 0.0 hacia atrás ya está en el objetivo: play() no-op");

        // Un caso con contenido real: adelante hasta 0.7, luego invertir.
        let mut anim2 = FoldAnimation::new(1.0);
        anim2.play();
        anim2.tick(0.7);
        anim2.reverse();
        anim2.play();
        assert_eq!(anim2.tick(1000.0), 0.0, "un paso enorme satura EXACTAMENTE en 0.0");
    }

    /// GARANTIZA: play/pause/toggle se comportan como se documenta, y `play()`
    /// es no-op si ya se está exactamente en el objetivo de la dirección
    /// actual (no queda "reproduciendo" sin poder avanzar).
    #[test]
    fn play_pause_toggle_and_noop_at_goal() {
        let mut anim = FoldAnimation::new(1.0);
        anim.toggle(); // equivalente a play()
        assert!(anim.is_playing());
        anim.toggle(); // pausa
        assert!(!anim.is_playing());

        anim.play();
        anim.tick(1.0); // llega exactamente a 1.0 y se autopausa
        assert_eq!(anim.position(), 1.0);
        anim.play();
        assert!(!anim.is_playing(), "ya en el objetivo: play() no reproduce");
    }

    /// GARANTIZA (4.3): el control manual manda — interrumpir DURANTE la
    /// reproducción pausa la animación y devuelve `true` (el llamador
    /// registra el gesto en el historial); interrumpir ya en pausa es no-op
    /// y devuelve `false`; posición y dirección quedan intactas en ambos
    /// casos.
    #[test]
    fn manual_interrupt_pauses_and_reports_only_when_playing() {
        let mut anim = FoldAnimation::new(1.0);
        anim.play();
        anim.tick(0.3);
        let pos = anim.position();
        assert!(anim.interrupt_for_manual_control(), "reproduciendo: la interrupción pausa");
        assert!(!anim.is_playing());
        assert_eq!(anim.position(), pos, "la posición no salta al pausar");
        assert_eq!(anim.direction(), Direction::Forward, "la dirección no cambia");
        assert!(!anim.interrupt_for_manual_control(), "ya en pausa: no-op, sin gesto");
        assert!(!anim.is_playing());
        assert_eq!(anim.position(), pos);
    }

    /// GARANTIZA: `reset()` vuelve a 0.0 sin tocar `playing` ni `direction`,
    /// y `reverse()` invierte el sentido sin saltar la posición actual.
    #[test]
    fn reset_preserves_playing_state_reverse_preserves_position() {
        let mut anim = FoldAnimation::new(0.5);
        anim.play();
        anim.tick(1.0);
        assert!(anim.is_playing(), "a mitad de camino sigue reproduciendo");
        let pos_before_reverse = anim.position();
        anim.reverse();
        assert_eq!(anim.position(), pos_before_reverse, "invertir no salta la posición");
        assert_eq!(anim.direction(), Direction::Backward);

        anim.reset();
        assert_eq!(anim.position(), 0.0);
        assert!(anim.is_playing(), "reset() no toca playing");
        assert_eq!(anim.direction(), Direction::Backward, "reset() no toca direction");
    }

    /// GARANTIZA: un ciclo completo adelante→atrás vía `tick` recorre TODO el
    /// rango [0, 1] pasando por valores intermedios monótonos.
    #[test]
    fn full_forward_backward_cycle_is_monotone() {
        // Velocidad 1.0: 10 ticks de 0.1s recorren ~[0, 1] (la suma de 10×0.1
        // en punto flotante puede quedar a un ULP de 1.0; el tick final con
        // dt grande fuerza el clamp EXACTO — el bit a bit ya lo cubre
        // `endpoints_are_bit_exact`, aquí solo importa la monotonía).
        let mut anim = FoldAnimation::new(1.0);
        anim.play();
        let mut prev = anim.position();
        for _ in 0..10 {
            let cur = anim.tick(0.1);
            assert!(cur >= prev, "avance no monótono");
            prev = cur;
        }
        assert_eq!(anim.tick(1000.0), 1.0);

        anim.reverse();
        anim.play();
        let mut prev = anim.position();
        for _ in 0..10 {
            let cur = anim.tick(0.1);
            assert!(cur <= prev, "retroceso no monótono");
            prev = cur;
        }
        assert_eq!(anim.tick(1000.0), 0.0);
    }

    /// GARANTIZA: `seek` salta a la posición (acotada) sin cambiar si reproduce ni la dirección, y
    /// la reproducción sigue desde ahí.
    #[test]
    fn seek_jumps_without_touching_playback() {
        let mut anim = FoldAnimation::new(1.0);
        anim.play();
        anim.seek(0.25);
        assert_eq!(anim.position(), 0.25);
        assert!(anim.is_playing(), "sigue reproduciendo");
        assert!((anim.tick(0.5) - 0.75).abs() < 1e-12, "continua desde donde se salto");
        anim.seek(7.0);
        assert_eq!(anim.position(), 1.0, "acotada");
        anim.seek(-3.0);
        assert_eq!(anim.position(), 0.0);
        assert_eq!(anim.direction(), Direction::Forward);
    }
}
