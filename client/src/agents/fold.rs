//! Cómo quedó el plegado 3D, para el agente: las mismas medidas y frases que ve el usuario en el
//! panel. Aquí no se calcula nada.

use agent_tools::edit::Pt;
use editor_core::document::EditorDocument;
use engine::fold_track::FoldTrack;
use figure_protocol::CulpritGeom;
use mcp_server::{FoldReport, FoldState, Motion, Place, MAX_PLACES};

use crate::final_figure::{
    computing_progress, notice, FailureItem, FigureState, FinalFigureRes, Notice, TrackState,
};
use crate::track_stages::penetration_share;

/// `None` si del patrón de ahora no hay nada: ni se ha pedido, o es el resultado de otro.
pub(super) fn report(figure: &FinalFigureRes, doc: &EditorDocument) -> Option<FoldReport> {
    if matches!(figure.state, FigureState::Idle) {
        return None;
    }
    let hash = doc.validation_hash();
    if figure.state.hash() != Some(hash) {
        return None;
    }
    let mut out = FoldReport { state: FoldState::Complete, ..Default::default() };
    if let TrackState::Complete { hash: of, track, .. }
    | TrackState::Refining { hash: of, track, .. }
    | TrackState::Partial { hash: of, track, .. } = &figure.track
    {
        out.motion = (*of == hash).then(|| motion(track));
    }
    match notice(&figure.state, &figure.track, Some(hash)) {
        None => {}
        Some(Notice::Computing { .. }) => {
            let done = computing_progress(&figure.state, &figure.track);
            out.state = FoldState::Computing;
            out.percent = Some((100.0 * done) as u8);
        }
        Some(Notice::PatternError(failure)) => {
            out.state = FoldState::PatternError;
            explain(&mut out, &failure.summary, &failure.items);
        }
        Some(Notice::Approximate { summary, items }) => {
            out.state = FoldState::Unavailable;
            explain(&mut out, summary, items);
        }
        Some(Notice::StageFailed { summary, items }) => {
            out.state = FoldState::Partial;
            explain(&mut out, summary, items);
        }
        Some(Notice::ApproxStages { summary, items }) => explain(&mut out, summary, items),
        // La barra ya llega a la figura: el agente no espera a que la física afine el camino.
        Some(Notice::Refining { .. }) => {
            out.message = Some(
                "El plegado ya llega a la figura final. Se está afinando el movimiento, que por \
                 ahora estira el papel por el camino."
                    .to_string(),
            );
        }
        Some(Notice::Curved { summary } | Notice::ApproxMotion { summary, .. }) => {
            explain(&mut out, summary, &[])
        }
    }
    Some(out)
}

fn explain(out: &mut FoldReport, summary: &str, items: &[FailureItem]) {
    out.message = Some(summary.to_string());
    out.places = items.iter().filter_map(place).take(MAX_PLACES).collect();
}

fn place(item: &FailureItem) -> Option<Place> {
    let at = match &item.geom {
        CulpritGeom::Point(p) => vec![*p],
        CulpritGeom::Segment(ends) => ends.to_vec(),
        CulpritGeom::Polygon(corners) => corners.clone(),
        CulpritGeom::None => return None,
    };
    let at = at.into_iter().map(|[x, y]| Pt { x, y }).collect();
    Some(Place { what: item.text.clone(), at })
}

fn tenths(v: f64) -> f64 {
    (10.0 * v).round() / 10.0
}

fn motion(track: &FoldTrack) -> Motion {
    let m = &track.metrics;
    let mut approximate: Vec<u32> = m.approximate.iter().map(|a| a.stage).collect();
    approximate.sort_unstable();
    approximate.dedup();
    Motion {
        stages: m.stages.max(1),
        approximate_stages: approximate.len(),
        crossing_percent: m.pen_measured.then(|| tenths(penetration_share(m).unwrap_or(0.0))),
        stretch_percent: tenths(100.0 * m.strain_p99_max),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::final_figure::{Approximation, Blame, FigureFailure};
    use crate::track_view::TrackPose;
    use engine::fold_track::{TrackMetrics, TrackStatus};
    use std::sync::Arc;

    fn track() -> FoldTrack {
        FoldTrack {
            status: TrackStatus::Complete,
            metrics: TrackMetrics {
                stages: 4,
                frames: 200,
                pen_measured: true,
                pen_frames: 25,
                strain_p99_max: 0.0312,
                ..Default::default()
            },
            diagonal: 1.0,
            paper: vec![],
            triangles: vec![],
            tri_face: vec![],
            frames: vec![],
            fold_t: vec![],
            arc: vec![],
            pen_offsets: vec![],
            pen_tris: vec![],
        }
    }

    fn item(geom: CulpritGeom) -> FailureItem {
        FailureItem { text: "aquí".into(), detail: "interno".into(), geom }
    }

    /// GARANTIZA que el agente recibe el resultado del patrón de AHORA, y de otro no recibe nada.
    #[test]
    fn el_informe_es_del_patron_abierto() {
        let doc = EditorDocument::default();
        let hash = doc.validation_hash();
        let mut figure = FinalFigureRes::default();
        assert_eq!(report(&figure, &doc), None);

        figure.state = FigureState::Computing { job: 1, hash, phase: None, units: 0 };
        let now = report(&figure, &doc).unwrap();
        assert_eq!((now.state, now.percent), (FoldState::Computing, Some(0)));
        figure.state = FigureState::Computing { job: 1, hash: hash + 1, phase: None, units: 0 };
        assert_eq!(report(&figure, &doc), None);
    }

    /// GARANTIZA que las medidas de la pista llegan y que un error trae su frase y su sitio, sin
    /// el detalle interno.
    #[test]
    fn el_informe_trae_medidas_y_sitios() {
        let doc = EditorDocument::default();
        let hash = doc.validation_hash();
        let mut figure = FinalFigureRes::default();
        let (mesh, _) = crate::track_layers::tests::crane();
        figure.state = FigureState::Ready { hash, mesh: Arc::new(mesh) };
        let why = Approximation {
            summary: "una etapa aproximada".into(),
            items: vec![item(CulpritGeom::Segment([[0.0, 0.0], [1.0, 0.5]]))],
        };
        figure.track = TrackState::Complete {
            hash,
            track: Arc::new(track()),
            pose: TrackPose::identity(),
            approx: Some(why.clone()),
        };
        let done = report(&figure, &doc).unwrap();
        assert_eq!((done.state, done.percent), (FoldState::Complete, None));
        assert_eq!(done.message.as_deref(), Some("una etapa aproximada"));
        let want = Motion {
            stages: 4,
            approximate_stages: 0,
            crossing_percent: Some(12.5),
            stretch_percent: 3.1,
        };
        assert_eq!(done.motion, Some(want));
        assert_eq!(done.places[0].at, [Pt { x: 0.0, y: 0.0 }, Pt { x: 1.0, y: 0.5 }]);

        figure.track = TrackState::Approximate { hash, why };
        assert_eq!(report(&figure, &doc).unwrap().state, FoldState::Unavailable);

        let items = vec![item(CulpritGeom::None), item(CulpritGeom::Point([0.5, 0.5]))];
        let failure = FigureFailure { blame: Blame::Pattern, summary: "no pliega".into(), items };
        figure.state = FigureState::Failed { hash, failure };
        let bad = report(&figure, &doc).unwrap();
        assert_eq!((bad.state, bad.places.len()), (FoldState::PatternError, 1));
        assert!(!serde_json::to_string(&bad).unwrap().contains("interno"));
    }
}
