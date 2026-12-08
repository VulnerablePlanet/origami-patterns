//! 11.0b — El Miura «por roles»: `InterpretJob` dice lo MISMO que el validador.
//!
//! La medición del lote 11 vio el Miura 3×3 `NotFlat {asignación: 2}` y el 4×4 `{asignación: 6}`
//! calculando por roles, y se sospechó del camino por roles. MEDIDO: no lo era. Ese Miura sale de
//! `generators::miura(_, _, 1.2, …)`, el fixture «mal asignado» de toda la batería de capas
//! (`flat_layers_oracle_test`, `flat_figure_test`, `protocol_test`…): su M/V rompe Big-Little-Big
//! en la mitad de los vértices, y `diagnose_flat` lo señala en los MISMOS vértices. Con todo
//! `MvReal` la M/V está fijada, la geometría admite otra elección, y `EmptyReason::Assignment` es
//! exactamente eso. Un Miura bien asignado (β ≤ 1,1, donde el generador acierta) pasa por roles
//! como `Assigned` sin tocar ninguna M/V.
//!
//! El generador con β > ~1,107 rad (el diálogo usa 1,05-1,48, por defecto 1,2) da ese Miura mal
//! asignado: es un defecto previo del GENERADOR, fuera de este cambio, pendiente de decisión del
//! usuario (ver apply-progress, «Lote 11 (tras la PARADA C)»).

use std::collections::BTreeSet;

use editor_core::generators;
use engine::assignment::job::{InterpretJob, InterpretOutcome, InterpretParams, InterpretStatus};
use engine::assignment::role::CreaseRole;
use engine::assignment::table::EmptyReason;
use engine::cp::CreasePattern;
use engine::flat_diagnosis::{diagnose_flat, FlatIssue};

fn cp(n: usize, beta: f64) -> CreasePattern {
    generators::miura(n, n, beta, 0.8, 1.0).expect("Miura válido").to_crease_pattern().unwrap()
}

/// Todo `MvReal` (la M/V del archivo, fija), el borde `Border`.
fn por_roles(cp: &CreasePattern) -> InterpretOutcome {
    let roles: Vec<CreaseRole> = cp
        .creases
        .iter()
        .map(|c| if c.assignment.is_fold() { CreaseRole::MvReal } else { CreaseRole::Border })
        .collect();
    let mut job = InterpretJob::new(cp, &roles, InterpretParams::default()).expect("1:1");
    loop {
        if let InterpretStatus::Done(o) = job.step(u64::MAX) {
            return o;
        }
    }
}

/// Vértices que el validador señala por sí solos (`LocalFlatFold`).
fn locales_del_validador(cp: &CreasePattern) -> BTreeSet<usize> {
    diagnose_flat(cp, &Default::default())
        .issues
        .iter()
        .filter_map(|i| match i {
            FlatIssue::LocalFlatFold { vertex, .. } => Some(*vertex),
            _ => None,
        })
        .collect()
}

#[test]
fn el_miura_mal_asignado_sale_not_flat_por_asignacion_donde_lo_dice_el_validador() {
    for (n, esperados) in [(3, 2), (4, 6)] {
        let cp = cp(n, 1.2);
        let validador = locales_del_validador(&cp);
        assert_eq!(validador.len(), esperados, "miura {n}×{n}: el fixture sigue mal asignado");
        let InterpretOutcome::NotFlat { vertices, unchecked } = por_roles(&cp) else {
            panic!("miura {n}×{n} mal asignado: debía ser NotFlat");
        };
        assert_eq!(unchecked, 0);
        assert!(
            vertices.iter().all(|v| v.reason == EmptyReason::Assignment),
            "miura {n}×{n}: la geometría admite otra elección; lo que no pliega es la M/V \
             fijada: {vertices:?}"
        );
        let por_roles: BTreeSet<usize> = vertices.iter().map(|v| v.vertex).collect();
        assert_eq!(por_roles, validador, "miura {n}×{n}: los mismos vértices que el validador");
    }
}

#[test]
fn el_miura_bien_asignado_pasa_por_roles_sin_tocar_su_mv() {
    for n in [3, 4] {
        let cp = cp(n, 0.9);
        assert!(locales_del_validador(&cp).is_empty(), "miura {n}×{n} β 0,9 pliega plano");
        match por_roles(&cp) {
            InterpretOutcome::Assigned { assigned, unfolded, .. } => {
                assert!(unfolded.is_empty());
                for (c, a) in cp.creases.iter().zip(&assigned.assignment) {
                    assert_eq!(c.assignment, *a, "miura {n}×{n}: la M/V real no se toca");
                }
            }
            otro => panic!("miura {n}×{n} bien asignado: {otro:?}"),
        }
    }
}
