//! Verificación independiente de la figura (2B.1): capas en orden y sin autointersección.
//!
//! Nada de lo que hace [`crate::flat_figure::build_flat_figure`] se reutiliza aquí: la
//! comprobación lee solo la MALLA (triángulos, nodos, alturas) y el estado de capas, así que un
//! error de la construcción no puede esconderse a sí mismo.
//!
//! * [`verify_strata`]: dos triángulos de caras distintas solo se solapan en 2D si cubren el
//!   MISMO triángulo del plano (la triangulación es conforme y única por celda). Para cada
//!   pareja así, el estado de capas dice cuál está encima y el centroide de esa tiene que estar
//!   ESTRICTAMENTE más alto.
//! * [`figure_self_intersects`]: el predicado de contacto de la física
//!   (`ccd::self_intersects`) sobre la malla. Salta las parejas que comparten un nodo
//!   (adyacentes por definición), de ahí que la comprobación de estratos sea la que caza las
//!   capas coplanares.
//! * [`certify_figure`]: las dos juntas, con error tipado. Nunca se entrega una figura que no
//!   pase por aquí (invariante I8).
//!
//! Solo `+ − × ÷` y orden determinista (`BTreeMap`).

use crate::ccd::{self_intersects, CollisionMesh};
use crate::flat_figure::zfield::{FlatFigure, ZFieldError, ZNote};
use crate::flat_layers::state::LayerState;
use nalgebra::Point3;
use std::collections::BTreeMap;

/// Por qué un par de triángulos viola el orden de las capas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrataViolationKind {
    /// El estado no dice cuál de las dos caras está encima.
    Unordered,
    /// La cara que el estado pone encima no está estrictamente más alta.
    NotAbove,
}

/// Una pareja de triángulos que cubren el mismo triángulo del plano con las capas mal puestas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StrataViolation {
    /// Índices en [`FlatFigure::triangles`].
    pub triangles: [usize; 2],
    /// Las caras de esos triángulos.
    pub faces: [u32; 2],
    pub kind: StrataViolationKind,
}

/// Parejas de triángulos que violan el orden de capas (vacío = figura estratificada).
pub fn verify_strata(fig: &FlatFigure, state: &LayerState) -> Vec<StrataViolation> {
    let pos = fig.positions_3d();
    let mut groups: BTreeMap<[u32; 3], Vec<usize>> = BTreeMap::new();
    for (i, t) in fig.triangles.iter().enumerate() {
        let mut key = t.nodes.map(|n| fig.nodes.get(n as usize).map_or(u32::MAX, |n| n.point));
        key.sort_unstable();
        groups.entry(key).or_default().push(i);
    }
    let zc = |i: usize| -> f64 {
        let t = &fig.triangles[i];
        t.nodes.iter().map(|&n| pos.get(n as usize).map_or(0.0, |p| p.z)).sum::<f64>() / 3.0
    };
    let mut bad = Vec::new();
    for members in groups.values() {
        for (a, &i) in members.iter().enumerate() {
            for &j in &members[a + 1..] {
                let (fi, fj) = (fig.triangles[i].face, fig.triangles[j].face);
                let kind = match state.above(fi as usize, fj as usize) {
                    Some(true) if zc(i) <= zc(j) => StrataViolationKind::NotAbove,
                    Some(false) if zc(j) <= zc(i) => StrataViolationKind::NotAbove,
                    None => StrataViolationKind::Unordered,
                    _ => continue,
                };
                bad.push(StrataViolation { triangles: [i, j], faces: [fi, fj], kind });
            }
        }
    }
    bad
}

/// ¿Se atraviesa la malla de la figura? (`ccd::self_intersects` sobre sus triángulos, con el
/// plano como referencia de los BVH.) Una malla con índices fuera de rango no se puede
/// verificar y cuenta como atravesada.
pub fn figure_self_intersects(fig: &FlatFigure) -> bool {
    let pos = fig.positions_3d();
    let flat: Vec<Point3<f64>> = pos.iter().map(|p| Point3::new(p.x, p.y, 0.0)).collect();
    let tris: Vec<[usize; 3]> = fig.triangles.iter().map(|t| t.nodes.map(|n| n as usize)).collect();
    let expected = tris.len();
    let mesh = CollisionMesh::from_triangles(tris, &flat);
    if mesh.triangles.len() != expected {
        return true;
    }
    self_intersects(&mesh, &pos)
}

/// Certifica la figura: capas en orden estricto y sin autointersección.
///
/// Si falla, `Pinch` cuando algún [`ZNote::InteriorContact`] explica el fallo (el primero cuyas
/// caras toquen una pareja violada; si la violación es solo de intersección, el primero), y
/// `ZInfeasible` cuando ningún pellizco lo explica. En ambos casos NO hay figura.
pub fn certify_figure(fig: &FlatFigure, state: &LayerState) -> Result<(), ZFieldError> {
    let strata = verify_strata(fig, state);
    let intersects = strata.is_empty() && figure_self_intersects(fig);
    if strata.is_empty() && !intersects {
        return Ok(());
    }
    let notes: Vec<(usize, &Vec<usize>)> = fig
        .notes
        .iter()
        .map(|n| match n {
            ZNote::InteriorContact { point, faces } => (*point, faces),
        })
        .collect();
    let explained = notes
        .iter()
        .find(|(_, faces)| {
            strata.iter().any(|v| v.faces.iter().any(|&f| faces.contains(&(f as usize))))
        })
        .or_else(|| notes.first());
    match explained {
        Some((point, faces)) => Err(ZFieldError::Pinch { point: *point, faces: (*faces).clone() }),
        None if !strata.is_empty() => {
            Err(ZFieldError::ZInfeasible("las capas de la figura no siguen el orden del estado"))
        }
        None => Err(ZFieldError::ZInfeasible("la figura se atraviesa a si misma")),
    }
}
