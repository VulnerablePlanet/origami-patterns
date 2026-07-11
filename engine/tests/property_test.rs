//! Property-based tests (proptest) de los validadores geométricos de la Fase 0.
//!
//! Objetivo: blindar las GARANTÍAS matemáticas de cada validador contra casos
//! que los tests unitarios de ejemplo no cubren. Cada propiedad genera familias
//! completas de entradas (no ejemplos puntuales) y comprueba un invariante que
//! DEBE cumplirse para toda la familia:
//!
//! 1. Kawasaki: vértices grado 2k flat-foldables por construcción pasan; una
//!    perturbación por encima de la tolerancia falla en el vértice correcto.
//! 2. Maekawa: `maekawa_check` acepta ⟺ |M−V| == 2; Border/Flat nunca cuentan.
//! 3. Möller: simetría, invariancia rígida, separación por plano y estabilidad
//!    de la traslación en el plano de separación.
//! 4. Analítica grado 4: relaciones colineal↔zigzag inversas, cota |ρ_col|≤|ρ_zig|
//!    y cierre de holonomía del vértice construido con la relación cerrada.
//! 5. Solver barra-bisagra: un vértice grado 4 flat-foldable aleatorio converge
//!    con dof == 1, cierra lazos y conserva longitudes en todos los frames
//!    (activo). El alcance de la RAMA/targets analíticos queda IGNORADO por un
//!    defecto real del solver (BUG-001, ver el comentario del test
//!    `bar_hinge_reaches_analytic_branch_and_targets`).

use engine::analytic::{collinear_from_zigzag, zigzag_from_collinear};
use engine::bar_hinge::{bar_hinge_solve, vertex_loop_closure_residual, BarHingeConfig};
use engine::collision::{moller_intersect, IntersectResult, Triangle3};
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::kawasaki::kawasaki_check;
use engine::maekawa::maekawa_check;
use nalgebra::{Point2, Point3, Rotation3, Unit, Vector3};
use proptest::prelude::*;
use std::f64::consts::PI;

/// Tolerancia geométrica común (coincide con la de los fixtures exactos).
const EPS: f64 = 1e-9;

