//! Cuándo se afina el plegado 3D y cuándo se avisa de que no se afina.
//!
//! El afinado (NEB) mejora el recorrido por física, pero cuesta MUCHO más que
//! calcularlo y compite con la interfaz por el hilo principal: en la web, con
//! Hu Tao, quedaba la UI a ~5 Hz con «como mucho 58 min más». Aquí vive la
//! decisión, PURA y sin Bevy dentro del tablero de decisión:
//!
//! 1. [`gate`]: ¿es ya el momento de decidir? Depende del estado de la figura
//!    certificada del patrón de AHORA. Si su pista es recorrible, la barra
//!    recorre ESE plegado y afinar el otro sería gastar CPU para nadie.
//! 2. [`decide`]: con la puerta abierta, ¿arranca? Solo si hay algo que ganar y
//!    el coste que estima el MOTOR cabe bajo el tope. El cliente no reimplementa
//!    la estimación: la recibe.

use std::time::Duration;

use crate::final_figure::{FigureState, FinalFigureRes, TrackState};

/// Tope del coste estimado del afinado, en tiempo de TRABAJO. Por encima, no
/// arranca. Documentado en nativo: 4×4, 30 s; 5×5, 14 s; 6×6, 21 s; Hu Tao en la
/// web, ~3 700 s.
pub const COST_CAP: Duration = Duration::from_secs(120);

/// Si ya se puede decidir sobre el afinado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// Todavía no se sabe qué gobernará el 3D: se espera sin gastar nada.
    Wait,
    /// Gobierna (o gobernará) la pista: no se afina y se suelta lo que hubiera.
    Never,
    /// La pista no va a gobernar: se puede afinar si aporta y cabe.
    Allowed,
}

/// Qué hacer con el afinado ahora.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Aún no: no se hace nada.
    Wait,
    /// Soltar el afinado que hubiera en curso.
    Release,
    /// Arrancar el afinado.
    Start,
    /// No se afina y NO se avisa (no hay ancla, o ya es bueno).
    SkipSilently,
    /// No se afina por caro: el panel «Plegado» lo avisa.
    SkipCost,
}

/// La puerta de D1, mirando la figura del patrón de AHORA (`current_hash`).
///
/// Se mira `playable_track()` y no `drives`: `drives` es falso durante la
/// transición 2D↔3D y en el 2D, y ahí la pista SÍ va a gobernar.
pub fn gate(figure: &FinalFigureRes, shows_document: bool) -> Gate {
    // Un modelo ajeno (preset, candidato, IA): la figura del documento no lo
    // gobierna, y esperarla sería esperar algo que no va a llegar.
    if !shows_document {
        return Gate::Allowed;
    }
    let Some(now) = figure.current_hash else {
        return Gate::Wait;
    };
    if figure.playable_track().is_some() {
        return Gate::Never;
    }
    // Todo lo demás depende de SI el estado habla del patrón de ahora: si es de
    // otro, el sistema de la figura lo va a recalcular y aún no se sabe nada.
    let fallida = matches!(&figure.state, FigureState::Failed { hash, .. } if *hash == now);
    let aproximada = matches!(&figure.track, TrackState::Approximate { hash, .. } if *hash == now);
    if fallida || aproximada || figure.cancelled_hash == Some(now) {
        Gate::Allowed
    } else {
        Gate::Wait
    }
}

