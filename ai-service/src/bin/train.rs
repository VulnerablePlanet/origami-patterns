// CLI de entrenamiento del VAE.
//
// Uso típico:
//   train --data data.jsonl --epochs 100 --batch-size 64 --latent-dim 8 \
//         --seed 42 --out ./checkpoints
//
// Entrena en CPU, loguea por época la pérdida de reconstrucción y la KL por
// separado, y guarda el MEJOR checkpoint según la pérdida total de validación.

use ai_service::dataset::Dataset;
use ai_service::vae::{
    build_optimizer, save, vae_loss, Reparam, Vae, VaeConfig, VaeMetadata,
};
use candle_core::{DType, Device, Result, Tensor};
use candle_nn::{Optimizer, VarBuilder, VarMap};
use clap::Parser;
use rand::seq::SliceRandom;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(about = "Entrena un VAE MLP sobre el vector de parámetros de la gramática")]
struct Args {
    /// Ruta al dataset JSONL del contrato.
    #[arg(long)]
    data: PathBuf,

    /// Número de épocas.
    #[arg(long, default_value_t = 100)]
    epochs: usize,

    /// Tamaño de batch.
    #[arg(long, default_value_t = 64)]
    batch_size: usize,

    /// Dimensión del espacio latente.
    #[arg(long, default_value_t = 8)]
    latent_dim: usize,

    /// Semilla global (reparametrización, barajado, split).
    #[arg(long, default_value_t = 42)]
    seed: u64,

    /// Directorio de salida para pesos + metadatos.
    #[arg(long)]
    out: PathBuf,

    /// Learning rate de AdamW.
    #[arg(long, default_value_t = 1e-3)]
    lr: f64,

    /// Peso β del término KL.
    #[arg(long, default_value_t = 1.0)]
    beta: f64,

    /// Fracción del dataset reservada a validación.
    #[arg(long, default_value_t = 0.2)]
    val_frac: f64,

    /// Capas ocultas del encoder (el decoder las refleja), separadas por comas.
    #[arg(long, default_value = "64,32")]
    hidden: String,
}

/// Construye un tensor (n, D) a partir de las filas indexadas por `indices`.
fn batch_tensor(samples: &[Vec<f32>], indices: &[usize], d: usize, device: &Device) -> Result<Tensor> {
    let mut flat: Vec<f32> = Vec::with_capacity(indices.len() * d);
    for &i in indices {
        flat.extend_from_slice(&samples[i]);
    }
    Tensor::from_vec(flat, (indices.len(), d), device)
}

/// Pérdida de validación (determinista): usa μ como latente (sin muestreo).
fn val_loss(vae: &Vae, samples: &[Vec<f32>], d: usize, beta: f64, device: &Device) -> Result<(f32, f32)> {
    if samples.is_empty() {
        return Ok((f32::NAN, f32::NAN));
    }
    let indices: Vec<usize> = (0..samples.len()).collect();
    let x = batch_tensor(samples, &indices, d, device)?;
    let (mu, logvar) = vae.encode(&x)?;
    let recon = vae.decode_latents(&mu)?;
    let (recon_loss, kl_loss) = vae_loss(&recon, &x, &mu, &logvar)?;
    let _ = beta; // el desglose se reporta por separado; el "mejor" usa el total
    Ok((
        recon_loss.to_scalar::<f32>()?,
        kl_loss.to_scalar::<f32>()?,
    ))
}

fn parse_hidden(s: &str) -> Vec<usize> {
    s.split(',')
        .filter_map(|p| p.trim().parse::<usize>().ok())
        .collect()
}

fn main() -> Result<()> {
    let args = Args::parse();
    let device = Device::Cpu;

    // 1. Carga y split determinista.
    let dataset = Dataset::load_jsonl(&args.data).map_err(candle_core::Error::wrap)?;
    let d = dataset.input_dim;
    println!(
        "Dataset: {} muestras válidas, D = {}",
        dataset.len(),
        d
    );
    let (train, val) = dataset.split(args.val_frac, args.seed);
    println!("Split: {} train / {} val", train.len(), val.len());

    // 2. Modelo.
    let hidden = parse_hidden(&args.hidden);
    let config = VaeConfig {
        input_dim: d,
        hidden,
        latent_dim: args.latent_dim,
        beta: args.beta,
    };
    let varmap = VarMap::new();
    let vb = VarBuilder::from_varmap(&varmap, DType::F32, &device);
    let vae = Vae::new(config.clone(), vb)?;
    let mut opt = build_optimizer(&varmap, args.lr)?;
    let mut reparam = Reparam::new(args.seed);

    let train_samples = train.samples().to_vec();
    let val_samples = val.samples().to_vec();
    let mut best_val = f32::INFINITY;

    // 3. Bucle de entrenamiento.
    for epoch in 0..args.epochs {
        // Barajado determinista por época (semilla derivada de la global).
        let mut order: Vec<usize> = (0..train_samples.len()).collect();
        let mut rng = ChaCha8Rng::seed_from_u64(args.seed.wrapping_add(epoch as u64));
        order.shuffle(&mut rng);

        let mut sum_recon = 0.0f32;
        let mut sum_kl = 0.0f32;
        let mut n_batches = 0usize;

        for chunk in order.chunks(args.batch_size) {
            let x = batch_tensor(&train_samples, chunk, d, &device)?;
            let eps = reparam.standard_normal((chunk.len(), args.latent_dim), &device)?;
            let (recon, mu, logvar) = vae.forward(&x, &eps)?;
            let (recon_loss, kl_loss) = vae_loss(&recon, &x, &mu, &logvar)?;
            let total = (&recon_loss + kl_loss.affine(args.beta, 0.0)?)?;
            opt.backward_step(&total)?;

            sum_recon += recon_loss.to_scalar::<f32>()?;
            sum_kl += kl_loss.to_scalar::<f32>()?;
            n_batches += 1;
        }

        let avg_recon = sum_recon / n_batches.max(1) as f32;
        let avg_kl = sum_kl / n_batches.max(1) as f32;

        // 4. Validación y checkpoint del mejor por pérdida total de val.
        let (v_recon, v_kl) = val_loss(&vae, &val_samples, d, args.beta, &device)?;
        let v_total = v_recon + args.beta as f32 * v_kl;

        println!(
            "epoch {:>4} | train recon {:.6} kl {:.6} | val recon {:.6} kl {:.6} total {:.6}",
            epoch, avg_recon, avg_kl, v_recon, v_kl, v_total
        );

        // Si no hay val, guardamos por pérdida total de train.
        let score = if val_samples.is_empty() {
            avg_recon + args.beta as f32 * avg_kl
        } else {
            v_total
        };
        if score < best_val {
            best_val = score;
            let metadata = VaeMetadata {
                config: config.clone(),
                normalization: None,
            };
            save(&varmap, &metadata, &args.out)?;
        }
    }

    println!(
        "Entrenamiento terminado. Mejor pérdida = {:.6}. Checkpoint en {}",
        best_val,
        args.out.display()
    );
    Ok(())
}
