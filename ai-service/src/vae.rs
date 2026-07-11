// VAE MLP en Candle sobre el vector de parámetros de la gramática.
//
// Contrato de datos: cada muestra aporta `params: [f64; D]` con valores
// NORMALIZADOS al rango [0, 1]. Por eso la activación final del decoder es una
// SIGMOIDE: garantiza que la reconstrucción viva en el mismo dominio [0, 1] que
// la entrada, evitando que el modelo tenga que "aprender" a respetar los
// límites del rango. Si en el futuro la normalización cambiara (p. ej. a
// media 0 / desviación 1), habría que sustituir la sigmoide por identidad y
// registrar las stats en los metadatos (campo `normalization`).

use candle_core::{DType, Device, Result, Tensor};
use candle_nn::{linear, AdamW, Linear, Module, Optimizer, ParamsAdamW, VarBuilder, VarMap};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Configuración del VAE. Es GENÉRICA en la dimensión de entrada `input_dim`
/// (D del contrato), que se conoce en runtime, no se hardcodea.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaeConfig {
    /// Dimensión del vector de parámetros de la gramática (D).
    pub input_dim: usize,
    /// Capas ocultas del encoder; el decoder las refleja en orden inverso.
    pub hidden: Vec<usize>,
    /// Dimensión del espacio latente.
    pub latent_dim: usize,
    /// Peso del término KL en la pérdida (β del β-VAE).
    pub beta: f64,
}

impl Default for VaeConfig {
    fn default() -> Self {
        Self {
            input_dim: 12,
            hidden: vec![64, 32],
            latent_dim: 8,
            beta: 1.0,
        }
    }
}

impl VaeConfig {
    /// Construye una configuración razonable a partir de D, con los defaults
    /// del resto de hiperparámetros.
    pub fn with_input_dim(input_dim: usize) -> Self {
        Self {
            input_dim,
            ..Default::default()
        }
    }
}

/// Metadatos que acompañan a los pesos safetensors para poder reconstruir el
/// modelo sin conocer de antemano D ni el resto de hiperparámetros.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaeMetadata {
    pub config: VaeConfig,
    /// Stats de normalización si el pipeline las aplicara. El contrato entrega
    /// los parámetros ya normalizados a [0, 1], así que por defecto es `None`.
    #[serde(default)]
    pub normalization: Option<NormalizationStats>,
}

/// Stats de normalización por dimensión (reservado para futuras variantes del
/// contrato que no entreguen los datos pre-normalizados).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizationStats {
    pub mean: Vec<f64>,
    pub std: Vec<f64>,
}

/// Muestreador de ruido gaussiano estándar con RNG semillado. Genera el épsilon
/// de la reparametrización de forma REPRODUCIBLE (Box-Muller sobre ChaCha8).
pub struct Reparam {
    rng: ChaCha8Rng,
}

impl Reparam {
    pub fn new(seed: u64) -> Self {
        Self {
            rng: ChaCha8Rng::seed_from_u64(seed),
        }
    }

    /// Tensor N(0, I) con la forma pedida, generado con el RNG semillado.
    pub fn standard_normal(&mut self, shape: (usize, usize), device: &Device) -> Result<Tensor> {
        let n = shape.0 * shape.1;
        let mut v: Vec<f32> = Vec::with_capacity(n);
        // Box-Muller: cada iteración produce dos muestras normales independientes.
        while v.len() < n {
            let u1: f32 = self.rng.gen::<f32>().max(1e-9);
            let u2: f32 = self.rng.gen::<f32>();
            let r = (-2.0 * u1.ln()).sqrt();
            let theta = std::f32::consts::TAU * u2;
            v.push(r * theta.cos());
            if v.len() < n {
                v.push(r * theta.sin());
            }
        }
        Tensor::from_vec(v, shape, device)
    }
}

/// VAE MLP. El encoder proyecta D → hidden → (μ, log σ²); el decoder proyecta
/// latent → hidden espejo → D con sigmoide final.
pub struct Vae {
    encoder: Vec<Linear>,
    fc_mu: Linear,
    fc_logvar: Linear,
    decoder: Vec<Linear>,
    fc_out: Linear,
    config: VaeConfig,
    device: Device,
}

impl Vae {
    /// Construye el modelo cableando las capas sobre el `VarBuilder` dado.
    pub fn new(config: VaeConfig, vb: VarBuilder) -> Result<Self> {
        let device = vb.device().clone();

        // Encoder: input_dim → hidden[0] → ... → hidden[last].
        let mut encoder = Vec::with_capacity(config.hidden.len());
        let mut prev = config.input_dim;
        for (i, &h) in config.hidden.iter().enumerate() {
            encoder.push(linear(prev, h, vb.pp(format!("enc{i}")))?);
            prev = h;
        }
        // `prev` es ahora la última dimensión oculta; de ahí salen las cabezas.
        let last_hidden = prev;
        let fc_mu = linear(last_hidden, config.latent_dim, vb.pp("mu"))?;
        let fc_logvar = linear(last_hidden, config.latent_dim, vb.pp("logvar"))?;

        // Decoder: latent → hidden invertido → input_dim (sigmoide al final).
        let mut decoder = Vec::with_capacity(config.hidden.len());
        let mut prev = config.latent_dim;
        for (i, &h) in config.hidden.iter().rev().enumerate() {
            decoder.push(linear(prev, h, vb.pp(format!("dec{i}")))?);
            prev = h;
        }
        let fc_out = linear(prev, config.input_dim, vb.pp("out"))?;

        Ok(Self {
            encoder,
            fc_mu,
            fc_logvar,
            decoder,
            fc_out,
            config,
            device,
        })
    }

