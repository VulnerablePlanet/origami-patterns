//! PUENTES en los saltos de la pista por etapas.
//!
//! Dos etapas contiguas se calculan en mallas distintas y se colocan componiendo poses: el último
//! fotograma de una y el primero de la siguiente son el MISMO hito, pero pueden no coincidir. Un
//! salto así, o uno dentro de una etapa, por encima de [`CONTINUITY_MAX`], tumbaba la pista ENTERA
//! (`Unavailable { Discontinuous }`) y la barra no llegaba al 100 %. MEDIDO en un 5×5 de la
//! comunidad: 8 costuras de 0,031·D con todas las etapas calculadas.
//!
//! Ahora el salto se cubre con fotogramas interpolados (lineal: es la interpolación cuyo mayor
//! paso entre fotogramas es el menor posible) y el tramo se marca APROXIMADO con su causa
//! ([`StageFailKind::Discontinuous`] y el tamaño del salto). El traspaso de los fotogramas del
//! puente se mide como el de cualquier otro: no se oculta. Si el salto cae dentro del tramo
//! aproximado de una etapa, el puente se suma a ese tramo (la etapa ya está marcada). Una pista
//! sin saltos no se toca.

use super::model::Params;
use super::CONTINUITY_MAX;
use super::{measure, ApproxSegment, Frame, StageFailKind, TrackLimit, TrackMilestone};

/// Mayor paso entre dos fotogramas de un puente (fracción de D): el de los tramos aproximados
/// (0,9·`dmax`), muy por debajo de [`CONTINUITY_MAX`].
pub(super) fn bridge_step() -> f64 {
    0.9 * Params::staged().dmax
}

/// Cubre con un puente cada salto de `frames` mayor que [`CONTINUITY_MAX`]. `pen` y `strain` son
/// el traspaso marcado y el estirado de cada fotograma (se completan con los del puente, que da
/// `measure_bridge(antes, después, puente)`, con los dos extremos del salto); los fotogramas de `milestones` y de `segments` se renumeran, y cada puente añade su
/// tramo aproximado a `segments` (ordenados por fotograma). `stages` es el total de etapas.
/// Devuelve cuántos puentes puso: con 0 no se ha tocado nada.
pub(super) fn bridge_jumps(
    frames: &mut Vec<Frame>,
    pen: &mut Vec<Vec<u32>>,
    strain: &mut Vec<f64>,
    milestones: &mut [TrackMilestone],
    segments: &mut Vec<ApproxSegment>,
    stages: u32,
    measure_bridge: impl Fn(&Frame, &Frame, &[Frame]) -> Vec<(Vec<u32>, f64)>,
) -> usize {
    // los saltos: (índice del fotograma DESPUÉS del salto, tamaño)
    let jumps: Vec<(usize, f64)> = (1..frames.len())
        .map(|k| (k, measure::max_displacement(&frames[k].x, &frames[k - 1].x)))
        .filter(|&(_, d)| d > CONTINUITY_MAX)
        .collect();
    if jumps.is_empty() {
        return 0;
    }
    let step = bridge_step();
    let old_frames = std::mem::take(frames);
    let old_pen = std::mem::take(pen);
    let old_strain = std::mem::take(strain);
    // fotogramas nuevos insertados ANTES de cada índice viejo (acumulado)
    let mut shift = vec![0usize; old_frames.len()];
    let mut bridges: Vec<(usize, usize, f64, f64)> = Vec::new(); // (k viejo, nuevos, salto, estirado)
    let mut inserted = 0usize;
    let mut next_jump = jumps.iter().peekable();
    for (k, ((f, p), s)) in old_frames.into_iter().zip(old_pen).zip(old_strain).enumerate() {
        if let Some(&&(_, jump)) = next_jump.peek().filter(|j| j.0 == k) {
            next_jump.next();
            let a = frames.last().expect("un salto tiene fotograma anterior");
            let steps = (jump / step).ceil().max(2.0) as usize;
            let made: Vec<Frame> = (1..steps)
                .map(|i| {
                    let w = i as f64 / steps as f64;
                    Frame {
                        t: a.t + (f.t - a.t) * w,
                        x: a.x.iter().zip(&f.x).map(|(p, q)| p + (q - p) * w).collect(),
                        snap: false,
                    }
                })
                .collect();
            let measured = measure_bridge(a, &f, &made);
            let worst = measured.iter().map(|m| m.1).fold(0.0f64, f64::max);
            for (fr, (pn, st)) in made.into_iter().zip(measured) {
                frames.push(fr);
                pen.push(pn);
                strain.push(st);
            }
            inserted += steps - 1;
            bridges.push((k, steps - 1, jump, worst));
        }
        shift[k] = inserted;
        frames.push(f);
        pen.push(p);
        strain.push(s);
    }
    let at = |old: u32| old + shift.get(old as usize).copied().unwrap_or(inserted) as u32;
    for m in milestones.iter_mut() {
        m.frame = at(m.frame);
    }
    for a in segments.iter_mut() {
        a.frame_first = at(a.frame_first);
        a.frame_last = at(a.frame_last);
    }
    for &(k, made, jump, worst) in &bridges {
        let (first, last) = (at(k as u32 - 1), at(k as u32));
        let step_max = jump / (made + 1) as f64;
        // dentro del tramo aproximado de una etapa: ya está marcada con su causa; el puente se
        // suma a su tramo (contarlo aparte la daría por dos etapas)
        let host = segments.iter_mut().find(|a| a.frame_first <= first && last <= a.frame_last);
        if let Some(a) = host {
            a.disp_max = a.disp_max.max(step_max);
            a.strain_p99 = a.strain_p99.max(worst);
            continue;
        }
        // el puente es de la etapa que acaba en el primer hito que queda en o tras él
        let hito = milestones.iter().find(|m| m.frame >= last).or(milestones.last());
        segments.push(ApproxSegment {
            stage: hito.map_or(stages, |m| m.index),
            stages,
            frame_first: first,
            frame_last: last,
            op: hito.and_then(|m| m.op),
            creases: hito.map(|m| m.creases.clone()).unwrap_or_default(),
            faces: hito.map(|m| m.faces.clone()).unwrap_or_default(),
            kind: StageFailKind::Discontinuous,
            limit: TrackLimit::Discontinuous { disp_max: jump },
            strain_p99: worst,
            disp_max: step_max,
            by_face: false,
            physical_units: 0,
        });
    }
    segments.sort_by_key(|a| (a.frame_first, a.frame_last));
    bridges.len()
}

