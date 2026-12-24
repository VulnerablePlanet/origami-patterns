//! El sombreado por capas avanza pliegue a pliegue (cambio `capas-por-pliegue`). Puro: sin ECS ni
//! assets. De la cuenta de capas de cada HITO de la pista (un estado plano certificado) y de la
//! posición de la barra, qué se enseña.
//!
//! La política: entre dos hitos se ve la cuenta del hito ANTERIOR (el pliegue en curso todavía no
//! ha puesto sus capas) y, en una ventana corta al FINAL del tramo ([`STEP_FADE`]), se pasa a la
//! del siguiente, de modo que en el hito se ve su cuenta exacta.

use engine::fold_track::{FoldTrack, TrackStatus};

/// Fracción FINAL de cada tramo en la que se pasa del escalón anterior al siguiente.
pub const STEP_FADE: f64 = 0.15;

/// Guarda de planitud de un fotograma de hito: dispersión de alturas sobre su plano medio,
/// en fracción de D, por encima de lo que explica la pila ((capas + 1)·grosor).
pub const MILESTONE_FLAT_MAX: f64 = 0.01;

/// La cuenta de capas de cada triángulo de la pista en un hito y su posición en la barra.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerStep {
    pub u: f64,
    pub counts: Vec<u32>,
}

/// Los escalones de una pista, ordenados por `u` (el primero, el fotograma 0; el último, u = 1) y
/// el mayor número de capas de todos ellos (el de la leyenda).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LayerSteps {
    steps: Vec<LayerStep>,
    max: u32,
}

/// Qué se enseña con la barra en `bar`: el escalón `from`, el `to` y cuánto de `to` (0..=1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepBlend {
    pub from: usize,
    pub to: usize,
    pub alpha: f32,
}

