//! Las ETAPAS de la pista de plegado, vistas desde la interfaz (cambio `estado-plano-con-capas`,
//! lote «cliente por etapas»).
//!
//! Puro: de una [`FoldTrack`] (o de sus métricas) a los textos y posiciones que la barra y el panel
//! enseñan, sin ECS ni egui.
//!
//! * [`milestone_marks`]: los hitos (estados planos certificados) como posiciones `u` de la barra,
//!   con su etiqueta genérica («Etapa 3 de 9: pliegue invertido»). Ningún nombre de figura: solo la
//!   operación que el motor aplicó.
//! * [`next_milestone`]: a dónde llevan los botones «etapa anterior / siguiente».
//! * [`penetration_summary`]: el traspaso como cifra del recorrido, no como aviso fijo.
//! * [`failure_headline`], [`failure_summary`] y [`failure_items`]: la etapa que no salió, con sus
//!   pliegues traducidos al documento. Sin culpar al dibujo.

use engine::cp::CreasePattern;
use engine::curved_fold::{CurvedFold, CurvedStop};
use engine::flat_milestones::OperationKind;
use engine::fold_track::{FoldTrack, StageFailure, TrackMetrics};
use figure_protocol::CulpritGeom;

use crate::final_figure::FailureItem;

/// Holgura para decir que la barra está «en» un hito.
const AT_MILESTONE_EPS: f64 = 1e-4;

/// Nombre llano de la operación de una etapa.
pub fn op_name(op: Option<OperationKind>) -> &'static str {
    match op {
        Some(OperationKind::Simple) => "pliegue simple",
        Some(OperationKind::Inverted) => "pliegue invertido",
        Some(OperationKind::Collapse) => "colapso de la base",
        None => "pliegue",
    }
}

/// «Etapa k de N: operación».
pub fn stage_label(index: u32, stages: u32, op: Option<OperationKind>) -> String {
    format!("Etapa {index} de {stages}: {}", op_name(op))
}

/// Un hito de la pista sobre la barra.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StageMark {
    /// Posición en la barra (0 a 1).
    pub u: f64,
    /// Número del hito (0 = papel plano; k = el final de la etapa k).
    pub index: u32,
    /// Etapas de la pista.
    pub stages: u32,
    /// Operación que lleva a este hito desde el anterior (`None` en el papel).
    pub op: Option<OperationKind>,
    /// ¿La etapa que acaba en este hito se muestra de forma aproximada?
    pub approximate: bool,
}

impl StageMark {
    /// La etiqueta de la etapa que ACABA en este hito (`None` en el papel plano: no acaba nada).
    pub fn label(&self) -> Option<String> {
        (self.index > 0).then(|| {
            let base = stage_label(self.index, self.stages, self.op);
            if self.approximate {
                format!("{base} (aproximada)")
            } else {
                base
            }
        })
    }

    /// ¿Es una marca interior (ni el papel plano ni la figura)? Esas son las que se dibujan.
    pub fn is_interior(&self) -> bool {
        self.u > AT_MILESTONE_EPS && self.u < 1.0 - AT_MILESTONE_EPS
    }
}

/// Los hitos de `track` en el orden de la barra. Vacío si la pista es de una sola etapa.
pub fn milestone_marks(track: &FoldTrack) -> Vec<StageMark> {
    let metrics = &track.metrics;
    if metrics.milestones.is_empty() || metrics.stages < 2 {
        return Vec::new();
    }
    metrics
        .milestones
        .iter()
        .filter_map(|m| {
            // La posición la da el arco del fotograma: una pista parcial deja `u` a cero.
            let u = f64::from(*track.arc.get(m.frame as usize)?);
            let approximate = metrics.approximate.iter().any(|a| a.stage == m.index);
            Some(StageMark { u, index: m.index, stages: metrics.stages, op: m.op, approximate })
        })
        .collect()
}

/// Un tramo APROXIMADO sobre la barra: de `from` a `to` (posiciones `u`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ApproxSpan {
    pub from: f64,
    pub to: f64,
    pub stage: u32,
}