#[cfg(test)]
mod tests {
    use super::super::math::V3;
    use super::super::OperationKind;
    use super::*;

    fn frame(t: f64, dx: f64) -> Frame {
        Frame { t, x: vec![V3::new(dx, 0.0, 0.0), V3::new(1.0 + dx, 0.0, 0.0)], snap: false }
    }

    fn milestone(index: u32, frame: u32) -> TrackMilestone {
        TrackMilestone {
            index,
            frame,
            u: 0.0,
            t: 0.0,
            folded: index,
            op: (index > 0).then_some(OperationKind::Simple),
            creases: vec![index * 10],
            faces: vec![index],
        }
    }

    fn no_measure(_: &Frame, _: &Frame, fs: &[Frame]) -> Vec<(Vec<u32>, f64)> {
        fs.iter().map(|_| (vec![7], 0.5)).collect()
    }

    fn max_step(frames: &[Frame]) -> f64 {
        (1..frames.len())
            .map(|k| measure::max_displacement(&frames[k].x, &frames[k - 1].x))
            .fold(0.0, f64::max)
    }

    /// GARANTIZA: una pista sin saltos sale IDÉNTICA (bit a bit): ni fotogramas, ni traspaso, ni
    /// hitos, ni tramos cambian.
    #[test]
    fn una_pista_sin_saltos_no_se_toca() {
        let mut frames: Vec<Frame> =
            (0..6).map(|k| frame(k as f64 / 5.0, k as f64 * 0.01)).collect();
        let before: Vec<Vec<u64>> = frames
            .iter()
            .map(|f| f.x.iter().flat_map(|p| p.iter().map(|c| c.to_bits())).collect())
            .collect();
        let mut pen = vec![Vec::new(); 6];
        let mut strain = vec![0.0; 6];
        let mut ms = vec![milestone(0, 0), milestone(1, 5)];
        let mut segs = Vec::new();
        let n = bridge_jumps(&mut frames, &mut pen, &mut strain, &mut ms, &mut segs, 1, no_measure);
        assert_eq!(n, 0);
        let after: Vec<Vec<u64>> = frames
            .iter()
            .map(|f| f.x.iter().flat_map(|p| p.iter().map(|c| c.to_bits())).collect())
            .collect();
        assert_eq!(before, after);
        assert_eq!((pen.len(), strain.len(), ms[1].frame, segs.len()), (6, 6, 5, 0));
    }

    /// Dos etapas con una costura de 0,031·D (la medida en el 5×5) entre los fotogramas 2 y 3.
    fn costura() -> (Vec<Frame>, Vec<TrackMilestone>) {
        let frames = vec![
            frame(0.0, 0.0),
            frame(0.25, 0.005),
            frame(0.5, 0.01),
            frame(0.5, 0.041),
            frame(0.75, 0.046),
            frame(1.0, 0.051),
        ];
        (frames, vec![milestone(0, 0), milestone(1, 2), milestone(2, 5)])
    }

