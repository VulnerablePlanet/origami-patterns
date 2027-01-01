//! El aviso del plegado por física (elástico) y su coherencia con el veredicto de la figura plana.
//!
//! Son dos preguntas distintas: si el papel pliega RÍGIDO (la física) y si el patrón pliega PLANO
//! (la figura certificada, que llega de un trabajo en segundo plano). El usuario ve un solo mensaje,
//! así que el aviso de la física no puede afirmar nada sobre el dibujo que el veredicto de la figura
//! desmienta, ni adelantarse a un veredicto que aún no ha llegado.
//!
//! La decisión del texto vive aquí, pura. El sistema que la aplica es `sync_physics_mesh`.

use crate::final_figure::{Blame, FigureState};

/// Qué se sabe del patrón como figura plana.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlatVerdict {
    /// El veredicto aún no ha llegado (se está calculando o ni siquiera ha empezado).
    Pending,
    /// El patrón pliega plano: la figura está certificada.
    Valid,
    /// El patrón tiene un error que impide plegarlo plano.
    PatternError,
    /// Nada que decir del dibujo: el motor no pudo decidirlo (límite, tiempo) o lleva curvas.
    Unknown,
}

/// El veredicto de la figura para el patrón de huella `doc_hash`.
pub fn flat_verdict(state: &FigureState, doc_hash: Option<u64>) -> FlatVerdict {
    if state.hash() != doc_hash {
        return FlatVerdict::Pending;
    }
    match state {
        FigureState::Ready { .. } => FlatVerdict::Valid,
        FigureState::Curved { .. } => FlatVerdict::Unknown,
        FigureState::Failed { failure, .. } => match failure.blame {
            Blame::Pattern => FlatVerdict::PatternError,
            Blame::Engine => FlatVerdict::Unknown,
        },
        FigureState::Idle | FigureState::Computing { .. } => FlatVerdict::Pending,
    }
}

/// Por qué la física no encontró un plegado rígido.
#[derive(Debug, Clone, PartialEq)]
pub enum ElasticKind {
    /// Cruces de dos rectas: `cruces` vértices, y como mucho `tope` de `total` pliegues a medio doblar.
    Crossings { cruces: usize, tope: usize, total: usize },
    /// El simulador no halló la forma exacta y no hay un motivo del dibujo que lo explique.
    NoExactForm,
}

/// Los datos del aviso elástico, medidos una vez.
#[derive(Debug, Clone, PartialEq)]
pub struct ElasticNotice {
    pub kind: ElasticKind,
    /// Estirado del papel en pantalla, en fracción (0.05 = 5 %).
    pub distortion: f64,
    /// Lo que el afinado en segundo plano tenga que contar (ya redactado).
    pub refinement_note: Option<String>,
}

