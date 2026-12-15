//! El Miura «MAL ASIGNADO»: el fixture que rompe Big-Little-Big a propósito.
//!
//! Hasta la tarea 11.0c, `generators::miura` con β = 1,2 daba este patrón SIN QUERER: calculaba la
//! columna de cada pliegue con `round`, y con un desfase de fila cot β < 0,5 (β > ~1,107) las filas
//! desplazadas no cambiaban de fase. Una batería de tests de capas lo usaba como su ejemplo de
//! asignación imposible (`Unsatisfiable` por `TacoTortilla`, `NotFlat` por Big-Little-Big…). El
//! generador ya pliega con todo β, así que el ejemplo se construye aquí a mano: la GEOMETRÍA del
//! generador (que no cambió) y, encima, la regla de asignación de antes, explícita.
//!
//! Comprobado al migrar: para (4, 4, 1,2, 0,8, 1,0), (4, 4, 1,2, 0,6, 0,5) y (3, 3, 1,2, 0,8, 1,0)
//! el resultado es IDÉNTICO (JSON byte a byte) al `CreasePattern` que daba el generador viejo, de
//! modo que cada test migrado comprueba exactamente lo mismo que antes.
//!
//! Se comparte entre crates con `#[path]` (solo depende de `engine`).

use engine::cp::{CreaseAssignment, CreasePattern};

/// Reasigna la M/V de un Miura generado con la regla VIEJA (columna por `round`). `row_height` es
/// la `scale` con la que se generó. La geometría y la magnitud de los ángulos no se tocan.
pub fn miura_mal_asignado(mut cp: CreasePattern, row_height: f64) -> CreasePattern {
    for i in 0..cp.creases.len() {
        let crease = &cp.creases[i];
        if !matches!(crease.assignment, CreaseAssignment::Mountain | CreaseAssignment::Valley) {
            continue;
        }
        let (a, b) = (cp.vertices[crease.v0].position, cp.vertices[crease.v1].position);
        let horizontal = (a.y - b.y).abs() <= row_height * 1e-9;
        let columna = (a.x.min(b.x) / row_height).round() as i64;
        let paridad = if horizontal { 0 } else { 1 };
        let valley = (columna + paridad).rem_euclid(2) == 0;
        let crease = &mut cp.creases[i];
        crease.assignment =
            if valley { CreaseAssignment::Valley } else { CreaseAssignment::Mountain };
        let mag = crease.target_fold_angle.abs();
        crease.target_fold_angle = if valley { mag } else { -mag };
    }
    cp
}
