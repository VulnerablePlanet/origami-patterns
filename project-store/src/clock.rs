//! Tiempo UTC en milisegundos y el reloj INYECTABLE.
//!
//! Ningún código del almacén llama al reloj del sistema directamente
//! (PS-TRASH-1): la papelera de 30 días, las fechas de `meta.json` y la
//! idempotencia dependen de este trait, y los tests avanzan el tiempo a mano.
//! Producción: `SystemTime` (escritorio) o `Date.now()` (web), en `client`.

use serde::{Deserialize, Serialize};
use std::cell::Cell;

/// Instante UTC en milisegundos desde la época Unix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UtcMillis(pub i64);

pub trait Clock {
    fn now(&self) -> UtcMillis;
}

/// Reloj de tests: solo avanza (o salta) cuando se le dice.
#[derive(Debug, Default)]
pub struct ManualClock(Cell<i64>);

impl ManualClock {
    pub fn new(start: i64) -> Self {
        ManualClock(Cell::new(start))
    }

    pub fn set(&self, ms: i64) {
        self.0.set(ms);
    }

    pub fn advance(&self, ms: i64) {
        self.0.set(self.0.get() + ms);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> UtcMillis {
        UtcMillis(self.0.get())
    }
}

/// Un reloj compartido por referencia también es un reloj: el test conserva su
/// `ManualClock` y el almacén toma `&ManualClock`.
impl<C: Clock + ?Sized> Clock for &C {
    fn now(&self) -> UtcMillis {
        (**self).now()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_reloj_manual_avanza_y_salta() {
        let c = ManualClock::new(1_000);
        assert_eq!(c.now(), UtcMillis(1_000));
        c.advance(250);
        assert_eq!(c.now(), UtcMillis(1_250));
        c.set(5);
        assert_eq!(c.now(), UtcMillis(5), "puede ir hacia atrás: un reloj manipulado");
    }

    #[test]
    fn por_referencia_comparte_el_estado() {
        let c = ManualClock::new(0);
        let r = &c;
        c.advance(10);
        assert_eq!(Clock::now(&r), UtcMillis(10));
    }

    #[test]
    fn serializa_como_un_entero() {
        assert_eq!(serde_json::to_string(&UtcMillis(42)).unwrap(), "42");
    }
}