/// El texto del aviso, o `None` si no debe verse.
///
/// Con la pista al mando (`track_drives`) la barra recorre el plegado certificado y la física
/// calla: el aviso sobraría.
pub fn elastic_text(
    notice: &ElasticNotice,
    flat: FlatVerdict,
    track_drives: bool,
) -> Option<String> {
    if track_drives {
        return None;
    }
    let pct = notice.distortion * 100.0;
    let mut text = match &notice.kind {
        ElasticKind::Crossings { cruces, tope, total } => format!(
            "Plegado elástico: esta figura no tiene plegado rígido. {cruces} de sus vértices son \
             un cruce de dos rectas. Por ahí el papel solo puede doblarse por una de las dos a la \
             vez. Como mucho {tope} de sus {total} pliegues pueden estar a medio doblar sin \
             estirar el papel. Para cerrarlos todos tiene que curvarse, y eso es lo que ves, con \
             un {pct:.0} % de estirado."
        ),
        ElasticKind::NoExactForm => format!(
            "Plegado aproximado: el simulador no ha encontrado la forma exacta de esta figura. \
             El papel de la pantalla sale estirado un {pct:.0} %. La forma real puede existir: es \
             un límite del simulador con patrones de varios vértices."
        ),
    };
    if let Some(nota) = &notice.refinement_note {
        text.push_str(nota);
    }
    text.push_str(match flat {
        FlatVerdict::Valid => " No es un fallo de tu dibujo ni del simulador.",
        FlatVerdict::Pending => " Comprobando si el patrón pliega plano…",
        FlatVerdict::PatternError => {
            " Además, el patrón tiene errores que impiden plegarlo por etapas: revisa el panel \
             Plegado."
        }
        FlatVerdict::Unknown => "",
    });
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::final_figure::FigureFailure;

    fn cruces() -> ElasticNotice {
        ElasticNotice {
            kind: ElasticKind::Crossings { cruces: 136, tope: 511, total: 677 },
            distortion: 0.05,
            refinement_note: None,
        }
    }

    fn fallo(blame: Blame) -> FigureState {
        FigureState::Failed {
            hash: 7,
            failure: FigureFailure { blame, summary: "x".into(), items: Vec::new() },
        }
    }

    /// GARANTIZA que con un error del patrón el aviso NO dice que el dibujo esté bien y remite
    /// al panel Plegado.
    #[test]
    fn un_error_del_patron_no_se_niega_y_remite_al_panel() {
        let t = elastic_text(&cruces(), FlatVerdict::PatternError, false).unwrap();
        assert!(!t.contains("No es un fallo de tu dibujo"), "{t}");
        assert!(t.ends_with("revisa el panel Plegado."), "{t}");
    }

    /// GARANTIZA que sin veredicto el aviso no concluye nada sobre el dibujo.
    #[test]
    fn con_el_veredicto_pendiente_no_se_concluye_nada() {
        let t = elastic_text(&cruces(), FlatVerdict::Pending, false).unwrap();
        assert!(!t.contains("No es un fallo de tu dibujo"), "{t}");
        assert!(t.ends_with("Comprobando si el patrón pliega plano…"), "{t}");
    }

    /// GARANTIZA que con la figura válida se conserva el sentido y sin mayúsculas enfáticas.
    #[test]
    fn con_la_figura_valida_se_conserva_el_sentido() {
        let t = elastic_text(&cruces(), FlatVerdict::Valid, false).unwrap();
        assert!(t.contains("136 de sus vértices"), "{t}");
        assert!(t.contains("5 % de estirado"), "{t}");
        assert!(t.ends_with("No es un fallo de tu dibujo ni del simulador."), "{t}");
        assert!(!t.contains("ELASTICO") && !t.contains("RIGIDO"), "{t}");
    }

    /// GARANTIZA que con la pista al mando el aviso no se muestra, sea cual sea el veredicto.
    #[test]
    fn con_la_pista_al_mando_no_se_muestra() {
        for v in [
            FlatVerdict::Pending,
            FlatVerdict::Valid,
            FlatVerdict::PatternError,
            FlatVerdict::Unknown,
        ] {
            assert_eq!(elastic_text(&cruces(), v, true), None, "{v:?}");
        }
    }

    /// GARANTIZA el mapeo del estado de la figura: pendiente hasta que llega, y solo un fallo del
    /// patrón cuenta como error del patrón.
    #[test]
    fn el_estado_de_la_figura_se_traduce_al_veredicto() {
        assert_eq!(flat_verdict(&FigureState::Idle, Some(7)), FlatVerdict::Pending);
        let computing = FigureState::Computing { job: 1, hash: 7, phase: None, units: 0 };
        assert_eq!(flat_verdict(&computing, Some(7)), FlatVerdict::Pending);
        assert_eq!(flat_verdict(&fallo(Blame::Pattern), Some(7)), FlatVerdict::PatternError);
        assert_eq!(flat_verdict(&fallo(Blame::Engine), Some(7)), FlatVerdict::Unknown);
        // el resultado de otro patrón no cuenta
        assert_eq!(flat_verdict(&fallo(Blame::Pattern), Some(8)), FlatVerdict::Pending);
    }
}
