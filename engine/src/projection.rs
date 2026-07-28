//! Proyección de movimientos de usuario al subespacio de configuraciones
//! válidas (constraint-based dragging, precondición 2.0 de la Fase 2, ver #3).
//!
//! PRINCIPIO DE DISEÑO NO NEGOCIABLE: el arrastre de mouse NUNCA mueve un
//! vértice libremente en 3D. El delta deseado se proyecta, vía mínimos
//! cuadrados sobre el Jacobiano de cierre de lazos, a la configuración de
//! ángulos diédricos más cercana que siga siendo geométricamente válida.

use crate::bar_hinge::{constraint_jacobian, constraints, least_squares_step, reconstruct_positions};
use crate::collision::{moller_intersect, IntersectResult};
use crate::cp::{CreasePattern, FaceId, VertexId};
use crate::fold_state::FoldState;
use nalgebra::{DMatrix, DVector, Matrix3, Point3, Vector3};
use thiserror::Error;

// ---------------------------------------------------------------------------
// Constantes numéricas
// ---------------------------------------------------------------------------

/// Amplitud de la semilla ligeramente plegada. El estado plano es un punto de
/// bifurcación con Jacobiano singular y núcleo CONTAMINADO por el modo de
/// pliegue simple (lección de BUG-001, ver `bar_hinge`). Cerca del plano el
/// núcleo se mide en esta semilla proyectada a la variedad, no en el plano.
const SEED_FOLD: f64 = 0.1;
/// Umbral de valor singular para decidir el rango del Jacobiano de restricciones.
const RANK_TOL: f64 = 1e-6;
/// Paso angular de las diferencias finitas centrales del Jacobiano de posición.
const FD_EPS_ANGLE: f64 = 1e-6;
/// Máximo de iteraciones de Newton en la reproyección a la variedad.
const NEWTON_MAX_ITERS: usize = 60;
/// Por debajo de esta fracción del delta deseado, el movimiento se considera
/// infactible (delta ortogonal al subespacio factible): identidad exacta y
/// `achieved_ratio ≈ 0`. Evita micro-desplazamientos numéricos del estado.
const RATIO_FEASIBLE_EPS: f64 = 1e-6;
/// Pasos de bisección para afinar el frenado (colisión / delta alcanzado).
const BRAKE_BISECTION_STEPS: usize = 48;
/// Incremento angular máximo por paso de continuación (rad). Suficientemente
/// pequeño para que Newton reproyecte dentro de la cuenca de la identidad.
const MARCH_STEP: f64 = 0.05;
/// Tope de pasos de continuación (cubre un rango angular amplio del mecanismo).
const MAX_MARCH_STEPS: usize = 160;
/// Error relativo de longitud de barra admitido para considerar VÁLIDO un estado
/// reconstruido (por encima, la holonomía dejó de cerrar de verdad).
const LENGTH_VALID_TOL: f64 = 1e-9;

#[derive(Debug, Clone)]
pub struct DragRequest {
    /// Vértice arrastrado por el usuario.
    pub vertex: VertexId,
    /// Desplazamiento 3D deseado (coordenadas del mundo).
    pub desired_delta: Vector3<f64>,
}

#[derive(Debug, Clone)]
pub struct ProjectionConfig {
    /// Distancia a la que empieza el frenado suave por proximidad de colisión.
    pub collision_soft_margin: f64,
    /// Tolerancia del residuo de cierre de lazos tras la proyección.
    pub loop_residual_tolerance: f64,
}

