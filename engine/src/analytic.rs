//! Relación analítica cerrada del vértice grado 4 plano-plegable.
//!
//! Para un vértice interior de grado 4 que cumple Kawasaki con un par de
//! creases COLINEALES (una recta que atraviesa el vértice) y un par de creases
//! en ZIGZAG (espejo respecto de esa recta), la cinemática de plegado rígido
//! tiene exactamente 1 grado de libertad y admite una relación cerrada tipo
//! Huffman/Tachi entre los ángulos diédricos de ambos pares.
//!
//! Derivación completa en `docs/analytic-degree4.md`. Resumen de la única rama
//! de plegado rígido suave que arranca del estado plano:
//!
//! ```text
//!   rho_col_2 = -rho_col_1             (par COLINEAL: igual magnitud, signo OPUESTO)
//!   rho_zig_2 =  rho_zig_1             (par ZIGZAG: igual magnitud, MISMO signo)
//!   tan(rho_col / 2) = cos(beta) * tan(rho_zig / 2)
//! ```
//!
//! donde `beta` es el ángulo sectorial pequeño (entre una crease colineal y la
//! crease zigzag adyacente). El factor `cos(beta) < 1` implica que la crease
//! colineal SIEMPRE se pliega menos que la zigzag.
//!
//! IMPORTANTE (asignación montaña/valle): con esta geometría el par colineal
//! es forzosamente uno montaña y otro valle, y el par zigzag comparte tipo.
//! El patrón "colineal del mismo tipo + zigzag opuestas" solo cierra la
//! holonomía del vértice en el estado totalmente plegado (rho_col = ±pi), una
//! rama singular DESCONECTADA del estado plano y por tanto no alcanzable por
//! una trayectoria rígida. Ver la nota en `docs/analytic-degree4.md`.
//!
//! La relación se valida numéricamente en los tests de este módulo verificando
//! que la holonomía del vértice (producto de las rotaciones de plegado
//! alrededor de las direcciones planas REALES de cada crease de la fixture) es
//! la identidad para un barrido denso del parámetro de plegado.

/// Ángulo diédrico (con signo) de la crease colineal a partir del de la crease
/// zigzag, dado el ángulo sectorial pequeño `beta`.
///
/// Relación cerrada: `tan(rho_col/2) = cos(beta) * tan(rho_zig/2)`.
///
/// El valor devuelto comparte signo con `rho_zigzag` (pues `cos(beta) > 0`) y
/// es la MAGNITUD con signo del par colineal; las dos creases colineales del
/// vértice toman este valor con signos opuestos (ver [`Degree4Dihedrals`]).
pub fn collinear_from_zigzag(beta: f64, rho_zigzag: f64) -> f64 {
    2.0 * (beta.cos() * (rho_zigzag / 2.0).tan()).atan()
}

/// Inversa de [`collinear_from_zigzag`]: ángulo (con signo) de la crease zigzag
/// a partir del de la crease colineal.
///
/// Relación cerrada: `tan(rho_zig/2) = tan(rho_col/2) / cos(beta)`.
pub fn zigzag_from_collinear(beta: f64, rho_collinear: f64) -> f64 {
    2.0 * ((rho_collinear / 2.0).tan() / beta.cos()).atan()
}

/// Los cuatro ángulos diédricos del vértice grado 4.
///
/// - `collinear_pos` / `collinear_neg`: las dos creases del par colineal;
///   misma magnitud, signo opuesto.
/// - `zigzag_a` / `zigzag_b`: las dos creases del par zigzag; idénticas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Degree4Dihedrals {
    /// Crease colineal con el signo de la magnitud base (mismo signo que la zigzag).
    pub collinear_pos: f64,
    /// Crease colineal opuesta: `-collinear_pos`.
    pub collinear_neg: f64,
    /// Primera crease zigzag (conductora).
    pub zigzag_a: f64,
    /// Segunda crease zigzag: idéntica a la primera.
    pub zigzag_b: f64,
}

