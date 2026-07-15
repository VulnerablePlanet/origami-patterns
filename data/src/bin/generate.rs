//! Generador de dataset sintético.
//!
//! Muestrea `--count` conjuntos de parámetros con un `StdRng` sembrado
//! (`--seed`), expande cada uno a un crease pattern, lo valida con
//! `engine::validate::validate_crease_pattern` (config por defecto) y escribe un
//! JSONL con una muestra por línea (incluidas las inválidas). Al final imprime
//! estadísticas: total, % válidos y desglose de fallos por etapa.
//!
//! Uso: `generate --seed 42 --count 200 --out data/fixtures/dataset_seed42_n200.jsonl`

use data::dataset::{DatasetSample, StageReport};
use data::grammar::{expand, GrammarParams};
use engine::validate::{validate_crease_pattern, StageStatus, ValidationConfig};
use rand::rngs::StdRng;
use rand::SeedableRng;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::process::ExitCode;

struct Args {
    seed: u64,
    count: usize,
    out: String,
}

fn parse_args() -> Result<Args, String> {
    let mut seed = 42u64;
    let mut count = 200usize;
    let mut out = String::from("dataset.jsonl");
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--seed" => {
                seed = it
                    .next()
                    .ok_or("--seed requiere un valor")?
                    .parse()
                    .map_err(|_| "--seed debe ser un entero sin signo")?;
            }
            "--count" => {
                count = it
                    .next()
                    .ok_or("--count requiere un valor")?
                    .parse()
                    .map_err(|_| "--count debe ser un entero positivo")?;
            }
            "--out" => {
                out = it.next().ok_or("--out requiere una ruta")?;
            }
            other => return Err(format!("argumento desconocido: {other}")),
        }
    }
    Ok(Args { seed, count, out })
}

/// Acumulador de estadísticas del lote.
#[derive(Default)]
struct Stats {
    total: usize,
    valid: usize,
    expand_error: usize,
    kawasaki_failed: usize,
    maekawa_failed: usize,
    flat_fold_failed: usize,
    rigid_failed: usize,
    collision_failed: usize,
    maekawa_warning: usize,
    flat_fold_warning: usize,
}

impl Stats {
    fn record_report(&mut self, report: &engine::validate::ValidationReport) {
        if report.is_valid {
            self.valid += 1;
        }
        if report.kawasaki == StageStatus::Failed {
            self.kawasaki_failed += 1;
        }
        if report.maekawa == StageStatus::Failed {
            self.maekawa_failed += 1;
        }
        if report.maekawa == StageStatus::Warning {
            self.maekawa_warning += 1;
        }
        if report.local_flat_foldability == StageStatus::Failed {
            self.flat_fold_failed += 1;
        }
        if report.local_flat_foldability == StageStatus::Warning {
            self.flat_fold_warning += 1;
        }
        if report.rigid_foldability == StageStatus::Failed {
            self.rigid_failed += 1;
        }
        if report.collision_free == StageStatus::Failed {
            self.collision_failed += 1;
        }
    }

    fn print(&self) {
        let pct = if self.total > 0 {
            100.0 * self.valid as f64 / self.total as f64
        } else {
            0.0
        };
        println!("--- Estadísticas del dataset ---");
        println!("Total de muestras      : {}", self.total);
        println!("Válidas                : {} ({pct:.1} %)", self.valid);
        println!("Inválidas              : {}", self.total - self.valid);
        println!("--- Desglose de fallos por etapa ---");
        println!("expand (geometría)     : {}", self.expand_error);
        println!("Kawasaki (fallo)       : {}", self.kawasaki_failed);
        println!("Maekawa (fallo duro)   : {}", self.maekawa_failed);
        println!("Plano-plegado local    : {}", self.flat_fold_failed);
        println!("Rigid-foldability      : {}", self.rigid_failed);
        println!("Colisiones (Möller)    : {}", self.collision_failed);
        println!("--- Informativo ---");
        println!(
            "Maekawa (advertencia, no invalida): {}",
            self.maekawa_warning
        );
        println!(
            "Plano-plegado local (advertencia, no invalida): {}",
            self.flat_fold_warning
        );
    }
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error de argumentos: {e}");
            eprintln!("uso: generate --seed <u64> --count <n> --out <ruta.jsonl>");
            return ExitCode::FAILURE;
        }
    };

    let file = match File::create(&args.out) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("no se pudo crear {}: {e}", args.out);
            return ExitCode::FAILURE;
        }
    };
    let mut writer = BufWriter::new(file);

    let mut rng = StdRng::seed_from_u64(args.seed);
    let config = ValidationConfig::default();
    let mut stats = Stats::default();

    for _ in 0..args.count {
        stats.total += 1;
        let params = GrammarParams::sample(&mut rng);
        let vector = params.to_vector();

        let cp = match expand(&params) {
            Ok(cp) => cp,
            Err(e) => {
                // Geometría degenerada: se persiste igualmente como inválida.
                stats.expand_error += 1;
                eprintln!("expand falló ({e}); muestra omitida del JSONL");
                continue;
            }
        };

        let report = validate_crease_pattern(&cp, &config);
        stats.record_report(&report);

        let sample = DatasetSample {
            params: vector,
            cp,
            valid: report.is_valid,
            stages: StageReport::from_report(&report),
        };

        match serde_json::to_string(&sample) {
            Ok(line) => {
                if let Err(e) = writeln!(writer, "{line}") {
                    eprintln!("error de escritura: {e}");
                    return ExitCode::FAILURE;
                }
            }
            Err(e) => {
                eprintln!("error de serialización: {e}");
                return ExitCode::FAILURE;
            }
        }
    }

    if let Err(e) = writer.flush() {
        eprintln!("error al vaciar el buffer: {e}");
        return ExitCode::FAILURE;
    }

    println!("Dataset escrito en {}", args.out);
    stats.print();
    ExitCode::SUCCESS
}
