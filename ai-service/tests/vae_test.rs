// Tests del VAE con datos SINTÉTICOS generados in-test (no dependen del
// dataset real, que aún no existe en este worktree). Los datos son una mezcla
// de gaussianas en D = 12 proyectada al rango [0, 1] mediante una sigmoide,
// consistente con la normalización del contrato.

use ai_service::dataset::Dataset;
use ai_service::vae::{
    build_optimizer, save, vae_loss, Reparam, Vae, VaeConfig, VaeMetadata,
};
use candle_core::{DType, Device, Tensor};
use candle_nn::{Optimizer, VarBuilder, VarMap};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

const D: usize = 12;
const N: usize = 800;
const LATENT: usize = 8;
const SEED: u64 = 1234;

/// Genera una mezcla de gaussianas en D dimensiones, proyectada a [0, 1] con
/// una sigmoide (dominio del contrato). Semilla fija ⇒ datos reproducibles.
fn synthetic_dataset(n: usize, seed: u64) -> Dataset {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    // Tres centros de cluster en el espacio latente de los datos.
    let centers: [[f32; D]; 3] = std::array::from_fn(|_| std::array::from_fn(|_| rng.gen::<f32>() * 6.0 - 3.0));

    let mut samples = Vec::with_capacity(n);
    for _ in 0..n {
        let c = centers[rng.gen_range(0..centers.len())];
        let row: Vec<f32> = (0..D)
            .map(|k| {
                // Ruido gaussiano (Box-Muller) alrededor del centro, y sigmoide.
                let u1: f32 = rng.gen::<f32>().max(1e-9);
                let u2: f32 = rng.gen::<f32>();
                let g = (-2.0 * u1.ln()).sqrt() * (std::f32::consts::TAU * u2).cos();
                let v = c[k] + 0.3 * g;
                1.0 / (1.0 + (-v).exp())
            })
            .collect();
        samples.push(row);
    }
    Dataset::from_vecs(samples).expect("dataset sintético válido")
}

fn train_tensor(ds: &Dataset, device: &Device) -> Tensor {
    let (flat, n) = ds.to_flat();
    Tensor::from_vec(flat, (n, ds.input_dim), device).unwrap()
}

/// Entrena un VAE unas pocas épocas y devuelve (modelo, varmap, pérdidas).
fn train_small(
    ds: &Dataset,
    epochs: usize,
    beta: f32,
    device: &Device,
) -> (Vae, VarMap, VaeConfig, f32, f32) {
    let config = VaeConfig {
        input_dim: D,
        hidden: vec![64, 32],
        latent_dim: LATENT,
        beta: beta as f64,
    };
    let varmap = VarMap::new();
    let vb = VarBuilder::from_varmap(&varmap, DType::F32, device);
    let vae = Vae::new(config.clone(), vb).unwrap();
    let mut opt = build_optimizer(&varmap, 1e-3).unwrap();
    let mut reparam = Reparam::new(SEED);

    let x = train_tensor(ds, device);
    let batch = 64usize;
    let n = ds.len();

    let mut first_loss = f32::NAN;
    let mut last_loss = f32::NAN;

    for epoch in 0..epochs {
        let mut sum = 0.0f32;
        let mut nb = 0usize;
        let mut start = 0usize;
        while start < n {
            let end = (start + batch).min(n);
            let xb = x.narrow(0, start, end - start).unwrap();
            let eps = reparam
                .standard_normal((end - start, LATENT), device)
                .unwrap();
            let (recon, mu, logvar) = vae.forward(&xb, &eps).unwrap();
            let (recon_loss, kl_loss) = vae_loss(&recon, &xb, &mu, &logvar).unwrap();
            let total = (&recon_loss + kl_loss.affine(beta as f64, 0.0).unwrap()).unwrap();
            opt.backward_step(&total).unwrap();
            sum += total.to_scalar::<f32>().unwrap();
            nb += 1;
            start = end;
        }
        let avg = sum / nb as f32;
        if epoch == 0 {
            first_loss = avg;
        }
        last_loss = avg;
    }

    (vae, varmap, config, first_loss, last_loss)
}

/// (a) El entrenamiento REDUCE la pérdida con margen claro.
#[test]
fn training_reduces_loss() {
    let device = Device::Cpu;
    let ds = synthetic_dataset(N, SEED);
    let (_vae, _vm, _cfg, first, last) = train_small(&ds, 40, 1.0, &device);
    println!("pérdida inicial = {first:.6}, final = {last:.6}");
    assert!(first.is_finite() && last.is_finite());
    // Margen claro: la final debe ser sensiblemente menor que la inicial.
    assert!(
        last < first * 0.7,
        "esperaba reducción clara: inicial {first:.6}, final {last:.6}"
    );
}

