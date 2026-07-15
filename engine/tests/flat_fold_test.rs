//! Tests de `engine::flat_fold` (tarea 5.1 del plan).
//!
//! Lo que estos tests tienen que demostrar NO es "compila y se ve bien", sino
//! las GARANTÍAS matemáticas del módulo:
//!
//! El corazón es `kawasaki_and_maekawa_pass_but_vertex_does_not_fold_flat`:
//! exhibe un vértice que pasa los DOS validadores viejos y NO pliega plano.
//! Sin ese test, el módulo no está justificado; con él, queda demostrado que
//! `local_flat_foldability_check` es ESTRICTAMENTE más fuerte que
//! `kawasaki_check` + `maekawa_check` juntos.
//!
//! Los oráculos de las propiedades son teoremas INDEPENDIENTES del algoritmo
//! implementado (Kawasaki, Maekawa, BLB): así la recursión de crimp se
//! contrasta contra la teoría, no contra sí misma.

use approx::assert_relative_eq;
use engine::cp::{Crease, CreaseAssignment, CreasePattern, Face, Vertex};
use engine::flat_fold::{
    count_flat_foldable_assignments, local_flat_foldability_check, vertex_flat_foldable,
    FlatFoldViolationKind, MAX_COUNT_DEGREE,
};
use engine::kawasaki::kawasaki_check;
use engine::maekawa::maekawa_check;
use nalgebra::Point2;
use proptest::prelude::*;
use std::f64::consts::{PI, TAU};

const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");
const SINGLE_VERTEX_MIURA: &str = include_str!("fixtures/single_vertex_miura.json");

const TOL: f64 = 1e-9;

// ===========================================================================
// Constructores
// ===========================================================================

/// Estrella de un vértice interior en el origen a partir de sus ÁNGULOS
/// SECTORIALES: la crease `i` se coloca en la dirección `Σ_{j<i} sectors[j]`,
/// de modo que `sectors[i]` es el sector entre la crease `i` y la `i+1`. Ese es
/// exactamente el invariante que usa `flat_fold`.
///
/// Sin caras: `flat_fold` solo mira vértices y creases, igual que Kawasaki.
fn star_from_sectors(sectors: &[f64], mv: &[CreaseAssignment]) -> CreasePattern {
    assert_eq!(sectors.len(), mv.len());
    let mut vertices = vec![Vertex {
        position: Point2::new(0.0, 0.0),
        is_boundary: false,
    }];
    let mut creases = Vec::new();
    let mut acc: f64 = 0.0;
    for (i, (&s, &assignment)) in sectors.iter().zip(mv).enumerate() {
        vertices.push(Vertex {
            position: Point2::new(acc.cos(), acc.sin()),
            is_boundary: true,
        });
        creases.push(Crease {
            v0: 0,
            v1: i + 1,
            assignment,
            target_fold_angle: 0.0,
        });
        acc += s;
    }
    CreasePattern {
        vertices,
        creases,
        faces: Vec::new(),
    }
}

fn deg(v: f64) -> f64 {
    v.to_radians()
}

use CreaseAssignment::{Mountain, Valley};

// ===========================================================================
// EL TEST: el nuevo check es estrictamente más fuerte que los dos viejos
// ===========================================================================