/// Los tramos aproximados de `track` sobre la barra (vacío si todo el movimiento es físico).
pub fn approx_spans(track: &FoldTrack) -> Vec<ApproxSpan> {
    track
        .metrics
        .approximate
        .iter()
        .filter_map(|a| {
            let from = f64::from(*track.arc.get(a.frame_first as usize)?);
            let to = f64::from(*track.arc.get(a.frame_last as usize)?);
            Some(ApproxSpan { from, to, stage: a.stage })
        })
        .collect()
}

/// Hasta dónde llega un plegado curvo y por qué no más.
fn curved_summary(c: &CurvedFold) -> String {
    let why = match c.stop {
        CurvedStop::Touches => "ahí el papel se toca consigo mismo",
        CurvedStop::Stretches => "para seguir habría que estirar el papel",
        CurvedStop::Folded => "ahí ya no se cierran más",
    };
    format!(
        "Los pliegues curvos doblan el papel a los dos lados, así que este patrón no acaba plano. \
         La barra los cierra sin estirar el papel hasta donde da: {:.0}° de media (180° es cerrado \
         del todo); {why}.",
        c.degrees
    )
}

/// El aviso de los tramos aproximados (`None` si no hay): cuántas etapas, y qué significa. Las
/// etapas que no se pudieron calcular y los PUENTES de costura (un salto entre dos etapas que sí
/// se calcularon, ver [`engine::fold_track::ApproxSegment::is_seam_bridge`]) se cuentan aparte,
/// cada etapa una vez.
pub fn approx_summary(metrics: &TrackMetrics) -> Option<String> {
    if let Some(curved) = &metrics.curved {
        return Some(curved_summary(curved));
    }
    if metrics.quick {
        let strain = metrics.strain_motion_p99_max;
        return (strain > engine::fold_track::QUICK_GOOD_STRAIN).then(|| {
            format!(
                "La figura final es exacta. Por el camino el papel tiene que flexionar y la vista \
                 rápida lo estira hasta un {:.0} %.",
                100.0 * strain
            )
        });
    }
    let mut approx: Vec<u32> =
        metrics.approximate.iter().filter(|a| !a.is_seam_bridge()).map(|a| a.stage).collect();
    approx.sort_unstable();
    approx.dedup();
    let mut seams: Vec<u32> = metrics
        .approximate
        .iter()
        .filter(|a| a.is_seam_bridge() && !approx.contains(&a.stage))
        .map(|a| a.stage)
        .collect();
    seams.sort_unstable();
    seams.dedup();
    if approx.is_empty() && seams.is_empty() {
        return None;
    }
    let total = metrics.approximate.first().map_or(1, |a| a.stages).max(metrics.stages).max(1);
    let noun = if total == 1 { "etapa" } else { "etapas" };
    let mut text = String::new();
    if !approx.is_empty() {
        let n = approx.len();
        let verb = if n == 1 { "se muestra" } else { "se muestran" };
        text = format!(
            "{n} de {total} {noun} {verb} de forma aproximada: el movimiento real no pudo \
             calcularse y el papel puede atravesarse."
        );
    }
    if !seams.is_empty() {
        let n = seams.len();
        let start = if n == 1 { "empieza" } else { "empiezan" };
        let what = "tras un salto entre etapas, que se muestra como una transición directa";
        if text.is_empty() {
            text = format!(
                "{n} de {total} {noun} {start} {what}: el papel puede atravesarse en ese tramo."
            );
        } else {
            let etapa = if n == 1 { "etapa" } else { "etapas" };
            text.push_str(&format!(" Además, {n} {etapa} {start} {what}."));
        }
    }
    text.push_str(" El estado final es exacto.");
    Some(text)
}

/// Los pliegues de los tramos aproximados, como segmentos del documento (índices del patrón
/// CONVEXIFICADO; los que no existen en `cp` se ignoran).
pub fn approx_items(cp: &CreasePattern, metrics: &TrackMetrics) -> Vec<FailureItem> {
    let mut out = Vec::new();
    for a in &metrics.approximate {
        for &i in &a.creases {
            let Some(c) = cp.creases.get(i as usize).filter(|c| c.assignment.is_fold()) else {
                continue;
            };
            let (Some(p), Some(q)) = (cp.vertices.get(c.v0), cp.vertices.get(c.v1)) else {
                continue;
            };
            out.push(FailureItem {
                text: "Este pliegue es de una etapa que se muestra de forma aproximada."
                    .to_string(),
                detail: format!("pliegue {i} de la etapa {} de {}", a.stage, a.stages),
                geom: CulpritGeom::Segment([
                    [p.position.x, p.position.y],
                    [q.position.x, q.position.y],
                ]),
            });
        }
    }
    out
}