    pub fn config(&self) -> &VaeConfig {
        &self.config
    }

    pub fn device(&self) -> &Device {
        &self.device
    }

    /// Encoder: devuelve (μ, log σ²).
    pub fn encode(&self, x: &Tensor) -> Result<(Tensor, Tensor)> {
        let mut h = x.clone();
        for layer in &self.encoder {
            h = layer.forward(&h)?.relu()?;
        }
        let mu = self.fc_mu.forward(&h)?;
        let logvar = self.fc_logvar.forward(&h)?;
        Ok((mu, logvar))
    }

    /// Truco de reparametrización: z = μ + σ ⊙ ε, con σ = exp(0.5·log σ²).
    pub fn reparametrize(&self, mu: &Tensor, logvar: &Tensor, eps: &Tensor) -> Result<Tensor> {
        let std = (logvar * 0.5)?.exp()?;
        mu + (std * eps)?
    }

    /// Decoder: latent → D en [0, 1] gracias a la sigmoide final.
    pub fn decode(&self, z: &Tensor) -> Result<Tensor> {
        let mut h = z.clone();
        for layer in &self.decoder {
            h = layer.forward(&h)?.relu()?;
        }
        let out = self.fc_out.forward(&h)?;
        candle_nn::ops::sigmoid(&out)
    }

    /// Paso completo: devuelve (reconstrucción, μ, log σ²). El `eps` externo
    /// permite fijar la semilla del muestreo desde el bucle de entrenamiento.
    pub fn forward(&self, x: &Tensor, eps: &Tensor) -> Result<(Tensor, Tensor, Tensor)> {
        let (mu, logvar) = self.encode(x)?;
        let z = self.reparametrize(&mu, &logvar, eps)?;
        let recon = self.decode(&z)?;
        Ok((recon, mu, logvar))
    }

    /// Reconstrucción determinista (sin muestreo): usa directamente μ como z.
    /// Útil para evaluación y para el test de roundtrip save/load.
    pub fn reconstruct(&self, x: &Tensor) -> Result<Tensor> {
        let (mu, _logvar) = self.encode(x)?;
        self.decode(&mu)
    }

    /// Decodifica latentes ya dados (p. ej. muestras del prior N(0, I)).
    pub fn decode_latents(&self, z: &Tensor) -> Result<Tensor> {
        self.decode(z)
    }
}

/// Pérdida del VAE: (MSE de reconstrucción, KL). El total es recon + β·KL.
///
/// - recon: error cuadrático medio sobre todos los elementos del batch.
/// - kl: divergencia KL analítica del gaussiano frente a N(0, I), promediada
///   por muestra del batch.
///
/// TODO(β-annealing): se podría hacer crecer β desde 0 durante las primeras
/// épocas para evitar el "posterior collapse". No implementado aquí; β es fijo.
pub fn vae_loss(recon: &Tensor, x: &Tensor, mu: &Tensor, logvar: &Tensor) -> Result<(Tensor, Tensor)> {
    // MSE medio sobre batch × dimensiones.
    let diff = (recon - x)?;
    let recon_loss = diff.sqr()?.mean_all()?;

    // KL = -0.5 · Σ_latent (1 + log σ² - μ² - σ²), promediada sobre el batch.
    let mu2 = mu.sqr()?;
    let var = logvar.exp()?;
    let ones = Tensor::ones_like(logvar)?;
    let term = ((&ones + logvar)? - (mu2 + var)?)?; // 1 + logvar - mu^2 - var
    let kl_per_sample = term.sum(1)?.affine(-0.5, 0.0)?; // -0.5·Σ_latent
    let kl_loss = kl_per_sample.mean_all()?;

    Ok((recon_loss, kl_loss))
}

/// Optimizador AdamW sobre todas las variables del `VarMap`.
pub fn build_optimizer(varmap: &VarMap, lr: f64) -> Result<AdamW> {
    let params = ParamsAdamW {
        lr,
        ..Default::default()
    };
    AdamW::new(varmap.all_vars(), params)
}

/// Persiste pesos (safetensors) + metadatos (JSON) en `dir`.
/// Genera `dir/model.safetensors` y `dir/metadata.json`.
pub fn save(varmap: &VarMap, metadata: &VaeMetadata, dir: impl AsRef<Path>) -> Result<()> {
    let dir = dir.as_ref();
    std::fs::create_dir_all(dir).map_err(candle_core::Error::wrap)?;
    varmap.save(dir.join("model.safetensors"))?;
    let json = serde_json::to_string_pretty(metadata).map_err(candle_core::Error::wrap)?;
    std::fs::write(dir.join("metadata.json"), json).map_err(candle_core::Error::wrap)?;
    Ok(())
}

/// Carga metadatos + pesos desde `dir` y reconstruye el modelo. Devuelve
/// también el `VarMap` (necesario si se quisiera continuar entrenando).
pub fn load(dir: impl AsRef<Path>, device: &Device) -> Result<(Vae, VaeMetadata, VarMap)> {
    let dir = dir.as_ref();
    let json = std::fs::read_to_string(dir.join("metadata.json")).map_err(candle_core::Error::wrap)?;
    let metadata: VaeMetadata = serde_json::from_str(&json).map_err(candle_core::Error::wrap)?;

    let mut varmap = VarMap::new();
    let vb = VarBuilder::from_varmap(&varmap, DType::F32, device);
    let vae = Vae::new(metadata.config.clone(), vb)?;
    // Carga los pesos por nombre sobre las variables ya creadas.
    varmap.load(dir.join("model.safetensors"))?;

    Ok((vae, metadata, varmap))
}