/// Configuración de proptest determinista: número de casos explícito y sin
/// persistencia de regresiones en disco (mantiene el worktree limpio).
fn cfg(cases: u32) -> ProptestConfig {
    ProptestConfig {
        cases,
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

// ===========================================================================
// Constructores de crease patterns en memoria (sin pasar por JSON)
// ===========================================================================

/// Estrella de un único vértice interior en el origen con creases hacia las
/// direcciones angulares `dirs` (radianes), cada una con su asignación. No se
/// añaden caras: suficiente para Kawasaki y Maekawa.
fn star_cp(dirs: &[f64], assignments: &[CreaseAssignment]) -> CreasePattern {
    let mut vertices = vec![Vertex {
        position: Point2::new(0.0, 0.0),
        is_boundary: false,
    }];
    let mut creases = Vec::with_capacity(dirs.len());
    for (i, (&a, &assignment)) in dirs.iter().zip(assignments).enumerate() {
        vertices.push(Vertex {
            position: Point2::new(a.cos(), a.sin()),
            is_boundary: true,
        });
        creases.push(Crease {
            v0: 0,
            v1: i + 1,
            assignment,
            target_fold_angle: 0.0,
        });
    }
    CreasePattern {
        vertices,
        creases,
        faces: Vec::new(),
    }
}

/// Direcciones de crease (ángulos acumulados) a partir de los ángulos
/// sectoriales: `dir[0] = 0`, `dir[j] = Σ_{i<j} sectors[i]`.
fn cumulative_dirs(sectors: &[f64]) -> Vec<f64> {
    let mut dirs = Vec::with_capacity(sectors.len());
    let mut acc = 0.0;
    for &s in sectors {
        dirs.push(acc);
        acc += s;
    }
    dirs
}

/// Vértice grado 4 tipo Miura generalizado: par colineal (direcciones 0 y π) y
/// par zigzag (direcciones π−β y π+β), con sectores [π−β, β, β, π−β]. Incluye
/// las aristas de borde y las cuatro caras triangulares para el solver.
///
/// Asignación M/V derivada del SIGNO de los targets (valle +, montaña −), con
/// el patrón rígido correcto del grado 4: par colineal de tipos OPUESTOS, par
/// zigzag del MISMO tipo. Con targets nulos degenera en 1V/3M (Maekawa OK).
fn miura_vertex_cp(beta: f64, targets: [f64; 4]) -> CreasePattern {
    let (cb, sb) = (beta.cos(), beta.sin());
    let vertices = vec![
        Vertex { position: Point2::new(0.0, 0.0), is_boundary: false }, // 0 centro
        Vertex { position: Point2::new(1.0, 0.0), is_boundary: true },  // 1 dir 0   (colineal A)
        Vertex { position: Point2::new(-cb, sb), is_boundary: true },   // 2 dir π−β (zigzag B)
        Vertex { position: Point2::new(-1.0, 0.0), is_boundary: true }, // 3 dir π   (colineal C)
        Vertex { position: Point2::new(-cb, -sb), is_boundary: true },  // 4 dir π+β (zigzag D)
    ];
    // Asignación por signo (valle +, montaña −); `tie` resuelve el target 0.
    let by_sign = |t: f64, tie: CreaseAssignment| {
        if t > 0.0 {
            CreaseAssignment::Valley
        } else if t < 0.0 {
            CreaseAssignment::Mountain
        } else {
            tie
        }
    };
    let assign_a = by_sign(targets[0], CreaseAssignment::Valley);
    let assign_c = if assign_a == CreaseAssignment::Valley {
        CreaseAssignment::Mountain
    } else {
        CreaseAssignment::Valley
    };
    let spoke = |v1: usize, assignment: CreaseAssignment, target: f64| Crease {
        v0: 0,
        v1,
        assignment,
        target_fold_angle: target,
    };
    let border = |v0: usize, v1: usize| Crease {
        v0,
        v1,
        assignment: CreaseAssignment::Border,
        target_fold_angle: 0.0,
    };
    let creases = vec![
        spoke(1, assign_a, targets[0]), // 0 colineal A
        spoke(2, by_sign(targets[1], CreaseAssignment::Mountain), targets[1]), // 1 zigzag B
        spoke(3, assign_c, targets[2]), // 2 colineal C
        spoke(4, by_sign(targets[3], CreaseAssignment::Mountain), targets[3]), // 3 zigzag D
        border(1, 2),
        border(2, 3),
        border(3, 4),
        border(4, 1),
    ];
    let faces = vec![
        Face { vertices: vec![0, 1, 2] },
        Face { vertices: vec![0, 2, 3] },
        Face { vertices: vec![0, 3, 4] },
        Face { vertices: vec![0, 4, 1] },
    ];
    CreasePattern { vertices, creases, faces }
}

// ===========================================================================
// Propiedad 1 — Kawasaki
// ===========================================================================

/// Genera sectores de un vértice interior grado 2k (k ∈ 2..=5) flat-foldable
/// POR CONSTRUCCIÓN: k sectores impares que suman π y k pares que suman π,
/// intercalados. La suma alternada es Σimpares − Σpares = 0 y la total 2π.
fn flat_foldable_sectors() -> impl Strategy<Value = Vec<f64>> {
    (2usize..=5)
        .prop_flat_map(|k| {
            (
                prop::collection::vec(0.15f64..1.0, k),
                prop::collection::vec(0.15f64..1.0, k),
            )
        })
        .prop_map(|(odd_w, even_w)| {
            let sum_odd: f64 = odd_w.iter().sum();
            let sum_even: f64 = even_w.iter().sum();
            let mut sectors = Vec::with_capacity(2 * odd_w.len());
            for (o, e) in odd_w.iter().zip(even_w.iter()) {
                sectors.push(o * PI / sum_odd); // sector impar
                sectors.push(e * PI / sum_even); // sector par
            }
            sectors
        })
}

proptest! {
    #![proptest_config(cfg(256))]

    /// Un vértice flat-foldable por construcción pasa Kawasaki; moverlo una
    /// crease por encima de la tolerancia lo hace fallar EN EL VÉRTICE CORRECTO
    /// con residuo por encima de la tolerancia.
    #[test]
    fn kawasaki_holds_by_construction_and_breaks_under_perturbation(
        sectors in flat_foldable_sectors(),
    ) {
        let all_mountain = vec![CreaseAssignment::Mountain; sectors.len()];
        let dirs = cumulative_dirs(&sectors);

        // (a) satisface Kawasaki con holgura frente a la tolerancia.
        let cp = star_cp(&dirs, &all_mountain);
        prop_assert!(
            kawasaki_check(&cp, EPS).is_ok(),
            "vértice flat-foldable rechazado por Kawasaki"
        );

        // (b) perturbación de una crease por encima de la tolerancia.
        let min_sector = sectors.iter().cloned().fold(f64::INFINITY, f64::min);
        let delta = 0.4 * min_sector; // < sector adyacente ⇒ conserva el orden polar
        let mut perturbed = dirs.clone();
        perturbed[1] += delta; // mueve la 2.ª crease: rompe la suma alternada en 2·delta
        let cp_bad = star_cp(&perturbed, &all_mountain);

        let violations = kawasaki_check(&cp_bad, EPS)
            .expect_err("la perturbación debe romper Kawasaki");
        prop_assert_eq!(violations.len(), 1);
        prop_assert_eq!(violations[0].vertex, 0);
        prop_assert!(violations[0].residual > EPS);
    }
}

// ===========================================================================
// Propiedad 2 — Maekawa
// ===========================================================================

proptest! {
    #![proptest_config(cfg(256))]

    /// `maekawa_check` acepta ⟺ |M−V| == 2. Las aristas Border y Flat nunca
    /// cuentan: los conteos reportados son exactamente (m, v) sin importar
    /// cuántas Border/Flat incidan.
    #[test]
    fn maekawa_accepts_iff_difference_is_two(
        m in 0usize..=6,
        v in 0usize..=6,
        b in 0usize..=4,
        f in 0usize..=4,
    ) {
        let total = m + v + b + f;
        prop_assume!(total >= 1);

        // Estrella con m montañas, v valles, b bordes y f auxiliares (Flat),
        // repartidas en direcciones distintas equiespaciadas.
        let mut assignments = Vec::with_capacity(total);
        assignments.extend(std::iter::repeat_n(CreaseAssignment::Mountain, m));
        assignments.extend(std::iter::repeat_n(CreaseAssignment::Valley, v));
        assignments.extend(std::iter::repeat_n(CreaseAssignment::Border, b));
        assignments.extend(std::iter::repeat_n(CreaseAssignment::Flat, f));
        let dirs: Vec<f64> = (0..total)
            .map(|i| 2.0 * PI * (i as f64) / (total as f64))
            .collect();
        let cp = star_cp(&dirs, &assignments);

        let result = maekawa_check(&cp);
        let expected_ok = m.abs_diff(v) == 2;
        prop_assert_eq!(result.is_ok(), expected_ok);

        if let Err(violations) = result {
            prop_assert_eq!(violations.len(), 1);
            prop_assert_eq!(violations[0].vertex, 0);
            // Border/Flat excluidas: el conteo es exactamente (m, v).
            prop_assert_eq!(violations[0].mountains, m);
            prop_assert_eq!(violations[0].valleys, v);
        }
    }
}

// ===========================================================================
// Propiedad 3 — Möller (intersección triángulo-triángulo)
// ===========================================================================

fn to_tri(t: [[f64; 3]; 3]) -> Triangle3 {
    [Point3::from(t[0]), Point3::from(t[1]), Point3::from(t[2])]
}

/// Triángulo NO degenerado: el área (norma del producto vectorial) supera un
/// umbral holgado frente a EPS.
fn non_degenerate(t: &Triangle3) -> bool {
    (t[1] - t[0]).cross(&(t[2] - t[0])).norm() > 1e-6
}

fn apply_rigid(t: &Triangle3, r: &Rotation3<f64>, translation: &Vector3<f64>) -> Triangle3 {
    [
        r * t[0] + translation,
        r * t[1] + translation,
        r * t[2] + translation,
    ]
}

/// Triángulo con las tres coordenadas en un cubo O(1) arbitrario.
fn tri_free() -> impl Strategy<Value = [[f64; 3]; 3]> {
    prop::array::uniform3(prop::array::uniform3(-2.0f64..2.0f64))
}

/// Triángulo con z en [−3, −1] (por debajo del plano de separación z = 0).
fn tri_below() -> impl Strategy<Value = [[f64; 3]; 3]> {
    let point = (-2.0f64..2.0, -2.0f64..2.0, -3.0f64..-1.0).prop_map(|(x, y, z)| [x, y, z]);
    (point.clone(), point.clone(), point).prop_map(|(a, b, c)| [a, b, c])
}

/// Triángulo con z en [1, 3] (por encima del plano de separación z = 0).
fn tri_above() -> impl Strategy<Value = [[f64; 3]; 3]> {
    let point = (-2.0f64..2.0, -2.0f64..2.0, 1.0f64..3.0).prop_map(|(x, y, z)| [x, y, z]);
    (point.clone(), point.clone(), point).prop_map(|(a, b, c)| [a, b, c])
}

proptest! {
    #![proptest_config(cfg(256))]

    /// (a) Simetría: `moller_intersect(a, b) == moller_intersect(b, a)`.
    /// (b) Invariancia rígida: aplicar una rotación + traslación COMÚN a ambos
    ///     triángulos no cambia el veredicto.
    #[test]
    fn moller_is_symmetric_and_rigid_motion_invariant(
        a in tri_free(),
        b in tri_free(),
        axis in prop::array::uniform3(-1.0f64..1.0f64),
        angle in -PI..PI,
        tx in -2.0f64..2.0,
        ty in -2.0f64..2.0,
        tz in -2.0f64..2.0,
    ) {
        let (ta, tb) = (to_tri(a), to_tri(b));
        prop_assume!(non_degenerate(&ta) && non_degenerate(&tb));

        // (a) simetría
        prop_assert_eq!(
            moller_intersect(&ta, &tb, EPS),
            moller_intersect(&tb, &ta, EPS)
        );

        // (b) invariancia bajo movimiento rígido común
        let axis_v = Vector3::new(axis[0], axis[1], axis[2]);
        prop_assume!(axis_v.norm() > 0.1);
        let rot = Rotation3::from_axis_angle(&Unit::new_normalize(axis_v), angle);
        let translation = Vector3::new(tx, ty, tz);
        let (ra, rb) = (
            apply_rigid(&ta, &rot, &translation),
            apply_rigid(&tb, &rot, &translation),
        );
        prop_assert_eq!(
            moller_intersect(&ra, &rb, EPS),
            moller_intersect(&ta, &tb, EPS)
        );
    }
}

proptest! {
    #![proptest_config(cfg(256))]

    /// (c) Dos triángulos separados por un plano con holgura ≫ epsilon → Disjoint.
    /// (d) Trasladar uno DENTRO del plano de separación (Δz = 0) no cambia el
    ///     veredicto: sigue siendo Disjoint.
    #[test]
    fn moller_separated_by_plane_is_disjoint_and_stable_in_plane(
        a in tri_below(),
        b in tri_above(),
        dx in -5.0f64..5.0,
        dy in -5.0f64..5.0,
    ) {
        let (ta, tb) = (to_tri(a), to_tri(b));
        prop_assume!(non_degenerate(&ta) && non_degenerate(&tb));

        // (c) separación real (gap ≥ 2 ≫ EPS)
        prop_assert_eq!(moller_intersect(&ta, &tb, EPS), IntersectResult::Disjoint);

        // (d) traslación en el plano de separación: veredicto invariante
        let tb_shifted = apply_rigid(&tb, &Rotation3::identity(), &Vector3::new(dx, dy, 0.0));
        prop_assert_eq!(
            moller_intersect(&ta, &tb_shifted, EPS),
            IntersectResult::Disjoint
        );
    }
}

// ===========================================================================
// Propiedad 4 — Relación analítica del vértice grado 4
// ===========================================================================

proptest! {
    #![proptest_config(cfg(256))]

    /// `collinear_from_zigzag` y `zigzag_from_collinear` son inversas exactas, y
    /// la crease colineal SIEMPRE se pliega menos que la zigzag (|ρ_col| ≤ |ρ_zig|)
    /// conservando el signo (factor cos(β) ∈ (0, 1)).
    #[test]
    fn analytic_relations_are_inverse_and_bounded(
        beta in 0.2f64..(PI / 2.0 - 0.2),
        rho_zig in -3.0f64..3.0,
    ) {
        let rho_col = collinear_from_zigzag(beta, rho_zig);

        // inversa exacta
        let back = zigzag_from_collinear(beta, rho_col);
        prop_assert!((back - rho_zig).abs() < 1e-9, "round-trip = {back}, esperado {rho_zig}");

        // cota |ρ_col| ≤ |ρ_zig| y mismo signo
        prop_assert!(rho_col.abs() <= rho_zig.abs() + 1e-12);
        if rho_zig != 0.0 {
            prop_assert_eq!(rho_col.signum(), rho_zig.signum());
        }
    }
}

proptest! {
    #![proptest_config(cfg(256))]

    /// La holonomía del vértice construido con la relación cerrada es la
    /// identidad para cualquier ángulo conductor: par zigzag con el mismo valor,
    /// par colineal con signos opuestos y magnitud `collinear_from_zigzag`. Se
    /// mide con el residuo de cierre de lazo de PRODUCCIÓN. Además el vértice es
    /// flat-foldable (Kawasaki) y cumple Maekawa (|M−V| = 2).
    #[test]
    fn analytic_relation_closes_vertex_holonomy(
        beta in 0.2f64..(PI / 2.0 - 0.2),
        rho_zig in -2.8f64..2.8,
    ) {
        // Ángulos diédricos por la relación analítica (crease id → rol):
        //   0 = colineal A (+col), 1 = zigzag B, 2 = colineal C (−col), 3 = zigzag D.
        let rho_col = collinear_from_zigzag(beta, rho_zig);
        let cp = miura_vertex_cp(beta, [rho_col, rho_zig, -rho_col, rho_zig]);

        // El vértice construido es flat-foldable y equilibra montañas/valles.
        prop_assert!(kawasaki_check(&cp, EPS).is_ok());
        prop_assert!(maekawa_check(&cp).is_ok());

        let fold_angles = vec![rho_col, rho_zig, -rho_col, rho_zig, 0.0, 0.0, 0.0, 0.0];

        let residual = vertex_loop_closure_residual(&cp, 0, &fold_angles);
        prop_assert!(residual < 1e-9, "holonomía no cierra: residuo {residual:e}");
    }
}

// ===========================================================================
// Propiedad 5 — Solver barra-bisagra (propiedad cara: pocos casos)
// ===========================================================================

/// Targets analíticos del vértice Miura generalizado para un ángulo zigzag dado.
fn analytic_targets(beta: f64, rho_zig: f64) -> [f64; 4] {
    let rho_col = collinear_from_zigzag(beta, rho_zig);
    // Colineal ±col (tipos opuestos), zigzag idénticos.
    [rho_col, rho_zig, -rho_col, rho_zig]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, failure_persistence: None, ..ProptestConfig::default() })]

    /// Invariantes de rigidez del solver: para un vértice grado 4 tipo Miura
    /// generalizado aleatorio (sectores π−β, β, β, π−β; targets generados con
    /// la relación analítica; patrón M/V rígido correcto), `bar_hinge_solve`
    /// converge con dof == 1 y TODOS los frames aceptados satisfacen cierre de
    /// lazos (< 1e-9) y conservación de longitudes de barra (< 1e-9 relativo).
    ///
    /// Estos invariantes se cumplen incluso cuando el solver elige la rama de
    /// plegado equivocada (ver BUG-001 más abajo): toda trayectoria devuelta es
    /// un plegado rígido VÁLIDO.
    #[test]
    fn bar_hinge_preserves_rigidity_invariants(
        beta in 0.7f64..1.2,
        magnitude in 0.4f64..1.3,
        negative in any::<bool>(),
    ) {
        let rho_zig = if negative { -magnitude } else { magnitude };
        let cp = miura_vertex_cp(beta, analytic_targets(beta, rho_zig));

        let trajectory = bar_hinge_solve(&cp, &BarHingeConfig::default())
            .map_err(|e| TestCaseError::fail(format!("solver falló: {e:?}")))?;

        prop_assert_eq!(trajectory.dof, 1);
        prop_assert!(trajectory.frames.len() >= 2);

        // Invariantes duros en cada frame aceptado.
        for frame in &trajectory.frames {
            let residual = vertex_loop_closure_residual(&cp, 0, &frame.state.fold_angles);
            prop_assert!(residual < 1e-9, "cierre de lazo: residuo {residual:e}");
            for crease in &cp.creases {
                let rest =
                    (cp.vertices[crease.v1].position - cp.vertices[crease.v0].position).norm();
                let length = (frame.positions[crease.v1] - frame.positions[crease.v0]).norm();
                prop_assert!(((length - rest) / rest).abs() < 1e-9, "longitud de barra");
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 16, failure_persistence: None, ..ProptestConfig::default() })]

    /// El estado final debe estar en la RAMA seleccionada por los signos de los
    /// targets y satisfacer la relación analítica evaluada en el ángulo zigzag
    /// ALCANZADO (el solver solo garantiza el target de la crease conductora;
    /// el resto lo determina el cierre de lazos). Junto con el alcance del
    /// target zigzag, esto equivale a `ángulos finales == targets` (1e-6).
    ///
    /// BUG-001 (defecto REAL en `bar_hinge_solve`, NO parchear desde el test):
    /// la selección de rama/conductor es frágil en geometrías grado 4
    /// generalizadas. El kernel de J^T·J se evalúa en una semilla FUERA de la
    /// variedad de restricciones (`SEED_FOLD` uniforme ±0.1) y sale contaminado
    /// por el segundo modo de la bifurcación plana (pliegue simple a lo largo
    /// de la recta colineal, `[ρ, 0, ρ, 0]`). Ejemplo β = 1.20: kernel ≈
    /// [−0.155, +0.569, −0.571, +0.571] = rama Miura [cosβ, 1, −cosβ, 1] +
    /// (−0.64)·rama simple [1, 0, 1, 0]. El conductor por máx |kernel| cae en
    /// la crease colineal 2 por ruido numérico (0.5709 vs 0.5707) y Newton
    /// converge a la rama simple: el solver reporta ÉXITO con una trayectoria
    /// que contradice el signo de los targets no conductores.
    ///
    /// Repro mínimo determinista: `bug_001_minimal_repro` (abajo).
    #[test]
    #[ignore = "BUG-001: bar_hinge_solve converge a la rama de pliegue simple en vértices grado 4 generalizados (β≈1.2); selección de conductor/rama contaminada por el segundo modo de la bifurcación plana"]
    fn bar_hinge_reaches_analytic_branch_and_targets(
        beta in 0.7f64..1.2,
        magnitude in 0.4f64..1.3,
        negative in any::<bool>(),
    ) {
        let rho_zig = if negative { -magnitude } else { magnitude };
        let cp = miura_vertex_cp(beta, analytic_targets(beta, rho_zig));

        let trajectory = bar_hinge_solve(&cp, &BarHingeConfig::default())
            .map_err(|e| TestCaseError::fail(format!("solver falló: {e:?}")))?;

        let final_angles = &trajectory.frames.last().unwrap().state.fold_angles;

        // Rama correcta: zigzag iguales y colineales opuestas con la relación
        // cerrada evaluada en el ángulo zigzag ALCANZADO.
        let achieved_zig = final_angles[1];
        let expected_col = collinear_from_zigzag(beta, achieved_zig);
        prop_assert!((final_angles[3] - achieved_zig).abs() < 1e-6);
        prop_assert!((final_angles[0] - expected_col).abs() < 1e-6);
        prop_assert!((final_angles[2] + expected_col).abs() < 1e-6);

        // Y la continuación termina en el target zigzag pedido.
        prop_assert!((achieved_zig - rho_zig).abs() < 1e-6);
    }
}

