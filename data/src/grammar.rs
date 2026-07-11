//! Gramática generativa "principle of three units" para teselaciones Miura-ori
//! de UN grado de libertad.
//!
//! Transcripción EXACTA de `docs/grammar-three-units.md`. Cada muestra del
//! dataset se expresa como un vector de parámetros normalizado de dimensión fija
//! ([`PARAM_DIM`]); [`GrammarParams`] es su forma estructurada. El mapeo
//! determinista parámetros → crease pattern es [`expand`].
//!
//! Los `target_fold_angle` se derivan de la relación cerrada del vértice grado 4
//! (`engine::analytic::collinear_from_zigzag`) para que sean mutuamente
//! consistentes en signo (contrato duro con `bar_hinge_solve`, que usa el signo
//! del target para elegir la rama de plegado).

use engine::analytic::collinear_from_zigzag;
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use nalgebra::Point2;
use thiserror::Error;

/// Dimensión FIJA del vector de parámetros normalizado (contrato con el VAE).
pub const PARAM_DIM: usize = 8;

// --- Rangos crudos (única fuente de verdad; la tabla de `docs/grammar-three-units.md`
//     es su reflejo documental y debe mantenerse sincronizada). ---

/// Columnas de paneles: `{2, 3, 4}`.
pub const COLS_RANGE: (usize, usize) = (2, 4);
/// Filas de paneles: `{2, 3, 4}`.
pub const ROWS_RANGE: (usize, usize) = (2, 4);
/// Ángulo sectorial pequeño base `β`, en radianes (≈ 60°–85°).
pub const BETA_BASE_RANGE: (f64, f64) = (1.047_197_551_196_597_6, 1.483_529_864_195_180_2);
/// Pendiente lineal de `β` por columna, en radianes.
pub const BETA_SLOPE_RANGE: (f64, f64) = (-0.06, 0.06);
/// Magnitud del ángulo diédrico zigzag conductor `ρ_zig`, en radianes (≈ 20°–74°).
pub const RHO_DRIVE_RANGE: (f64, f64) = (0.35, 1.30);
/// Altura de fila `H` y unidad de longitud global.
pub const SCALE_RANGE: (f64, f64) = (0.6, 1.8);
/// Razón ancho de columna / altura de fila.
pub const WIDTH_RATIO_RANGE: (f64, f64) = (0.7, 1.5);

/// Cota inferior del `clamp` de `β_j` (sector estrictamente positivo).
const BETA_MIN: f64 = 1.0;
/// Cota superior del `clamp` de `β_j` (aleja de `β → π/2`).
const BETA_MAX: f64 = 1.5;

/// Parámetros estructurados de una muestra de la gramática.
#[derive(Debug, Clone, PartialEq)]
pub struct GrammarParams {
    /// Columnas de paneles `C ∈ {2, 3, 4}`.
    pub n_cols_faces: usize,
    /// Filas de paneles `R ∈ {2, 3, 4}`.
    pub n_rows_faces: usize,
    /// Ángulo sectorial pequeño base `β_base`, en radianes.
    pub beta_base: f64,
    /// Pendiente lineal de `β` por columna: `β_j = β_base + (j − C/2)·beta_slope`.
    pub beta_slope: f64,
    /// Magnitud del ángulo diédrico zigzag conductor, en radianes.
    pub rho_drive: f64,
    /// Altura de fila `H`.
    pub scale: f64,
    /// Razón ancho de columna / altura de fila.
    pub width_ratio: f64,
    /// Orientación global del plegado: `+1.0` o `−1.0`.
    pub drive_sign: f64,
}

