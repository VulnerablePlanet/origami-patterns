//! El plegado por física ASIENTA: no se degrada si lo dejas correr.
//!
//! # Qué estaba mal
//!
//! El estiramiento del papel al terminar el recorrido no era un equilibrio: era
//! una foto de un estado que deambulaba. Dejando la simulación correr con el
//! objetivo FIJO en el plegado completo, el estado se DEGRADABA — el `non_rigid`
//! pasaba del 8.5 % de estirado al 20.4 % y uno de sus pliegues se desplomaba
//! del 98 % al 1.4 %; el waterbomb 3×3 llegaba al 30 %.
//!
//! La causa: las bisagras se resuelven después de las barras, así que la última
//! palabra sobre la longitud de una barra la tenía el pliegue. El papel se
//! estiraba obedeciendo, y nada lo devolvía. Ver
//! [`IntegratorParams::isometry_passes`], que la sesión enciende.
//!
//! Lo que este test fija NO es un valor de estiramiento —ese depende del patrón
//! y hay figuras que de verdad no tienen forma isométrica— sino que **el número
//! no empeore por seguir mirando**. Eso sí es una promesa que se puede cumplir.

use engine::ccd::active_contacts;
use engine::cp::CreasePattern;
use engine::physics::*;

const NON_RIGID: &str = include_str!("fixtures/non_rigid.json");
const MIURA_3X3: &str = include_str!("fixtures/miura_3x3.json");
const SINGLE_VERTEX: &str = include_str!("fixtures/single_vertex_miura.json");

/// Sesión lista para plegar, sin trayectoria precalculada: aquí se quiere
/// SIMULAR, que es donde vive la deriva.
fn sesion(cp: &CreasePattern) -> PhysicsSession {
    let mut s = PhysicsSession::from_pattern(cp, &PhysicsParams::default(), Material::default())
        .expect("la sesión arranca");
    for h in s.hinges.iter_mut() {
        if h.kind == HingeKind::Fold {
            h.rest_angle = h.target_angle;
        }
    }
    // Siembra fuera del plano: romper la bifurcación, como hace la sesión real.
    let corta = s.state.bars.iter().map(|b| b.rest_length).fold(f64::INFINITY, f64::min);
    let amp = corta * 0.01;
    let hinges = s.hinges.clone();
    for h in hinges.iter().filter(|h| h.kind == HingeKind::Fold) {
        let dir = if h.target_angle >= 0.0 { 1.0 } else { -1.0 };
        s.state.positions[h.flap_a].coords.z += amp * dir;
        s.state.positions[h.flap_b].coords.z -= amp * dir;
    }
    s
}

/// Un paso del bucle de producción a un progreso dado.
fn paso(s: &mut PhysicsSession, progreso: f64) {
    let contactos = active_contacts(&s.mesh, &s.state.positions, s.contact_thickness);
    let mut propuesta = s.state.clone();
    xpbd_step_with_contacts(
        &mut propuesta,
        &s.hinges,
        &s.material,
        &s.integrator,
        &s.pinned,
        progreso,
        &contactos,
        s.contact_thickness,
    );
    let salida = advance_with_ccd(&mut s.state, &s.mesh, &propuesta.positions, &s.ccd, s.safety);
    if salida == StepOutcome::Full {
        s.state.velocities = propuesta.velocities;
    }
}

/// GARANTIZA: el papel no se estira MÁS por dejarlo correr.
///
/// Se recorre el plegado entero y luego se dan 2000 pasos más con el objetivo
/// quieto. El estiramiento puede quedarse donde está —hay figuras sin forma
/// isométrica y eso no lo arregla ningún solver— pero no puede DISPARARSE.
///
/// El margen es generoso a propósito (un 60 % sobre lo que había al terminar el
/// recorrido): lo que se persigue no es una cota fina sino la diferencia entre
/// asentarse y desbocarse, y esa es de factor 2–3 en lo medido.
#[test]
fn el_papel_no_se_estira_mas_por_dejarlo_correr() {
    for (nombre, json) in [
        ("non_rigid", NON_RIGID),
        ("miura_3x3", MIURA_3X3),
        ("single_vertex", SINGLE_VERTEX),
    ] {
        let cp = CreasePattern::from_json_str(json).expect("fixture válido");
        let mut s = sesion(&cp);
        for k in 0..=120 {
            for _ in 0..8 {
                paso(&mut s, k as f64 / 120.0);
            }
        }
        let al_terminar = max_bar_strain(s.positions(), &s.state.bars);
        for _ in 0..2000 {
            paso(&mut s, 1.0);
        }
        let despues = max_bar_strain(s.positions(), &s.state.bars);
        assert!(
            despues <= al_terminar * 1.6 + 1e-3,
            "{nombre} se degrada al seguir simulando: {:.2} % -> {:.2} %. El estado no \
             está asentado, y entonces el número que se enseña depende de dónde se pare \
             el reloj (ver `IntegratorParams::isometry_passes`)",
            al_terminar * 100.0,
            despues * 100.0
        );
    }
}

/// GARANTIZA: y los pliegues tampoco se ABREN por dejarlo correr.
///
/// La otra mitad, y la que más se veía: al `non_rigid` se le desplomaba un
/// pliegue del 98 % al 1.4 % de cierre mientras el mando seguía al máximo. Un
/// papel que se despliega solo mientras lo miras es el fallo más difícil de
/// explicarle a quien lo está mirando.
#[test]
fn los_pliegues_no_se_abren_solos() {
    let cp = CreasePattern::from_json_str(NON_RIGID).expect("fixture válido");
    let mut s = sesion(&cp);
    for k in 0..=120 {
        for _ in 0..8 {
            paso(&mut s, k as f64 / 120.0);
        }
    }
    let cierre = |s: &PhysicsSession| -> f64 {
        let pos = s.positions();
        s.hinges
            .iter()
            .filter(|h| h.kind == HingeKind::Fold)
            .map(|h| dihedral_angle(pos, h.i, h.j, h.flap_a, h.flap_b).abs())
            .fold(f64::INFINITY, f64::min)
            / std::f64::consts::PI
    };
    let al_terminar = cierre(&s);
    for _ in 0..2000 {
        paso(&mut s, 1.0);
    }
    let despues = cierre(&s);
    assert!(
        despues >= al_terminar * 0.5,
        "el pliegue más abierto pasó del {:.1} % al {:.1} % de cierre con el mando quieto \
         al máximo: el papel se despliega solo",
        al_terminar * 100.0,
        despues * 100.0
    );
}