/// La etapa en la que está la barra: la primera cuyo final queda por delante (o en) `u`. El hito
/// de partida de una pista (u = 0) no cuenta: lo que acaba en él ya pasó.
pub fn stage_at(marks: &[StageMark], u: f64) -> Option<&StageMark> {
    let mut ends = marks.iter().filter(|m| m.index > 0 && m.u > AT_MILESTONE_EPS);
    ends.clone().find(|m| m.u >= u - AT_MILESTONE_EPS).or_else(|| ends.next_back())
}

/// La posición del hito siguiente (`forward`) o anterior a `bar`, si lo hay.
pub fn next_milestone(marks: &[StageMark], bar: f64, forward: bool) -> Option<f64> {
    let us = marks.iter().map(|m| m.u);
    if forward {
        us.filter(|&u| u > bar + AT_MILESTONE_EPS).min_by(f64::total_cmp)
    } else {
        us.filter(|&u| u < bar - AT_MILESTONE_EPS).max_by(f64::total_cmp)
    }
}

/// La coordenada x de la posición `u` sobre un deslizador de egui de `left..right` y `height` de
/// alto: el carril va de un radio de la manija al otro (`radio = alto / 2.5`, como egui).
pub fn tick_x(left: f32, right: f32, height: f32, u: f64) -> f32 {
    let radius = height / 2.5;
    let (from, to) = (left + radius, right - radius);
    from + (to - from) * u.clamp(0.0, 1.0) as f32
}

/// La marca interior más cercana a `pointer_x` (a lo sumo `tolerance` píxeles), si la hay.
pub fn tick_under_pointer(
    marks: &[StageMark],
    (left, right, height): (f32, f32, f32),
    pointer_x: f32,
    tolerance: f32,
) -> Option<&StageMark> {
    marks
        .iter()
        .filter(|m| m.is_interior())
        .map(|m| (m, (tick_x(left, right, height, m.u) - pointer_x).abs()))
        .filter(|(_, distance)| *distance <= tolerance)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(m, _)| m)
}

/// El traspaso como porcentaje de los fotogramas, si se midió y hubo (`None` si no).
pub fn penetration_share(metrics: &TrackMetrics) -> Option<f64> {
    (metrics.pen_measured && metrics.pen_frames > 0 && metrics.frames > 0)
        .then(|| 100.0 * f64::from(metrics.pen_frames) / f64::from(metrics.frames))
}

/// La frase del indicador compacto del panel.
pub fn penetration_summary(metrics: &TrackMetrics) -> Option<String> {
    let share = penetration_share(metrics)?;
    let how_much = if share < 1.0 { "menos del 1 %".to_string() } else { format!("{share:.0} %") };
    Some(format!("El papel se atraviesa en parte del recorrido ({how_much} de los fotogramas)."))
}

/// Una etapa FÍSICA en la que el papel se atraviesa, sobre la barra: de `from` a `to`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PenSpan {
    pub from: f64,
    pub to: f64,
    pub stage: u32,
}

/// Las etapas FÍSICAS con traspaso de `track` sobre la barra (las aproximadas ya llevan su aviso
/// y no se cuentan aquí). Una etapa `j` abarca los fotogramas desde el hito `j-1` (sin él, salvo
/// en la primera) hasta el hito `j`. Como `pen_offsets` crece, «hay traspaso en ese rango» es una
/// resta: el coste es de O(etapas), no de fotogramas, y se puede pedir cada fotograma.
pub fn penetration_spans(track: &FoldTrack) -> Vec<PenSpan> {
    let metrics = &track.metrics;
    if metrics.stages < 2 || track.pen_offsets.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (j, pair) in metrics.milestones.windows(2).enumerate() {
        let (a, b) = (pair[0].frame as usize, pair[1].frame as usize);
        let first = if j == 0 { a } else { a + 1 };
        let stage = pair[1].index;
        // solo se deja fuera la etapa que un tramo aproximado cubre ENTERA (el puente de una
        // costura cubre solo su empalme: el traspaso del resto de la etapa no se oculta)
        if metrics
            .approximate
            .iter()
            .any(|s| s.frame_first as usize <= a && s.frame_last as usize >= b)
        {
            continue;
        }
        let (Some(&lo), Some(&hi)) = (track.pen_offsets.get(first), track.pen_offsets.get(b + 1))
        else {
            continue;
        };
        let (Some(&from), Some(&to)) = (track.arc.get(a), track.arc.get(b)) else { continue };
        if hi > lo {
            out.push(PenSpan { from: f64::from(from), to: f64::from(to), stage });
        }
    }
    out
}