/// La mezcla en `bar` para los escalones en `us` (ordenados, creciente). Pura.
pub fn blend_at(us: &[f64], bar: f64) -> StepBlend {
    let bar = if bar.is_finite() { bar.clamp(0.0, 1.0) } else { 0.0 };
    let Some(&first) = us.first() else { return StepBlend { from: 0, to: 0, alpha: 0.0 } };
    if bar <= first {
        return StepBlend { from: 0, to: 0, alpha: 0.0 };
    }
    // Primer escalón con `u >= bar`: el tramo es el que acaba en él.
    let to = us.partition_point(|&u| u < bar);
    if to >= us.len() {
        let last = us.len() - 1;
        return StepBlend { from: last, to: last, alpha: 0.0 };
    }
    let from = to - 1;
    let length = us[to] - us[from];
    let alpha = if length <= 0.0 || bar >= us[to] {
        1.0
    } else {
        let start = us[to] - STEP_FADE * length;
        if bar < start {
            0.0
        } else {
            let t = ((bar - start) / (STEP_FADE * length)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        }
    };
    StepBlend { from, to, alpha: alpha as f32 }
}

/// Los hitos que aportan escalón: `(fotograma, u)`. Pista con hitos: los suyos. Pista completa
/// sin hitos: el fotograma 0 (u = 0) y el último (u = 1). Parcial sin hitos: ninguno.
pub fn step_frames(track: &FoldTrack) -> Vec<(usize, f64)> {
    let at = |frame: u32| {
        let frame = frame as usize;
        (frame, f64::from(track.arc.get(frame).copied().unwrap_or(0.0)))
    };
    if !track.metrics.milestones.is_empty() {
        return track.metrics.milestones.iter().map(|m| at(m.frame)).collect();
    }
    match track.status {
        TrackStatus::Complete if track.frame_count() > 0 => {
            vec![(0, 0.0), (track.frame_count() - 1, 1.0)]
        }
        _ => Vec::new(),
    }
}

/// Cuenta geométrica del fotograma `frame` (plano): `None` si no pasa la guarda de planitud.
/// `thickness` y `max_stack` son los de la figura certificada: acotan la altura que explica la
/// pila.
pub fn flat_frame_counts(
    track: &FoldTrack,
    frame: usize,
    thickness: f64,
    max_stack: u32,
) -> Option<Vec<u32>> {
    if frame >= track.frame_count() || track.triangles.is_empty() {
        return None;
    }
    let pos = track.frame(frame);
    let node = |i: u32| {
        let k = 3 * i as usize;
        [f64::from(pos[k]), f64::from(pos[k + 1]), f64::from(pos[k + 2])]
    };
    let tris: Vec<[[f64; 3]; 3]> =
        track.triangles.iter().map(|t| [node(t[0]), node(t[1]), node(t[2])]).collect();
    let normals: Vec<[f64; 3]> =
        tris.iter().map(|t| cross(sub(t[1], t[0]), sub(t[2], t[0]))).collect();
    // Normal del plano: la de mayor área manda el signo; las caras volteadas miran al lado
    // contrario y se suman cambiadas de signo.
    let reference = *normals.iter().max_by(|a, b| norm(**a).total_cmp(&norm(**b)))?;
    let mut n = [0.0; 3];
    for v in &normals {
        let sign = if dot(*v, reference) < 0.0 { -1.0 } else { 1.0 };
        for (acc, c) in n.iter_mut().zip(v) {
            *acc += sign * c;
        }
    }
    let len = norm(n);
    if len <= 0.0 || !len.is_finite() {
        return None;
    }
    let n = [n[0] / len, n[1] / len, n[2] / len];
    // Guarda: la dispersión de alturas la explica la pila, no una torsión.
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for t in &tris {
        for p in t {
            let h = dot(*p, n);
            lo = lo.min(h);
            hi = hi.max(h);
        }
    }
    let d = track.diagonal;
    let allowed = MILESTONE_FLAT_MAX * d + (f64::from(max_stack) + 1.0) * thickness;
    if hi - lo > allowed || (hi - lo).is_nan() {
        return None;
    }
    // Base del plano y triángulos proyectados.
    let axis = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let u = cross(n, axis);
    let u = scale(u, 1.0 / norm(u));
    let v = cross(n, u);
    let flat: Vec<[[f64; 2]; 3]> = tris.iter().map(|t| t.map(|p| [dot(p, u), dot(p, v)])).collect();
    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for t in &flat {
        for p in t {
            for k in 0..2 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
    }
    let side = ((flat.len() as f64).sqrt().ceil() as usize).max(1);
    let cell = |k: usize, x: f64| {
        let span = (max[k] - min[k]).max(f64::MIN_POSITIVE);
        (((x - min[k]) / span * side as f64) as usize).min(side - 1)
    };
    let mut grid: Vec<Vec<u32>> = vec![Vec::new(); side * side];
    for (i, t) in flat.iter().enumerate() {
        let (x0, x1) = (cell(0, t.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min)), {
            cell(0, t.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max))
        });
        let (y0, y1) = (cell(1, t.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min)), {
            cell(1, t.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max))
        });
        for y in y0..=y1 {
            for x in x0..=x1 {
                grid[y * side + x].push(i as u32);
            }
        }
    }
    let eps = INSIDE_TOL * d;
    let mut faces: Vec<u32> = Vec::new();
    Some(
        flat.iter()
            .enumerate()
            .map(|(i, t)| {
                let c = [(t[0][0] + t[1][0] + t[2][0]) / 3.0, (t[0][1] + t[1][1] + t[2][1]) / 3.0];
                faces.clear();
                faces.push(track.tri_face[i]);
                for &j in &grid[cell(1, c[1]) * side + cell(0, c[0])] {
                    let face = track.tri_face[j as usize];
                    if face != track.tri_face[i] && strictly_inside(&flat[j as usize], c, eps) {
                        faces.push(face);
                    }
                }
                faces.sort_unstable();
                faces.dedup();
                faces.len() as u32
            })
            .collect(),
    )
}

/// Tolerancia de «dentro» (fracción de D): estricta, la configuración medida contra el oráculo.
const INSIDE_TOL: f64 = 1e-7;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

/// ¿`p` está dentro de `t` a más de `eps` de cada lado (con cualquier orientación)?
fn strictly_inside(t: &[[f64; 2]; 3], p: [f64; 2], eps: f64) -> bool {
    let area2 =
        (t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0]);
    if area2 == 0.0 {
        return false;
    }
    let sign = area2.signum();
    (0..3).all(|k| {
        let (a, b) = (t[k], t[(k + 1) % 3]);
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let len = ex.hypot(ey);
        // Distancia con signo al lado, positiva hacia dentro.
        sign * (ex * (p[1] - a[1]) - ey * (p[0] - a[0])) > eps * len
    })
}

