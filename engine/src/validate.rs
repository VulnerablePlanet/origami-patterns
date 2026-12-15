//! Orquestador de validación: ÚNICO punto de entrada del pipeline de IA.
//!
//! Orden: Kawasaki → Maekawa → plano-plegabilidad LOCAL → bar_hinge_solve →
//! Möller sobre cada frame. Falla rápido pero devuelve informe completo para
//! persistir en PostgreSQL: los CPs inválidos también tienen valor como dataset
//! futuro.

use crate::bar_hinge::{
    rigid_blocking_vertices, solve_core, BarHingeConfig, FoldTrajectory, Go, RigidFoldError,
    SolverRoute,
};
use crate::collision::{moller_intersect, IntersectResult, Triangle3};
use crate::cp::{CreasePattern, Face, VertexId};
use crate::flat_fold::{local_flat_foldability_check, FlatFoldViolation};
use crate::fold_state::FoldFrame;
use crate::kawasaki::{kawasaki_check, KawasakiViolation};
use crate::maekawa::{maekawa_check, MaekawaViolation};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub struct ValidationConfig {
    pub kawasaki_tolerance: f64,
    /// Gobierna las DOS etapas que solo hablan de plegado PLANO: Maekawa y
    /// plano-plegabilidad local. Ver ADR-0001: si es false, sus violaciones son
    /// Warning (los CPs rígidos no planos del MVP no requieren plegado plano);
    /// si es true, son fallo duro.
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StageStatus {
    Passed,
    Failed,
    Warning,
    /// Etapa no ejecutada porque una anterior falló.
    Skipped,
}

/// Un vértice interior que deja el papel rígido: lo que hace localizable el
/// aviso de 0 GDL en el lienzo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RigidBlocker {
    pub vertex: VertexId,
    /// Posición en el papel sin plegar (x, y).
    pub position: (f64, f64),
    /// Cuántos pliegues reales (montaña/valle) concurren: 2 o 3.
    pub degree: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationReport {
    pub kawasaki: StageStatus,
    pub kawasaki_violations: Vec<KawasakiViolation>,
    pub maekawa: StageStatus,
    pub maekawa_violations: Vec<MaekawaViolation>,
    /// Plano-plegabilidad LOCAL, vértice a vértice
    /// (`engine::flat_fold::local_flat_foldability_check`): Kawasaki,
    /// Big-Little-Big y la recursión de crimp sobre la asignación M/V ACTUAL.
    ///
    /// El nombre dice LOCAL porque eso es lo que certifica: `Passed` significa
    /// "todos los vértices interiores pliegan plano POR SEPARADO", jamás "el
    /// patrón pliega plano" (eso es NP-hard; ver el doc de `flat_fold`).
    /// Estrictamente más fuerte que `maekawa`: hay vértices que pasan Kawasaki
    /// y Maekawa y no pliegan plano.
    pub local_flat_foldability: StageStatus,
    pub flat_fold_violations: Vec<FlatFoldViolation>,
    pub rigid_foldability: StageStatus,
    /// Grados de libertad del mecanismo, cuando la etapa 4 llegó a medirlos.
    ///
    /// `None` = ni se midió (una etapa anterior cortó, o `bar_hinge_solve`
    /// falló ANTES del conteo: grafo de caras desconexo, corte en vértice
    /// interior, patrón sin creases plegables...).
    ///
    /// Existe para que quien rechaza pueda decir POR QUÉ, que es una cosa
    /// distinta en cada extremo: `Some(0)` es un papel RÍGIDO (el caso típico:
    /// un vértice interior donde concurren 3 creases no gira, sean cuales sean
    /// sus ángulos) y `Some(n>1)` es un mecanismo con una FAMILIA de formas
    /// plegadas en vez de una. Sin este dato el cliente solo podía adivinar, y
    /// adivinaba mal — le echaba la culpa a la malla densa siempre.
    pub rigid_dof: Option<usize>,
    /// DÓNDE está el bloqueo cuando `rigid_dof == Some(0)`: los vértices
    /// interiores rígidos por geometría local (ver
    /// [`rigid_blocking_vertices`]). Vacío en cualquier otro caso, y también si
    /// el bloqueo no es local: mejor no señalar nada que señalar un sitio falso.
    pub rigid_blockers: Vec<RigidBlocker>,
    /// `true` si el solver rígido NO pudo comprobar el patrón porque es demasiado grande
    /// ([`RigidFoldError::TooLargeToCheck`]). Entonces `rigid_foldability` es `Failed` (no hay
    /// certificado) pero `rigid_dof` es `None` y `rigid_blockers` está vacío: no se midió nada, y
    /// el informe no puede decir que el papel sea rígido ni que tenga 0 GDL.
    pub rigid_too_large: bool,
    pub collision_free: StageStatus,
    /// true solo si todas las etapas obligatorias pasan. Un CP con
    /// `is_valid == false` NUNCA se muestra al usuario.
    pub is_valid: bool,
}

/// Encadena los cinco validadores respetando `ValidationConfig` y el ADR-0001.
///
/// Semántica de estados:
/// - Un fallo DURO corta el pipeline: las etapas posteriores quedan `Skipped`
///   (el informe se devuelve completo igualmente, para persistirlo).
/// - Kawasaki, Maekawa y plano-plegabilidad local con
///   `strict_flat_foldability == false` (default del MVP) reportan `Warning`
///   ante violaciones y NO cortan el pipeline ni invalidan el CP (ADR-0001: las
///   TRES son condiciones de plegado PLANO, y este proyecto pide plegado
///   RÍGIDO). Con `true` son fallo duro como cualquier otra etapa.
/// - `is_valid` exige `Passed` en rigid-foldability y colisiones; en las tres
///   condiciones de aplanado admite `Passed` o `Warning`.
///
/// Por qué `local_flat_foldability` va DESPUÉS de Maekawa aunque lo subsume:
/// las dos etapas se reportan por separado porque el informe se persiste como
/// dataset, y "falla Maekawa" (cuenta de M/V) y "pasa Maekawa pero no pliega
/// plano" (Big-Little-Big o crimp) son señales distintas para el pipeline
/// generativo. Un CP que viola Maekawa viola también la etapa local; el informe
/// lo dice dos veces a propósito.
pub fn validate_crease_pattern(cp: &CreasePattern, config: &ValidationConfig) -> ValidationReport {
    validate_and_solve(cp, config).report
}

/// El informe de validación MÁS lo que contestó el solver rígido.
#[derive(Debug)]
pub struct Validated {
    pub report: ValidationReport,
    /// La respuesta de `bar_hinge_solve` en la etapa 4, TAL CUAL: la
    /// trayectoria si la hubo (con el GDL que sea) o el error. `None` si una
    /// etapa anterior cortó y el solver no llegó a correr.
    pub rigid: Option<Result<FoldTrajectory, RigidFoldError>>,
}

/// [`validate_crease_pattern`] sin TIRAR la respuesta del solver rígido.
///
/// Esa respuesta es lo caro de validar —medido con un patrón de la comunidad de
/// 886 creases: 105 s en release para concluir «0 GDL»—, y quien valida suele
/// necesitarla justo después: la trayectoria para cargar el modelo 3D, o el
/// error para saber que por el camino rígido no hay nada que buscar. Tirarla
/// obligaba a calcularla otra vez.
pub fn validate_and_solve(cp: &CreasePattern, config: &ValidationConfig) -> Validated {
    validate_core(cp, config, &Go::always())
}

/// [`validate_and_solve`] con un gancho de cancelación: `keep_going` se consulta en cada pieza
/// cara del solver rígido (ver [`crate::bar_hinge::bar_hinge_solve_with`]) y antes de cada
/// fotograma de Möller. Si dice `false`, devuelve `None` en cuanto acaba la pieza en curso. Con
/// `|| true` da EXACTAMENTE lo de [`validate_and_solve`].
pub fn validate_and_solve_with(
    cp: &CreasePattern,
    config: &ValidationConfig,
    keep_going: &dyn Fn() -> bool,
) -> Option<Validated> {
    let go = Go::new(keep_going);
    let validated = validate_core(cp, config, &go);
    (!go.cancelled()).then_some(validated)
}

fn validate_core(cp: &CreasePattern, config: &ValidationConfig, go: &Go) -> Validated {
    // Etapa 1: Kawasaki (Warning o fallo duro según `strict_flat_foldability`,
    // igual que Maekawa y por la MISMA razón).
    //
    // # Por qué dejó de ser fallo duro
    //
    // Porque vetaba patrones que pliegan perfectamente. Kawasaki es la condición
    // para que un vértice se APLANE, y este proyecto pide plegado RÍGIDO — que
    // es justo el argumento con el que el ADR-0001 ya había degradado a Maekawa
    // y a la plano-plegabilidad local. Kawasaki se quedó en fallo duro por
    // inercia, no por otro motivo.
    //
    // Medido sobre un vértice de grado 4 al que se le desvía un rayo para
    // romper Kawasaki a propósito:
    //
    //   desvío 0°   cumple   PLIEGA dof=1   deformación 0.01 %
    //   desvío 5°   VIOLA    PLIEGA dof=1   deformación 0.00 %
    //   desvío 15°  VIOLA    PLIEGA dof=1   deformación 0.00 %
    //   desvío 30°  VIOLA    PLIEGA dof=1   deformación 0.00 %
    //
    // Trayectoria rígida certificada de un grado de libertad y CERO deformación
    // del papel, rechazadas por incumplir una condición que habla de otra cosa.
    // Y no es un caso rebuscado: los patrones de origami complejo violan
    // Kawasaki continuamente, porque casi ninguno se aplana del todo.
    let (kawasaki, kawasaki_violations) = match kawasaki_check(cp, config.kawasaki_tolerance) {
        Ok(()) => (StageStatus::Passed, Vec::new()),
        Err(v) if config.strict_flat_foldability => (StageStatus::Failed, v),
        Err(v) => (StageStatus::Warning, v),
    };
    if kawasaki == StageStatus::Failed {
        let report = ValidationReport {
            kawasaki,
            kawasaki_violations,
            maekawa: StageStatus::Skipped,
            maekawa_violations: Vec::new(),
            local_flat_foldability: StageStatus::Skipped,
            flat_fold_violations: Vec::new(),
            rigid_foldability: StageStatus::Skipped,
            rigid_dof: None,
            rigid_blockers: Vec::new(),
            rigid_too_large: false,
            collision_free: StageStatus::Skipped,
            is_valid: false,
        };
        return Validated { report, rigid: None };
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
        let report = ValidationReport {
            kawasaki,
            kawasaki_violations,
            maekawa,
            maekawa_violations,
            local_flat_foldability: StageStatus::Skipped,
            flat_fold_violations: Vec::new(),
            rigid_foldability: StageStatus::Skipped,
            rigid_dof: None,
            rigid_blockers: Vec::new(),
            rigid_too_large: false,
            collision_free: StageStatus::Skipped,
            is_valid: false,
        };
        return Validated { report, rigid: None };
    }

    // Etapa 3: plano-plegabilidad LOCAL (Warning o fallo duro según ADR-0001,
    // igual que Maekawa: las dos hablan solo de plegado PLANO). Usa la misma
    // tolerancia angular que Kawasaki porque decide sobre los mismos sectores.
    let (local_flat_foldability, flat_fold_violations) =
        match local_flat_foldability_check(cp, config.kawasaki_tolerance) {
            Ok(()) => (StageStatus::Passed, Vec::new()),
            Err(v) if config.strict_flat_foldability => (StageStatus::Failed, v),
            Err(v) => (StageStatus::Warning, v),
        };
    if local_flat_foldability == StageStatus::Failed {
        let report = ValidationReport {
            kawasaki,
            kawasaki_violations,
            maekawa,
            maekawa_violations,
            local_flat_foldability,
            flat_fold_violations,
            rigid_foldability: StageStatus::Skipped,
            rigid_dof: None,
            rigid_blockers: Vec::new(),
            rigid_too_large: false,
            collision_free: StageStatus::Skipped,
            is_valid: false,
        };
        return Validated { report, rigid: None };
    }

    // Etapa 4: plegabilidad rígida (barra-bisagra). Fallo duro SIEMPRE.
    //
    // Se exige UN grado de libertad, y hay que exigirlo aquí explícitamente:
    // `bar_hinge_solve` sabe conducir mecanismos de varios GDL desde que existe
    // `multi_dof_trajectory`, así que ya no lo rechaza por su cuenta. La
    // capacidad de PLEGARLOS y el criterio de VALIDEZ son cosas distintas: un
    // patrón con varios grados de libertad no tiene una forma plegada, tiene una
    // familia, y presentarla como «la» trayectoria sería exactamente la mentira
    // que esta etapa existe para evitar.
    let resultado = solve_core(cp, &config.bar_hinge, SolverRoute::Auto, go);
    // El GDL medido se guarda en el informe para que el rechazo pueda NOMBRAR
    // la causa; ver el doc de `ValidationReport::rigid_dof`.
    let dof = match &resultado {
        Ok(t) => Some(t.dof),
        Err(RigidFoldError::NotSingleDof { detected }) => Some(*detected),
        Err(_) => None,
    };
    // Solo con 0 GDL tiene sentido preguntar DÓNDE.
    let rigid_blockers = if dof == Some(0) { blockers_of(cp) } else { Vec::new() };
    let trajectory = match &resultado {
        Ok(t) if t.dof == 1 => t,
        _ => {
            let report = ValidationReport {
                kawasaki,
                kawasaki_violations,
                maekawa,
                maekawa_violations,
                local_flat_foldability,
                flat_fold_violations,
                rigid_foldability: StageStatus::Failed,
                rigid_dof: dof,
                rigid_blockers,
                rigid_too_large: matches!(&resultado, Err(RigidFoldError::TooLargeToCheck { .. })),
                collision_free: StageStatus::Skipped,
                is_valid: false,
            };
            return Validated { report, rigid: Some(resultado) };
        }
    };

    // Etapa 5: Möller sobre cada frame de la trayectoria (las colisiones
    // intermedias invalidan aunque el estado final sea limpio). Fallo duro.
    //
    // Un fotograma es una pieza cara en un patrón grande (todos los pares de caras): el gancho de
    // cancelación se consulta antes de cada uno y, dentro, antes de cada cara.
    let penetration = trajectory
        .frames
        .iter()
        .any(|frame| go.ok() && frame_has_penetration(cp, frame, config.collision_epsilon, go));
    let collision_free = if penetration { StageStatus::Failed } else { StageStatus::Passed };

    // Un Warning de Maekawa o de plano-plegabilidad local NO invalida
    // (ADR-0001).
    let is_valid = collision_free == StageStatus::Passed;

    let report = ValidationReport {
        kawasaki,
        kawasaki_violations,
        maekawa,
        maekawa_violations,
        local_flat_foldability,
        flat_fold_violations,
        rigid_foldability: StageStatus::Passed,
        rigid_dof: Some(1),
        rigid_blockers: Vec::new(),
        rigid_too_large: false,
        collision_free,
        is_valid,
    };
    Validated { report, rigid: Some(resultado) }
}

/// Los vértices rígidos de `cp` con su posición y grado, para el informe.
fn blockers_of(cp: &CreasePattern) -> Vec<RigidBlocker> {
    rigid_blocking_vertices(cp)
        .into_iter()
        .map(|v| {
            let p = cp.vertices[v].position;
            let degree = cp
                .creases
                .iter()
                .filter(|c| c.assignment.is_fold() && (c.v0 == v || c.v1 == v))
                .count();
            RigidBlocker { vertex: v, position: (p.x, p.y), degree }
        })
        .collect()
}

/// Busca penetración entre paneles NO adyacentes en un frame.
///
/// Adyacencia a nivel de CARA: dos caras que comparten al menos un vértice
/// tienen contacto legítimo (bisagra o esquina común) y se excluyen del test;
/// entre ellas Möller reportaría `Touching` (legal), pero excluirlas aguas
/// arriba evita falsos positivos numéricos en la propia bisagra.
fn frame_has_penetration(cp: &CreasePattern, frame: &FoldFrame, epsilon: f64, go: &Go) -> bool {
    let triangulations: Vec<Vec<[VertexId; 3]>> = cp.faces.iter().map(fan_triangulate).collect();
    for i in 0..cp.faces.len() {
        if !go.ok() {
            // Cancelado: el resultado se tira, no importa lo que devuelva.
            return false;
        }
        for j in (i + 1)..cp.faces.len() {
            if faces_share_vertex(&cp.faces[i], &cp.faces[j]) {
                continue;
            }
            for ta in &triangulations[i] {
                let t0 = triangle_at_frame(ta, frame);
                for tb in &triangulations[j] {
                    let t1 = triangle_at_frame(tb, frame);
                    if moller_intersect(&t0, &t1, epsilon) == IntersectResult::Penetrating {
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
    (1..v.len().saturating_sub(1)).map(|i| [v[0], v[i], v[i + 1]]).collect()
}

fn faces_share_vertex(a: &Face, b: &Face) -> bool {
    a.vertices.iter().any(|v| b.vertices.contains(v))
}

fn triangle_at_frame(tri: &[VertexId; 3], frame: &FoldFrame) -> Triangle3 {
    [frame.positions[tri[0]], frame.positions[tri[1]], frame.positions[tri[2]]]
}