/// El aviso discreto de las etapas con traspaso (`None` si no hay). Sin color ni alarma: el
/// movimiento cruza el papel consigo mismo, la figura final no.
pub fn penetration_note(track: &FoldTrack) -> Option<String> {
    let n = penetration_spans(track).len();
    if n == 0 {
        return None;
    }
    let total = track.metrics.stages;
    Some(format!(
        "En {n} de {total} etapas el papel se cruza consigo mismo durante el movimiento; el \
         estado final es exacto."
    ))
}

/// «La etapa k de N no se pudo animar».
pub fn failure_headline(f: &StageFailure) -> String {
    format!("La etapa {} de {} no se pudo animar", f.stage, f.stages)
}

/// El aviso completo de una etapa que no salió; `partial` = la barra recorre el resto.
pub fn failure_summary(f: &StageFailure, partial: bool) -> String {
    let what = match f.op {
        Some(op) => format!(" ({})", op_name(Some(op))),
        None => String::new(),
    };
    let bar = if partial {
        format!(
            "La barra recorre solo la parte que sí se pudo calcular: desde el final de la etapa \
             {} hasta la figura.",
            f.stage
        )
    } else {
        "La barra usa el plegado de siempre.".to_string()
    };
    format!("{}{what}. {bar} Esto no es un error de tu dibujo.", failure_headline(f))
}

