//! BUG-001: la selección de RAMA en la bifurcación plana, fijada sobre los
//! patrones que el GENERADOR produce — que son los que el usuario ve.
//!
//! # Qué era
//!
//! El estado plano es un punto de bifurcación, y la rama del PLIEGUE SIMPLE
//! —doblar por una línea y dejar el resto del papel quieto— es un movimiento
//! rígido tan legítimo como el que el dibujo describe. El solver la elegía casi
//! siempre: 2 de 4 pliegues en un Miura 2×2, 3 de 12 en un 3×3, 4 de 24 en un
//! 4×4. `physics::rigid_trajectory` los rechazaba —con razón: es mejor un papel
//! aproximado que uno que contradice el dibujo— y acababan plegados por física,
//! con un 6–14 % de deformación, pudiendo plegarse exactos.
//!
//! # Por qué el test vive AQUÍ y no en el engine
//!
//! Porque un Miura escrito a mano es fácil de escribir MAL, y entonces el test
//! acusa al solver de un fallo que es del fixture. Me pasó escribiendo esto:
//! alternando los tramos verticales por FILA en vez de por COLUMNA, el 4×4 sale
//! con 4 de 24 pliegues doblados y la mitad de los signos en contra — BUG-001
//! clavado, salvo que el patrón no era un Miura plano-plegable. El generador
//! aplica `reassign_for_flat_foldability`, así que sus patrones sí lo son.
//!
//! La frontera del bug —qué patrones se rechazan CON RAZÓN— se fija aparte, en
//! `engine/tests/branch_test.rs`.

use editor_core::generators;
use engine::bar_hinge::{bar_hinge_solve, straight_cross_vertices, BarHingeConfig};
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::physics::{
    dihedral_angle, hinges_from_pattern, HingeKind, Material, PhysicsParams, PhysicsSession,
};

/// Hasta dónde conduce el plegado `physics::rigid_trajectory`.
const RIGID_FOLD_ANGLE: f64 = 0.99 * std::f64::consts::PI;
/// Cuánto tiene que doblarse un pliegue, respecto del más cerrado, para contar
/// como doblado DE VERDAD. Mismo criterio que la guarda del motor.
const DOBLADO: f64 = 0.3;

fn cp_de(
    d: Result<editor_core::document::EditorDocument, generators::GeneratorError>,
) -> CreasePattern {
    d.expect("el generador debe producir el documento")
        .to_crease_pattern()
        .expect("el patrón debe planarizar")
}

fn miuras() -> Vec<(String, CreasePattern)> {
    [(2, 2), (3, 3), (4, 4)]
        .iter()
        .map(|&(c, r)| {
            (
                format!("miura {c}×{r}"),
                cp_de(generators::miura(c, r, 0.7, 0.5, 0.3)),
            )
        })
        .collect()
}

/// Ángulos diédricos de los pliegues en el último fotograma, con su objetivo,
/// pidiendo el plegado COMPLETO con los signos del dibujo — que es exactamente
/// lo que `physics::rigid_trajectory` le pide al solver.
fn cierre_final(cp: &CreasePattern) -> Vec<(f64, f64)> {
    let mut objetivo = cp.clone();
    for c in objetivo.creases.iter_mut() {
        c.target_fold_angle = match c.assignment {
            CreaseAssignment::Mountain => -RIGID_FOLD_ANGLE,
            CreaseAssignment::Valley => RIGID_FOLD_ANGLE,
            _ => c.target_fold_angle,
        };
    }
    let t = bar_hinge_solve(&objetivo, &BarHingeConfig::default()).expect("el solver resuelve");
    let last = &t.frames.last().expect("hay fotogramas").positions;
    hinges_from_pattern(cp)
        .expect("las bisagras se extraen")
        .iter()
        .filter(|h| h.kind == HingeKind::Fold)
        .map(|h| (dihedral_angle(last, h.i, h.j, h.flap_a, h.flap_b), h.target_angle))
        .collect()
}