/// GARANTIZA: existe un vértice que pasa `kawasaki_check` Y `maekawa_check` y
/// que NO pliega plano, y `local_flat_foldability_check` lo caza señalando el
/// Big-Little-Big. Es la prueba de que el módulo nuevo aporta poder de decisión
/// real y no es una envoltura de los dos validadores viejos.
///
/// Construcción: sectores 60/90/120/90.
/// Kawasaki: 60 − 90 + 120 − 90 = 0 → PASA (y por tanto ALGUNA asignación M/V
/// de este vértice pliega plano; el defecto no puede estar en la geometría).
/// Asignación M,M,M,V → 3 montañas, 1 valle → |M − V| = 2 → Maekawa PASA.
/// Pero el sector de 60° es un mínimo ESTRICTO (sus vecinos son 90 y 90) y sus
/// dos creases delimitadoras (k_0 y k_1) son AMBAS montaña → Big-Little-Big
/// violado → el vértice NO pliega plano. Ningún validador anterior lo ve.
#[test]
fn kawasaki_and_maekawa_pass_but_vertex_does_not_fold_flat() {
    let sectors = [deg(60.0), deg(90.0), deg(120.0), deg(90.0)];
    let cp = star_from_sectors(&sectors, &[Mountain, Mountain, Mountain, Valley]);

    // Los dos validadores viejos dan luz verde.
    assert!(
        kawasaki_check(&cp, TOL).is_ok(),
        "Kawasaki debe pasar: la suma alternada es exactamente 0"
    );
    assert!(
        maekawa_check(&cp).is_ok(),
        "Maekawa debe pasar: 3 montañas y 1 valle → |M − V| = 2"
    );

    // El nuevo lo rechaza, y explica POR QUÉ.
    let violation = vertex_flat_foldable(&cp, 0, TOL).unwrap_err();
    assert_eq!(violation.vertex, 0);
    match violation.kind {
        FlatFoldViolationKind::BigLittleBig {
            creases,
            little,
            neighbours,
            shared,
        } => {
            assert_eq!(creases, (0, 1), "las creases que delimitan el sector de 60°");
            assert_relative_eq!(little, deg(60.0), epsilon = 1e-12);
            assert_relative_eq!(neighbours.0, deg(90.0), epsilon = 1e-12);
            assert_relative_eq!(neighbours.1, deg(90.0), epsilon = 1e-12);
            assert_eq!(shared, Mountain);
        }
        other => panic!("se esperaba BigLittleBig, se obtuvo {other:?}"),
    }

    // Y el check por CP lo reporta por vértice, igual que Kawasaki/Maekawa.
    let violations = local_flat_foldability_check(&cp, TOL).unwrap_err();
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].vertex, 0);
}

/// GARANTIZA: el mismo vértice de 60/90/120/90 SÍ pliega plano con una
/// asignación que respeta el Big-Little-Big. Sin este test el anterior sería
/// compatible con un módulo que rechaza todo.
#[test]
fn same_vertex_folds_flat_with_a_blb_respecting_assignment() {
    let sectors = [deg(60.0), deg(90.0), deg(120.0), deg(90.0)];
    // k_0 ≠ k_1 (delimitan el mínimo estricto) y k_2 == k_3 (caso base del crimp).
    let cp = star_from_sectors(&sectors, &[Mountain, Valley, Mountain, Mountain]);
    assert!(kawasaki_check(&cp, TOL).is_ok());
    assert!(maekawa_check(&cp).is_ok());
    assert!(vertex_flat_foldable(&cp, 0, TOL).is_ok());
    assert!(local_flat_foldability_check(&cp, TOL).is_ok());
}

// ===========================================================================
// Miura: el vértice canónico del proyecto
// ===========================================================================

/// GARANTIZA: la asignación M/V REAL del fixture del vértice Miura aislado
/// pliega plano.
///
/// No es un caso fácil: sus sectores son `[β, β, π−β, π−β]` con β ≈ 106.7°, así
/// que NO tiene ningún mínimo estricto y el Big-Little-Big clásico es VACÍO
/// aquí. Solo lo decide el crimp con mínimos no estrictos.
#[test]
fn single_vertex_miura_folds_flat() {
    let cp = CreasePattern::from_json_str(SINGLE_VERTEX_MIURA).unwrap();
    let sectors = cp.fold_sector_angles(0);
    let beta = PI - 1.0f64.atan2(0.3);
    assert_relative_eq!(sectors[0], beta, epsilon = 1e-12);
    assert_relative_eq!(sectors[1], beta, epsilon = 1e-12);
    assert_relative_eq!(sectors[2], PI - beta, epsilon = 1e-12);
    assert_relative_eq!(sectors[3], PI - beta, epsilon = 1e-12);

    // Ningún sector es un mínimo estricto: cada uno tiene un vecino IGUAL.
    // Ojo con el `TOL`, y no es cosmético: los dos sectores de π−β salen de
    // restas distintas (`180° − 106.7°` y `−106.7° − 180° + 360°`) y diferen en
    // ~1e-16. "Iguales" SOLO tiene sentido con tolerancia; comparar `f64` con
    // `==` vería aquí un mínimo estricto fantasma.
    assert_ne!(
        sectors[2], sectors[3],
        "los dos sectores π−β del Miura NO son bit-idénticos: por eso la igualdad va con tolerancia"
    );
    for i in 0..4 {
        let prev = sectors[(i + 3) % 4];
        let next = sectors[(i + 1) % 4];
        assert!(
            !(prev - sectors[i] > TOL && next - sectors[i] > TOL),
            "el sector {i} del Miura no puede ser un mínimo estricto"
        );
    }

    assert!(vertex_flat_foldable(&cp, 0, TOL).is_ok());
    assert!(local_flat_foldability_check(&cp, TOL).is_ok());
}