/// Resuelve los cuatro ángulos diédricos del vértice grado 4 tomando la crease
/// zigzag como conductora. `beta` es el ángulo sectorial pequeño entre una
/// crease colineal y la crease zigzag adyacente.
pub fn dihedrals_driven_by_zigzag(beta: f64, rho_zigzag: f64) -> Degree4Dihedrals {
    let collinear = collinear_from_zigzag(beta, rho_zigzag);
    Degree4Dihedrals {
        collinear_pos: collinear,
        collinear_neg: -collinear,
        zigzag_a: rho_zigzag,
        zigzag_b: rho_zigzag,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nalgebra::{Matrix3, Rotation3, Unit, Vector2, Vector3};

    // Fixture real: vértice único grado 4 en el origen. Se reutilizan sus
    // posiciones para extraer las direcciones planas reales de cada crease.
    const SINGLE_VERTEX_MIURA: &str =
        include_str!("../tests/fixtures/single_vertex_miura.json");

    /// Rotación de plegado alrededor del eje (dirección plana real de la
    /// crease, embebida en z=0) por el ángulo diédrico `rho`.
    fn fold_rotation(axis_xy: Vector2<f64>, rho: f64) -> Rotation3<f64> {
        let axis = Unit::new_normalize(Vector3::new(axis_xy.x, axis_xy.y, 0.0));
        Rotation3::from_axis_angle(&axis, rho)
    }

    /// Rol geométrico de cada crease de la estrella del vértice.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Role {
        /// Crease con pareja antipodal: par colineal (recta que atraviesa el vértice).
        Collinear,
        /// Crease del par en zigzag.
        Zigzag,
    }

    /// Extrae, del vértice interior de la fixture y usando sus POSICIONES
    /// reales: el ángulo sectorial pequeño `beta`, las direcciones salientes en
    /// orden ciclico de la estrella, y el rol geométrico de cada crease.
    fn interior_vertex_geometry() -> (f64, Vec<Vector2<f64>>, Vec<Role>) {
        use crate::cp::CreasePattern;
        let cp = CreasePattern::from_json_str(SINGLE_VERTEX_MIURA).unwrap();
        let v = cp.interior_vertices().next().expect("hay un vértice interior");
        let sectors = cp.sector_angles(v);
        let beta = sectors.iter().cloned().fold(f64::INFINITY, f64::min);

        let star = cp.vertex_star(v);
        let dirs: Vec<Vector2<f64>> = star
            .iter()
            .map(|&c| {
                let crease = &cp.creases[c];
                let other = if crease.v0 == v { crease.v1 } else { crease.v0 };
                (cp.vertices[other].position - cp.vertices[v].position).normalize()
            })
            .collect();

        // Una crease es colineal si existe otra saliente antipodal (dot ~ -1).
        let roles = dirs
            .iter()
            .map(|d| {
                let antipode = dirs.iter().any(|e| d.dot(e) < -1.0 + 1e-9);
                if antipode { Role::Collinear } else { Role::Zigzag }
            })
            .collect();

        (beta, dirs, roles)
    }

    /// VERIFICACIÓN DE RIGOR (independiente de `bar_hinge_solve`): la holonomía
    /// del vértice —producto de las rotaciones de plegado alrededor de las
    /// direcciones planas reales de cada crease, en orden ciclico— debe ser la
    /// identidad para todo el barrido del parámetro de plegado si la relación
    /// analítica es correcta. Residuo exigido < 1e-12.
    #[test]
    fn loop_closure_is_identity_over_dense_sweep() {
        let (beta, dirs, roles) = interior_vertex_geometry();
        assert_eq!(dirs.len(), 4, "vértice grado 4");
        assert_eq!(
            roles.iter().filter(|r| **r == Role::Collinear).count(),
            2,
            "un par colineal"
        );

        let mut max_residual = 0.0_f64;
        let n = 4000;
        let limit = std::f64::consts::PI - 1e-3; // evitar la singularidad en ±pi
        for k in 0..=n {
            let rho_zig = -limit + 2.0 * limit * (k as f64) / (n as f64);
            let rho_col = collinear_from_zigzag(beta, rho_zig);

            // Par zigzag: mismo valor. Par colineal: signos opuestos.
            let mut collinear_sign = 1.0;
            let mut product = Rotation3::<f64>::identity();
            for i in 0..4 {
                let rho = match roles[i] {
                    Role::Zigzag => rho_zig,
                    Role::Collinear => {
                        let s = collinear_sign * rho_col;
                        collinear_sign = -collinear_sign;
                        s
                    }
                };
                product *= fold_rotation(dirs[i], rho);
            }

            let residual = (product.matrix() - Matrix3::identity()).abs().max();
            max_residual = max_residual.max(residual);
        }

        println!("residuo máximo de la holonomía = {max_residual:e}");
        assert!(
            max_residual < 1e-12,
            "residuo máximo de la holonomía {max_residual:e} >= 1e-12"
        );
    }

    /// Coherencia analítica: `collinear_from_zigzag` y `zigzag_from_collinear`
    /// son inversas exactas.
    #[test]
    fn collinear_zigzag_relations_are_inverse() {
        let beta = 1.279_f64;
        for k in -30..=30 {
            let rho_z = k as f64 * 0.1;
            let rho_c = collinear_from_zigzag(beta, rho_z);
            let back = zigzag_from_collinear(beta, rho_c);
            assert!((back - rho_z).abs() < 1e-12);
        }
    }

    /// La relación mantiene el orden esperado: la crease colineal se pliega
    /// menos que la zigzag (|rho_col| < |rho_zig|) para todo pliegue no trivial.
    #[test]
    fn collinear_folds_less_than_zigzag() {
        let (beta, _dirs, _roles) = interior_vertex_geometry();
        for k in 1..=20 {
            let rho_z = k as f64 * 0.15;
            let rho_c = collinear_from_zigzag(beta, rho_z);
            assert!(rho_c.abs() < rho_z.abs());
            assert!(rho_c.signum() == rho_z.signum());
        }
    }

    /// Imprime los targets refinados con precisión f64 completa. Ejecutar con
    /// `-- --nocapture`.
    #[test]
    fn print_refined_targets() {
        let (beta, _dirs, _roles) = interior_vertex_geometry();
        let driver = -std::f64::consts::FRAC_PI_2;
        let collinear = collinear_from_zigzag(beta, driver);
        println!("beta          = {beta:.17}");
        println!("cos(beta)     = {:.17}", beta.cos());
        println!("zigzag driver = {driver:.17}");
        println!("collinear +   = {collinear:.17}");
        println!("collinear -   = {:.17}", -collinear);
    }
}
