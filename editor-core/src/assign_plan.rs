//! Qué se calcula al pulsar «Calcular montes y valles», decidido por el DOCUMENTO (D3 del
//! diseño): el patrón, el rol de cada pliegue y las referencias grises que se quedan fuera.
//!
//! Solo LEE el documento: calcular no lo cambia nunca (regla de oro). Lo que se aplica después,
//! con su Ctrl+Z, es cosa de [`crate::assign_apply::apply_assignment`] y de
//! [`crate::proposals::ProposalSet::accept`].

use crate::assign_apply::crease_elements;
use crate::document::{EditorDocument, ElementId, ElementKind};
use engine::assignment::job::InterpretParams;
use engine::assignment::role::CreaseRole;
use engine::cp::CreasePattern;
use engine::planar::PlanarError;

/// Cómo se pide el cálculo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recalc {
    /// «Calcular montes y valles»: los roles del documento tal cual.
    Normal,
    /// «Recalcular ignorando la asignación del archivo» (botón EXPLÍCITO): se parte de cero, las
    /// `MvReal` pasan a libres (`Free`). Nunca ocurre solo (decisión del usuario, D3).
    IgnoreFileAssignment,
}

/// Lo que hay que calcular.
#[derive(Debug, Clone)]
pub struct AssignPlan {
    /// El patrón del documento (`to_crease_pattern`).
    pub cp: CreasePattern,
    /// El rol de cada pliegue de `cp` (el de su trazo; `Border` para el papel y los cortes).
    pub roles: Vec<CreaseRole>,
    /// Las `Reference` que hay en `cp` ya son PROMOVIDAS (una referencia sin promover es un
    /// elemento `Reference`, que no entra al patrón): el cálculo debe verlas.
    pub promote_references: bool,
    /// Las referencias grises SIN promover: fuera del cálculo, materia de la propuesta de
    /// promoverlas (el informe las menciona).
    pub pending_references: Vec<ElementId>,
    /// Si el cálculo no tiene solución, ¿se repite SOLO «desde cero» (el reintento de
    /// `estado-plano`)? Únicamente sin trazos `MvReal` que plieguen: con montes y valles reales
    /// del archivo no se ignoran a escondidas.
    pub automatic_retry: bool,
    /// ¿Se ofrece el botón «Recalcular ignorando la asignación del archivo»? Con `MvReal`.
    pub offer_ignore_file: bool,
}

impl AssignPlan {
    /// Los parámetros del cálculo (`InterpretJob`) para este plan.
    pub fn params(&self) -> InterpretParams {
        InterpretParams {
            promote_references: self.promote_references,
            ..InterpretParams::default()
        }
    }
}

/// El plan de cálculo de `doc`. Error si el dibujo ni siquiera planariza.
pub fn assign_plan(doc: &EditorDocument, mode: Recalc) -> Result<AssignPlan, PlanarError> {
    let cp = doc.to_crease_pattern()?;
    let mut roles: Vec<CreaseRole> = crease_elements(doc, &cp)
        .into_iter()
        .map(|o| o.and_then(|id| doc.element(id)).map_or(CreaseRole::Border, |e| e.info.role))
        .collect();
    let mv_real = roles
        .iter()
        .zip(&cp.creases)
        .any(|(r, c)| *r == CreaseRole::MvReal && c.assignment.is_fold());
    let (automatic_retry, offer_ignore_file) = match mode {
        Recalc::Normal => (!mv_real, mv_real),
        Recalc::IgnoreFileAssignment => {
            for r in roles.iter_mut().filter(|r| **r == CreaseRole::MvReal) {
                *r = CreaseRole::Free;
            }
            (false, false)
        }
    };
    let promote_references = roles.contains(&CreaseRole::Reference);
    let pending_references = doc
        .elements()
        .iter()
        .filter(|e| {
            matches!(e.kind, ElementKind::Reference { .. }) && e.info.role == CreaseRole::Reference
        })
        .map(|e| e.id)
        .collect();
    Ok(AssignPlan {
        cp,
        roles,
        promote_references,
        pending_references,
        automatic_retry,
        offer_ignore_file,
    })
}