/// GARANTIZA: el vértice interior del fixture Miura 3x3 pliega plano con su
/// asignación real.
#[test]
fn miura_3x3_interior_vertex_folds_flat() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    assert_eq!(cp.interior_vertices().collect::<Vec<_>>(), vec![4]);
    assert!(local_flat_foldability_check(&cp, TOL).is_ok());
}

/// GARANTIZA: invertir UNA crease del vértice Miura rompe el plegado plano.
/// El fixture es M,M,V,M; con M,M,M,M ni siquiera hay dos creases opuestas.
#[test]
fn miura_vertex_breaks_when_the_valley_becomes_a_mountain() {
    let cp = CreasePattern::from_json_str(SINGLE_VERTEX_MIURA).unwrap();
    let sectors = cp.fold_sector_angles(0);
    let all_mountain = star_from_sectors(&sectors, &[Mountain; 4]);
    assert!(vertex_flat_foldable(&all_mountain, 0, TOL).is_err());
}

// ===========================================================================
// Conteo de asignaciones
// ===========================================================================

/// GARANTIZA: un vértice de grado 4 con ángulos GENÉRICOS que cumple Kawasaki
/// tiene EXACTAMENTE 4 asignaciones M/V plano-plegables.
///
/// Derivación (no es un número medido a posteriori):
/// sea `α_0 < α_1, α_3` el único mínimo estricto, con Kawasaki
/// `α_0 − α_1 + α_2 − α_3 = 0`.
/// 1. Big-Little-Big fuerza `µ(k_0) ≠ µ(k_1)` → 2 elecciones.
/// 2. Crimpar `α_0` funde `α_3, α_0, α_1` en `α_3 − α_0 + α_1`, que por Kawasaki
///    es exactamente `α_2`. Queda un cono de grado 2 con los dos sectores
///    IGUALES y creases `k_3`, `k_2`.
/// 3. El caso base exige `µ(k_2) = µ(k_3)` → 2 elecciones, independientes de (1).
///
/// Total: 2 × 2 = 4, de las 16 posibles y de las 8 que pasan Maekawa. O sea:
/// Maekawa deja pasar el doble de asignaciones de las que realmente pliegan.
#[test]
fn generic_degree4_vertex_has_exactly_four_flat_foldable_assignments() {
    let sectors = [deg(60.0), deg(90.0), deg(120.0), deg(90.0)];
    assert_relative_eq!(
        sectors[0] - sectors[1] + sectors[2] - sectors[3],
        0.0,
        epsilon = 1e-12
    );
    assert_eq!(count_flat_foldable_assignments(&sectors, TOL).unwrap(), 4);

    // Y la mitad de las que pasan Maekawa NO pliegan: el conteo lo confirma.
    let maekawa_ok = (0..16u32)
        .filter(|m| {
            let mountains = (0..4).filter(|i| m & (1 << i) != 0).count();
            mountains.abs_diff(4 - mountains) == 2
        })
        .count();
    assert_eq!(maekawa_ok, 8);
}