/// GARANTIZA: la rama elegida mueve el papel ENTERO, no un corte.
///
/// Es BUG-001. A la izquierda lo que había, medido; a la derecha lo que este
/// test exige:
///
/// | patrón    | antes   | ahora |
/// |-----------|---------|-------|
/// | Miura 2×2 | 2 de 4  | 4/4   |
/// | Miura 3×3 | 3 de 12 | 12/12 |
/// | Miura 4×4 | 4 de 24 | 24/24 |
#[test]
fn la_rama_elegida_mueve_el_papel_entero() {
    for (nombre, cp) in miuras() {
        let angulos = cierre_final(&cp);
        assert!(!angulos.is_empty(), "{nombre} debe tener pliegues");
        let mayor = angulos.iter().map(|(a, _)| a.abs()).fold(0.0_f64, f64::max);
        assert!(mayor > 0.0, "{nombre} no dobla nada");
        let doblados = angulos.iter().filter(|(a, _)| a.abs() >= DOBLADO * mayor).count();
        assert_eq!(
            doblados,
            angulos.len(),
            "{nombre} dobla {doblados} de {} pliegues: el solver ha vuelto a la rama del \
             PLIEGUE SIMPLE (BUG-001)",
            angulos.len()
        );
    }
}

/// GARANTIZA: y los dobla en el SENTIDO QUE EL DIBUJO DECLARA.
///
/// La otra mitad de BUG-001, y la que más tardó en caer: durante un tiempo la
/// rama movía el papel entero pero plegaba la mitad justa de las creases al
/// revés. Un papel que contradice el dibujo es peor que uno aproximado, así que
/// la guarda de signos del motor lo rechazaba igual y el arreglo no se notaba.
#[test]
fn los_pliegues_van_en_el_sentido_dibujado() {
    for (nombre, cp) in miuras() {
        let angulos = cierre_final(&cp);
        let mayor = angulos.iter().map(|(a, _)| a.abs()).fold(0.0_f64, f64::max);
        // Por debajo del 3 % del más cerrado el signo es ruido: ese pliegue está
        // esencialmente plano y no dice nada. Mismo criterio que el motor.
        let contra: Vec<f64> = angulos
            .iter()
            .filter(|(a, t)| a.abs() >= 0.03 * mayor && a.signum() != t.signum())
            .map(|(a, _)| a.to_degrees())
            .collect();
        assert!(
            contra.is_empty(),
            "{nombre} pliega {} creases contra el dibujo: {contra:?}",
            contra.len()
        );
    }
}

/// GARANTIZA: el visor los resuelve por el camino RÍGIDO, con isometría exacta.
///
/// El de extremo a extremo: de nada sirve que el solver encuentre la rama si la
/// guarda del motor la rechaza igual. Lo que se mide aquí es lo que el usuario
/// ve en pantalla.
#[test]
fn el_visor_los_pliega_por_el_camino_rigido() {
    for (nombre, cp) in miuras() {
        let s =
            PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
                .expect("la sesión arranca");
        // El camino rígido deja la trayectoria lista al construir; el de física
        // la va calculando a trozos.
        assert!(
            s.trajectory_is_ready(),
            "{nombre} ha caído al camino de física: la trayectoria rígida se rechazó"
        );
        let d = s.fold_distortion().expect("con recorrido hay distorsión");
        assert!(
            d < 1e-6,
            "{nombre}: el camino rígido es isométrico por construcción y sale con \
             {:.4} % de deformación",
            d * 100.0
        );
    }
}

/// GARANTIZA que el waterbomb NO se lea como BUG-001.
///
/// Cae al camino de física, igual que caían los Miura, y se parece mucho al bug.
/// No lo es: cada celda tiene un vértice interior que es un CRUCE DE RECTAS, y
/// ahí el pliegue simple es lo ÚNICO que sale del plano. Este test fija las dos
/// mitades —que cae a física Y que el motivo tiene nombre—, para que la próxima
/// vez el diagnóstico no haya que rehacerlo desde cero.
#[test]
fn el_waterbomb_cae_a_fisica_por_un_motivo_con_nombre() {
    for celdas in [1, 2, 3] {
        let cp = cp_de(generators::waterbomb(celdas, 0.3));
        let cruces = straight_cross_vertices(&cp);
        assert!(
            !cruces.is_empty(),
            "el waterbomb {celdas}×{celdas} debe tener cruces de rectas; si esto falla, \
             el motivo por el que no pliega rígido ha cambiado y hay que volver a medirlo"
        );
        let s =
            PhysicsSession::folded_from_pattern(&cp, &PhysicsParams::default(), Material::default())
                .expect("la sesión arranca");
        assert!(
            !s.trajectory_is_ready(),
            "el waterbomb {celdas}×{celdas} tiene {} cruces de rectas y aun así encontró \
             trayectoria rígida — si es cierto, la medida de `straight_cross_vertices` \
             se ha quedado corta y hay que rehacerla",
            cruces.len()
        );
    }
}

