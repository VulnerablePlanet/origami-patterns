//! Candidatos del ai-service (Fase 2.8): carga PURA de un JSONL de muestras
//! del VAE con re-validación local OBLIGATORIA.
//!
//! REGLA CENTRAL (principio nº 1 del plan): los campos `valid` y `stages` del
//! archivo se IGNORAN por completo — vengan como vengan. Cada candidato se
//! re-valida aquí con `engine::validate::validate_crease_pattern` y SOLO los
//! que pasan la validación local se exponen a la UI. Las líneas malformadas y
//! los CPs que fallan la matemática dura se descartan y se CUENTAN, nunca
//! panic. La validación ocurre UNA vez, al cargar (setup), no por frame.
//!
//! El endpoint HTTP de inferencia queda diferido a la Fase 3: hoy los
//! candidatos llegan como fixture embebido (`include_str!`, WASM-ready).
//!
//! El fixture [`CANDIDATES_JSONL`] se regenera con el pipeline de la Fase 1
//! (ver `data/README.md` § Métrica Fase 1) fijando el muestreo en 24
//! candidatos; los artefactos intermedios NO se versionan, solo el fixture:
//!
//! ```text
//! cargo run --release -p data --bin generate -- --seed 42 --count 1000 --out dataset.jsonl
//! cargo run --release -p ai-service --bin train -- --data dataset.jsonl --epochs 200 \
//!     --batch-size 64 --latent-dim 8 --seed 42 --beta 0.01 --out ckpt
//! cargo run --release -p ai-service --bin sample -- --checkpoint ckpt --count 24 --seed 7 \
//!     --out samples.jsonl
//! cargo run --release -p data --bin evaluate -- --in samples.jsonl \
//!     --out client/fixtures/candidates_vae_seed7_n24.jsonl
//! ```

use engine::cp::CreasePattern;
use engine::validate::{validate_crease_pattern, ValidationConfig};

/// Fixture de candidatos del VAE embebido en el binario (WASM-compatible:
/// sin filesystem). 24 decodificaciones del prior, `seed = 7`; el comando de
/// regeneración está en la cabecera del módulo.
pub const CANDIDATES_JSONL: &str = include_str!("../fixtures/candidates_vae_seed7_n24.jsonl");

/// Conjunto de candidatos VALIDADOS localmente, con índice activo y ciclado
/// `next`/`prev` con wrap. Solo contiene CPs que pasaron
/// `validate_crease_pattern`; lo descartado queda contado para la UI o el log.
#[derive(Debug, Clone)]
pub struct CandidateSet {
    cps: Vec<CreasePattern>,
    active: usize,
    discarded_malformed: usize,
    discarded_invalid: usize,
}

impl CandidateSet {
    /// Carga un JSONL de muestras (`{"params":…, "cp":…, "valid":…, "stages":…}`,
    /// el contrato `DatasetSample` de `/data`). De cada línea solo se usa `cp`;
    /// el resto se ignora. Nunca falla: lo inadmisible se descarta y se cuenta.
    pub fn from_jsonl(jsonl: &str) -> Self {
        let mut set =
            Self { cps: Vec::new(), active: 0, discarded_malformed: 0, discarded_invalid: 0 };
        let config = ValidationConfig::default();
        set.admit_jsonl(jsonl, &config);
        set
    }

    /// Como [`Self::from_jsonl`], anteponiendo un CP "de fábrica" (JSON de un
    /// `CreasePattern` a secas, como el fixture Miura 3×3) que pasa por LA
    /// MISMA re-validación obligatoria: nada se expone sin validar, tampoco
    /// lo embebido de fábrica.
    pub fn with_builtin(builtin_cp_json: &str, jsonl: &str) -> Self {
        let mut set =
            Self { cps: Vec::new(), active: 0, discarded_malformed: 0, discarded_invalid: 0 };
        let config = ValidationConfig::default();
        set.admit_cp_json(builtin_cp_json, &config);
        set.admit_jsonl(jsonl, &config);
        set
    }