/// GARANTIZA: el vértice Miura de grado 4 (`[β, β, π−β, π−β]`) tiene EXACTAMENTE
/// 6 asignaciones plano-plegables, no 4 y no 8.
///
/// Derivación. Sin mínimo estricto, el BLB clásico no dice nada; manda el crimp
/// sobre la carrera de mínimos `{α_2, α_3}` (los dos `π−β`), con dos opciones:
/// (A) crimpar `α_2`: exige `µ(k_2) ≠ µ(k_3)`; funde `α_1, α_2, α_3` en
///     `β − (π−β) + (π−β) = β`, dejando el cono `[β, β]` con creases `k_1, k_0`
///     → el caso base exige `µ(k_0) = µ(k_1)`.
/// (B) crimpar `α_3`: exige `µ(k_3) ≠ µ(k_0)`; deja `[β, β]` con `k_2, k_1`
///     → el caso base exige `µ(k_1) = µ(k_2)`.
/// Cada rama admite 2 × 2 = 4 asignaciones, y comparten exactamente 2 (`MMMV` y
/// `VVVM`), así que |A ∪ B| = 4 + 4 − 2 = 6.
///
/// El contraste con los otros dos casos de grado 4 es la lección del módulo:
/// genérico → 4, Miura (pares adyacentes iguales) → 6, equiángulo → 8. Más
/// simetría = menos mínimos estrictos = menos ataduras del BLB = MÁS
/// asignaciones válidas. Las 8 de grado 4 pasan Maekawa siempre, así que Maekawa
/// solo acierta el recuento en el caso equiángulo.
#[test]
fn miura_degree4_vertex_has_six_flat_foldable_assignments() {
    let cp = CreasePattern::from_json_str(SINGLE_VERTEX_MIURA).unwrap();
    let sectors = cp.fold_sector_angles(0);
    assert_eq!(count_flat_foldable_assignments(&sectors, TOL).unwrap(), 6);

    // Las 2 que Maekawa deja pasar y NO pliegan son justo aquellas en las que
    // las 3 creases que delimitan la carrera de mínimos (k_2, k_3, k_0) son
    // iguales → BLB generalizado (|M − V| = 3 > 1).
    for mv in [
        [Mountain, Valley, Mountain, Mountain],
        [Valley, Mountain, Valley, Valley],
    ] {
        let cp = star_from_sectors(&sectors, &mv);
        assert!(maekawa_check(&cp).is_ok(), "{mv:?} pasa Maekawa");
        match vertex_flat_foldable(&cp, 0, TOL).unwrap_err().kind {
            FlatFoldViolationKind::GeneralizedBigLittleBig {
                creases,
                run_len,
                mountains,
                valleys,
                ..
            } => {
                assert_eq!(creases, vec![2, 3, 0]);
                assert_eq!(run_len, 2);
                assert_eq!(mountains.abs_diff(valleys), 3);
            }
            other => panic!("se esperaba GeneralizedBigLittleBig, se obtuvo {other:?}"),
        }
    }
}

/// GARANTIZA: el vértice de grado 4 EQUIÁNGULO (4 × 90°) tiene 8 asignaciones,
/// no 4. La simetría total elimina el mínimo estricto y con él la restricción
/// del BLB: quedan exactamente las 8 que pasan Maekawa (3M1V y 1M3V).
///
/// Es la comprobación de que el módulo NO trata el caso de ángulos iguales como
/// si fuera el genérico: si lo hiciera, contaría 4.
#[test]
fn equiangular_degree4_vertex_has_eight_flat_foldable_assignments() {
    let sectors = [deg(90.0); 4];
    assert_eq!(count_flat_foldable_assignments(&sectors, TOL).unwrap(), 8);
}

/// GARANTIZA: grado 2 (una recta por el vértice) → 2 asignaciones (las dos
/// mitades montaña, o las dos valle). Es el caso base del crimp, y coincide con
/// lo que dice Maekawa (`|2 − 0| = 2`).
#[test]
fn degree2_vertex_has_two_flat_foldable_assignments() {
    assert_eq!(count_flat_foldable_assignments(&[PI, PI], TOL).unwrap(), 2);
}

/// GARANTIZA: si Kawasaki falla, NINGUNA asignación pliega plano (Kawasaki es
/// necesaria). Y grados imposibles cuentan 0.
#[test]
fn impossible_vertices_count_zero() {
    // Suma alternada = 20°, no 0.
    let bad = [deg(80.0), deg(100.0), deg(90.0), deg(90.0)];
    assert_eq!(count_flat_foldable_assignments(&bad, TOL).unwrap(), 0);
    // Grado impar: Kawasaki no puede cumplirse.
    assert_eq!(
        count_flat_foldable_assignments(&[deg(120.0); 3], TOL).unwrap(),
        0
    );
    // Grado 0: no hay pliegues, luego Maekawa (necesaria) es inalcanzable.
    assert_eq!(count_flat_foldable_assignments(&[], TOL).unwrap(), 0);
    // Cono degenerado.
    assert_eq!(
        count_flat_foldable_assignments(&[0.0, PI, PI, 0.0], TOL).unwrap(),
        0
    );
    assert_eq!(
        count_flat_foldable_assignments(&[f64::NAN, PI, PI, PI], TOL).unwrap(),
        0
    );
}

/// GARANTIZA: el conteo declara su límite en vez de colgarse. Un grado enorme
/// devuelve error estructural, no un proceso bloqueado 2^d iteraciones.
#[test]
fn counting_declares_its_limit_instead_of_hanging() {
    let huge = vec![TAU / 40.0; MAX_COUNT_DEGREE + 2];
    let err = count_flat_foldable_assignments(&huge, TOL).unwrap_err();
    assert_eq!(err.degree, MAX_COUNT_DEGREE + 2);
    assert_eq!(err.max, MAX_COUNT_DEGREE);
}

