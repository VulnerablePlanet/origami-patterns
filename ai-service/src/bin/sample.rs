// CLI de muestreo del VAE.
//
// Carga un checkpoint y:
//   - por defecto, muestrea K puntos del prior N(0, I), o
//   - con `--interpolate`, interpola linealmente entre DOS latentes del prior
//     en K pasos.
// Decodifica los latentes a vectores de parámetros y los escribe como JSONL
// `{"params": [...]}`. La expansión a CP y la validación de Fase 0 NO son de
// este binario: son integración posterior del orquestador.

use ai_service::vae::{load, Reparam};
use candle_core::{Device, Result, Tensor};
use clap::Parser;
use std::io::Write;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(about = "Muestrea vectores de parámetros desde un VAE entrenado")]
struct Args {
    /// Directorio del checkpoint (model.safetensors + metadata.json).
    #[arg(long)]
    checkpoint: PathBuf,

    /// Número de muestras (o de pasos de interpolación).
    #[arg(long, default_value_t = 10)]
    count: usize,

    /// Semilla del muestreo del prior.
    #[arg(long, default_value_t = 0)]
    seed: u64,

    /// Interpola entre dos latentes del prior en lugar de muestrear K puntos.
    #[arg(long, default_value_t = false)]
    interpolate: bool,

    /// Fichero de salida JSONL; si se omite, escribe a stdout.
    #[arg(long)]
    out: Option<PathBuf>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let device = Device::Cpu;

    let (vae, metadata, _varmap) = load(&args.checkpoint, &device)?;
    let latent_dim = metadata.config.latent_dim;
    let mut reparam = Reparam::new(args.seed);

    // Construye la matriz de latentes (count, latent_dim).
    let z = if args.interpolate {
        // Dos extremos del prior; interpolación lineal en `count` pasos.
        let a = reparam.standard_normal((1, latent_dim), &device)?;
        let b = reparam.standard_normal((1, latent_dim), &device)?;
        let a_v = a.flatten_all()?.to_vec1::<f32>()?;
        let b_v = b.flatten_all()?.to_vec1::<f32>()?;
        let steps = args.count.max(2);
        let mut flat: Vec<f32> = Vec::with_capacity(steps * latent_dim);
        for s in 0..steps {
            let t = s as f32 / (steps - 1) as f32;
            for k in 0..latent_dim {
                flat.push(a_v[k] * (1.0 - t) + b_v[k] * t);
            }
        }
        Tensor::from_vec(flat, (steps, latent_dim), &device)?
    } else {
        reparam.standard_normal((args.count, latent_dim), &device)?
    };

    // Decodifica a vectores de parámetros en [0, 1].
    let params = vae.decode_latents(&z)?;
    let rows = params.to_vec2::<f32>()?;

    // Escribe JSONL {"params": [...]}.
    let mut writer: Box<dyn Write> = match &args.out {
        Some(path) => Box::new(std::fs::File::create(path).map_err(candle_core::Error::wrap)?),
        None => Box::new(std::io::stdout()),
    };
    for row in rows {
        let params_f64: Vec<f64> = row.iter().map(|&v| v as f64).collect();
        let obj = serde_json::json!({ "params": params_f64 });
        writeln!(writer, "{}", obj).map_err(candle_core::Error::wrap)?;
    }

    Ok(())
}
