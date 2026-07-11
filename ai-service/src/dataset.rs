// Lector del dataset JSONL del contrato compartido.
//
// Contrato: una muestra por línea, con forma
//   {"params": [f64; D], "cp": {...}, "valid": bool, "stages": {...}}
// Para el ENTRENAMIENTO del VAE sólo importan `params` y `valid`: se filtran
// las muestras con `valid == false` (los inválidos ya están persistidos por el
// generador; aquí simplemente se ignoran). Los campos `cp` y `stages` se
// deserializan de forma laxa y se descartan.

use rand::seq::SliceRandom;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use serde::Deserialize;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DatasetError {
    #[error("error de E/S leyendo el dataset: {0}")]
    Io(#[from] std::io::Error),
    #[error("línea {line} malformada: {source}")]
    Parse {
        line: usize,
        #[source]
        source: serde_json::Error,
    },
    #[error("dimensión inconsistente en la línea {line}: se esperaban {expected}, llegaron {got}")]
    InconsistentDim {
        line: usize,
        expected: usize,
        got: usize,
    },
    #[error("no hay muestras válidas en el dataset")]
    Empty,
}

/// Una línea del contrato. Sólo se capturan los campos necesarios; el resto se
/// ignora vía `#[serde(default)]` y ausencia de captura.
#[derive(Debug, Clone, Deserialize)]
struct RawSample {
    params: Vec<f64>,
    #[serde(default)]
    valid: bool,
}

/// Dataset ya filtrado y validado, listo para entrenar. Los parámetros se
/// almacenan aplanados en `f32` (dtype nativo del modelo) junto con D.
#[derive(Debug, Clone)]
pub struct Dataset {
    /// Dimensión D del vector de parámetros (longitud de la primera muestra).
    pub input_dim: usize,
    /// Muestras válidas, cada una un vector de longitud `input_dim`.
    samples: Vec<Vec<f32>>,
}

impl Dataset {
    /// Carga un JSONL, quedándose sólo con las muestras `valid == true` y
    /// verificando que todas tengan la misma dimensión que la primera.
    pub fn load_jsonl(path: impl AsRef<Path>) -> Result<Self, DatasetError> {
        let content = std::fs::read_to_string(path)?;
        Self::from_str(&content)
    }

    /// Igual que `load_jsonl` pero sobre contenido en memoria (útil en tests).
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(content: &str) -> Result<Self, DatasetError> {
        let mut samples: Vec<Vec<f32>> = Vec::new();
        let mut input_dim: Option<usize> = None;

        for (idx, line) in content.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let raw: RawSample =
                serde_json::from_str(line).map_err(|source| DatasetError::Parse {
                    line: idx + 1,
                    source,
                })?;

            // La dimensión de referencia la fija la PRIMERA muestra (cualquiera,
            // válida o no, define D; el contrato garantiza D fijo por dataset).
            let d = *input_dim.get_or_insert(raw.params.len());
            if raw.params.len() != d {
                return Err(DatasetError::InconsistentDim {
                    line: idx + 1,
                    expected: d,
                    got: raw.params.len(),
                });
            }

            // Sólo las válidas entran al entrenamiento.
            if raw.valid {
                samples.push(raw.params.iter().map(|&v| v as f32).collect());
            }
        }

        match input_dim {
            Some(d) if !samples.is_empty() => Ok(Self {
                input_dim: d,
                samples,
            }),
            _ => Err(DatasetError::Empty),
        }
    }

    /// Construye un dataset directamente desde vectores (para tests sintéticos).
    pub fn from_vecs(samples: Vec<Vec<f32>>) -> Result<Self, DatasetError> {
        let input_dim = samples.first().map(|s| s.len()).ok_or(DatasetError::Empty)?;
        for (idx, s) in samples.iter().enumerate() {
            if s.len() != input_dim {
                return Err(DatasetError::InconsistentDim {
                    line: idx + 1,
                    expected: input_dim,
                    got: s.len(),
                });
            }
        }
        Ok(Self { input_dim, samples })
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn samples(&self) -> &[Vec<f32>] {
        &self.samples
    }

    /// Split determinista train/val por semilla. `val_frac` en [0, 1) indica la
    /// fracción reservada para validación. El barajado usa un RNG semillado
    /// para que el mismo `seed` produzca SIEMPRE el mismo split.
    pub fn split(&self, val_frac: f64, seed: u64) -> (Dataset, Dataset) {
        let mut indices: Vec<usize> = (0..self.samples.len()).collect();
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        indices.shuffle(&mut rng);

        let n_val = ((self.samples.len() as f64) * val_frac).round() as usize;
        let n_val = n_val.min(self.samples.len());

        let val: Vec<Vec<f32>> = indices[..n_val]
            .iter()
            .map(|&i| self.samples[i].clone())
            .collect();
        let train: Vec<Vec<f32>> = indices[n_val..]
            .iter()
            .map(|&i| self.samples[i].clone())
            .collect();

        (
            Dataset {
                input_dim: self.input_dim,
                samples: train,
            },
            Dataset {
                input_dim: self.input_dim,
                samples: val,
            },
        )
    }

    /// Aplana todas las muestras en un único `Vec<f32>` en orden fila-mayor,
    /// listo para `Tensor::from_vec((n, D), ...)`.
    pub fn to_flat(&self) -> (Vec<f32>, usize) {
        let flat: Vec<f32> = self.samples.iter().flatten().copied().collect();
        (flat, self.samples.len())
    }
}