// ===========================================================================
// Convenciones del engine
// ===========================================================================

/// GARANTIZA: los vértices de BORDE se ignoran SIEMPRE, igual que en
/// `kawasaki_check`. El fixture Miura 3x3 tiene 8 vértices de borde cuyos
/// ángulos no suman 2π y ninguno se reporta.
#[test]
fn boundary_vertices_are_ignored() {
    let cp = CreasePattern::from_json_str(MIURA_3X3).unwrap();
    let boundary: Vec<_> = (0..cp.vertices.len())
        .filter(|&v| cp.vertices[v].is_boundary)
        .collect();
    assert!(!boundary.is_empty());
    for v in boundary {
        assert!(
            vertex_flat_foldable(&cp, v, TOL).is_ok(),
            "el vértice de borde {v} no puede reportarse"
        );
    }
    // Y un vértice de borde que sería una violación clarísima si fuera interior.
    let mut cp = star_from_sectors(
        &[deg(60.0), deg(90.0), deg(120.0), deg(90.0)],
        &[Mountain, Mountain, Mountain, Valley],
    );
    cp.vertices[0].is_boundary = true;
    assert!(vertex_flat_foldable(&cp, 0, TOL).is_ok());
    assert!(local_flat_foldability_check(&cp, TOL).is_ok());
}

/// GARANTIZA: un vértice interior de grado impar se reporta como no plegable, y
/// uno fuera de rango como tal (nunca panic, nunca `Ok` silencioso).
#[test]
fn odd_degree_and_out_of_range_are_structural_errors() {
    let cp = star_from_sectors(&[deg(120.0); 3], &[Mountain, Mountain, Valley]);
    match vertex_flat_foldable(&cp, 0, TOL).unwrap_err().kind {
        FlatFoldViolationKind::DegreeNotFoldable { degree } => assert_eq!(degree, 3),
        other => panic!("se esperaba DegreeNotFoldable, se obtuvo {other:?}"),
    }
    assert_eq!(
        vertex_flat_foldable(&cp, 99, TOL).unwrap_err().kind,
        FlatFoldViolationKind::VertexOutOfRange
    );
}

/// GARANTIZA: una crease `Border` en un vértice INTERIOR se reporta como error
/// de modelado, no como asignación mala: ahí el papel se acaba y no hay cono de
/// 2π sobre el que aplicar el teorema.
#[test]
fn border_crease_at_interior_vertex_is_reported() {
    let mut cp = star_from_sectors(
        &[deg(90.0); 4],
        &[Mountain, Mountain, Mountain, CreaseAssignment::Valley],
    );
    cp.creases[2].assignment = CreaseAssignment::Border;
    match vertex_flat_foldable(&cp, 0, TOL).unwrap_err().kind {
        FlatFoldViolationKind::BorderCreaseAtInteriorVertex { crease } => assert_eq!(crease, 2),
        other => panic!("se esperaba BorderCreaseAtInteriorVertex, se obtuvo {other:?}"),
    }
}

/// GARANTIZA: las aristas `Flat` (triangulación auxiliar) NO dividen sectores,
/// exactamente como en `kawasaki_check`. Añadir una `Flat` en mitad de un sector
/// no cambia el veredicto.
#[test]
fn flat_creases_do_not_split_sectors() {
    let sectors = [deg(60.0), deg(90.0), deg(120.0), deg(90.0)];
    let mut cp = star_from_sectors(&sectors, &[Mountain, Valley, Mountain, Mountain]);
    assert!(vertex_flat_foldable(&cp, 0, TOL).is_ok());
    // Una arista auxiliar dentro del sector de 120° (dir. 150° + 60°).
    let dir: f64 = deg(210.0);
    cp.vertices.push(Vertex {
        position: Point2::new(dir.cos(), dir.sin()),
        is_boundary: true,
    });
    let last = cp.vertices.len() - 1;
    cp.creases.push(Crease {
        v0: 0,
        v1: last,
        assignment: CreaseAssignment::Flat,
        target_fold_angle: 0.0,
    });
    assert!(
        vertex_flat_foldable(&cp, 0, TOL).is_ok(),
        "una arista Flat no puede cambiar el veredicto"
    );
}

