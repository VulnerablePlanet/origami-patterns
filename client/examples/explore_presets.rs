//! Utilidad de exploración (Fase 3.3, NO parte del deliverable de producción):
//! para varios candidatos de `GrammarParams` mide la caja envolvente 3D del
//! FRAME FINAL de la trayectoria de plegado, para elegir empíricamente los dos
//! vectores curados de `presets::PredefinedShape` (domo/puente). Se ejecuta
//! con `cargo run -p client --example explore_presets`.

use data::grammar::GrammarParams;
use engine::bar_hinge::{bar_hinge_solve, BarHingeConfig};
use engine::validate::{validate_crease_pattern, ValidationConfig};

struct Candidate {
    label: &'static str,
    cols: usize,
    rows: usize,
    beta_base: f64,
    beta_slope: f64,
    rho_drive: f64,
    scale: f64,
    width_ratio: f64,
    drive_sign: f64,
}

fn try_candidate(c: &Candidate) {
    let params = GrammarParams {
        n_cols_faces: c.cols,
        n_rows_faces: c.rows,
        beta_base: c.beta_base,
        beta_slope: c.beta_slope,
        rho_drive: c.rho_drive,
        scale: c.scale,
        width_ratio: c.width_ratio,
        drive_sign: c.drive_sign,
    };
    let cp = match data::grammar::expand(&params) {
        Ok(cp) => cp,
        Err(e) => {
            println!("{:<24} EXPAND ERROR: {e}", c.label);
            return;
        }
    };
    let report = validate_crease_pattern(&cp, &ValidationConfig::default());
    if !report.is_valid {
        println!("{:<24} INVALID: {:?}", c.label, report);
        return;
    }
    let trajectory = match bar_hinge_solve(&cp, &BarHingeConfig::default()) {
        Ok(t) => t,
        Err(e) => {
            println!("{:<24} valid but SOLVE ERROR: {e}", c.label);
            return;
        }
    };
    let last = trajectory.frames.last().unwrap();
    let (mut min, mut max) = (
        [f64::INFINITY; 3],
        [f64::NEG_INFINITY; 3],
    );
    for p in &last.positions {
        let arr = [p.x, p.y, p.z];
        for i in 0..3 {
            min[i] = min[i].min(arr[i]);
            max[i] = max[i].max(arr[i]);
        }
    }
    let extent: Vec<f64> = (0..3).map(|i| max[i] - min[i]).collect();
    let footprint_aspect = extent[0].max(extent[1]) / extent[0].min(extent[1]).max(1e-9);
    let params_vec = params.to_vector();
    println!(
        "{:<24} VALID  frames={:<4} extent(x,y,z)=({:.3},{:.3},{:.3}) footprint_aspect={:.2} vec={:?}",
        c.label,
        trajectory.frames.len(),
        extent[0],
        extent[1],
        extent[2],
        footprint_aspect,
        params_vec,
    );
}

fn main() {
    let candidates = vec![
        Candidate {
            label: "bridge_4x2_slope0",
            cols: 4,
            rows: 2,
            beta_base: 1.2,
            beta_slope: 0.0,
            rho_drive: 0.9,
            scale: 1.0,
            width_ratio: 1.0,
            drive_sign: 1.0,
        },
        Candidate {
            label: "bridge_4x2_lowbeta",
            cols: 4,
            rows: 2,
            beta_base: 1.1,
            beta_slope: 0.0,
            rho_drive: 1.1,
            scale: 1.0,
            width_ratio: 1.2,
            drive_sign: 1.0,
        },
        Candidate {
            label: "bridge_3x2",
            cols: 3,
            rows: 2,
            beta_base: 1.2,
            beta_slope: 0.0,
            rho_drive: 0.9,
            scale: 1.0,
            width_ratio: 1.0,
            drive_sign: 1.0,
        },
        Candidate {
            label: "dome_3x3_slope_pos",
            cols: 3,
            rows: 3,
            beta_base: 1.2,
            beta_slope: 0.06,
            rho_drive: 0.9,
            scale: 1.0,
            width_ratio: 1.0,
            drive_sign: 1.0,
        },
        Candidate {
            label: "dome_3x3_slope_neg",
            cols: 3,
            rows: 3,
            beta_base: 1.2,
            beta_slope: -0.06,
            rho_drive: 0.9,
            scale: 1.0,
            width_ratio: 1.0,
            drive_sign: 1.0,
        },
        Candidate {
            label: "dome_3x3_slope0",
            cols: 3,
            rows: 3,
            beta_base: 1.2,
            beta_slope: 0.0,
            rho_drive: 0.9,
            scale: 1.0,
            width_ratio: 1.0,
            drive_sign: 1.0,
        },
        Candidate {
            label: "dome_2x2",
            cols: 2,
            rows: 2,
            beta_base: 1.2,
            beta_slope: 0.03,
            rho_drive: 0.9,
            scale: 1.0,
            width_ratio: 1.0,
            drive_sign: 1.0,
        },
        Candidate {
            label: "bridge_4x2_hirho",
            cols: 4,
            rows: 2,
            beta_base: 1.3,
            beta_slope: 0.0,
            rho_drive: 1.2,
            scale: 1.0,
            width_ratio: 0.9,
            drive_sign: 1.0,
        },
        // --- Ronda 2: buscar un puente más ELONGADO (ratio de huella más
        // alto) que el domo compacto, manteniendo altura z no trivial.
        Candidate {
            label: "bridge_4x2_wide1",
            cols: 4,
            rows: 2,
            beta_base: 1.3,
            beta_slope: 0.0,
            rho_drive: 0.6,
            scale: 1.0,
            width_ratio: 1.5,
            drive_sign: 1.0,
        },
        Candidate {
            label: "bridge_4x2_wide2",
            cols: 4,
            rows: 2,
            beta_base: 1.4,
            beta_slope: 0.0,
            rho_drive: 0.5,
            scale: 1.0,
            width_ratio: 1.5,
            drive_sign: 1.0,
        },
        Candidate {
            label: "bridge_4x2_wide3",
            cols: 4,
            rows: 2,
            beta_base: 1.45,
            beta_slope: 0.0,
            rho_drive: 0.45,
            scale: 1.2,
            width_ratio: 1.5,
            drive_sign: 1.0,
        },
        Candidate {
            label: "bridge_4x2_wide_lowscale",
            cols: 4,
            rows: 2,
            beta_base: 1.4,
            beta_slope: 0.0,
            rho_drive: 0.55,
            scale: 0.7,
            width_ratio: 1.5,
            drive_sign: 1.0,
        },
        // --- Domo alternativo: grilla mínima (2x2, único vértice interior)
        // con distintas magnitudes de curvatura/pliegue para comparar altura.
        Candidate {
            label: "dome_2x2_more_rho",
            cols: 2,
            rows: 2,
            beta_base: 1.2,
            beta_slope: 0.03,
            rho_drive: 1.1,
            scale: 1.0,
            width_ratio: 1.0,
            drive_sign: 1.0,
        },
        Candidate {
            label: "dome_2x2_slope_neg",
            cols: 2,
            rows: 2,
            beta_base: 1.2,
            beta_slope: -0.03,
            rho_drive: 0.9,
            scale: 1.0,
            width_ratio: 1.0,
            drive_sign: 1.0,
        },
        Candidate {
            label: "dome_2x2_bigslope",
            cols: 2,
            rows: 2,
            beta_base: 1.2,
            beta_slope: 0.06,
            rho_drive: 1.0,
            scale: 1.0,
            width_ratio: 1.0,
            drive_sign: 1.0,
        },
    ];
    for c in &candidates {
        try_candidate(c);
    }
}