/// Errores del mapeo de la gramática.
#[derive(Debug, Error, PartialEq)]
pub enum GrammarError {
    #[error("dimensión de vector inválida: {got}, se esperaba {expected}")]
    VectorDim { got: usize, expected: usize },
    #[error("geometría degenerada: {0}")]
    Degenerate(&'static str),
}

fn normalize(x: f64, (lo, hi): (f64, f64)) -> f64 {
    ((x - lo) / (hi - lo)).clamp(0.0, 1.0)
}

fn denormalize(u: f64, (lo, hi): (f64, f64)) -> f64 {
    lo + u.clamp(0.0, 1.0) * (hi - lo)
}

fn encode_discrete(x: usize, (lo, hi): (usize, usize)) -> f64 {
    (x.saturating_sub(lo)) as f64 / (hi - lo) as f64
}

fn decode_discrete(u: f64, (lo, hi): (usize, usize)) -> usize {
    let span = (hi - lo) as f64;
    lo + (u.clamp(0.0, 1.0) * span).round() as usize
}

impl GrammarParams {
    /// Codifica los parámetros al vector normalizado `[0,1]^PARAM_DIM`.
    ///
    /// Inversa de [`GrammarParams::from_vector`] hasta epsilon de f64 en los
    /// continuos y de forma exacta en los discretos.
    pub fn to_vector(&self) -> Vec<f64> {
        vec![
            encode_discrete(self.n_cols_faces, COLS_RANGE),
            encode_discrete(self.n_rows_faces, ROWS_RANGE),
            normalize(self.beta_base, BETA_BASE_RANGE),
            normalize(self.beta_slope, BETA_SLOPE_RANGE),
            normalize(self.rho_drive, RHO_DRIVE_RANGE),
            normalize(self.scale, SCALE_RANGE),
            normalize(self.width_ratio, WIDTH_RATIO_RANGE),
            if self.drive_sign >= 0.0 { 1.0 } else { 0.0 },
        ]
    }

    /// Decodifica un vector normalizado a parámetros legales.
    ///
    /// Todo vector de `[0,1]^PARAM_DIM` decodifica a `GrammarParams` legal (los
    /// discretos se cuantizan al bin más cercano, los continuos se desnormalizan
    /// dentro de rango); solo falla si la dimensión no es [`PARAM_DIM`].
    pub fn from_vector(v: &[f64]) -> Result<Self, GrammarError> {
        if v.len() != PARAM_DIM {
            return Err(GrammarError::VectorDim {
                got: v.len(),
                expected: PARAM_DIM,
            });
        }
        Ok(Self {
            n_cols_faces: decode_discrete(v[0], COLS_RANGE),
            n_rows_faces: decode_discrete(v[1], ROWS_RANGE),
            beta_base: denormalize(v[2], BETA_BASE_RANGE),
            beta_slope: denormalize(v[3], BETA_SLOPE_RANGE),
            rho_drive: denormalize(v[4], RHO_DRIVE_RANGE),
            scale: denormalize(v[5], SCALE_RANGE),
            width_ratio: denormalize(v[6], WIDTH_RATIO_RANGE),
            drive_sign: if v[7] < 0.5 { -1.0 } else { 1.0 },
        })
    }

    /// Muestrea parámetros en los rangos crudos declarados.
    ///
    /// El RNG es Rust puro (contrato del plan: nada de Python en el hot path).
    ///
    /// La grilla se muestrea con SESGO hacia TIRAS (una única fila o columna de
    /// vértices interiores): es la región que el gate de la Fase 0 valida de
    /// forma fiable como mecanismo de 1 GDL. Una fracción menor son mallas 2D
    /// densas (ambas dimensiones ≥ 3), casi siempre inválidas por los límites del
    /// detector de 1-GDL y del cierre de lazos de `bar_hinge_solve`, pero
    /// valiosas como dataset de infactibles (ver `docs/grammar-three-units.md` §7).
    pub fn sample<R: rand::Rng>(rng: &mut R) -> Self {
        const STRIP_PROB: f64 = 0.85;
        let (n_cols_faces, n_rows_faces) = if rng.gen_bool(STRIP_PROB) {
            let len = rng.gen_range(COLS_RANGE.0..=COLS_RANGE.1);
            if rng.gen_bool(0.5) {
                (len, ROWS_RANGE.0) // tira horizontal: 1 fila interior
            } else {
                (COLS_RANGE.0, len) // tira vertical: 1 columna interior
            }
        } else {
            (rng.gen_range(3..=COLS_RANGE.1), rng.gen_range(3..=ROWS_RANGE.1))
        };
        Self {
            n_cols_faces,
            n_rows_faces,
            beta_base: rng.gen_range(BETA_BASE_RANGE.0..=BETA_BASE_RANGE.1),
            beta_slope: rng.gen_range(BETA_SLOPE_RANGE.0..=BETA_SLOPE_RANGE.1),
            rho_drive: rng.gen_range(RHO_DRIVE_RANGE.0..=RHO_DRIVE_RANGE.1),
            scale: rng.gen_range(SCALE_RANGE.0..=SCALE_RANGE.1),
            width_ratio: rng.gen_range(WIDTH_RATIO_RANGE.0..=WIDTH_RATIO_RANGE.1),
            drive_sign: if rng.gen_bool(0.5) { 1.0 } else { -1.0 },
        }
    }