/// GARANTIZA: la salida es determinista — violaciones en orden ascendente de
/// `VertexId`, una por vértice.
#[test]
fn violations_are_reported_in_ascending_vertex_order() {
    // Dos vértices interiores independientes, ambos con BLB roto.
    let a = star_from_sectors(
        &[deg(60.0), deg(90.0), deg(120.0), deg(90.0)],
        &[Mountain, Mountain, Mountain, Valley],
    );
    let mut cp = CreasePattern {
        vertices: Vec::new(),
        creases: Vec::new(),
        faces: Vec::new(),
    };
    for copy in 0..3 {
        let base = cp.vertices.len();
        let dx = 10.0 * copy as f64;
        for v in &a.vertices {
            cp.vertices.push(Vertex {
                position: Point2::new(v.position.x + dx, v.position.y),
                is_boundary: v.is_boundary,
            });
        }
        for c in &a.creases {
            cp.creases.push(Crease {
                v0: c.v0 + base,
                v1: c.v1 + base,
                assignment: c.assignment,
                target_fold_angle: c.target_fold_angle,
            });
        }
    }
    let violations = local_flat_foldability_check(&cp, TOL).unwrap_err();
    let ids: Vec<_> = violations.iter().map(|v| v.vertex).collect();
    assert_eq!(ids, vec![0, 5, 10]);
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);
    // Repetible bit a bit.
    let again = local_flat_foldability_check(&cp, TOL).unwrap_err();
    assert_eq!(violations, again);
}

/// GARANTIZA: `local_flat_foldability_check` no toca las caras; un CP sin caras
/// se valida igual (misma convención que Kawasaki/Maekawa).
#[test]
fn faces_are_not_required() {
    let cp = star_from_sectors(
        &[deg(60.0), deg(90.0), deg(120.0), deg(90.0)],
        &[Mountain, Valley, Mountain, Mountain],
    );
    assert!(cp.faces.is_empty());
    assert!(local_flat_foldability_check(&cp, TOL).is_ok());
    let _ = Face { vertices: vec![] };
}

// ===========================================================================
// Propiedades (oráculos = teoremas independientes del algoritmo)
// ===========================================================================

/// Ángulos sectoriales de un vértice de grado `2n` que cumple Kawasaki POR
/// CONSTRUCCIÓN: se eligen `n` ángulos impares libres y los pares se derivan
/// para que la suma alternada sea 0 y el total 2π.
fn kawasaki_sectors(n: usize) -> impl Strategy<Value = Vec<f64>> {
    prop::collection::vec(0.05f64..1.0, 2 * n).prop_map(move |raw| {
        // Se separan las posiciones pares y las impares, y CADA grupo se
        // normaliza a suma π. Entonces Σ_par = Σ_impar = π → suma alternada = 0
        // (Kawasaki) y total = 2π, para cualquier vector `raw` positivo.
        let evens: Vec<f64> = raw.iter().step_by(2).copied().collect();
        let odds: Vec<f64> = raw.iter().skip(1).step_by(2).copied().collect();
        let se: f64 = evens.iter().sum();
        let so: f64 = odds.iter().sum();
        let mut out = Vec::with_capacity(2 * n);
        for i in 0..n {
            out.push(evens[i] / se * PI);
            out.push(odds[i] / so * PI);
        }
        out
    })
}

// ---------------------------------------------------------------------------
// Decisor de REFERENCIA (solo tests)
// ---------------------------------------------------------------------------