/// GARANTIZA que el camino de varios GDL no rechace por GRANDE lo que es
/// BARATO.
///
/// El tope era `creases plegables > 24`, y un acordeón de 29 pliegues no pasaba
/// — cuando ese patrón no tiene ni un vértice interior, o sea que su Jacobiano
/// no tiene filas y resolverlo cuesta 1 ms. Salía `NotSingleDof { detected: 29 }`
/// y el visor lo plegaba por física, pudiendo plegarlo exacto.
///
/// El tope ahora es sobre `p × vértices interiores`, que es la magnitud que
/// gobierna el coste de verdad. Ver `bar_hinge::multi_dof_trajectory`.
#[test]
fn un_patron_grande_pero_barato_no_se_rechaza_por_tamano() {
    let cp = cp_de(generators::accordion(30, 8, 40, 0.3));
    let plegables = cp.creases.iter().filter(|c| c.assignment.is_fold()).count();
    assert!(
        plegables > 24,
        "el caso debe superar el tope viejo para que el test muerda; tiene {plegables}"
    );
    assert_eq!(
        cp.interior_vertices().count(),
        0,
        "y debe ser de los baratos: sin vértices interiores no hay lazos que cerrar"
    );
    let angulos = cierre_final(&cp);
    let mayor = angulos.iter().map(|(a, _)| a.abs()).fold(0.0_f64, f64::max);
    let doblados = angulos.iter().filter(|(a, _)| a.abs() >= DOBLADO * mayor).count();
    assert_eq!(
        doblados,
        angulos.len(),
        "el acordeón de {plegables} pliegues debe doblarlos todos, y dobla {doblados}"
    );
}

/// GARANTIZA la COTA de plegado intermedio.
///
/// `intermediate_fold_ceiling` cuenta cruces de rectas en el dibujo PLANO y
/// deduce cuántos pliegues pueden estar a medio doblar a la vez sin estirar el
/// papel:
///
/// | patrón        | pliegues | cruces | cota |
/// |---------------|----------|--------|------|
/// | waterbomb 1×1 | 4        | 1      | 2    |
/// | waterbomb 2×2 | 20       | 4      | 12   |
/// | waterbomb 3×3 | 48       | 9      | 30   |
/// | waterbomb 4×4 | 88       | 16     | 56   |
///
/// Esa columna coincide EXACTAMENTE con lo que el solver rígido llegaba a doblar
/// cuando se le dejaba intentarlo (medido con el tope de `multi_dof_trajectory`
/// levantado): dos cálculos sin nada en común, cuatro coincidencias. Hoy no se
/// puede reproducir aquí porque la puerta por motivo de ese camino corta antes
/// —lo comprueba `el_waterbomb_cae_a_fisica_por_un_motivo_con_nombre`—, así que
/// lo que este test fija es la cota, y la confirmación queda escrita en el
/// doc-comment de la función.
#[test]
fn la_cota_de_plegado_intermedio() {
    use engine::bar_hinge::intermediate_fold_ceiling;
    for (celdas, esperada) in [(1usize, 2usize), (2, 12), (3, 30), (4, 56)] {
        let cp = cp_de(generators::waterbomb(celdas, 0.3));
        let plegables = cp.creases.iter().filter(|c| c.assignment.is_fold()).count();
        assert_eq!(
            intermediate_fold_ceiling(&cp),
            esperada,
            "la cota del waterbomb {celdas}×{celdas} cambió (tiene {plegables} pliegues):              si el generador cambió el patrón hay que volver a medir, y si no, la cuenta              de cruces está mal"
        );
    }
}

/// GARANTIZA que la cota no muerde donde no debe: un patrón sin cruces de rectas
/// puede plegar TODOS sus pliegues a medio camino, y la cota tiene que decirlo.
#[test]
fn sin_cruces_la_cota_no_quita_nada() {
    use engine::bar_hinge::intermediate_fold_ceiling;
    for (nombre, cp) in miuras() {
        let plegables = cp.creases.iter().filter(|c| c.assignment.is_fold()).count();
        assert_eq!(
            intermediate_fold_ceiling(&cp),
            plegables,
            "{nombre} no tiene cruces de rectas: la cota debe dejarle sus {plegables} pliegues"
        );
    }
}
