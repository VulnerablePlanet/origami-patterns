//! Métrica end-to-end de la Fase 1 (tarea 1.4).
//!
//! Lee un JSONL de decodificaciones del VAE (`{"params": [f64; PARAM_DIM]}`,
//! salida del binario `sample` de `/ai-service`), decodifica cada vector con
//! la gramática (`GrammarParams::from_vector`), lo expande a crease pattern y
//! lo valida con `engine::validate::validate_crease_pattern` SIN
//! post-procesado alguno. Al final imprime la métrica del plan: % de
//! decodificaciones que pasan la Fase 0, con desglose de fallos por etapa.
//!
//! Con `--out`, persiste cada muestra evaluada (incluidas las inválidas) en el
//! mismo contrato JSONL del dataset (`DatasetSample`).
//!
//! Uso: `evaluate --in samples.jsonl [--out evaluated.jsonl]`

use data::dataset::{DatasetSample, StageReport};
use data::grammar::{expand, GrammarParams};
use engine::validate::{validate_crease_pattern, StageStatus, ValidationConfig};
use serde::Deserialize;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::process::ExitCode;

/// Línea de entrada: solo el vector de parámetros decodificado por el VAE.
#[derive(Deserialize)]
struct ParamsLine {
    params: Vec<f64>,
}

struct Args {
    input: String,
    out: Option<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut input: Option<String> = None;
    let mut out: Option<String> = None;
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--in" => input = Some(it.next().ok_or("--in requiere una ruta")?),
            "--out" => out = Some(it.next().ok_or("--out requiere una ruta")?),
            other => return Err(format!("argumento desconocido: {other}")),
        }
    }
    Ok(Args {
        input: input.ok_or("falta --in <ruta.jsonl>")?,
        out,
    })
}

/// Acumulador de la métrica del lote (espejo del binario `generate`).
#[derive(Default)]
struct Stats {
    total: usize,
    valid: usize,
    decode_error: usize,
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
        println!("--- Métrica Fase 1: decodificaciones vs Fase 0 ---");
        println!("Decodificaciones       : {}", self.total);
        println!("Pasan Fase 0           : {} ({pct:.1} %)", self.valid);
        println!("No pasan               : {}", self.total - self.valid);
        println!("--- Desglose de fallos por etapa ---");
        println!("decode (vector)        : {}", self.decode_error);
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
            eprintln!("uso: evaluate --in <samples.jsonl> [--out <evaluated.jsonl>]");
            return ExitCode::FAILURE;
        }
    };

    let file = match File::open(&args.input) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("no se pudo abrir {}: {e}", args.input);
            return ExitCode::FAILURE;
        }
    };
    let reader = BufReader::new(file);

    let mut writer = match &args.out {
        Some(path) => match File::create(path) {
            Ok(f) => Some(BufWriter::new(f)),
            Err(e) => {
                eprintln!("no se pudo crear {path}: {e}");
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };

    let config = ValidationConfig::default();
    let mut stats = Stats::default();

    for (n, line) in reader.lines().enumerate() {
        let line = match line {
            Ok(l) if !l.trim().is_empty() => l,
            Ok(_) => continue,
            Err(e) => {
                eprintln!("error de lectura en línea {}: {e}", n + 1);
                return ExitCode::FAILURE;
            }
        };
        stats.total += 1;

        let parsed: ParamsLine = match serde_json::from_str(&line) {
            Ok(p) => p,
            Err(e) => {
                stats.decode_error += 1;
                eprintln!("línea {}: JSON inválido ({e})", n + 1);
                continue;
            }
        };

        // La decodificación es total en [0,1]^D: solo falla por dimensión.
        let params = match GrammarParams::from_vector(&parsed.params) {
            Ok(p) => p,
            Err(e) => {
                stats.decode_error += 1;
                eprintln!("línea {}: vector inválido ({e})", n + 1);
                continue;
            }
        };

        let cp = match expand(&params) {
            Ok(cp) => cp,
            Err(e) => {
                stats.expand_error += 1;
                eprintln!("línea {}: expand falló ({e})", n + 1);
                continue;
            }
        };

        let report = validate_crease_pattern(&cp, &config);
        stats.record_report(&report);

        if let Some(w) = writer.as_mut() {
            let sample = DatasetSample {
                params: parsed.params,
                cp,
                valid: report.is_valid,
                stages: StageReport::from_report(&report),
            };
            match serde_json::to_string(&sample) {
                Ok(json) => {
                    if let Err(e) = writeln!(w, "{json}") {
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
    }

    if let Some(w) = writer.as_mut() {
        if let Err(e) = w.flush() {
            eprintln!("error al vaciar el buffer: {e}");
            return ExitCode::FAILURE;
        }
    }

    stats.print();
    ExitCode::SUCCESS
}