    fn admit_jsonl(&mut self, jsonl: &str, config: &ValidationConfig) {
        for line in jsonl.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
                self.discarded_malformed += 1;
                continue;
            };
            let Some(cp_value) = value.get("cp") else {
                self.discarded_malformed += 1;
                continue;
            };
            // Los campos `valid`/`stages`/`params` de la línea NO se leen.
            self.admit_cp_json(&cp_value.to_string(), config);
        }
    }

    /// Único punto de admisión: puerta de integridad estructural del engine
    /// (`from_json_str`) y después la validación matemática completa. Solo un
    /// CP con `is_valid == true` entra en la lista expuesta.
    fn admit_cp_json(&mut self, cp_json: &str, config: &ValidationConfig) {
        match CreasePattern::from_json_str(cp_json) {
            Ok(cp) => {
                if validate_crease_pattern(&cp, config).is_valid {
                    self.cps.push(cp);
                } else {
                    self.discarded_invalid += 1;
                }
            }
            Err(_) => self.discarded_malformed += 1,
        }
    }

    /// Número de candidatos validados y expuestos.
    pub fn len(&self) -> usize {
        self.cps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.cps.is_empty()
    }

    /// Índice del candidato activo (0 si el conjunto está vacío).
    pub fn active_index(&self) -> usize {
        self.active
    }

    /// CP del candidato activo; `None` solo si nada sobrevivió la validación.
    pub fn active_cp(&self) -> Option<&CreasePattern> {
        self.cps.get(self.active)
    }

    /// Avanza cíclicamente al siguiente candidato validado (wrap en el último)
    /// y lo devuelve. No-op (`None`) con el conjunto vacío.
    ///
    /// No es un `Iterator`: es un cursor cíclico infinito sobre el conjunto
    /// (nunca "termina"), de ahí el nombre compartido pero sin el trait.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<&CreasePattern> {
        if self.cps.is_empty() {
            return None;
        }
        self.active = (self.active + 1) % self.cps.len();
        self.active_cp()
    }

    /// Retrocede cíclicamente al candidato anterior (wrap en el primero) y lo
    /// devuelve. No-op (`None`) con el conjunto vacío.
    pub fn prev(&mut self) -> Option<&CreasePattern> {
        if self.cps.is_empty() {
            return None;
        }
        self.active = (self.active + self.cps.len() - 1) % self.cps.len();
        self.active_cp()
    }

    /// Candidatos expuestos, en orden de admisión.
    pub fn iter(&self) -> impl Iterator<Item = &CreasePattern> {
        self.cps.iter()
    }

    /// Líneas descartadas por no parsear (JSON roto, sin campo `cp`, CP sin
    /// integridad estructural).
    pub fn discarded_malformed(&self) -> usize {
        self.discarded_malformed
    }

    /// CPs bien formados descartados por FALLAR la validación local (aunque el
    /// archivo los declarase `"valid": true`).
    pub fn discarded_invalid(&self) -> usize {
        self.discarded_invalid
    }

    /// Total de entradas descartadas (para el log o la UI).
    pub fn discarded_total(&self) -> usize {
        self.discarded_malformed + self.discarded_invalid
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold_model::MIURA_3X3_JSON;

    /// Envuelve un CP en una línea del contrato `DatasetSample`, declarando el
    /// veredicto `valid` que se quiera FALSIFICAR (el módulo debe ignorarlo).
    fn sample_line(cp: &CreasePattern, claimed_valid: bool) -> String {
        serde_json::json!({
            "params": vec![0.0; 8],
            "cp": serde_json::to_value(cp).unwrap(),
            "valid": claimed_valid,
            "stages": {
                "kawasaki": "Passed",
                "maekawa": "Passed",
                "rigid_foldability": "Passed",
                "collision_free": "Passed"
            }
        })
        .to_string()
    }

    /// Miura 3×3 con el vértice interior desplazado EN DIAGONAL: rompe
    /// Kawasaki (fallo duro SIEMPRE, ADR-0001), así que es matemáticamente
    /// inválido. Ojo: un desplazamiento solo en X (o solo en Y) NO basta —
    /// conserva la simetría especular de la estrella del vértice y Kawasaki
    /// sigue cumpliéndose; hay que romper ambos ejes.
    fn broken_miura() -> CreasePattern {
        let mut cp = CreasePattern::from_json_str(MIURA_3X3_JSON).unwrap();
        let interior = cp
            .interior_vertices()
            .next()
            .expect("el Miura 3×3 tiene un vértice interior");
        cp.vertices[interior].position.x += 0.3;
        cp.vertices[interior].position.y += 0.2;
        // Autoverificación del helper: si esto validara, el resto de los
        // tests que lo usan estarían midiendo aire.
        assert!(
            !validate_crease_pattern(&cp, &ValidationConfig::default()).is_valid,
            "el CP perturbado debe ser matemáticamente inválido"
        );
        cp
    }

    /// GARANTIZA (regla central de 2.8): el flag `valid` del archivo se IGNORA
    /// en ambos sentidos — un CP inválido marcado `"valid": true` NUNCA se
    /// expone, y un CP válido marcado `"valid": false` SÍ se expone. La única
    /// verdad es la re-validación local contra la matemática dura.
    #[test]
    fn file_valid_flag_is_ignored_in_both_directions() {
        let good = CreasePattern::from_json_str(MIURA_3X3_JSON).unwrap();
        let jsonl = format!(
            "{}\n{}\n",
            sample_line(&broken_miura(), true), // mentira: inválido marcado válido
            sample_line(&good, false),          // mentira: válido marcado inválido
        );
        let set = CandidateSet::from_jsonl(&jsonl);
        assert_eq!(set.len(), 1, "solo el CP que PASA la validación local se expone");
        assert_eq!(set.discarded_invalid(), 1, "el falso 'valid: true' quedó descartado");
        assert_eq!(set.discarded_malformed(), 0);
        // Y lo expuesto re-pasa la validación del engine (defensa en profundidad).
        let report =
            validate_crease_pattern(set.active_cp().unwrap(), &ValidationConfig::default());
        assert!(report.is_valid);
    }

    /// GARANTIZA: las líneas malformadas (JSON roto, sin campo `cp`, `cp` de
    /// tipo equivocado, CP sin integridad estructural) se descartan SIN panic
    /// y se cuentan, y las líneas en blanco ni cuentan ni descartan.
    #[test]
    fn malformed_lines_are_counted_never_panic() {
        let good = CreasePattern::from_json_str(MIURA_3X3_JSON).unwrap();
        let jsonl = format!(
            "esto no es json\n\
             {{\"params\": [0.1], \"valid\": true}}\n\
             {{\"cp\": 42, \"valid\": true}}\n\
             {{\"cp\": {{\"vertices\": [], \"creases\": [{{\"v0\": 0, \"v1\": 7, \"assignment\": \"Mountain\"}}], \"faces\": []}}}}\n\
             \n\
             {}\n",
            sample_line(&good, true),
        );
        let set = CandidateSet::from_jsonl(&jsonl);
        assert_eq!(set.discarded_malformed(), 4);
        assert_eq!(set.discarded_invalid(), 0);
        assert_eq!(set.len(), 1, "la única línea sana sobrevive");
        assert_eq!(set.discarded_total(), 4);
    }

    /// GARANTIZA: el fixture REAL de candidatos del VAE carga, expone al menos
    /// un candidato y TODO lo expuesto re-pasa `validate_crease_pattern` (la
    /// promesa de la UI: nada visible sin validación local).
    #[test]
    fn real_fixture_loads_and_every_exposed_candidate_revalidates() {
        let set = CandidateSet::from_jsonl(CANDIDATES_JSONL);
        assert!(!set.is_empty(), "el fixture debe aportar candidatos validados");
        let lines = CANDIDATES_JSONL.lines().filter(|l| !l.trim().is_empty()).count();
        assert_eq!(
            set.len() + set.discarded_total(),
            lines,
            "cada línea del fixture se admite o se cuenta como descartada"
        );
        let config = ValidationConfig::default();
        for cp in set.iter() {
            assert!(
                validate_crease_pattern(cp, &config).is_valid,
                "un candidato expuesto NO pasa la validación local"
            );
        }
    }

    /// GARANTIZA: `next`/`prev` ciclan con wrap en AMBOS extremos, el índice
    /// activo acompaña, y sobre un conjunto vacío (hasta el builtin puede ser
    /// descartado: también se re-valida) son no-ops sin panic.
    #[test]
    fn next_prev_cycle_with_wrap_and_empty_is_noop() {
        // Builtin + las dos primeras líneas del fixture real = 3 candidatos.
        let two_lines: Vec<&str> = CANDIDATES_JSONL.lines().take(2).collect();
        let mut set = CandidateSet::with_builtin(MIURA_3X3_JSON, &two_lines.join("\n"));
        assert_eq!(set.len(), 3);
        assert_eq!(set.active_index(), 0, "arranca en el candidato de fábrica");

        assert!(set.next().is_some());
        assert_eq!(set.active_index(), 1);
        assert!(set.next().is_some());
        assert_eq!(set.active_index(), 2);
        assert!(set.next().is_some());
        assert_eq!(set.active_index(), 0, "wrap al frente tras el último");
        assert!(set.prev().is_some());
        assert_eq!(set.active_index(), 2, "wrap al final desde el primero");

        // El builtin también se re-valida: uno roto deja el conjunto vacío.
        let broken = serde_json::to_string(&broken_miura()).unwrap();
        let mut empty = CandidateSet::with_builtin(&broken, "");
        assert!(empty.is_empty());
        assert_eq!(empty.discarded_invalid(), 1);
        assert!(empty.active_cp().is_none());
        assert!(empty.next().is_none(), "next sobre vacío es no-op");
        assert!(empty.prev().is_none(), "prev sobre vacío es no-op");
    }

    /// GARANTIZA (a nivel de módulos puros, lo mismo que hace el adaptador de
    /// `app.rs`): cambiar de candidato es un DOCUMENTO NUEVO — la trayectoria
    /// se recalcula, el `FoldModel` arranca plano, el historial queda sembrado
    /// solo con el estado inicial y la selección se limpia.
    #[test]
    fn switching_candidate_resets_document_state() {
        use crate::fold_model::FoldModel;
        use crate::history::{History, DEFAULT_CAPACITY};
        use crate::picking::PickTarget;
        use crate::selection::SelectionState;

        let first_line = CANDIDATES_JSONL.lines().next().unwrap();
        let mut set = CandidateSet::with_builtin(MIURA_3X3_JSON, first_line);
        assert_eq!(set.len(), 2);

        // Documento A con trabajo acumulado: plegado avanzado, historial con
        // dos entradas y un vértice seleccionado.
        let mut model = FoldModel::from_cp(set.active_cp().unwrap().clone()).unwrap();
        let mut history = History::new(model.snapshot(), DEFAULT_CAPACITY);
        let mut selection = SelectionState::default();
        model.step(3);
        assert!(history.push_if_changed(model.snapshot()));
        selection.click(Some(PickTarget::Vertex(0)), false);
        assert!(history.can_undo());
        assert!(!selection.is_empty());

        // Cambio de candidato = documento nuevo (la secuencia del adaptador).
        let cp = set.next().unwrap().clone();
        let model = FoldModel::from_cp(cp).unwrap();
        let history = History::new(model.snapshot(), DEFAULT_CAPACITY);
        let selection = SelectionState::default();

        assert_eq!(model.position(), 0.0, "el documento nuevo arranca plano");
        assert_eq!(model.fraction(), 0.0);
        assert!(model.frame_count() > 1, "la trayectoria se recalculó");
        assert_eq!(history.len(), 1, "historial sembrado solo con el inicial");
        assert!(!history.can_undo());
        assert!(!history.can_redo());
        assert!(selection.is_empty(), "la selección se limpia");
    }
}