impl LayerSteps {
    /// Como [`LayerSteps::new`], descartando los hitos que no pasaron la guarda (`None`).
    pub fn from_optional(steps: Vec<Option<LayerStep>>) -> LayerSteps {
        LayerSteps::new(steps.into_iter().flatten().collect())
    }

    /// Los escalones ya ordenados por `u`.
    pub fn new(steps: Vec<LayerStep>) -> LayerSteps {
        let max = steps.iter().flat_map(|s| s.counts.iter().copied()).max().unwrap_or(0);
        LayerSteps { steps, max }
    }

    pub fn len(&self) -> usize {
        self.steps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }

    pub fn blend(&self, bar: f64) -> StepBlend {
        let us: Vec<f64> = self.steps.iter().map(|s| s.u).collect();
        blend_at(&us, bar)
    }

    /// Capas (fraccionarias en la ventana) del triángulo `tri`: «Sombreado por capas».
    pub fn shown(&self, tri: usize, b: StepBlend) -> f32 {
        let (from, to, w) = self.pair(tri, b);
        (1.0 - w) * from.max(1) as f32 + w * to.max(1) as f32
    }

    /// Las dos cuentas y el peso: «Número de capas por color».
    pub fn pair(&self, tri: usize, b: StepBlend) -> (u32, u32, f32) {
        let at = |i: usize| self.steps.get(i).and_then(|s| s.counts.get(tri)).copied().unwrap_or(0);
        (at(b.from), at(b.to), b.alpha)
    }

