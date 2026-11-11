//! Durabilidad del almacén del navegador (PS-WEB-2, PS-SIZE-1).
//!
//! El navegador puede borrar el origen entero cuando le falta espacio, salvo que
//! haya concedido `navigator.storage.persist()`. Este módulo es la LÓGICA de esa
//! decisión, sin tocar ninguna API del navegador (la llamada real vive en el
//! cliente, fina): qué estado resulta de lo que contestó, cuándo conviene PEDIR
//! la persistencia y cuándo avisar de que se acaba la cuota.
//!
//! Analogía de obra: `persist()` es pedir al ayuntamiento que no derribe tu
//! trastero cuando haga falta solar. Se pide cuando ya hay algo dentro que
//! proteger, no al abrir el solar vacío.

/// Qué garantía tienen los proyectos guardados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Durability {
    /// El navegador concedió `persist()`: no los borrará por falta de espacio.
    Persistent,
    /// Sin garantía: el navegador PUEDE borrar el origen (Safari a los 7 días sin
    /// interacción, cualquiera con poco espacio).
    BestEffort,
}

impl Durability {
    /// El estado a partir de lo que contestó el navegador.
    ///
    /// `already`: lo que dijo `persisted()` antes de pedir nada. `granted`: lo que
    /// contestó `persist()` si se llegó a pedir (`None` = no se pidió o falló).
    /// `persisted()` falso y `persist()` denegado o ausente ⇒ `BestEffort`.
    pub fn from_answers(already: bool, granted: Option<bool>) -> Durability {
        if already || granted == Some(true) {
            Durability::Persistent
        } else {
            Durability::BestEffort
        }
    }
}

/// Cuándo puede ser razonable pedir `persist()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersistTrigger {
    /// Arranque: nadie ha hecho nada todavía. NO se pide (Firefox lo
    /// convertiría en un aviso al abrir la página, sin contexto).
    Startup,
    /// Se acaba de crear el primer proyecto.
    FirstProject,
    /// Se acaba de guardar por primera vez.
    FirstSave,
}

/// Política de «pedir `persist()` una sola vez, con trabajo que proteger».
#[derive(Debug, Clone, Copy, Default)]
pub struct PersistPolicy {
    asked: bool,
    settled: bool,
}

impl PersistPolicy {
    pub fn new() -> Self {
        PersistPolicy::default()
    }

    /// ¿Hay que pedir ahora? Verdadero como mucho UNA vez, y nunca en `Startup`.
    pub fn should_ask(&mut self, trigger: PersistTrigger) -> bool {
        if self.asked || self.settled || trigger == PersistTrigger::Startup {
            return false;
        }
        self.asked = true;
        true
    }

    /// Ya es persistente (o no se puede pedir): no hay nada que pedir.
    pub fn settle(&mut self) {
        self.settled = true;
    }
}

/// Fracción de la cuota a partir de la cual se avisa (80 %, decisión D).
pub const QUOTA_WARN_RATIO: f64 = 0.8;

/// Uso / cuota, si ambos son números sanos y la cuota es positiva.
pub fn usage_ratio(usage: f64, quota: f64) -> Option<f64> {
    if !usage.is_finite() || !quota.is_finite() || usage < 0.0 || quota <= 0.0 {
        return None;
    }
    Some(usage / quota)
}

/// ¿Hay que avisar de que se acaba el espacio? Desde el 80 % inclusive. Un
/// `estimate()` ausente o absurdo no avisa (mejor callar que alarmar en falso).
pub fn quota_alarm(usage: Option<f64>, quota: Option<f64>) -> bool {
    match (usage, quota) {
        (Some(u), Some(q)) => usage_ratio(u, q).is_some_and(|r| r >= QUOTA_WARN_RATIO),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_ya_verdadero_es_persistente_sin_pedir() {
        assert_eq!(Durability::from_answers(true, None), Durability::Persistent);
        assert_eq!(Durability::from_answers(true, Some(false)), Durability::Persistent);
    }

    #[test]
    fn persist_concedido_es_persistente() {
        assert_eq!(Durability::from_answers(false, Some(true)), Durability::Persistent);
    }

    #[test]
    fn persist_denegado_o_sin_respuesta_es_best_effort() {
        assert_eq!(Durability::from_answers(false, Some(false)), Durability::BestEffort);
        assert_eq!(Durability::from_answers(false, None), Durability::BestEffort);
    }

    #[test]
    fn no_se_pide_al_arrancar_pero_si_al_primer_proyecto_o_guardado() {
        let mut p = PersistPolicy::new();
        assert!(!p.should_ask(PersistTrigger::Startup));
        assert!(!p.should_ask(PersistTrigger::Startup), "arrancar nunca pide");
        assert!(p.should_ask(PersistTrigger::FirstProject));
        let mut q = PersistPolicy::new();
        assert!(q.should_ask(PersistTrigger::FirstSave));
    }

    #[test]
    fn se_pide_una_sola_vez() {
        let mut p = PersistPolicy::new();
        assert!(p.should_ask(PersistTrigger::FirstProject));
        assert!(!p.should_ask(PersistTrigger::FirstSave));
        assert!(!p.should_ask(PersistTrigger::FirstProject));
    }

    #[test]
    fn si_ya_es_persistente_no_se_pide() {
        let mut p = PersistPolicy::new();
        p.settle();
        assert!(!p.should_ask(PersistTrigger::FirstSave));
    }

    #[test]
    fn el_aviso_de_cuota_empieza_exactamente_en_el_ochenta_por_ciento() {
        assert!(!quota_alarm(Some(79.0), Some(100.0)));
        assert!(!quota_alarm(Some(79.999), Some(100.0)));
        assert!(quota_alarm(Some(80.0), Some(100.0)));
        assert!(quota_alarm(Some(100.0), Some(100.0)));
        assert!(quota_alarm(Some(150.0), Some(100.0)), "pasarse de cuota también avisa");
    }

    #[test]
    fn un_estimate_ausente_o_absurdo_no_avisa() {
        assert!(!quota_alarm(None, Some(100.0)));
        assert!(!quota_alarm(Some(90.0), None));
        assert!(!quota_alarm(Some(90.0), Some(0.0)), "cuota 0 = dato inútil");
        assert!(!quota_alarm(Some(-5.0), Some(100.0)));
        assert!(!quota_alarm(Some(f64::NAN), Some(100.0)));
        assert!(!quota_alarm(Some(90.0), Some(f64::INFINITY)));
    }

    #[test]
    fn la_razon_es_uso_entre_cuota() {
        assert_eq!(usage_ratio(25.0, 100.0), Some(0.25));
        assert_eq!(usage_ratio(1.0, 0.0), None);
    }
}