/// (b) Roundtrip save/load: los pesos cargados reproducen la reconstrucción.
#[test]
fn save_load_roundtrip() {
    let device = Device::Cpu;
    let ds = synthetic_dataset(N, SEED);
    let (vae, varmap, config, _f, _l) = train_small(&ds, 10, 1.0, &device);

    let x = train_tensor(&ds, &device).narrow(0, 0, 16).unwrap();
    let recon_before = vae.reconstruct(&x).unwrap();

    // Guarda en un directorio temporal único.
    let dir = std::env::temp_dir().join(format!("vae_roundtrip_{}", std::process::id()));
    let metadata = VaeMetadata {
        config,
        normalization: None,
    };
    save(&varmap, &metadata, &dir).unwrap();

    let (vae2, _md, _vm2) = ai_service::vae::load(&dir, &device).unwrap();
    let recon_after = vae2.reconstruct(&x).unwrap();

    let a = recon_before.flatten_all().unwrap().to_vec1::<f32>().unwrap();
    let b = recon_after.flatten_all().unwrap().to_vec1::<f32>().unwrap();
    let max_diff = a
        .iter()
        .zip(b.iter())
        .map(|(x, y)| (x - y).abs())
        .fold(0.0f32, f32::max);
    println!("máxima diferencia roundtrip = {max_diff:e}");
    assert!(max_diff < 1e-6, "roundtrip difiere en {max_diff:e}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// (c) Decodificación del prior: dimensión D y rango de la sigmoide [0, 1].
#[test]
fn prior_decode_shape_and_range() {
    let device = Device::Cpu;
    let ds = synthetic_dataset(N, SEED);
    let (vae, _vm, _cfg, _f, _l) = train_small(&ds, 5, 1.0, &device);

    let mut reparam = Reparam::new(7);
    let k = 20usize;
    let z = reparam.standard_normal((k, LATENT), &device).unwrap();
    let decoded = vae.decode_latents(&z).unwrap();

    assert_eq!(decoded.dims(), &[k, D]);
    let vals = decoded.flatten_all().unwrap().to_vec1::<f32>().unwrap();
    for v in vals {
        assert!((0.0..=1.0).contains(&v), "valor fuera de [0,1]: {v}");
    }
}

/// (d) Reconstrucción de datos de entrenamiento razonable.
///
/// Criterio auto-documentado y HOLGADO: la reconstrucción debe batir CLARAMENTE
/// al baseline trivial (predecir la media por dimensión, cuyo MSE es la
/// varianza media de los datos). Exigimos `recon_mse < 0.3 · baseline` (el VAE
/// explica >70 % de la varianza) y un tope absoluto de 0.02 sobre datos en
/// [0, 1].
///
/// NOTA sobre β: aquí se usa β = 0.02, NO el default 1.0 del modelo. En estos
/// datos sintéticos hay una TRANSICIÓN DE FASE de "posterior collapse" en torno
/// a β ≈ 0.1: por debajo el VAE reconstruye (ratio ~0.03-0.06), por encima la
/// KL domina y el decoder colapsa a la media (ratio ~1.0). Esto es
/// comportamiento REAL de un β-VAE, no un fallo: con β alto se prioriza un
/// latente limpio (bueno para muestreo/interpolación) a costa de la
/// reconstrucción. El test comprueba la CAPACIDAD de reconstrucción, por eso
/// usa un β que la favorece.
#[test]
fn reconstruction_mse_reasonable() {
    let device = Device::Cpu;
    let ds = synthetic_dataset(N, SEED);
    let (vae, _vm, _cfg, _f, _l) = train_small(&ds, 120, 0.02, &device);

    let x = train_tensor(&ds, &device);
    let recon = vae.reconstruct(&x).unwrap();
    let mse = (recon.clone() - x.clone())
        .unwrap()
        .sqr()
        .unwrap()
        .mean_all()
        .unwrap()
        .to_scalar::<f32>()
        .unwrap();

    // Baseline: MSE de predecir la media por dimensión (= varianza media).
    let mean = x.mean(0).unwrap(); // (D,)
    let baseline = x
        .broadcast_sub(&mean)
        .unwrap()
        .sqr()
        .unwrap()
        .mean_all()
        .unwrap()
        .to_scalar::<f32>()
        .unwrap();

    println!(
        "MSE reconstrucción = {mse:.6} | baseline (varianza) = {baseline:.6} | ratio = {:.3}",
        mse / baseline
    );
    assert!(
        mse < 0.3 * baseline,
        "el VAE no bate al baseline: recon {mse:.6} vs 0.3·baseline {:.6}",
        0.3 * baseline
    );
    assert!(mse < 0.02, "MSE de reconstrucción demasiado alto: {mse:.6}");
}