    /// GARANTIZA: una costura de 0,031·D entre dos etapas FÍSICAS se cubre con un puente: ningún
    /// paso pasa de [`bridge_step`], los extremos no se mueven, los hitos que siguen se renumeran,
    /// y el puente queda como tramo APROXIMADO de la etapa a la que entra, con su causa (salto y
    /// su tamaño) y su traspaso medido (no se oculta).
    #[test]
    fn una_costura_grande_se_cubre_con_un_puente_aproximado() {
        let (mut frames, mut ms) = costura();
        let (first, last) = (frames[2].x.clone(), frames[3].x.clone());
        let mut pen = vec![Vec::new(); 6];
        let mut strain = vec![0.0; 6];
        let mut segs = Vec::new();
        let n = bridge_jumps(&mut frames, &mut pen, &mut strain, &mut ms, &mut segs, 2, no_measure);
        assert_eq!(n, 1);
        // 0,031 / 0,009 → 4 pasos: 3 fotogramas nuevos
        assert_eq!(frames.len(), 9);
        assert!(max_step(&frames) <= bridge_step() + 1e-12, "{}", max_step(&frames));
        assert!(max_step(&frames) < CONTINUITY_MAX);
        assert_eq!(frames[2].x, first);
        assert_eq!(frames[6].x, last);
        assert_eq!((pen.len(), strain.len()), (9, 9));
        assert_eq!(&pen[3..6], &[vec![7], vec![7], vec![7]], "el traspaso del puente se mide");
        assert_eq!(ms.iter().map(|m| m.frame).collect::<Vec<_>>(), vec![0, 2, 8]);
        assert_eq!(segs.len(), 1);
        let bridge = &segs[0];
        assert_eq!((bridge.frame_first, bridge.frame_last), (2, 6));
        assert_eq!((bridge.stage, bridge.stages), (2, 2));
        assert_eq!(bridge.kind, StageFailKind::Discontinuous);
        match bridge.limit {
            TrackLimit::Discontinuous { disp_max } => assert!((disp_max - 0.031).abs() < 1e-9),
            ref other => panic!("{other:?}"),
        }
        assert_eq!((bridge.op, bridge.creases.clone()), (Some(OperationKind::Simple), vec![20]));
        assert!((bridge.strain_p99 - 0.5).abs() < 1e-12);
        assert!(bridge.is_seam_bridge(), "el cliente lo reconoce como puente");
    }

    /// GARANTIZA: una costura que cae DENTRO del tramo aproximado de una etapa (que empieza en el
    /// hito anterior) no añade otro tramo: la etapa ya está marcada con su causa, y contarla dos
    /// veces la daría por dos etapas (el aviso dice «N de M etapas»). El tramo se renumera para
    /// cubrir el puente y su paso máximo no baja del del puente.
    #[test]
    fn una_costura_dentro_de_un_tramo_aproximado_no_lo_duplica() {
        let (mut frames, mut ms) = costura();
        let mut pen = vec![Vec::new(); 6];
        let mut strain = vec![0.0; 6];
        // la etapa 2 ya era aproximada (por tope): su tramo va del hito 1 al 2
        let stage2 = ApproxSegment {
            stage: 2,
            stages: 2,
            frame_first: 2,
            frame_last: 5,
            op: Some(OperationKind::Simple),
            creases: vec![20],
            faces: vec![2],
            kind: StageFailKind::Budget,
            limit: TrackLimit::BudgetExhausted { t_reached: 0.5 },
            strain_p99: 0.1,
            disp_max: 0.005,
            by_face: true,
            physical_units: 64_000,
        };
        let mut segs = vec![stage2];
        let n = bridge_jumps(&mut frames, &mut pen, &mut strain, &mut ms, &mut segs, 2, no_measure);
        assert_eq!(n, 1);
        assert_eq!(frames.len(), 9);
        assert_eq!(segs.len(), 1, "{segs:?}");
        let a = &segs[0];
        assert_eq!((a.frame_first, a.frame_last), (2, 8));
        assert_eq!(a.kind, StageFailKind::Budget, "conserva su causa");
        assert!(!a.is_seam_bridge(), "sigue siendo una etapa aproximada");
        assert!((a.disp_max - 0.031 / 4.0).abs() < 1e-12, "{}", a.disp_max);
        assert!((a.strain_p99 - 0.5).abs() < 1e-12, "{}", a.strain_p99);
    }
}
