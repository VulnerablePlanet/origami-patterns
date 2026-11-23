//! El ROL de cada trazo: qué es en el dibujo del autor, separado de su M/V.
//!
//! El rol lo CLASIFICA el import (`formats`), lo GUARDA el documento por trazo y lo LEE el
//! asignador para decidir el dominio de cada pliegue ([`super::domain`]). Viaja en paralelo a
//! `cp.creases` (un rol por crease). Clasificar nunca cambia la geometría ni inventa M/V.

use serde::{Deserialize, Serialize};

/// Qué es un trazo en el dibujo del autor.
///
/// `Default` = [`CreaseRole::MvReal`]: un trazo dibujado por el usuario o leído de un archivo
/// con montes y valles reales (y todo `.origami` antiguo) conserva su asignación.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CreaseRole {
    /// Monte o valle REAL del archivo: se respeta tal cual.
    #[default]
    MvReal,
    /// Color no M/V sin convención reconocida: pliega, con M/V libre (el asignador de hoy).
    Free,
    /// Borde del papel: no es variable.
    Border,
    /// Cresta (rojo en la convención de Lang): pliega siempre, M/V libre.
    Ridge,
    /// Bisagra (azul en Lang): puede quedar sin plegar.
    Hinge,
    /// Contorno (verde/marrón en Lang): pliega siempre y su M/V es `P xor parity`, con UNA
    /// variable global `P` compartida por todos los contornos. `parity` vale 0 o 1.
    Contour { parity: u8 },
    /// Línea de referencia (gris, auxiliar de `.cp`): fuera del cálculo hasta que el usuario
    /// acepte su promoción a pliegue.
    Reference,
    /// Tramo añadido al aceptar una completación propuesta: pliega siempre, M/V libre.
    Completion,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crease_role_serde_ida_y_vuelta() {
        let todos = [
            CreaseRole::MvReal,
            CreaseRole::Free,
            CreaseRole::Border,
            CreaseRole::Ridge,
            CreaseRole::Hinge,
            CreaseRole::Contour { parity: 0 },
            CreaseRole::Contour { parity: 1 },
            CreaseRole::Reference,
            CreaseRole::Completion,
        ];
        for rol in todos {
            let json = serde_json::to_string(&rol).expect("serializa");
            let vuelta: CreaseRole = serde_json::from_str(&json).expect("deserializa");
            assert_eq!(vuelta, rol, "{json}");
        }
        assert_eq!(CreaseRole::default(), CreaseRole::MvReal);
    }
}
