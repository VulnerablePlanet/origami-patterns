//! Dominio de cada pliegue según su rol (tabla D3 del diseño).
//!
//! | Rol | Pliega | M/V |
//! |---|---|---|
//! | `Contour{parity}` | siempre | `m = P xor parity` (UNA `P` global) |
//! | `Ridge`, `Completion`, `Free` | siempre | libre |
//! | `Hinge`, `Reference` promovida | opcional («sin plegar») | libre |
//! | `MvReal` | siempre | la dibujada, fija |
//! | `Border`, `Reference` sin promover | — (no es variable) | — |
//!
//! `Free` no figura en la tabla D3: es el trazo sin convención reconocida, y su dominio es el
//! del asignador de hoy (pliega, M/V libre).
//!
//! La regla de oro vale aquí: el dominio nunca mueve geometría ni cambia una M/V real; solo
//! dice qué puede elegir el asignador.

use super::role::CreaseRole;

/// Si el trazo pliega.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FoldDomain {
    /// Pliega siempre (monte o valle).
    Always,
    /// Puede quedar «sin plegar» (el estado ternario: M, V o sin plegar).
    Optional,
}

/// Qué M/V puede tomar el trazo cuando pliega.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MvDomain {
    /// La M/V dibujada en el patrón (la del archivo), fija.
    Drawn,
    /// Monte o valle, a elegir.
    Free,
    /// `m = P xor parity` con la `P` global de los contornos.
    Parity(u8),
}

/// Dominio de un trazo que participa en el cálculo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CreaseDomain {
    pub fold: FoldDomain,
    pub mv: MvDomain,
}

/// Dominio de un trazo con rol `role`. `None` = no es variable del cálculo (borde, o referencia
/// cuya promoción el usuario NO ha aceptado: ni se pliega ni cambia de estado).
///
/// `promoted` solo cuenta para [`CreaseRole::Reference`]: `true` = el usuario aceptó pasarla a
/// pliegue.
pub fn crease_domain(role: CreaseRole, promoted: bool) -> Option<CreaseDomain> {
    let (fold, mv) = match role {
        CreaseRole::Border => return None,
        CreaseRole::Reference if !promoted => return None,
        CreaseRole::Reference | CreaseRole::Hinge => (FoldDomain::Optional, MvDomain::Free),
        CreaseRole::Contour { parity } => (FoldDomain::Always, MvDomain::Parity(parity)),
        CreaseRole::Ridge | CreaseRole::Completion | CreaseRole::Free => {
            (FoldDomain::Always, MvDomain::Free)
        }
        CreaseRole::MvReal => (FoldDomain::Always, MvDomain::Drawn),
    };
    Some(CreaseDomain { fold, mv })
}

/// Modo estructural ⇔ algún trazo con rol `Contour`, `Ridge`, `Hinge`, `Reference` o
/// `Completion`. Si no (sin roles, o solo `MvReal`/`Free`/`Border`), el cálculo es el camino de
/// hoy: `MvAssignJob` sin cambios.
pub fn structural_mode(roles: Option<&[CreaseRole]>) -> bool {
    roles.is_some_and(|roles| {
        roles.iter().any(|r| {
            matches!(
                r,
                CreaseRole::Contour { .. }
                    | CreaseRole::Ridge
                    | CreaseRole::Hinge
                    | CreaseRole::Reference
                    | CreaseRole::Completion
            )
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assignment::role::CreaseRole;

    fn dom(fold: FoldDomain, mv: MvDomain) -> Option<CreaseDomain> {
        Some(CreaseDomain { fold, mv })
    }

    #[test]
    fn dominio_por_rol() {
        use FoldDomain::{Always, Optional};
        // Contorno: pliega siempre, m = P xor parity con UNA P global.
        assert_eq!(
            crease_domain(CreaseRole::Contour { parity: 0 }, false),
            dom(Always, MvDomain::Parity(0))
        );
        assert_eq!(
            crease_domain(CreaseRole::Contour { parity: 1 }, false),
            dom(Always, MvDomain::Parity(1))
        );
        // Cresta y completación: pliegan siempre, m libre.
        assert_eq!(crease_domain(CreaseRole::Ridge, false), dom(Always, MvDomain::Free));
        assert_eq!(crease_domain(CreaseRole::Completion, false), dom(Always, MvDomain::Free));
        // Bisagra y referencia PROMOVIDA: libres, con «sin plegar».
        assert_eq!(crease_domain(CreaseRole::Hinge, false), dom(Optional, MvDomain::Free));
        assert_eq!(crease_domain(CreaseRole::Reference, true), dom(Optional, MvDomain::Free));
        // M/V real: pliega siempre con su M/V dibujada, fija.
        assert_eq!(crease_domain(CreaseRole::MvReal, false), dom(Always, MvDomain::Drawn));
        // Borde: sin variable.
        assert_eq!(crease_domain(CreaseRole::Border, false), None);
        // Referencia NO promovida: fuera del cálculo.
        assert_eq!(crease_domain(CreaseRole::Reference, false), None);
        // Libre (sin convención): lo que hace hoy el asignador, pliega con m libre.
        assert_eq!(crease_domain(CreaseRole::Free, false), dom(Always, MvDomain::Free));
        // `promoted` solo cambia la referencia.
        assert_eq!(crease_domain(CreaseRole::Hinge, true), crease_domain(CreaseRole::Hinge, false));
        assert_eq!(
            crease_domain(CreaseRole::MvReal, true),
            crease_domain(CreaseRole::MvReal, false)
        );
    }

    #[test]
    fn modo_estructural_solo_con_rol_estructural() {
        use CreaseRole::*;
        // Sin roles: el camino de hoy.
        assert!(!structural_mode(None));
        assert!(!structural_mode(Some(&[])));
        // Solo M/V real, libres y bordes: el camino de hoy.
        assert!(!structural_mode(Some(&[MvReal, Free, Border, MvReal])));
        // Basta UN trazo con rol estructural.
        for rol in
            [Contour { parity: 0 }, Contour { parity: 1 }, Ridge, Hinge, Reference, Completion]
        {
            assert!(structural_mode(Some(&[MvReal, Free, Border, rol])), "{rol:?}");
        }
    }
}