/// La decisión de D2. `can_refine` y `estimate` son perezosos: con la puerta
/// cerrada no se paga ninguno (`can_refine` reconstruye el estado plegado).
/// `estimate` es la del motor ([`engine::physics::PhysicsSession::refinement_estimate`]).
pub fn decide(
    gate: Gate,
    can_refine: impl FnOnce() -> bool,
    estimate: impl FnOnce() -> Option<Duration>,
) -> Decision {
    match gate {
        Gate::Wait => Decision::Wait,
        Gate::Never => Decision::Release,
        Gate::Allowed => {
            // Primero lo barato de descartar (sin ancla no hay nada que estimar);
            // `None` es «sin recorrido entero»: tampoco hay qué afinar.
            if !can_refine() {
                return Decision::SkipSilently;
            }
            match estimate() {
                None => Decision::SkipSilently,
                Some(coste) if coste > COST_CAP => Decision::SkipCost,
                Some(_) => Decision::Start,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::final_figure::{Approximation, Blame, FigureFailure};
    use crate::track_view::TrackPose;
    use engine::cp::CreasePattern;
    use engine::fold_track::{FoldTrack, TrackStatus};
    use engine::physics::{Material, PhysicsParams, PhysicsSession};
    use std::cell::Cell;
    use std::sync::Arc;

    /// Una pista mínima de un triángulo y un fotograma (suficiente para tener pose).
    fn track(status: TrackStatus) -> FoldTrack {
        FoldTrack {
            status,
            metrics: Default::default(),
            diagonal: 1.0,
            paper: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            triangles: vec![[0, 1, 2]],
            tri_face: vec![0],
            frames: vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            fold_t: vec![1.0],
            arc: vec![1.0],
            pen_offsets: vec![],
            pen_tris: vec![],
        }
    }

    fn approx() -> Approximation {
        Approximation { summary: String::new(), items: Vec::new() }
    }

    /// Una figura del patrón de huella 7 con la pista dada.
    fn figure(track: TrackState) -> FinalFigureRes {
        let mut f = FinalFigureRes::default();
        f.current_hash = Some(7);
        f.track = track;
        f
    }

    fn complete(hash: u64) -> TrackState {
        let t = track(TrackStatus::Complete);
        TrackState::Complete {
            hash,
            pose: TrackPose::of(&t).unwrap(),
            track: Arc::new(t),
            approx: None,
        }
    }

    fn partial(hash: u64) -> TrackState {
        let t = track(TrackStatus::Complete);
        TrackState::Partial {
            hash,
            pose: TrackPose::of(&t).unwrap(),
            track: Arc::new(t),
            why: approx(),
        }
    }

    fn failed(hash: u64) -> FigureState {
        FigureState::Failed {
            hash,
            failure: FigureFailure {
                blame: Blame::Engine,
                summary: String::new(),
                items: Vec::new(),
            },
        }
    }

    /// GARANTIZA la tabla de la puerta, fila a fila. Cambiar `Wait` por `Allowed`
    /// en cualquier fila de «aún no se sabe» la rompe: es la mutación que haría
    /// arrancar el afinado antes de saber si la pista va a gobernar.
    #[test]
    fn la_puerta_sigue_la_tabla_de_d1() {
        // Aún no se sabe: sin huella, en reposo, calculando la figura o su pista.
        let mut sin_huella = FinalFigureRes::default();
        sin_huella.current_hash = None;
        assert_eq!(gate(&sin_huella, true), Gate::Wait, "sin huella");
        assert_eq!(gate(&figure(TrackState::Pending), true), Gate::Wait, "reposo");
        let mut calculando = figure(TrackState::Pending);
        calculando.state = FigureState::Computing { job: 1, hash: 7, phase: None, units: 0 };
        assert_eq!(gate(&calculando, true), Gate::Wait, "calculando la figura");
        let pista = figure(TrackState::Computing { job: 1, hash: 7, fold_t: 0.5, stage: None });
        assert_eq!(gate(&pista, true), Gate::Wait, "calculando la pista");
        // Lo calculado es de OTRO patrón: se va a recalcular, así que aún no se sabe.
        assert_eq!(gate(&figure(complete(6)), true), Gate::Wait, "pista de otro patrón");
        assert_eq!(gate(&figure(partial(6)), true), Gate::Wait, "pista parcial de otro patrón");
        let mut otro = figure(TrackState::Pending);
        otro.state = failed(6);
        assert_eq!(gate(&otro, true), Gate::Wait, "fallo de otro patrón");
        assert_eq!(
            gate(&figure(TrackState::Approximate { hash: 6, why: approx() }), true),
            Gate::Wait,
            "aproximada de otro patrón"
        );

        // Gobierna la pista: nunca.
        assert_eq!(gate(&figure(complete(7)), true), Gate::Never, "pista completa");
        assert_eq!(gate(&figure(partial(7)), true), Gate::Never, "pista parcial");

        // La pista no va a gobernar: se puede.
        let mut fallo = figure(TrackState::Pending);
        fallo.state = failed(7);
        assert_eq!(gate(&fallo, true), Gate::Allowed, "figura fallida");
        assert_eq!(
            gate(&figure(TrackState::Approximate { hash: 7, why: approx() }), true),
            Gate::Allowed,
            "pista aproximada"
        );
        let mut cancelado = figure(TrackState::Pending);
        cancelado.cancelled_hash = Some(7);
        assert_eq!(gate(&cancelado, true), Gate::Allowed, "cancelado por el usuario");
        let mut cancelado_otro = figure(TrackState::Pending);
        cancelado_otro.cancelled_hash = Some(6);
        assert_eq!(gate(&cancelado_otro, true), Gate::Wait, "cancelaste OTRO patrón");

        // Un modelo ajeno al documento: la figura del documento no lo gobierna.
        assert_eq!(gate(&figure(TrackState::Pending), false), Gate::Allowed, "ajeno, en reposo");
        assert_eq!(gate(&figure(complete(7)), false), Gate::Allowed, "ajeno, con pista");
    }

    /// GARANTIZA que la decisión sigue D2: sin ancla se calla, por encima del tope
    /// se avisa y por debajo se arranca (119 s sí, 120 s sí, 121 s no).
    #[test]
    fn decide_sigue_d2() {
        let est = |s: u64| move || Some(Duration::from_secs(s));
        assert_eq!(decide(Gate::Allowed, || false, est(1)), Decision::SkipSilently, "sin ancla");
        assert_eq!(
            decide(Gate::Allowed, || true, || None),
            Decision::SkipSilently,
            "sin recorrido"
        );
        assert_eq!(decide(Gate::Allowed, || true, est(121)), Decision::SkipCost);
        assert_eq!(decide(Gate::Allowed, || true, est(120)), Decision::Start, "el tope cabe");
        assert_eq!(decide(Gate::Allowed, || true, est(119)), Decision::Start);
        assert_eq!(decide(Gate::Never, || true, est(1)), Decision::Release);
        assert_eq!(decide(Gate::Wait, || true, est(1)), Decision::Wait);
    }

    /// GARANTIZA que con la puerta cerrada no se paga nada: ni la comprobación
    /// del ancla ni la estimación (la primera reconstruye el estado plegado).
    #[test]
    fn con_la_puerta_cerrada_no_se_calcula_nada() {
        let llamadas = Cell::new(0);
        for g in [Gate::Wait, Gate::Never] {
            decide(
                g,
                || {
                    llamadas.set(llamadas.get() + 1);
                    true
                },
                || {
                    llamadas.set(llamadas.get() + 1);
                    None
                },
            );
        }
        assert_eq!(llamadas.get(), 0);
        // Y sin ancla tampoco se estima.
        decide(
            Gate::Allowed,
            || false,
            || {
                llamadas.set(llamadas.get() + 1);
                None
            },
        );
        assert_eq!(llamadas.get(), 0, "sin ancla no hay nada que estimar");
    }

    /// GARANTIZA, con las magnitudes MEDIDAS, que Hu Tao no arranca el afinado y
    /// un recorrido barato sí. En la web Hu Tao gastaba ~100 ms por tarea durante
    /// «58 min más»: con el trabajo medido de su recorrido (12.7 s en nativo) la
    /// estimación del motor sale en cientos de segundos y la política avisa. El
    /// 4×4 de waterbomb (449 ms de recorrido, ~30 s de afinado documentado)
    /// arranca.
    #[test]
    fn hu_tao_no_arranca_y_un_recorrido_barato_si() {
        let cp = CreasePattern::from_json_str(include_str!(
            "../../engine/tests/fixtures/non_rigid.json"
        ))
        .unwrap();
        let mut s = PhysicsSession::folded_from_pattern(
            &cp,
            &PhysicsParams::default(),
            Material::default(),
        )
        .unwrap();
        s.precompute_trajectory(120); // las 121 imágenes de siempre
        let con =
            |trabajo: Duration| decide(Gate::Allowed, || true, || s.refinement_estimate(trabajo));
        assert_eq!(
            con(Duration::from_millis(12_736)),
            Decision::SkipCost,
            "Hu Tao: 12,7 s de recorrido"
        );
        assert_eq!(con(Duration::from_millis(7_816)), Decision::SkipCost, "GenericMan16: 7,8 s");
        assert_eq!(con(Duration::from_millis(449)), Decision::Start, "4×4: 449 ms");
    }
}