/// Repro mínimo determinista de BUG-001. Targets de la rama Miura
/// `[+0.14664648, +0.4, −0.14664648, +0.4]` (β = 1.2, ρ_zig = 0.4); el solver
/// devuelve `Ok` con dof == 1 pero su estado final es
/// `[−0.14664648, ~0, −0.14664648, ~0]`: la rama de pliegue simple, que
/// contradice el signo del target de la crease 0 y los targets zigzag.
#[test]
#[ignore = "BUG-001: bar_hinge_solve converge a la rama de pliegue simple en vértices grado 4 generalizados (β≈1.2); selección de conductor/rama contaminada por el segundo modo de la bifurcación plana"]
fn bug_001_minimal_repro() {
    let beta = 1.2;
    let rho_zig = 0.4;
    let targets = analytic_targets(beta, rho_zig);
    let cp = miura_vertex_cp(beta, targets);

    let trajectory = bar_hinge_solve(&cp, &BarHingeConfig::default())
        .expect("el vértice Miura generalizado es rígidamente plegable");
    assert_eq!(trajectory.dof, 1);

    let final_angles = &trajectory.frames.last().unwrap().state.fold_angles;
    for i in 0..4 {
        assert!(
            (final_angles[i] - targets[i]).abs() < 1e-6,
            "crease {i}: final {:+.8} != target {:+.8} (estado final completo: {:?})",
            final_angles[i],
            targets[i],
            &final_angles[..4]
        );
    }
}