/// Recursión de crimp de referencia, con un espacio de búsqueda ESTRICTAMENTE
/// MAYOR que el del módulo: crimpa en TODO mínimo no estricto
/// (`α_{i-1} ≥ α_i ≤ α_{i+1}`), no solo en los mínimos GLOBALES.
///
/// Existe para auditar la única decisión de diseño delicada del módulo: que
/// baste con mirar los mínimos globales. Un crimp es físicamente realizable
/// siempre que la solapa quepa (`α_{i-1} ≥ α_i ≤ α_{i+1}`) y las creases sean
/// opuestas, así que este decisor es SANO; si además acepta algo que el módulo
/// rechaza, el módulo estaría perdiendo soluciones. No comparte una sola línea
/// con la implementación: si ambos coinciden, no es por construcción.
fn reference_foldable(sectors: &[f64], mv: &[bool], tol: f64) -> bool {
    let d = sectors.len();
    if d == 0 || !d.is_multiple_of(2) {
        return false;
    }
    if d == 2 {
        return (sectors[0] - sectors[1]).abs() <= tol && mv[0] == mv[1];
    }
    for i in 0..d {
        let prev = sectors[(i + d - 1) % d];
        let next = sectors[(i + 1) % d];
        // Mínimo NO estricto: la solapa cabe por ambos lados.
        if prev - sectors[i] < -tol || next - sectors[i] < -tol {
            continue;
        }
        if mv[i] == mv[(i + 1) % d] {
            continue;
        }
        let (p, n) = ((i + d - 1) % d, (i + 1) % d);
        let merged = sectors[p] - sectors[i] + sectors[n];
        let mut rs = vec![merged];
        let mut rmv = vec![mv[p]];
        let mut j = (n + 1) % d;
        while j != p {
            rs.push(sectors[j]);
            rmv.push(mv[j]);
            j = (j + 1) % d;
        }
        if reference_foldable(&rs, &rmv, tol) {
            return true;
        }
    }
    false
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 200, failure_persistence: None, ..ProptestConfig::default() })]

    /// GARANTIZA: restringir los crimps a los mínimos GLOBALES no pierde ninguna
    /// solución. El decisor de referencia explora un superconjunto (todo mínimo
    /// no estricto) y coincide asignación a asignación con el módulo.
    ///
    /// De paso audita `blb_scan`: el módulo aplica Big-Little-Big (clásico y
    /// generalizado) ANTES de la recursión, y la referencia no lo aplica en
    /// absoluto. Si el BLB estuviera mal implementado y rechazara de más, esta
    /// propiedad lo cazaría.
    #[test]
    fn restricting_crimps_to_global_minima_loses_no_solution(
        sectors in (1usize..=4).prop_flat_map(kawasaki_sectors)
    ) {
        let d = sectors.len();
        for mask in 0u32..(1u32 << d) {
            let mountain: Vec<bool> = (0..d).map(|i| mask & (1 << i) != 0).collect();
            let mv: Vec<CreaseAssignment> = mountain
                .iter()
                .map(|m| if *m { Mountain } else { Valley })
                .collect();
            let module = vertex_flat_foldable(&star_from_sectors(&sectors, &mv), 0, 1e-9).is_ok();
            let reference = reference_foldable(&sectors, &mountain, 1e-9);
            prop_assert_eq!(
                module, reference,
                "discrepancia en {:?} con {:?}: módulo={}, referencia={}",
                sectors, mv, module, reference
            );
        }
    }

    /// GARANTIZA (Kawasaki-Justin): la suma alternada = 0 es NECESARIA Y
    /// SUFICIENTE para que EXISTA alguna asignación M/V plano-plegable. El
    /// oráculo es el teorema, no el algoritmo: si el crimp fuera incompleto,
    /// aparecería un vértice que cumple Kawasaki y cuenta 0.
    #[test]
    fn kawasaki_holds_iff_some_assignment_folds_flat(
        sectors in (1usize..=4).prop_flat_map(kawasaki_sectors)
    ) {
        let count = count_flat_foldable_assignments(&sectors, 1e-9).unwrap();
        prop_assert!(count > 0, "Kawasaki se cumple por construcción → debe existir al menos una asignación; sectores {sectors:?}");
    }

    /// GARANTIZA (Kawasaki, dirección necesaria): romper la suma alternada por
    /// encima de la tolerancia deja el conteo en 0.
    #[test]
    fn breaking_kawasaki_leaves_no_foldable_assignment(
        sectors in (1usize..=4).prop_flat_map(kawasaki_sectors),
        bump in 0.01f64..0.5,
    ) {
        let mut broken = sectors.clone();
        broken[0] += bump;
        prop_assert_eq!(count_flat_foldable_assignments(&broken, 1e-9).unwrap(), 0);
    }

    /// GARANTIZA (Maekawa, teorema independiente): TODA asignación que el módulo
    /// declara plano-plegable cumple |M − V| = 2. Si el crimp fuera demasiado
    /// permisivo, esta propiedad lo delataría.
    #[test]
    fn every_flat_foldable_assignment_satisfies_maekawa(
        sectors in (1usize..=3).prop_flat_map(kawasaki_sectors)
    ) {
        let d = sectors.len();
        for mask in 0u32..(1u32 << d) {
            let mv: Vec<CreaseAssignment> = (0..d)
                .map(|i| if mask & (1 << i) != 0 { Mountain } else { Valley })
                .collect();
            let cp = star_from_sectors(&sectors, &mv);
            if vertex_flat_foldable(&cp, 0, 1e-9).is_ok() {
                let m = mv.iter().filter(|a| **a == Mountain).count();
                let v = d - m;
                prop_assert_eq!(m.abs_diff(v), 2, "Maekawa violado por una asignación aceptada: {:?} / {:?}", sectors, mv);
            }
        }
    }

    /// GARANTIZA (Big-Little-Big, teorema independiente): TODA asignación
    /// aceptada respeta el BLB clásico en todos sus mínimos estrictos.
    #[test]
    fn every_flat_foldable_assignment_satisfies_big_little_big(
        sectors in (1usize..=3).prop_flat_map(kawasaki_sectors)
    ) {
        let d = sectors.len();
        for mask in 0u32..(1u32 << d) {
            let mv: Vec<CreaseAssignment> = (0..d)
                .map(|i| if mask & (1 << i) != 0 { Mountain } else { Valley })
                .collect();
            let cp = star_from_sectors(&sectors, &mv);
            if vertex_flat_foldable(&cp, 0, 1e-9).is_err() {
                continue;
            }
            for i in 0..d {
                let prev = sectors[(i + d - 1) % d];
                let next = sectors[(i + 1) % d];
                if prev - sectors[i] > 1e-9 && next - sectors[i] > 1e-9 {
                    prop_assert_ne!(mv[i], mv[(i + 1) % d], "BLB violado en el sector {} de {:?}", i, sectors);
                }
            }
        }
    }

    /// GARANTIZA: el camino por CP (`vertex_flat_foldable`) y el camino por
    /// ángulos crudos (`count_flat_foldable_assignments`) coinciden. Son dos
    /// entradas al mismo núcleo y no pueden divergir.
    #[test]
    fn cp_path_and_raw_angles_path_agree(
        sectors in (1usize..=3).prop_flat_map(kawasaki_sectors)
    ) {
        let d = sectors.len();
        let mut via_cp = 0usize;
        for mask in 0u32..(1u32 << d) {
            let mv: Vec<CreaseAssignment> = (0..d)
                .map(|i| if mask & (1 << i) != 0 { Mountain } else { Valley })
                .collect();
            if vertex_flat_foldable(&star_from_sectors(&sectors, &mv), 0, 1e-9).is_ok() {
                via_cp += 1;
            }
        }
        prop_assert_eq!(via_cp, count_flat_foldable_assignments(&sectors, 1e-9).unwrap());
    }

    /// GARANTIZA: NUNCA panic con ángulos arbitrarios. Incluye degenerados
    /// (ceros, negativos), no finitos (NaN, ±inf) y grados 0/1/2. El conteo
    /// devuelve un `Result` o un número; jamás aborta.
    #[test]
    fn counting_never_panics_on_arbitrary_angles(
        angles in prop::collection::vec(
            prop_oneof![
                Just(0.0f64),
                Just(-1.0f64),
                Just(f64::NAN),
                Just(f64::INFINITY),
                Just(f64::NEG_INFINITY),
                Just(f64::MIN_POSITIVE),
                -10.0f64..10.0,
            ],
            0..=8,
        ),
        tolerance in prop_oneof![Just(0.0f64), Just(-1.0f64), Just(f64::NAN), 0.0f64..1.0],
    ) {
        let _ = count_flat_foldable_assignments(&angles, tolerance);
    }

    /// GARANTIZA: NUNCA panic por el camino del CP, ni siquiera con posiciones
    /// no finitas — que harían panic dentro de `cp::vertex_star` (`partial_cmp`
    /// + `unwrap` sobre NaN) si `flat_fold` no las filtrara ANTES.
    #[test]
    fn cp_path_never_panics_on_arbitrary_geometry(
        coords in prop::collection::vec(
            prop_oneof![
                Just(0.0f64),
                Just(f64::NAN),
                Just(f64::INFINITY),
                Just(f64::NEG_INFINITY),
                -5.0f64..5.0,
            ],
            0..=12,
        ),
        flags in prop::collection::vec(any::<bool>(), 0..=6),
    ) {
        let n = coords.len() / 2;
        let mut vertices = vec![Vertex { position: Point2::new(0.0, 0.0), is_boundary: false }];
        for i in 0..n {
            vertices.push(Vertex {
                position: Point2::new(coords[2 * i], coords[2 * i + 1]),
                is_boundary: false,
            });
        }
        let mut creases = Vec::new();
        for i in 0..n {
            creases.push(Crease {
                v0: 0,
                v1: i + 1,
                assignment: if flags.get(i).copied().unwrap_or(false) { Mountain } else { Valley },
                target_fold_angle: 0.0,
            });
        }
        let cp = CreasePattern { vertices, creases, faces: Vec::new() };
        let _ = local_flat_foldability_check(&cp, 1e-9);
        let _ = vertex_flat_foldable(&cp, 0, 1e-9);
    }
}