/// Los pliegues de la etapa que no salió, como segmentos del documento. Los índices de `f` son
/// del patrón CONVEXIFICADO: los que no existen en `cp` (diagonales añadidas) se ignoran.
pub fn failure_items(cp: &CreasePattern, f: &StageFailure) -> Vec<FailureItem> {
    f.creases
        .iter()
        .filter_map(|&i| {
            let c = cp.creases.get(i as usize).filter(|c| c.assignment.is_fold())?;
            let (a, b) = (cp.vertices.get(c.v0)?.position, cp.vertices.get(c.v1)?.position);
            Some(FailureItem {
                text: "Este pliegue es de la etapa que no se pudo animar.".to_string(),
                detail: format!("pliegue {i} de la etapa {} de {}", f.stage, f.stages),
                geom: CulpritGeom::Segment([[a.x, a.y], [b.x, b.y]]),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::cp::CreaseAssignment;
    use engine::fold_track::{StageFailKind, TrackMilestone, TrackStatus};

    fn milestone(index: u32, frame: u32, op: Option<OperationKind>) -> TrackMilestone {
        TrackMilestone {
            index,
            frame,
            u: 0.0, // las pistas parciales no lo rellenan: manda `arc`
            t: 0.0,
            folded: index * 4,
            op,
            creases: vec![],
            faces: vec![],
        }
    }

    /// Una pista de 5 fotogramas y 3 etapas, con los hitos en los fotogramas 0, 1, 3 y 4.
    fn staged_track() -> FoldTrack {
        use OperationKind::{Collapse, Inverted, Simple};
        let metrics = TrackMetrics {
            stages: 3,
            milestones: vec![
                milestone(0, 0, None),
                milestone(1, 1, Some(Collapse)),
                milestone(2, 3, Some(Inverted)),
                milestone(3, 4, Some(Simple)),
            ],
            ..Default::default()
        };
        FoldTrack {
            status: TrackStatus::Complete,
            metrics,
            diagonal: 1.0,
            paper: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            triangles: vec![[0, 1, 2]],
            tri_face: vec![0],
            frames: vec![0.0; 5 * 9],
            fold_t: vec![0.0, 0.2, 0.5, 0.8, 1.0],
            arc: vec![0.0, 0.2, 0.5, 0.8, 1.0],
            pen_offsets: vec![],
            pen_tris: vec![],
        }
    }

    // ------------------------------------------------------------ nombres y etiquetas

    /// GARANTIZA: cada operación tiene su nombre llano y ninguno nombra una figura.
    #[test]
    fn every_operation_has_a_plain_generic_name() {
        assert_eq!(op_name(Some(OperationKind::Simple)), "pliegue simple");
        assert_eq!(op_name(Some(OperationKind::Inverted)), "pliegue invertido");
        assert_eq!(op_name(Some(OperationKind::Collapse)), "colapso de la base");
        assert_eq!(op_name(None), "pliegue");
        for op in [OperationKind::Simple, OperationKind::Inverted, OperationKind::Collapse] {
            let name = op_name(Some(op)).to_lowercase();
            for banned in ["grulla", "pajaro", "pájaro", "cabeza", "ala", "cola"] {
                assert!(!name.split_whitespace().any(|w| w == banned), "{name}");
            }
        }
    }

    /// GARANTIZA: la etiqueta es «Etapa k de N: operación».
    #[test]
    fn the_label_says_the_stage_number_and_what_happens() {
        assert_eq!(
            stage_label(3, 9, Some(OperationKind::Inverted)),
            "Etapa 3 de 9: pliegue invertido"
        );
    }

    // ------------------------------------------------------------ marcas de la barra

    /// GARANTIZA: las marcas salen de `arc` (no de `TrackMilestone::u`, que una pista parcial
    /// deja a cero), en orden, con el número de etapas.
    #[test]
    fn marks_take_their_position_from_the_arc_of_their_frame() {
        let marks = milestone_marks(&staged_track());
        let us: Vec<f64> = marks.iter().map(|m| (m.u * 10.0).round() / 10.0).collect();
        assert_eq!(us, vec![0.0, 0.2, 0.8, 1.0]);
        assert!(marks.iter().all(|m| m.stages == 3));
        assert_eq!(marks[1].index, 1);
        assert_eq!(marks[2].op, Some(OperationKind::Inverted));
    }

    /// GARANTIZA: una pista de una sola etapa no trae marcas (no hay nada que enseñar).
    #[test]
    fn a_single_stage_track_has_no_marks() {
        let mut t = staged_track();
        t.metrics = TrackMetrics::default();
        assert!(milestone_marks(&t).is_empty());
    }

    /// GARANTIZA: una marca con un fotograma fuera de rango no entra en pánico (se ignora).
    #[test]
    fn a_milestone_beyond_the_frames_is_ignored() {
        let mut t = staged_track();
        t.metrics.milestones.push(milestone(4, 99, Some(OperationKind::Simple)));
        assert_eq!(milestone_marks(&t).len(), 4);
    }

    /// GARANTIZA: solo las marcas interiores se dibujan, y el papel plano no tiene etiqueta.
    #[test]
    fn only_interior_marks_are_drawn_and_the_paper_has_no_label() {
        let marks = milestone_marks(&staged_track());
        let drawn: Vec<u32> = marks.iter().filter(|m| m.is_interior()).map(|m| m.index).collect();
        assert_eq!(drawn, vec![1, 2]);
        assert_eq!(marks[0].label(), None);
        assert_eq!(marks[1].label().as_deref(), Some("Etapa 1 de 3: colapso de la base"));
        assert_eq!(marks[3].label().as_deref(), Some("Etapa 3 de 3: pliegue simple"));
    }

    /// GARANTIZA: la etapa en curso es la que acaba por delante de la barra.
    #[test]
    fn the_current_stage_is_the_one_that_ends_ahead_of_the_bar() {
        let marks = milestone_marks(&staged_track());
        assert_eq!(stage_at(&marks, 0.0).map(|m| m.index), Some(1));
        assert_eq!(stage_at(&marks, 0.1).map(|m| m.index), Some(1));
        assert_eq!(stage_at(&marks, 0.5).map(|m| m.index), Some(2));
        assert_eq!(stage_at(&marks, 0.9).map(|m| m.index), Some(3));
        assert_eq!(stage_at(&marks, 1.0).map(|m| m.index), Some(3));
        assert_eq!(stage_at(&[], 0.5), None);
    }

    /// GARANTIZA: «etapa siguiente/anterior» lleva al hito vecino y no se pasa de los extremos.
    #[test]
    fn next_and_previous_milestone_walk_the_marks() {
        let marks = milestone_marks(&staged_track());
        let near = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() < 1e-6);
        assert!(near(next_milestone(&marks, 0.0, true), 0.2));
        assert!(near(next_milestone(&marks, 0.2, true), 0.8), "estando EN un hito va al siguiente");
        assert!(near(next_milestone(&marks, 0.5, true), 0.8));
        assert!(near(next_milestone(&marks, 0.9, true), 1.0));
        assert_eq!(next_milestone(&marks, 1.0, true), None);
        assert!(near(next_milestone(&marks, 0.5, false), 0.2));
        assert!(near(next_milestone(&marks, 0.8, false), 0.2));
        assert!(near(next_milestone(&marks, 0.1, false), 0.0));
        assert_eq!(next_milestone(&marks, 0.0, false), None);
        assert_eq!(next_milestone(&[], 0.5, true), None);
    }

    /// GARANTIZA: las marcas se sitúan sobre el carril del deslizador (de un radio de manija a
    /// otro) y el puntero encuentra la marca interior más cercana dentro de la tolerancia.
    #[test]
    fn ticks_sit_on_the_slider_rail_and_the_pointer_finds_them() {
        // alto 18 → radio 7,2: el carril de 100 a 300 va de 107,2 a 292,8
        assert!((tick_x(100.0, 300.0, 18.0, 0.0) - 107.2).abs() < 1e-3);
        assert!((tick_x(100.0, 300.0, 18.0, 1.0) - 292.8).abs() < 1e-3);
        assert!((tick_x(100.0, 300.0, 18.0, 0.5) - 200.0).abs() < 1e-3);
        let marks = milestone_marks(&staged_track());
        let rail = (100.0, 300.0, 18.0);
        let x = tick_x(100.0, 300.0, 18.0, 0.8);
        assert_eq!(tick_under_pointer(&marks, rail, x + 3.0, 6.0).map(|m| m.index), Some(2));
        assert_eq!(tick_under_pointer(&marks, rail, x + 30.0, 6.0), None, "lejos de todas");
        // los extremos (papel y figura) no son marcas que se señalen
        let end = tick_x(100.0, 300.0, 18.0, 1.0);
        assert_eq!(tick_under_pointer(&marks, rail, end, 6.0), None);
        assert_eq!(tick_under_pointer(&[], rail, x, 6.0), None);
    }

    // ------------------------------------------------------------ traspaso

    /// GARANTIZA: el indicador de traspaso sale del porcentaje de fotogramas, y solo si se midió
    /// y hubo.
    #[test]
    fn the_penetration_summary_is_a_share_of_the_frames() {
        let mut m =
            TrackMetrics { frames: 200, pen_frames: 50, pen_measured: true, ..Default::default() };
        assert_eq!(penetration_share(&m), Some(25.0));
        let text = penetration_summary(&m).unwrap();
        assert!(text.contains("25 %") && text.contains("atraviesa"), "{text}");
        m.pen_measured = false;
        assert_eq!(penetration_share(&m), None, "sin medir no se dice nada");
        m.pen_measured = true;
        m.pen_frames = 0;
        assert_eq!(penetration_summary(&m), None, "sin traspaso no hay indicador");
        m.frames = 0;
        m.pen_frames = 3;
        assert_eq!(penetration_share(&m), None, "sin fotogramas no hay porcentaje");
    }

    /// GARANTIZA: un traspaso mínimo no se redondea a «0 %» (se dice «menos del 1 %»).
    #[test]
    fn a_tiny_penetration_is_not_reported_as_zero() {
        let m =
            TrackMetrics { frames: 1000, pen_frames: 1, pen_measured: true, ..Default::default() };
        let text = penetration_summary(&m).unwrap();
        assert!(text.contains("menos del 1 %"), "{text}");
    }

    /// `staged_track` con traspaso en los fotogramas dados (el resto, sin).
    fn staged_track_penetrating(frames: &[u32]) -> FoldTrack {
        let mut track = staged_track();
        let mut offsets = vec![0u32];
        let mut tris = Vec::new();
        for k in 0..5u32 {
            if frames.contains(&k) {
                tris.push(0);
            }
            offsets.push(tris.len() as u32);
        }
        track.pen_offsets = offsets;
        track.pen_tris = tris;
        track
    }

    /// GARANTIZA: las etapas con traspaso salen de los fotogramas marcados de cada etapa (hitos en
    /// los fotogramas 0, 1, 3 y 4: etapa 1 = {0,1}, etapa 2 = {2,3}, etapa 3 = {4}) y llevan la
    /// posición de la barra de su primer a su último fotograma.
    #[test]
    fn the_penetrating_stages_come_from_the_marked_frames_of_each_stage() {
        let track = staged_track_penetrating(&[2]);
        let spans = penetration_spans(&track);
        let want = PenSpan { from: f64::from(0.2_f32), to: f64::from(0.8_f32), stage: 2 };
        assert_eq!(spans, vec![want]);
        let note = penetration_note(&track).unwrap();
        assert!(note.contains("1 de 3 etapas"), "{note}");
        assert!(penetration_spans(&staged_track()).is_empty(), "sin medir no hay etapas");
        assert_eq!(penetration_note(&staged_track()), None);
    }

    /// GARANTIZA: una etapa APROXIMADA no cuenta (ya lleva su propio aviso) y el texto nuevo
    /// es discreto: sin la palabra «rojo», y dice que el final es exacto.
    #[test]
    fn an_approximate_stage_is_not_counted_and_the_note_is_discreet() {
        let mut track = staged_track_penetrating(&[0, 2, 4]);
        assert_eq!(penetration_spans(&track).len(), 3);
        track.metrics.approximate = vec![engine::fold_track::ApproxSegment {
            stage: 1,
            stages: 3,
            frame_first: 0,
            frame_last: 1,
            op: None,
            creases: vec![],
            faces: vec![],
            kind: StageFailKind::Blocked,
            limit: engine::fold_track::TrackLimit::BudgetExhausted { t_reached: 0.5 },
            strain_p99: 0.1,
            disp_max: 0.005,
            by_face: true,
            physical_units: 0,
        }];
        let stages: Vec<u32> = penetration_spans(&track).iter().map(|s| s.stage).collect();
        assert_eq!(stages, vec![2, 3], "la etapa 1 ya es aproximada");
        let note = penetration_note(&track).unwrap();
        assert!(note.contains("2 de 3 etapas"), "{note}");
        assert!(note.contains("el estado final es exacto"), "{note}");
        assert!(!note.to_lowercase().contains("rojo"), "{note}");
    }

    /// GARANTIZA: el PUENTE de una costura (tramo aproximado que cubre solo el principio de una
    /// etapa física) no oculta el traspaso del resto de la etapa: la etapa sigue en la barra.
    /// Solo deja de contar la etapa que su tramo aproximado cubre ENTERA.
    #[test]
    fn a_bridge_over_a_seam_does_not_hide_the_stage_penetration() {
        let mut track = staged_track_penetrating(&[3]);
        track.metrics.approximate = vec![engine::fold_track::ApproxSegment {
            stage: 2,
            stages: 3,
            frame_first: 1,
            frame_last: 2,
            op: None,
            creases: vec![],
            faces: vec![],
            kind: StageFailKind::Discontinuous,
            limit: engine::fold_track::TrackLimit::Discontinuous { disp_max: 0.031 },
            strain_p99: 0.0,
            disp_max: 0.008,
            by_face: false,
            physical_units: 0,
        }];
        let stages: Vec<u32> = penetration_spans(&track).iter().map(|s| s.stage).collect();
        assert_eq!(stages, vec![2], "el traspaso de la etapa 2 no se oculta");
    }

    /// Un tramo aproximado de la etapa `stage` de 3: el PUENTE de una costura (salto entre
    /// etapas, sin movimiento calculado) o una etapa que no se pudo calcular.
    fn approx_segment(stage: u32, bridge: bool) -> engine::fold_track::ApproxSegment {
        use engine::fold_track::TrackLimit;
        engine::fold_track::ApproxSegment {
            stage,
            stages: 3,
            frame_first: 0,
            frame_last: 1,
            op: None,
            creases: vec![],
            faces: vec![],
            kind: if bridge { StageFailKind::Discontinuous } else { StageFailKind::Blocked },
            limit: if bridge {
                TrackLimit::Discontinuous { disp_max: 0.031 }
            } else {
                TrackLimit::BudgetExhausted { t_reached: 0.5 }
            },
            strain_p99: 0.0,
            disp_max: 0.008,
            by_face: false,
            physical_units: if bridge { 0 } else { 64_000 },
        }
    }

    /// GARANTIZA: el aviso de un PUENTE de costura dice lo que es (un salto entre etapas que se
    /// muestra como transición directa), no que «el movimiento real no pudo calcularse»: esa
    /// etapa sí se calculó. Y una etapa no se cuenta dos veces.
    #[test]
    fn a_seam_bridge_is_announced_as_a_jump_between_stages() {
        let metrics = TrackMetrics {
            stages: 3,
            approximate: vec![approx_segment(2, true)],
            ..Default::default()
        };
        let text = approx_summary(&metrics).unwrap();
        assert!(text.contains("salto entre etapas"), "{text}");
        assert!(!text.contains("no pudo calcularse"), "{text}");
        assert!(text.contains("El estado final es exacto"), "{text}");
        // una etapa aproximada (la 1) y un puente en otra (la 2): cada cosa con su frase
        let metrics = TrackMetrics {
            stages: 3,
            approximate: vec![approx_segment(1, false), approx_segment(2, true)],
            ..Default::default()
        };
        let text = approx_summary(&metrics).unwrap();
        assert!(text.starts_with("1 de 3 etapas se muestra de forma aproximada"), "{text}");
        assert!(text.contains("no pudo calcularse"), "{text}");
        assert!(text.contains("salto entre etapas"), "{text}");
    }

    // ------------------------------------------------------------ la etapa que no sale

    fn failure(creases: Vec<u32>) -> StageFailure {
        StageFailure {
            stage: 4,
            stages: 9,
            kind: StageFailKind::Blocked,
            op: Some(OperationKind::Inverted),
            creases,
            faces: vec![1, 2],
        }
    }

    /// GARANTIZA: el titular dice qué etapa y el resumen no culpa al dibujo.
    #[test]
    fn the_failure_names_the_stage_and_does_not_blame_the_drawing() {
        let f = failure(vec![]);
        assert_eq!(failure_headline(&f), "La etapa 4 de 9 no se pudo animar");
        for partial in [true, false] {
            let s = failure_summary(&f, partial);
            assert!(s.contains("La etapa 4 de 9 no se pudo animar"), "{s}");
            assert!(s.contains("pliegue invertido"), "{s}");
            assert!(s.contains("no es un error de tu dibujo"), "{s}");
        }
        assert!(failure_summary(&f, true).contains("barra recorre"), "dice qué recorre la barra");
        assert!(!failure_summary(&f, false).contains("barra recorre"));
    }

    /// GARANTIZA: los pliegues de la etapa se traducen a segmentos del documento; los índices que
    /// no existen en el documento (diagonales del patrón convexificado) y los bordes se ignoran.
    #[test]
    fn failure_creases_become_document_segments_and_unknown_ones_are_ignored() {
        let cp = editor_core::generators::waterbomb(3, 1.0).unwrap().to_crease_pattern().unwrap();
        let folds: Vec<u32> = (0..cp.creases.len() as u32)
            .filter(|&i| cp.creases[i as usize].assignment.is_fold())
            .collect();
        let border = (0..cp.creases.len() as u32)
            .find(|&i| cp.creases[i as usize].assignment == CreaseAssignment::Border)
            .expect("el papel tiene borde");
        let beyond = cp.creases.len() as u32 + 7;
        let items = failure_items(&cp, &failure(vec![folds[0], beyond, folds[1], border]));
        assert_eq!(items.len(), 2, "ni el inexistente ni el borde");
        assert!(items.iter().all(|i| i.focus_point().is_some()));
        assert!(matches!(items[0].geom, CulpritGeom::Segment(_)));
        assert!(failure_items(&cp, &failure(vec![])).is_empty());
    }
}