impl Default for ProjectionConfig {
    fn default() -> Self {
        Self {
            collision_soft_margin: 1e-2,
            loop_residual_tolerance: 1e-9,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CollisionWarning {
    /// Caras involucradas en la colisión inminente (para resaltado en la UI).
    pub faces: (FaceId, FaceId),
    /// Distancia restante hasta el contacto.
    pub distance: f64,
}

#[derive(Debug, Clone)]
pub struct ProjectionResult {
    /// Nuevo estado, garantizado válido (cierre de lazos + longitudes de barra).
    pub state: FoldState,
    /// Norma del residuo de cierre de lazos tras la proyección.
    pub loop_residual: f64,
    /// Fracción del delta deseado efectivamente lograda, en [0, 1]
    /// (< 1 cuando hay frenado suave o el delta es infactible).
    pub achieved_ratio: f64,
    /// Presente si el movimiento fue frenado por colisión inminente (Möller).
    pub collision_warning: Option<CollisionWarning>,
}

#[derive(Debug, Error)]
pub enum ProjectionError {
    #[error("estado de partida inválido: residuo de lazo {residual}")]
    InvalidStartState { residual: f64 },
    #[error("Jacobiano singular; no hay dirección factible")]
    SingularJacobian,
}

/// Proyecta el movimiento deseado al subespacio factible del mecanismo.
///
/// Algoritmo (Fase 2.0, sobre las piezas de bar_hinge de Fase 0):
/// 1. Valida el estado de partida (residuo de lazo ≤ tolerancia).
/// 2. Núcleo de J (direcciones de plegado factibles) vía SVD del Jacobiano de
///    cierre de lazos. Cerca del plano —punto de bifurcación singular— el núcleo
///    se mide en una semilla ligeramente plegada y proyectada a la variedad
///    (lección de BUG-001), aislando el modo de mecanismo real.
/// 3. Jacobiano de posición del vértice arrastrado por diferencias finitas
///    centrales sobre `reconstruct_positions`, en un gauge de mejor ajuste
///    (Kabsch) respecto al estado de partida —imprescindible porque el vértice
///    interior del Miura pertenece a todas las caras y en el gauge crudo nunca
///    se movería—. Mínimos cuadrados: δθ que mejor aproxima `desired_delta`.
/// 4. Avance por continuación (predictor-corrector) a lo largo de la dirección
///    factible, con reproyección de Newton en caliente a la variedad exacta.
/// 5. Barrido de colisiones (Möller + distancia triángulo-triángulo) con frenado
///    SUAVE dentro de `collision_soft_margin`: nunca atraviesa paneles.
/// 6. Un delta ortogonal al subespacio factible ⇒ `achieved_ratio ≈ 0` e
///    identidad exacta; un delta cero ⇒ identidad.
///
/// El contrato de tests vive en `tests/projection_test.rs`.
pub fn project_to_valid_configuration(
    cp: &CreasePattern,
    current: &FoldState,
    drag: &DragRequest,
    config: &ProjectionConfig,
) -> Result<ProjectionResult, ProjectionError> {
    let interior: Vec<VertexId> = cp.interior_vertices().collect();
    let fold_creases: Vec<usize> = cp
        .creases
        .iter()
        .enumerate()
        .filter(|(_, c)| c.assignment.is_fold())
        .map(|(i, _)| i)
        .collect();
    let angles0 = current.fold_angles.clone();

    // 1. Validar el estado de partida: debe estar ya sobre la variedad.
    let start_residual = constraints(cp, &interior, &angles0).norm();
    if start_residual > config.loop_residual_tolerance {
        return Err(ProjectionError::InvalidStartState { residual: start_residual });
    }

    // Referencia de gauge: posiciones del estado de partida. El desplazamiento
    // del vértice arrastrado se mide SIEMPRE tras alinear rígidamente (Kabsch) el
    // estado candidato con esta referencia. Es imprescindible: `reconstruct_positions`
    // ancla la cara 0, y en el fixture Miura el vértice interior pertenece a TODAS
    // las caras, por lo que en el gauge crudo nunca se movería. El gauge de mejor
    // ajuste reparte el movimiento rígido y deja que el vértice arrastrado avance.
    let pos0 = reconstruct_positions(cp, &angles0);
    let anchor = &pos0[drag.vertex];

    let desired = drag.desired_delta;
    let desired_norm2 = desired.norm_squared();

    // 5. Idempotencia: delta cero sobre un estado válido ⇒ identidad exacta.
    if desired_norm2 == 0.0 {
        return Ok(ProjectionResult {
            state: current.clone(),
            loop_residual: start_residual,
            achieved_ratio: 0.0,
            collision_warning: None,
        });
    }

    // 2. Direcciones factibles δθ (núcleo del Jacobiano de cierre de lazos).
    let kernel = feasible_kernel(cp, &interior, &fold_creases, &angles0);
    if kernel.is_empty() {
        return Err(ProjectionError::SingularJacobian);
    }

    // 3. Jacobiano de posición del vértice arrastrado respecto a cada modo del
    //    núcleo (diferencias finitas centrales sobre `reconstruct_positions`,
    //    alineadas al gauge de referencia). Columnas: ∂pos(vértice)/∂(modo).
    let m = kernel.len();
    let mut pmat = DMatrix::zeros(3, m);
    for (col, mode) in kernel.iter().enumerate() {
        let mut plus = angles0.clone();
        let mut minus = angles0.clone();
        for (idx, &c) in fold_creases.iter().enumerate() {
            plus[c] += FD_EPS_ANGLE * mode[idx];
            minus[c] -= FD_EPS_ANGLE * mode[idx];
        }
        let pp = aligned_vertex(cp, &plus, &pos0, drag.vertex);
        let pm = aligned_vertex(cp, &minus, &pos0, drag.vertex);
        let dp = (pp - pm) / (2.0 * FD_EPS_ANGLE);
        pmat[(0, col)] = dp.x;
        pmat[(1, col)] = dp.y;
        pmat[(2, col)] = dp.z;
    }

    // Mínimos cuadrados: coeficientes c que mejor aproximan el delta deseado
    // dentro del subespacio factible (c = P⁺·desired). La predicción P·c es la
    // proyección ortogonal de `desired` sobre el rango de P.
    let desired_vec = DVector::from_row_slice(&[desired.x, desired.y, desired.z]);
    let c = least_squares_solve(&pmat, &desired_vec);
    let pred = &pmat * &c;
    // cos²θ entre el delta deseado y su mejor aproximación factible.
    let ratio_lin = (pred.dot(&desired_vec) / desired_norm2).clamp(0.0, 1.0);

    // 6. Delta esencialmente ortogonal al subespacio factible ⇒ identidad exacta
    //    y ratio ≈ 0. El vértice NUNCA se mueve libremente en 3D.
    if ratio_lin < RATIO_FEASIBLE_EPS {
        return Ok(ProjectionResult {
            state: current.clone(),
            loop_residual: start_residual,
            achieved_ratio: 0.0,
            collision_warning: None,
        });
    }

    // Paso angular completo (sin frenar): angles0 + Σ c_i · modo_i.
    let mut full_step = vec![0.0; cp.creases.len()];
    for (idx, &crease) in fold_creases.iter().enumerate() {
        let mut s = 0.0;
        for (col, mode) in kernel.iter().enumerate() {
            s += c[col] * mode[idx];
        }
        full_step[crease] = s;
    }

    // 4 + 5. Avance por continuación (predictor-corrector) a lo largo de la
    //    dirección factible: pasos angulares pequeños con reproyección de Newton
    //    en caliente (mantiene la holonomía cerca de la identidad y EVITA las
    //    soluciones espurias de π-rotación que un único paso grande produciría).
    //    En cada paso se exige (a) validez geométrica —conservación de longitudes
    //    de barra— y (b) margen de colisión (frenado suave Möller). Se detiene al
    //    alcanzar el delta deseado, al frenar por colisión o al agotar el rango.
    let pairs = non_adjacent_triangle_pairs(cp);
    let march = march_projection(
        cp,
        &interior,
        &fold_creases,
        &angles0,
        &pos0,
        &full_step,
        drag.vertex,
        &desired,
        config.collision_soft_margin,
        config.loop_residual_tolerance,
        &pairs,
    );
    let angles_final = march.angles;
    let pos_final = march.positions;
    let collision_warning = march.warning;

    // Estado final garantizado sobre la variedad (residuo < tolerancia).
    let loop_residual = constraints(cp, &interior, &angles_final).norm();

    // 6. achieved_ratio = proyección del desplazamiento REAL del vértice sobre el
    //    delta deseado normalizado, en [0, 1].
    let aligned = kabsch_align(&pos_final, &pos0);
    let actual = aligned[drag.vertex] - anchor;
    let achieved_ratio = (actual.dot(&desired) / desired_norm2).clamp(0.0, 1.0);

    Ok(ProjectionResult {
        state: FoldState { fold_angles: angles_final },
        loop_residual,
        achieved_ratio,
        collision_warning,
    })
}

/// Residuo de cierre de lazos del estado `state` sobre el patrón `cp`: norma
/// euclídea del vector de restricciones de holonomía (3 residuos por vértice
/// interior) que ya usa internamente [`project_to_valid_configuration`].
///
/// Un estado rígidamente plegable EXACTO tiene residuo ≤
/// [`ProjectionConfig::loop_residual_tolerance`] (1e-9 por defecto): es la misma
/// cota que el gate de partida del proyector. Se expone para que los clientes
/// CERTIFIQUEN DIRECTAMENTE la validez de un `FoldState` (candidato del VAE,
/// endpoint de shape predefinida, snapshot de undo/redo) sin tener que provocar
/// un `project_to_valid_configuration` y leer su rechazo por estado de partida.
///
/// Un CP sin vértices interiores no tiene restricciones de lazo: residuo 0.
pub fn loop_residual(cp: &CreasePattern, state: &FoldState) -> f64 {
    let interior: Vec<VertexId> = cp.interior_vertices().collect();
    constraints(cp, &interior, &state.fold_angles).norm()
}

// ---------------------------------------------------------------------------
// Núcleo factible del Jacobiano de cierre de lazos
// ---------------------------------------------------------------------------

/// Base del subespacio de direcciones de plegado factibles (núcleo de J) en el
/// estado `angles`, expresada en el espacio de las creases plegables.
///
/// Sin vértices interiores no hay restricciones de lazo: todas las creases son
/// libres (base canónica). Cerca del estado plano (bifurcación singular) el
/// núcleo se mide en una semilla ligeramente plegada y proyectada a la variedad,
/// para no arrastrar el modo espurio de pliegue simple (BUG-001).
fn feasible_kernel(
    cp: &CreasePattern,
    interior: &[VertexId],
    fold_creases: &[usize],
    angles: &[f64],
) -> Vec<DVector<f64>> {
    let p = fold_creases.len();
    if p == 0 {
        return Vec::new();
    }
    if interior.is_empty() {
        // Mecanismo sin restricciones de lazo: base canónica completa.
        return (0..p)
            .map(|i| {
                let mut e = DVector::zeros(p);
                e[i] = 1.0;
                e
            })
            .collect();
    }

    // Punto de medida del Jacobiano: si el estado está cerca del plano, se mide
    // en la semilla proyectada (no singular); si no, en el propio estado.
    let amplitude = fold_creases.iter().map(|&c| angles[c].abs()).fold(0.0, f64::max);
    let measure = if amplitude < SEED_FOLD * 0.5 {
        seed_on_manifold(cp, interior, fold_creases)
    } else {
        angles.to_vec()
    };

    let j = constraint_jacobian(cp, interior, &measure, fold_creases);
    // Sin creases plegables no hay base del núcleo que devolver, y el Gram sería
    // 0×0 (panic en el SVD). El vacío es la respuesta correcta.
    if j.ncols() == 0 {
        return Vec::new();
    }
    let gram = j.transpose() * &j;
    let svd = gram.svd(true, true);
    let sv = &svd.singular_values;
    let rank = sv.iter().filter(|&&s| s.sqrt() > RANK_TOL).count();
    let dim = p.saturating_sub(rank);
    if dim == 0 {
        return Vec::new();
    }
    let v_t = match svd.v_t.as_ref() {
        Some(v) => v,
        None => return Vec::new(),
    };
    // Los `dim` menores valores singulares (últimas filas de V^T) generan el núcleo.
    (0..dim)
        .map(|k| {
            let row = p - 1 - k;
            let mut mode = DVector::zeros(p);
            for i in 0..p {
                mode[i] = v_t[(row, i)];
            }
            mode
        })
        .collect()
}

/// Semilla ligeramente plegada (signos de los targets) proyectada a la variedad
/// de restricciones por Newton en mínimos cuadrados. Réplica del arranque de
/// `bar_hinge_solve` para alejarse del punto de bifurcación plano.
fn seed_on_manifold(cp: &CreasePattern, interior: &[VertexId], fold_creases: &[usize]) -> Vec<f64> {
    let n = cp.creases.len();
    let mut seed = vec![0.0; n];
    for &c in fold_creases {
        seed[c] = SEED_FOLD * branch_sign(cp.creases[c].target_fold_angle);
    }
    let raw = seed.clone();
    for _ in 0..NEWTON_MAX_ITERS {
        let g = constraints(cp, interior, &seed);
        if g.norm() < 1e-12 {
            break;
        }
        let j = constraint_jacobian(cp, interior, &seed, fold_creases);
        let delta = least_squares_step(&j, &g);
        if !delta.iter().all(|x| x.is_finite()) {
            break;
        }
        for (idx, &c) in fold_creases.iter().enumerate() {
            seed[c] += delta[idx];
        }
    }
    // Si la proyección colapsó al plano (rango degenerado), recupera la semilla cruda.
    let amp = fold_creases.iter().map(|&c| seed[c].abs()).fold(0.0, f64::max);
    if amp < SEED_FOLD * 0.1 {
        return raw;
    }
    seed
}

fn branch_sign(target: f64) -> f64 {
    if target < 0.0 {
        -1.0
    } else {
        1.0
    }
}

// ---------------------------------------------------------------------------
// Reproyección de Newton a la variedad
// ---------------------------------------------------------------------------

/// Corrige `angles` (in situ) sobre las creases plegables hasta que el residuo
/// de cierre de lazos baje de `tol`. Paso de mínima norma (J⁺): preserva el
/// avance tangencial y solo corrige la componente que viola las restricciones.
fn newton_reproject(
    cp: &CreasePattern,
    interior: &[VertexId],
    fold_creases: &[usize],
    angles: &mut [f64],
    tol: f64,
) {
    if interior.is_empty() {
        return;
    }
    for _ in 0..NEWTON_MAX_ITERS {
        let g = constraints(cp, interior, angles);
        if g.norm() < tol {
            break;
        }
        let j = constraint_jacobian(cp, interior, angles, fold_creases);
        let delta = least_squares_step(&j, &g);
        if !delta.iter().all(|x| x.is_finite()) {
            break;
        }
        for (idx, &c) in fold_creases.iter().enumerate() {
            angles[c] += delta[idx];
        }
    }
}

// ---------------------------------------------------------------------------
// Álgebra auxiliar
// ---------------------------------------------------------------------------

/// Resuelve `min ‖A·x − b‖` vía pseudo-inversa SVD.
fn least_squares_solve(a: &DMatrix<f64>, b: &DVector<f64>) -> DVector<f64> {
    // Ver `bar_hinge::least_squares_step`: el SVD de una matriz vacía hace panic
    // y en wasm eso aborta el módulo.
    if a.nrows() == 0 || a.ncols() == 0 {
        return DVector::zeros(a.ncols());
    }
    let svd = a.clone().svd(true, true);
    match svd.pseudo_inverse(1e-12) {
        Ok(pinv) => pinv * b,
        Err(_) => DVector::zeros(a.ncols()),
    }
}

/// Posición 3D del vértice `v` tras reconstruir con `angles` y alinear (Kabsch)
/// al gauge de referencia `reference`.
fn aligned_vertex(
    cp: &CreasePattern,
    angles: &[f64],
    reference: &[Point3<f64>],
    v: VertexId,
) -> Point3<f64> {
    let pos = reconstruct_positions(cp, angles);
    kabsch_align(&pos, reference)[v]
}

/// Mejor movimiento rígido (rotación propia + traslación) que lleva `from` sobre
/// `reference` en mínimos cuadrados (Kabsch/Procrustes ortogonal). Devuelve las
/// posiciones de `from` ya transformadas. Elimina los 6 GDL de cuerpo rígido sin
/// congelar ningún vértice concreto.
fn kabsch_align(from: &[Point3<f64>], reference: &[Point3<f64>]) -> Vec<Point3<f64>> {
    let n = from.len();
    if n == 0 {
        return Vec::new();
    }
    let inv_n = 1.0 / n as f64;
    let cf = from.iter().fold(Vector3::zeros(), |a, p| a + p.coords) * inv_n;
    let cr = reference.iter().fold(Vector3::zeros(), |a, p| a + p.coords) * inv_n;
    let mut h = Matrix3::zeros();
    for (f, r) in from.iter().zip(reference.iter()) {
        h += (f.coords - cf) * (r.coords - cr).transpose();
    }
    let svd = h.svd(true, true);
    let (u, v_t) = match (svd.u, svd.v_t) {
        (Some(u), Some(v_t)) => (u, v_t),
        _ => (Matrix3::identity(), Matrix3::identity()),
    };
    // Corrección de reflexión: garantiza det(R) = +1 (rotación propia).
    let mut d = Matrix3::identity();
    d[(2, 2)] = (v_t.transpose() * u.transpose()).determinant().signum();
    let r = v_t.transpose() * d * u.transpose();
    let t = cr - r * cf;
    from.iter().map(|p| Point3::from(r * p.coords + t)).collect()
}

// ---------------------------------------------------------------------------
// Barrido de colisiones y frenado suave (Möller)
// ---------------------------------------------------------------------------

/// Par de triángulos (de caras distintas y no adyacentes) candidato a colisión
/// propia. Cada entrada guarda la cara de origen (para la advertencia de UI) y
/// los tres índices de vértice del triángulo.
struct TrianglePair {
    faces: (FaceId, FaceId),
    a: [VertexId; 3],
    b: [VertexId; 3],
}

/// Triángulos de caras NO adyacentes (sin vértices en común). Las caras
/// adyacentes tienen contacto legítimo en su bisagra o esquina y se excluyen.
/// Cada cara se triangula en abanico (polígonos simples CCW del formato).
fn non_adjacent_triangle_pairs(cp: &CreasePattern) -> Vec<TrianglePair> {
    let fan: Vec<Vec<[VertexId; 3]>> = cp
        .faces
        .iter()
        .map(|f| {
            let v = &f.vertices;
            (1..v.len().saturating_sub(1))
                .map(|i| [v[0], v[i], v[i + 1]])
                .collect()
        })
        .collect();
    let mut pairs = Vec::new();
    for i in 0..cp.faces.len() {
        for j in (i + 1)..cp.faces.len() {
            let share = cp.faces[i]
                .vertices
                .iter()
                .any(|v| cp.faces[j].vertices.contains(v));
            if share {
                continue;
            }
            for ta in &fan[i] {
                for tb in &fan[j] {
                    pairs.push(TrianglePair { faces: (i, j), a: *ta, b: *tb });
                }
            }
        }
    }
    pairs
}

/// Resultado del avance por continuación.
struct MarchResult {
    angles: Vec<f64>,
    positions: Vec<Point3<f64>>,
    warning: Option<CollisionWarning>,
}

/// Avanza por continuación a lo largo de la dirección factible `full_step` en
/// pasos angulares pequeños (`MARCH_STEP`), reproyectando con Newton en caliente
/// tras cada paso. Se detiene cuando (a) el vértice arrastrado alcanza el delta
/// deseado, (b) el frenado suave por colisión lo impide, o (c) el estado dejaría
/// de ser geométricamente válido (delta infactible más allá del rango del
/// mecanismo). Devuelve el último estado válido y seguro.
#[allow(clippy::too_many_arguments)]
fn march_projection(
    cp: &CreasePattern,
    interior: &[VertexId],
    fold_creases: &[usize],
    angles0: &[f64],
    pos0: &[Point3<f64>],
    full_step: &[f64],
    vertex: VertexId,
    desired: &Vector3<f64>,
    margin: f64,
    tol: f64,
    pairs: &[TrianglePair],
) -> MarchResult {
    let desired_norm = desired.norm();
    let desired_hat = desired / desired_norm;

    // Incremento por paso: `full_step` reescalado a `MARCH_STEP` en su mayor
    // componente angular (la dirección se conserva; el signo ya lo fijó el LS).
    let maxabs = fold_creases.iter().map(|&c| full_step[c].abs()).fold(0.0, f64::max);
    let mut cur = angles0.to_vec();
    let mut cur_pos = pos0.to_vec();
    if maxabs < 1e-15 {
        return MarchResult { angles: cur, positions: cur_pos, warning: None };
    }
    let scale = MARCH_STEP / maxabs;
    let mut inc = vec![0.0; cur.len()];
    for &c in fold_creases {
        inc[c] = full_step[c] * scale;
    }

    // Detección de estancamiento: si el avance del vértice sobre la dirección
    // deseada deja de crecer (delta infactible: el mecanismo saturó o la
    // trayectoria giró), no tiene sentido seguir plegando.
    let mut best_progress = 0.0_f64;
    let mut stalled = 0usize;

    for _ in 0..MAX_MARCH_STEPS {
        // Predictor + corrector de Newton (arranque en caliente desde `cur`).
        let mut trial = cur.clone();
        for &c in fold_creases {
            trial[c] += inc[c];
        }
        newton_reproject(cp, interior, fold_creases, &mut trial, tol);
        let tpos = reconstruct_positions(cp, &trial);

        // (c) Validez geométrica: si las longitudes de barra no se conservan, el
        //     mecanismo ya no cierra (delta más allá del rango factible): parar.
        if !lengths_preserved(cp, &tpos) {
            break;
        }

        // (b) Frenado suave por colisión: si el paso acerca dos paneles no
        //     adyacentes por debajo del margen, bisectar dentro del incremento
        //     hasta rozar el margen y detenerse con advertencia.
        if !pairs.is_empty() {
            let (dist, _) = min_pair_distance(&tpos, pairs);
            if dist < margin {
                let (b_ang, b_pos, b_dist, faces) =
                    bisect_to_margin(cp, interior, fold_creases, &cur, &inc, margin, tol, pairs);
                return MarchResult {
                    angles: b_ang,
                    positions: b_pos,
                    warning: faces.map(|faces| CollisionWarning { faces, distance: b_dist }),
                };
            }
        }

        // (a) ¿Se alcanzó el delta deseado? Progreso = avance del vértice
        //     (alineado al gauge) sobre la dirección deseada.
        let aligned = kabsch_align(&tpos, pos0);
        let progress = (aligned[vertex] - pos0[vertex]).dot(&desired_hat);
        if progress >= desired_norm {
            // Bisección dentro del último incremento para no sobrepasar el delta.
            let (b_ang, b_pos) = bisect_to_progress(
                cp, interior, fold_creases, &cur, &inc, pos0, vertex, &desired_hat, desired_norm, tol,
            );
            return MarchResult { angles: b_ang, positions: b_pos, warning: None };
        }

        // Estancamiento: el avance ya no mejora ⇒ delta infactible, detener.
        if progress <= best_progress + 1e-7 {
            stalled += 1;
            if stalled >= 4 {
                break;
            }
        } else {
            stalled = 0;
            best_progress = progress;
        }

        cur = trial;
        cur_pos = tpos;
    }

    MarchResult { angles: cur, positions: cur_pos, warning: None }
}

/// Conservación de longitudes de barra: `reconstruct_positions` las preserva por
/// construcción SOLO si la holonomía cierra de verdad; si Newton cayó en una
/// solución espuria (π-rotación) las aristas no arbóreas se estiran.
fn lengths_preserved(cp: &CreasePattern, positions: &[Point3<f64>]) -> bool {
    for crease in &cp.creases {
        let rest = (cp.vertices[crease.v1].position - cp.vertices[crease.v0].position).norm();
        if rest <= 0.0 {
            continue;
        }
        let length = (positions[crease.v1] - positions[crease.v0]).norm();
        if ((length - rest) / rest).abs() > LENGTH_VALID_TOL {
            return false;
        }
    }
    true
}

/// Bisección de la fracción `f ∈ [0, 1]` del incremento `inc` que deja los
/// paneles justo en el margen de colisión (frenado suave). Devuelve estado,
/// posiciones, distancia alcanzada y par de caras más cercano.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn bisect_to_margin(
    cp: &CreasePattern,
    interior: &[VertexId],
    fold_creases: &[usize],
    base: &[f64],
    inc: &[f64],
    margin: f64,
    tol: f64,
    pairs: &[TrianglePair],
) -> (Vec<f64>, Vec<Point3<f64>>, f64, Option<(FaceId, FaceId)>) {
    let eval = |f: f64| {
        let mut a = base.to_vec();
        for &c in fold_creases {
            a[c] += f * inc[c];
        }
        newton_reproject(cp, interior, fold_creases, &mut a, tol);
        let pos = reconstruct_positions(cp, &a);
        (a, pos)
    };
    let mut lo = 0.0; // seguro (≥ margen)
    let mut hi = 1.0; // inseguro (< margen)
    let mut best = 0.0;
    for _ in 0..BRAKE_BISECTION_STEPS {
        let mid = 0.5 * (lo + hi);
        let (_, pos) = eval(mid);
        let (d, _) = min_pair_distance(&pos, pairs);
        if d >= margin {
            best = mid;
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let (a, pos) = eval(best);
    let (dist, faces) = min_pair_distance(&pos, pairs);
    (a, pos, dist, faces)
}

/// Bisección de la fracción del último incremento para que el vértice arrastrado
/// alcance EXACTAMENTE el delta deseado (sin sobrepasarlo).
#[allow(clippy::too_many_arguments)]
fn bisect_to_progress(
    cp: &CreasePattern,
    interior: &[VertexId],
    fold_creases: &[usize],
    base: &[f64],
    inc: &[f64],
    pos0: &[Point3<f64>],
    vertex: VertexId,
    desired_hat: &Vector3<f64>,
    target: f64,
    tol: f64,
) -> (Vec<f64>, Vec<Point3<f64>>) {
    let eval = |f: f64| {
        let mut a = base.to_vec();
        for &c in fold_creases {
            a[c] += f * inc[c];
        }
        newton_reproject(cp, interior, fold_creases, &mut a, tol);
        let pos = reconstruct_positions(cp, &a);
        (a, pos)
    };
    let mut lo = 0.0; // progreso < target
    let mut hi = 1.0; // progreso ≥ target
    let mut best = 1.0;
    for _ in 0..BRAKE_BISECTION_STEPS {
        let mid = 0.5 * (lo + hi);
        let (_, pos) = eval(mid);
        let progress = kabsch_align(&pos, pos0)[vertex]
            .coords
            .dot(desired_hat)
            - pos0[vertex].coords.dot(desired_hat);
        if progress >= target {
            best = mid;
            hi = mid;
        } else {
            lo = mid;
        }
    }
    eval(best)
}

/// Distancia mínima entre paneles no adyacentes y el par de CARAS que la realiza.
/// Penetración (Möller) ⇒ distancia 0 (contacto duro).
fn min_pair_distance(
    positions: &[Point3<f64>],
    pairs: &[TrianglePair],
) -> (f64, Option<(FaceId, FaceId)>) {
    let mut best = f64::INFINITY;
    let mut best_faces = None;
    for pair in pairs {
        let ta = [positions[pair.a[0]], positions[pair.a[1]], positions[pair.a[2]]];
        let tb = [positions[pair.b[0]], positions[pair.b[1]], positions[pair.b[2]]];
        let d = if moller_intersect(&ta, &tb, 1e-12) == IntersectResult::Penetrating {
            0.0
        } else {
            triangle_distance(&ta, &tb)
        };
        if d < best {
            best = d;
            best_faces = Some(pair.faces);
        }
    }
    (best, best_faces)
}

// ---------------------------------------------------------------------------
// Distancia triángulo-triángulo (mínima entre paneles disjuntos)
// ---------------------------------------------------------------------------

/// Distancia euclídea mínima entre dos triángulos que no se solapan: el mínimo
/// se alcanza en un par arista-arista o en un par vértice-cara.
fn triangle_distance(t0: &[Point3<f64>; 3], t1: &[Point3<f64>; 3]) -> f64 {
    let mut best = f64::INFINITY;
    // arista-arista (9 pares)
    for i in 0..3 {
        let a0 = t0[i];
        let a1 = t0[(i + 1) % 3];
        for j in 0..3 {
            let b0 = t1[j];
            let b1 = t1[(j + 1) % 3];
            best = best.min(segment_segment_distance(&a0, &a1, &b0, &b1));
        }
    }
    // vértice-cara (3 + 3)
    for p in t0.iter() {
        best = best.min(point_triangle_distance(p, t1));
    }
    for p in t1.iter() {
        best = best.min(point_triangle_distance(p, t0));
    }
    best
}

/// Distancia entre dos segmentos cerrados (parametrización clamped estándar).
fn segment_segment_distance(
    p0: &Point3<f64>,
    p1: &Point3<f64>,
    q0: &Point3<f64>,
    q1: &Point3<f64>,
) -> f64 {
    let d1 = p1 - p0;
    let d2 = q1 - q0;
    let r = p0 - q0;
    let a = d1.dot(&d1);
    let e = d2.dot(&d2);
    let f = d2.dot(&r);
    const EPS: f64 = 1e-15;
    let (mut s, mut t);
    if a <= EPS && e <= EPS {
        return r.norm();
    }
    if a <= EPS {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(&r);
        if e <= EPS {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(&d2);
            let denom = a * e - b * b;
            s = if denom > EPS {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            t = (b * s + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            }
        }
    }
    let c1 = p0 + d1 * s;
    let c2 = q0 + d2 * t;
    (c1 - c2).norm()
}

/// Distancia de un punto al triángulo (proyección al plano con recorte a la
/// región de Voronoi de caras/aristas/vértices).
fn point_triangle_distance(p: &Point3<f64>, t: &[Point3<f64>; 3]) -> f64 {
    let ab = t[1] - t[0];
    let ac = t[2] - t[0];
    let ap = p - t[0];
    let d1 = ab.dot(&ap);
    let d2 = ac.dot(&ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return ap.norm();
    }
    let bp = p - t[1];
    let d3 = ab.dot(&bp);
    let d4 = ac.dot(&bp);
    if d3 >= 0.0 && d4 <= d3 {
        return bp.norm();
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (p - (t[0] + ab * v)).norm();
    }
    let cp = p - t[2];
    let d5 = ab.dot(&cp);
    let d6 = ac.dot(&cp);
    if d6 >= 0.0 && d5 <= d6 {
        return cp.norm();
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (p - (t[0] + ac * w)).norm();
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (p - (t[1] + (t[2] - t[1]) * w)).norm();
    }
    // Proyección interior: distancia al plano del triángulo.
    let denom = va + vb + vc;
    let v = vb / denom;
    let w = vc / denom;
    (p - (t[0] + ab * v + ac * w)).norm()
}