    pub fn max(&self) -> u32 {
        self.max
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Escalones de un triángulo con las cuentas dadas en las `u` dadas.
    fn steps(us: &[f64], counts: &[u32]) -> LayerSteps {
        LayerSteps::new(
            us.iter().zip(counts).map(|(&u, &c)| LayerStep { u, counts: vec![c] }).collect(),
        )
    }

    fn shown(s: &LayerSteps, bar: f64) -> f32 {
        s.shown(0, s.blend(bar))
    }

    const US: [f64; 3] = [0.0, 0.4, 1.0];
    const COUNTS: [u32; 3] = [1, 2, 4];

    #[test]
    fn entre_hitos_se_ve_la_cuenta_del_hito_anterior() {
        let s = steps(&US, &COUNTS);
        assert_eq!(shown(&s, 0.6), 2.0);
        assert_eq!(shown(&s, 0.2), 1.0);
    }

    #[test]
    fn en_el_hito_se_ve_su_cuenta_exacta() {
        let s = steps(&US, &COUNTS);
        assert_eq!(shown(&s, 0.4), 2.0);
        assert_eq!(shown(&s, 1.0), 4.0);
        assert_eq!(shown(&s, 0.0), 1.0);
    }

    #[test]
    fn la_cuenta_final_no_se_adelanta() {
        let s = steps(&US, &COUNTS);
        let end = 1.0 - STEP_FADE * 0.6;
        let mut bar = 0.0;
        while bar <= end {
            assert!(shown(&s, bar) <= 2.0 + 1e-6, "barra {bar}");
            bar += 0.001;
        }
    }

    #[test]
    fn la_ventana_va_al_final_del_tramo_y_es_continua_y_monotona() {
        let s = steps(&US, &COUNTS);
        let mut prev = shown(&s, 0.91);
        let mut bar = 0.91_f64;
        for _ in 0..90 {
            bar += 0.001;
            let v = shown(&s, bar.min(1.0));
            assert!(v >= prev - 1e-6, "no monótona en {bar}");
            assert!(v - prev < 0.2, "salto en {bar}");
            prev = v;
        }
        assert_eq!(prev, 4.0);
        assert!(shown(&s, 0.95) > 2.0 && shown(&s, 0.95) < 4.0);
    }

    #[test]
    fn un_tramo_degenerado_no_da_nan() {
        let s = steps(&[0.0, 0.5, 0.5, 1.0], &[1, 2, 3, 4]);
        for i in 0..=100 {
            let v = shown(&s, f64::from(i) / 100.0);
            assert!(v.is_finite(), "barra {i}");
        }
        assert_eq!(shown(&s, 1.0), 4.0);
    }

    #[test]
    fn una_barra_no_finita_es_cero_y_una_fuera_de_rango_se_acota() {
        let s = steps(&US, &COUNTS);
        assert_eq!(s.blend(f64::NAN), s.blend(0.0));
        assert_eq!(s.blend(f64::INFINITY), s.blend(0.0));
        assert_eq!(s.blend(-3.0), s.blend(0.0));
        assert_eq!(s.blend(7.0), s.blend(1.0));
    }

    #[test]
    fn es_funcion_pura_de_la_barra() {
        let s = steps(&US, &COUNTS);
        let bars: Vec<f64> = (0..=200).map(|i| f64::from(i) / 200.0).collect();
        let fwd: Vec<StepBlend> = bars.iter().map(|&b| s.blend(b)).collect();
        let back: Vec<StepBlend> = bars.iter().rev().map(|&b| s.blend(b)).collect();
        for (a, b) in fwd.iter().zip(back.iter().rev()) {
            assert_eq!((a.from, a.to, a.alpha.to_bits()), (b.from, b.to, b.alpha.to_bits()));
        }
    }

    #[test]
    fn una_sola_etapa_no_tine_hasta_la_ventana_final() {
        let s = steps(&[0.0, 1.0], &[1, 4]);
        assert_eq!(shown(&s, 0.8), 1.0);
        assert_eq!(shown(&s, 1.0), 4.0);
    }

    #[test]
    fn pair_da_las_dos_cuentas_y_el_peso() {
        let s = steps(&US, &COUNTS);
        assert_eq!(s.pair(0, s.blend(0.6)), (2, 4, 0.0));
        let (a, b, w) = s.pair(0, s.blend(0.95));
        assert_eq!((a, b), (2, 4));
        assert!(w > 0.0 && w < 1.0);
        assert_eq!(s.pair(0, s.blend(1.0)), (2, 4, 1.0));
    }

    #[test]
    fn max_es_el_mayor_de_todos_los_escalones() {
        assert_eq!(steps(&US, &[1, 5, 4]).max(), 5);
        assert_eq!(LayerSteps::default().max(), 0);
    }

    // ---- Lote 2: la cuenta exacta de cada hito, con pistas hechas a mano ----

    use engine::fold_track::{TrackMetrics, TrackMilestone};

    const T: f32 = 0.001;

    /// Un cuadrado de papel doblado por la mitad: nodos 0..5 en el papel (x = 0, 0,5, 1; y = 0, 1),
    /// la mitad izquierda es la cara 0 y la derecha la 1, con la MISMA triangulación reflejada.
    /// Fotogramas: 0 = papel plano, 1 = doblado (la derecha encima, boca abajo), 2 = a mitad.
    fn folded_square(milestones: Vec<TrackMilestone>, status: TrackStatus, tilt: f32) -> FoldTrack {
        let flat: [[f32; 3]; 6] =
            [[0., 0., 0.], [0.5, 0., 0.], [1., 0., 0.], [0., 1., 0.], [0.5, 1., 0.], [1., 1., 0.]];
        let folded: [[f32; 3]; 6] =
            [[0., 0., 0.], [0.5, 0., 0.], [0., 0., T], [0., 1., 0.], [0.5, 1., 0.], [0., 1., T]];
        let mid: [[f32; 3]; 6] = [
            [0., 0., 0.],
            [0.5, 0., 0.],
            [0.25, 0., 0.35],
            [0., 1., 0.],
            [0.5, 1., 0.],
            [0.25, 1., 0.35],
        ];
        let (s, c) = tilt.sin_cos();
        let mut frames = Vec::new();
        for f in [flat, folded, mid] {
            for [x, y, z] in f {
                frames.extend([x, y * c - z * s, y * s + z * c]);
            }
        }
        FoldTrack {
            status,
            metrics: TrackMetrics { milestones, ..Default::default() },
            diagonal: 2f64.sqrt(),
            paper: vec![[0., 0.], [0.5, 0.], [1., 0.], [0., 1.], [0.5, 1.], [1., 1.]],
            triangles: vec![[0, 1, 3], [1, 4, 3], [2, 1, 5], [1, 4, 5]],
            tri_face: vec![0, 0, 1, 1],
            frames,
            fold_t: vec![0.0, 1.0, 0.5],
            arc: vec![0.0, 1.0, 0.5],
            pen_offsets: vec![],
            pen_tris: vec![],
        }
    }

    fn milestone(index: u32, frame: u32) -> TrackMilestone {
        TrackMilestone {
            index,
            frame,
            u: 0.0,
            t: 0.0,
            folded: 0,
            op: None,
            creases: vec![],
            faces: vec![],
        }
    }

    #[test]
    fn el_papel_plano_cuenta_una_capa() {
        let t = folded_square(vec![], TrackStatus::Complete, 0.0);
        assert_eq!(flat_frame_counts(&t, 0, f64::from(T), 2), Some(vec![1; 4]));
    }

    #[test]
    fn dos_caras_superpuestas_cuentan_dos() {
        let t = folded_square(vec![], TrackStatus::Complete, 0.0);
        assert_eq!(flat_frame_counts(&t, 1, f64::from(T), 2), Some(vec![2; 4]));
    }

    #[test]
    fn una_cara_volteada_no_tuerce_el_plano() {
        // El mismo plegado inclinado 30 grados: las normales de las dos caras son opuestas y
        // un promedio sin signo las cancelaría.
        let t = folded_square(vec![], TrackStatus::Complete, 0.52);
        assert_eq!(flat_frame_counts(&t, 1, f64::from(T), 2), Some(vec![2; 4]));
    }

    #[test]
    fn un_fotograma_a_mitad_de_pliegue_no_pasa_la_guarda() {
        let t = folded_square(vec![], TrackStatus::Complete, 0.0);
        assert_eq!(flat_frame_counts(&t, 2, f64::from(T), 2), None);
    }

    #[test]
    fn step_frames_lee_los_hitos_y_sintetiza_los_de_una_etapa() {
        let hitos = vec![milestone(0, 0), milestone(1, 2), milestone(2, 1)];
        let t = folded_square(hitos.clone(), TrackStatus::Complete, 0.0);
        assert_eq!(step_frames(&t), vec![(0, 0.0), (2, 0.5), (1, 1.0)]);
        let sin = folded_square(vec![], TrackStatus::Complete, 0.0);
        assert_eq!(step_frames(&sin), vec![(0, 0.0), (2, 1.0)]);
        let parcial = || TrackStatus::Partial {
            reason: engine::fold_track::TrackLimit::BudgetExhausted { t_reached: 0.5 },
        };
        let p = folded_square(vec![], parcial(), 0.0);
        assert!(step_frames(&p).is_empty());
        let p = folded_square(hitos, parcial(), 0.0);
        assert_eq!(step_frames(&p).len(), 3);
    }

    #[test]
    fn un_hito_que_no_pasa_la_guarda_no_aporta_escalon() {
        let s = LayerSteps::from_optional(vec![
            Some(LayerStep { u: 0.0, counts: vec![1] }),
            None,
            Some(LayerStep { u: 1.0, counts: vec![4] }),
        ]);
        assert_eq!(s.len(), 2);
        assert_eq!(shown(&s, 0.6), 1.0);
        assert_eq!(shown(&s, 1.0), 4.0);
    }

    // ---- Lote 2: contra el motor (integración con patrones reales) ----

    use crate::track_layers::{tests as real_tracks, track_layers};
    use crate::track_view::TrackPose;
    use editor_core::generators;
    use engine::flat_figure::{FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus};
    use engine::flat_milestones::{Aff, MilestoneJob, MilestoneParams, MilestoneStep};
    use engine::fold_track::{FoldTrackJob, FoldTrackParams, StageMode, TrackStep};

    fn apply(a: &Aff, p: [f64; 2]) -> [f64; 2] {
        [a.m[0][0] * p[0] + a.m[0][1] * p[1] + a.t[0], a.m[1][0] * p[0] + a.m[1][1] * p[1] + a.t[1]]
    }

    /// Cuántos de los polígonos de papel `faces` contienen (estrictamente) la preimagen de `q`.
    fn oracle_count(
        cp: &engine::cp::CreasePattern,
        maps: &[Aff],
        inverses: &[Aff],
        q: [f64; 2],
        eps: f64,
    ) -> u32 {
        let mut n = 0;
        for (g, face) in cp.faces.iter().enumerate() {
            let p = apply(&inverses[g], q);
            let poly: Vec<[f64; 2]> = face
                .vertices
                .iter()
                .map(|&v| {
                    let at = cp.vertices[v].position;
                    [at.x, at.y]
                })
                .collect();
            let _ = &maps[g];
            // Poligono convexo antihorario: dentro = a la izquierda de cada lado.
            let inside = (0..poly.len()).all(|k| {
                let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
                let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
                (ex * (p[1] - a[1]) - ey * (p[0] - a[0])) > eps * ex.hypot(ey)
            });
            n += u32::from(inside);
        }
        n
    }

    /// La pista por etapas (forzada) de un documento, su figura certificada y la cadena de hitos.
    fn staged(
        doc: editor_core::document::EditorDocument,
    ) -> (engine::cp::CreasePattern, FoldTrack, f64, u32, engine::flat_milestones::MilestoneChain)
    {
        let base = doc.to_crease_pattern().unwrap();
        let mut job = FinalFigureJob::new(&base, FinalFigureParams::default());
        while let FinalStatus::Running { .. } = job.step(u64::MAX) {}
        let (convex, fig) = match (job.convex_input().cloned(), job.into_outcome()) {
            (Some(c), Some(FinalFigureOutcome::Figure(f))) => (c, *f),
            _ => panic!("tiene figura"),
        };
        let params = FoldTrackParams { staged: StageMode::Always, ..FoldTrackParams::default() };
        let mut tj = FoldTrackJob::with_layers(&convex, &fig, params);
        while let TrackStep::Running { .. } = tj.step(1_000_000) {}
        let track = tj.into_outcome().expect("hay pista");
        let mut mj = MilestoneJob::new(&convex, &fig, MilestoneParams::default()).unwrap();
        while let MilestoneStep::Running { .. } = mj.step(u64::MAX) {}
        let chain = mj.into_outcome().unwrap();
        (convex, track, fig.figure.thickness, fig.figure.stats.max_stack, chain)
    }

    #[test]
    fn cada_hito_coincide_con_el_oraculo_del_estado_plano() {
        for cells in [3, 4] {
            let (cp, track, thickness, max_stack, chain) =
                staged(generators::waterbomb(cells, 1.0).unwrap());
            let eps = 1e-7 * track.diagonal;
            let mut checked = 0;
            for hito in &track.metrics.milestones {
                let m = &chain.milestones[hito.index as usize];
                let counts = flat_frame_counts(&track, hito.frame as usize, thickness, max_stack)
                    .unwrap_or_else(|| panic!("waterbomb {cells}: hito {} no plano", hito.index));
                let inverses: Vec<Aff> = m.state.maps.iter().map(Aff::inverse).collect();
                let mut distintos = 0;
                for (t, tri) in track.triangles.iter().enumerate() {
                    let c = tri.map(|i| track.paper[i as usize]);
                    let p = [
                        f64::from(c[0][0] + c[1][0] + c[2][0]) / 3.0,
                        f64::from(c[0][1] + c[1][1] + c[2][1]) / 3.0,
                    ];
                    let q = apply(&m.state.maps[track.tri_face[t] as usize], p);
                    let truth = oracle_count(&cp, &m.state.maps, &inverses, q, eps);
                    distintos += usize::from(truth != counts[t]);
                }
                assert_eq!(distintos, 0, "waterbomb {cells}, hito {}", hito.index);
                checked += 1;
            }
            assert!(checked >= 3, "waterbomb {cells}: pocos hitos");
        }
    }

    #[test]
    fn el_ultimo_escalon_geometrico_es_la_cuenta_de_hoy() {
        let casos = [
            real_tracks::real(generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap()),
            real_tracks::real(generators::waterbomb(3, 1.0).unwrap()),
            real_tracks::crane(),
        ];
        for (i, (mesh, track)) in casos.iter().enumerate() {
            let pose = TrackPose::of(track).unwrap();
            let hoy = track_layers(track, &pose, mesh);
            let last = track.frame_count() - 1;
            let geometrica =
                flat_frame_counts(track, last, mesh.thickness, mesh.stats.max_stack).unwrap();
            assert_eq!(geometrica, hoy.counts, "caso {i}");
        }
    }

    #[test]
    fn el_fotograma_cero_de_una_completa_cuenta_una_capa() {
        let casos = [
            real_tracks::real(generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap()),
            real_tracks::real(generators::waterbomb(3, 1.0).unwrap()),
            real_tracks::crane(),
        ];
        for (i, (mesh, track)) in casos.iter().enumerate() {
            let c = flat_frame_counts(track, 0, mesh.thickness, mesh.stats.max_stack).unwrap();
            assert!(c.iter().all(|&n| n == 1), "caso {i}");
        }
    }
}
