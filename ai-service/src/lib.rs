// Crate `ai-service`: VAE en Candle sobre el vector de parámetros de la gramática.
// El VAE NO opera sobre el crease pattern crudo, sino sobre el vector de
// parámetros normalizados de la gramática generativa (dimensión fija D en
// runtime). La expansión a CP y la validación de Fase 0 pertenecen al motor.

pub mod dataset;
pub mod http;
pub mod vae;