    /// `β` de la columna `j`, con `clamp` a `[BETA_MIN, BETA_MAX]`.
    fn beta_at(&self, j: usize) -> f64 {
        let c = self.n_cols_faces as f64;
        (self.beta_base + (j as f64 - c / 2.0) * self.beta_slope).clamp(BETA_MIN, BETA_MAX)
    }
}

/// Asignación montaña/valle a partir del signo del target (valle positivo).
fn assignment_for(target: f64) -> CreaseAssignment {
    if target > 0.0 {
        CreaseAssignment::Valley
    } else {
        CreaseAssignment::Mountain
    }
}

/// Mapeo determinista parámetros → crease pattern (secciones 4–5 de
/// `docs/grammar-three-units.md`).
///
/// Construye una teselación Miura-ori generalizada de `(R+1)×(C+1)` vértices con
/// altura de fila uniforme (`scale`), zigzag de amplitud por columna
/// `s_j = H / tan(β_j)` y `target_fold_angle` derivados de la relación cerrada
/// del vértice grado 4. La construcción garantiza Kawasaki en todo vértice
/// interior; la plegabilidad rígida y la ausencia de colisiones las decide el
/// validador de la Fase 0.
pub fn expand(params: &GrammarParams) -> Result<CreasePattern, GrammarError> {
    let c = params.n_cols_faces;
    let r = params.n_rows_faces;
    if c < 1 || r < 1 {
        return Err(GrammarError::Degenerate("grilla vacía"));
    }
    let h = params.scale;
    let w = params.width_ratio * h;
    if !h.is_finite() || !w.is_finite() || h <= 0.0 || w <= 0.0 {
        return Err(GrammarError::Degenerate("escala o ancho no positivos"));
    }
    let sign = if params.drive_sign >= 0.0 { 1.0 } else { -1.0 };

    let n_rows = r + 1;
    let n_cols = c + 1;
    let vid = |i: usize, j: usize| i * n_cols + j;

    // --- Vértices: pos(i,j) = (X_j + (i mod 2)·s_j, i·H) ---
    let mut vertices = Vec::with_capacity(n_rows * n_cols);
    for i in 0..n_rows {
        for j in 0..n_cols {
            let s_j = h / params.beta_at(j).tan();
            let x = (j as f64) * w + ((i % 2) as f64) * s_j;
            let y = (i as f64) * h;
            let is_boundary = i == 0 || i == r || j == 0 || j == c;
            if !x.is_finite() || !y.is_finite() {
                return Err(GrammarError::Degenerate("posición no finita"));
            }
            vertices.push(Vertex {
                position: Point2::new(x, y),
                is_boundary,
            });
        }
    }

    // --- Creases ---
    let mut creases = Vec::new();

    // Horizontales (líneas colineales). Bordes en filas 0 y R; pliegues en el
    // interior con signo alternante (−1)^j y magnitud de la relación cerrada.
    for i in 0..n_rows {
        for j in 0..c {
            let v0 = vid(i, j);
            let v1 = vid(i, j + 1);
            if i == 0 || i == r {
                creases.push(Crease {
                    v0,
                    v1,
                    assignment: CreaseAssignment::Border,
                    target_fold_angle: 0.0,
                });
            } else {
                let mag = collinear_from_zigzag(params.beta_at(j), params.rho_drive).abs();
                let sigma = if j % 2 == 0 { 1.0 } else { -1.0 };
                let target = sigma * sign * mag;
                creases.push(Crease {
                    v0,
                    v1,
                    assignment: assignment_for(target),
                    target_fold_angle: target,
                });
            }
        }
    }

    // Verticales (columnas zigzag). Bordes en columnas 0 y C; pliegues zigzag en
    // el interior, todos del mismo signo (par zigzag = mismo tipo).
    for i in 0..r {
        for j in 0..n_cols {
            let v0 = vid(i, j);
            let v1 = vid(i + 1, j);
            if j == 0 || j == c {
                creases.push(Crease {
                    v0,
                    v1,
                    assignment: CreaseAssignment::Border,
                    target_fold_angle: 0.0,
                });
            } else {
                let target = -params.rho_drive * sign;
                creases.push(Crease {
                    v0,
                    v1,
                    assignment: assignment_for(target),
                    target_fold_angle: target,
                });
            }
        }
    }

    // --- Caras: cuadriláteros CCW ---
    let mut faces = Vec::with_capacity(r * c);
    for i in 0..r {
        for j in 0..c {
            faces.push(Face {
                vertices: vec![vid(i, j), vid(i, j + 1), vid(i + 1, j + 1), vid(i + 1, j)],
            });
        }
    }

    Ok(CreasePattern {
        vertices,
        creases,
        faces,
    })
}
