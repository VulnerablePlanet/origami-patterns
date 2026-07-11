//! Orquestador de validación: ÚNICO punto de entrada del pipeline de IA.
//!
//! Orden: Kawasaki → Maekawa → bar_hinge_solve → Möller sobre cada frame.
//! Falla rápido pero devuelve informe completo para persistir en PostgreSQL:
//! los CPs inválidos también tienen valor como dataset futuro.

use crate::bar_hinge::{bar_hinge_solve, BarHingeConfig};
use crate::collision::{moller_intersect, IntersectResult, Triangle3};
use crate::cp::{CreasePattern, Face, VertexId};
use crate::fold_state::FoldFrame;
use crate::kawasaki::{kawasaki_check, KawasakiViolation};
use crate::maekawa::{maekawa_check, MaekawaViolation};

#[derive(Debug, Clone)]
pub struct ValidationConfig {
    pub kawasaki_tolerance: f64,
    /// Ver ADR-0001: si es false, una violación de Maekawa es Warning (los CPs
    /// rígidos no planos del MVP no requieren plegado plano); si es true, es
    /// fallo duro.
    pub strict_flat_foldability: bool,
    pub collision_epsilon: f64,
    pub bar_hinge: BarHingeConfig,
}

impl Default for ValidationConfig {
    fn default() -> Self {
        Self {
            kawasaki_tolerance: 1e-9,
            strict_flat_foldability: false,
            collision_epsilon: 1e-9,
            bar_hinge: BarHingeConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageStatus {
    Passed,
    Failed,
    Warning,
    /// Etapa no ejecutada porque una anterior falló.
    Skipped,
}

#[derive(Debug)]
pub struct ValidationReport {
    pub kawasaki: StageStatus,
    pub kawasaki_violations: Vec<KawasakiViolation>,
    pub maekawa: StageStatus,
    pub maekawa_violations: Vec<MaekawaViolation>,
    pub rigid_foldability: StageStatus,
    pub collision_free: StageStatus,
    /// true solo si todas las etapas obligatorias pasan. Un CP con
    /// `is_valid == false` NUNCA se muestra al usuario.
    pub is_valid: bool,
}

/// Encadena los cuatro validadores respetando `ValidationConfig` y el ADR-0001.
///
/// Semántica de estados:
/// - Un fallo DURO corta el pipeline: las etapas posteriores quedan `Skipped`
///   (el informe se devuelve completo igualmente, para persistirlo).
/// - Maekawa con `strict_flat_foldability == false` (default del MVP) reporta
///   `Warning` ante violaciones y NO corta el pipeline ni invalida el CP
///   (ADR-0001: Maekawa solo es condición necesaria de plegado PLANO). Con
///   `true` es fallo duro como cualquier otra etapa.
/// - `is_valid` exige `Passed` en Kawasaki, rigid-foldability y colisiones;
///   en Maekawa admite `Passed` o `Warning`.
pub fn validate_crease_pattern(
    cp: &CreasePattern,
    config: &ValidationConfig,
) -> ValidationReport {
    // Etapa 1: Kawasaki (fallo duro SIEMPRE, ver ADR-0001).
    let (kawasaki, kawasaki_violations) =
        match kawasaki_check(cp, config.kawasaki_tolerance) {
            Ok(()) => (StageStatus::Passed, Vec::new()),
            Err(v) => (StageStatus::Failed, v),
        };
    if kawasaki == StageStatus::Failed {
        return ValidationReport {
            kawasaki,
            kawasaki_violations,
            maekawa: StageStatus::Skipped,
            maekawa_violations: Vec::new(),
            rigid_foldability: StageStatus::Skipped,
            collision_free: StageStatus::Skipped,
            is_valid: false,
        };
    }

    // Etapa 2: Maekawa (Warning o fallo duro según ADR-0001).
    let (maekawa, maekawa_violations) = match maekawa_check(cp) {
        Ok(()) => (StageStatus::Passed, Vec::new()),
        Err(v) if config.strict_flat_foldability => (StageStatus::Failed, v),
        // El informe persiste las violaciones aunque sean Warning (ADR-0001:
        // valor como dataset).
        Err(v) => (StageStatus::Warning, v),
    };
    if maekawa == StageStatus::Failed {
        return ValidationReport {
            kawasaki,
            kawasaki_violations,
            maekawa,
            maekawa_violations,
            rigid_foldability: StageStatus::Skipped,
            collision_free: StageStatus::Skipped,
            is_valid: false,
        };
    }

    // Etapa 3: plegabilidad rígida (barra-bisagra). Fallo duro SIEMPRE.
    let trajectory = match bar_hinge_solve(cp, &config.bar_hinge) {
        Ok(t) => t,
        Err(_) => {
            return ValidationReport {
                kawasaki,
                kawasaki_violations,
                maekawa,
                maekawa_violations,
                rigid_foldability: StageStatus::Failed,
                collision_free: StageStatus::Skipped,
                is_valid: false,
            };
        }
    };

    // Etapa 4: Möller sobre cada frame de la trayectoria (las colisiones
    // intermedias invalidan aunque el estado final sea limpio). Fallo duro.
    let penetration = trajectory
        .frames
        .iter()
        .any(|frame| frame_has_penetration(cp, frame, config.collision_epsilon));
    let collision_free = if penetration {
        StageStatus::Failed
    } else {
        StageStatus::Passed
    };

    // Un Warning de Maekawa NO invalida (ADR-0001).
    let is_valid = collision_free == StageStatus::Passed;

    ValidationReport {
        kawasaki,
        kawasaki_violations,
        maekawa,
        maekawa_violations,
        rigid_foldability: StageStatus::Passed,
        collision_free,
        is_valid,
    }
}

/// Busca penetración entre paneles NO adyacentes en un frame.
///
/// Adyacencia a nivel de CARA: dos caras que comparten al menos un vértice
/// tienen contacto legítimo (bisagra o esquina común) y se excluyen del test;
/// entre ellas Möller reportaría `Touching` (legal), pero excluirlas aguas
/// arriba evita falsos positivos numéricos en la propia bisagra.
fn frame_has_penetration(cp: &CreasePattern, frame: &FoldFrame, epsilon: f64) -> bool {
    let triangulations: Vec<Vec<[VertexId; 3]>> =
        cp.faces.iter().map(fan_triangulate).collect();
    for i in 0..cp.faces.len() {
        for j in (i + 1)..cp.faces.len() {
            if faces_share_vertex(&cp.faces[i], &cp.faces[j]) {
                continue;
            }
            for ta in &triangulations[i] {
                let t0 = triangle_at_frame(ta, frame);
                for tb in &triangulations[j] {
                    let t1 = triangle_at_frame(tb, frame);
                    if moller_intersect(&t0, &t1, epsilon) == IntersectResult::Penetrating
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Triangulación en abanico de una cara CCW.
///
/// No hay helper público de triangulación en el engine (la de barra-bisagra es
/// interna a ese módulo), así que se triangula aquí. Válido porque las caras
/// del formato son polígonos simples CCW y las del MVP son convexas (quads del
/// Miura); si en fases futuras aparecen caras cóncavas habrá que promover un
/// helper común (ear clipping) a `cp.rs`.
fn fan_triangulate(face: &Face) -> Vec<[VertexId; 3]> {
    let v = &face.vertices;
    (1..v.len().saturating_sub(1))
        .map(|i| [v[0], v[i], v[i + 1]])
        .collect()
}

fn faces_share_vertex(a: &Face, b: &Face) -> bool {
    a.vertices.iter().any(|v| b.vertices.contains(v))
}

fn triangle_at_frame(tri: &[VertexId; 3], frame: &FoldFrame) -> Triangle3 {
    [
        frame.positions[tri[0]],
        frame.positions[tri[1]],
        frame.positions[tri[2]],
    ]
}
