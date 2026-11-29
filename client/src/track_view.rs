//! La PISTA de plegado vista por la barra (cambio `estado-plano-con-capas`, lote «barra»).
//!
//! Puro: de una [`FoldTrack`] del motor y la posición `u ∈ [0, 1]` de la barra a lo que hay que
//! pintar, sin ECS ni assets. Los sistemas de Bevy que lo usan viven en `final_figure_view`.
//!
//! # Una sola conversión de la pista al visor
//!
//! [`TrackPose::render`] es el ÚNICO sitio que lleva un punto de la pista (convenio de la figura,
//! ver `engine::fold_track`) a coordenadas de render: el movimiento rígido que apoya el
//! fotograma t = 0 sobre el papel del visor (`FoldTrack::rigid_to_paper`) y después
//! `engine_to_render`. Ni la malla de la pista ni la figura certificada (modos de capas) pintan
//! un punto sin pasar por ahí.

use bevy::prelude::Vec3;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::fold_track::FoldTrack;
use nalgebra::Point3;

use crate::fold_model::{crease_base_color, engine_to_render};

/// Tolerancia con que la barra cuenta como «al 100 %».
pub const END_EPS: f64 = 1e-6;

/// Cuánto avanza la barra con cada línea de rueda sobre una pista (continuo: 33 líneas de punta a
/// punta, la mitad de brusco que la física).
pub const SCROLL_PER_LINE: f64 = 0.03;

/// ¿La barra está al 100 %?
pub fn at_end(u: f64) -> bool {
    u >= 1.0 - END_EPS
}

/// La barra tras `lines` líneas de rueda, acotada a `[0, 1]`.
pub fn scrolled(bar: f64, lines: f64) -> f64 {
    (bar + lines * SCROLL_PER_LINE).clamp(0.0, 1.0)
}

/// Qué pasa con la barra al adoptar la pista.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Adoption {
    /// Posición de la barra sobre la pista.
    pub bar: f64,
    /// ¿Sigue reproduciéndose (la reproducción que ya había pasa a la pista)?
    pub play: bool,
}

/// Política de cambio «plegado de siempre» → pista: se ADOPTA en cuanto está y la barra CONSERVA su
/// valor (la fracción que marcaba el motor de siempre) y su reproducción: nada salta si estaba a
/// medias.
pub fn adoption(engine_fraction: f64, was_playing: bool) -> Adoption {
    Adoption { bar: engine_fraction.clamp(0.0, 1.0), play: was_playing }
}

/// Movimiento rígido de la pista al papel del visor (la conversión única).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackPose {
    rot: [[f64; 3]; 3],
    trans: [f64; 3],
}

impl TrackPose {
    /// La pose de una pista PARCIAL: sin fotograma plano no hay movimiento rígido al papel que
    /// calcular, y la pista ya está en el convenio de la figura (plano `(x, y)`, `z` hacia arriba),
    /// que es el del visor salvo la z espejada de [`TrackPose::render`]: la identidad.
    pub fn identity() -> TrackPose {
        TrackPose { rot: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], trans: [0.0; 3] }
    }

    /// La pose de `track` (`None` si no tiene fotogramas).
    pub fn of(track: &FoldTrack) -> Option<TrackPose> {
        let (rot, trans) = track.rigid_to_paper()?;
        Some(TrackPose { rot, trans })
    }

    /// Un punto de la pista (convenio de la figura) a coordenadas de render: movimiento rígido al
    /// papel del visor y z ESPEJADA. MEDIDO (test `mountains_and_valleys_keep_their_on_screen_sense`):
    /// sin el espejo el diedro de cada pliegue sale con el signo contrario al del plegado de siempre
    /// (la figura es la imagen en espejo en z de la física, como ya notó la figura final). El papel
    /// plano no se mueve (z = 0) y el anverso del patrón sigue arriba, porque el devanado de los
    /// triángulos es el del papel.
    pub fn render(&self, p: [f64; 3]) -> Vec3 {
        let r = &self.rot;
        let q = Point3::new(
            r[0][0] * p[0] + r[0][1] * p[1] + r[0][2] * p[2] + self.trans[0],
            r[1][0] * p[0] + r[1][1] * p[1] + r[1][2] * p[2] + self.trans[1],
            -(r[2][0] * p[0] + r[2][1] * p[1] + r[2][2] * p[2] + self.trans[2]),
        );
        engine_to_render(&q)
    }
}

/// Posiciones de render de todos los nodos con la barra en `u`: interpolación lineal de los dos
/// fotogramas que da `locate` (longitud de arco). Con `u = 1` es EXACTAMENTE el último fotograma.
pub fn frame_positions(track: &FoldTrack, pose: &TrackPose, u: f64) -> Option<Vec<Vec3>> {
    let mut out = Vec::new();
    frame_positions_into(track, pose, u, &mut out).then_some(out)
}

/// Como [`frame_positions`] pero REUSANDO el búfer `out` (sin reservar memoria por fotograma al
/// mover la barra). Devuelve `false` (y deja `out` intacto) si la pista no tiene fotogramas.
pub fn frame_positions_into(
    track: &FoldTrack,
    pose: &TrackPose,
    u: f64,
    out: &mut Vec<Vec3>,
) -> bool {
    let Some((k0, k1, a)) = track.locate(u as f32) else { return false };
    let (f0, f1) = (track.frame(k0), track.frame(k1));
    let a = f64::from(a);
    out.clear();
    out.extend((0..track.node_count()).map(|i| {
        let lerp = |c: usize| {
            let (x, y) = (f64::from(f0[3 * i + c]), f64::from(f1[3 * i + c]));
            (1.0 - a) * x + a * y
        };
        pose.render([lerp(0), lerp(1), lerp(2)])
    }));
    true
}

/// Triángulos de la pista como índices de nodo.
pub fn triangle_indices(track: &FoldTrack) -> Vec<[usize; 3]> {
    track.triangles.iter().map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect()
}

/// Los triángulos que se MARCAN en rojo con la barra en `u`: los de [`penetrating_at`], salvo
/// dentro de un tramo APROXIMADO, que no se marca triángulo a triángulo: ya lleva su aviso («el
/// papel puede atravesarse») y allí el rojo es ruido constante. MEDIDO (`medida_rojo_aproximado`):
/// en los tramos aproximados de Bookman y GenericMan16 sale en el 68-80 % de los fotogramas y
/// cubre de media un tercio del papel (hasta el 87 %), sin agujas ni triángulos estirados que lo
/// expliquen; en las etapas físicas, 0,2 triángulos por fotograma.
pub fn marked_at(track: &FoldTrack, u: f64) -> &[u32] {
    let Some((k0, k1, a)) = track.locate(u as f32) else { return &[] };
    let k = if a < 0.5 { k0 } else { k1 } as u32;
    if track.metrics.approximate.iter().any(|s| (s.frame_first..=s.frame_last).contains(&k)) {
        return &[];
    }
    track.penetrating(k as usize)
}

/// Triángulos que se atraviesan con la barra en `u`: los del fotograma más cercano (con `u = 1`,
/// el último, que nunca se atraviesa).
pub fn penetrating_at(track: &FoldTrack, u: f64) -> &[u32] {
    match track.locate(u as f32) {
        Some((k0, k1, a)) => track.penetrating(if a < 0.5 { k0 } else { k1 }),
        None => &[],
    }
}

/// Un tramo de pliegue del documento sobre la malla de la pista: dos nodos CONSECUTIVOS que caen
/// sobre el segmento del pliegue. Un pliegue largo son varios tramos si la malla fina tiene nodos
/// intermedios sobre él.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CreaseEdge {
    pub a: u32,
    pub b: u32,
    pub assignment: CreaseAssignment,
}

/// Holgura (fracción de la diagonal) con la que un nodo cuenta como «sobre» un pliegue.
const ON_CREASE_TOL: f64 = 2e-4;

/// La correspondencia pliegue del documento → tramos de la malla de la pista. Se construye UNA vez
/// por pista (no por fotograma): cada fotograma solo busca la posición de dos nodos.
///
/// Se casa por GEOMETRÍA (los nodos de la pista son puntos del papel), así que no depende de cómo
/// numere el motor los vértices ni de las diagonales que añada al convexificar. Solo entran los
/// pliegues que se dibujan (montaña, valle, borde, corte), no las aristas auxiliares.
pub fn crease_edges(track: &FoldTrack, cp: &CreasePattern) -> Vec<CreaseEdge> {
    let tol = ON_CREASE_TOL * track.diagonal.max(f64::MIN_POSITIVE);
    let nodes: Vec<[f64; 2]> =
        track.paper.iter().map(|p| [f64::from(p[0]), f64::from(p[1])]).collect();
    let mut out = Vec::new();
    for crease in &cp.creases {
        if crease_base_color(crease.assignment).is_none() {
            continue;
        }
        let (Some(v0), Some(v1)) = (cp.vertices.get(crease.v0), cp.vertices.get(crease.v1)) else {
            continue;
        };
        let (p, q) = ([v0.position.x, v0.position.y], [v1.position.x, v1.position.y]);
        let d = [q[0] - p[0], q[1] - p[1]];
        let len2 = d[0] * d[0] + d[1] * d[1];
        if len2 <= 0.0 {
            continue;
        }
        let len = len2.sqrt();
        let mut on: Vec<(f64, u32)> = Vec::new();
        for (i, n) in nodes.iter().enumerate() {
            let t = ((n[0] - p[0]) * d[0] + (n[1] - p[1]) * d[1]) / len2;
            if !(-tol / len..=1.0 + tol / len).contains(&t) {
                continue;
            }
            let (cx, cy) = (p[0] + t * d[0] - n[0], p[1] + t * d[1] - n[1]);
            if cx * cx + cy * cy <= tol * tol {
                on.push((t, i as u32));
            }
        }
        on.sort_by(|x, y| x.0.total_cmp(&y.0));
        for pair in on.windows(2) {
            out.push(CreaseEdge { a: pair[0].1, b: pair[1].1, assignment: crease.assignment });
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::fold_model::FoldModel;
    use editor_core::document::EditorDocument;
    use editor_core::generators;
    use engine::cp::{CreaseAssignment, CreasePattern};
    use engine::fold_track::{FoldTrackParams, TrackStatus};
    use figure_protocol::{run_job_and_track, FigureRequest, TrackRequest, PROTOCOL};
    use std::sync::OnceLock;

    pub(crate) fn track_of(doc: &EditorDocument) -> FoldTrack {
        let cp = doc.to_crease_pattern().unwrap();
        let req = TrackRequest {
            figure: FigureRequest {
                protocol: PROTOCOL,
                job: 1,
                cp,
                work_cap: None,
                thickness: None,
            },
            track: FoldTrackParams::default(),
        };
        let out = run_job_and_track(&req, |_| {}, |_| {}, || true).expect("sin cancelar");
        out.track.expect("figura certificada: hay pista")
    }

    fn miura_doc() -> EditorDocument {
        generators::miura(4, 4, 0.9, 0.6, 0.5).unwrap()
    }

    fn miura() -> &'static FoldTrack {
        static T: OnceLock<FoldTrack> = OnceLock::new();
        T.get_or_init(|| track_of(&miura_doc()))
    }

    fn wb3() -> &'static FoldTrack {
        static T: OnceLock<FoldTrack> = OnceLock::new();
        T.get_or_init(|| track_of(&generators::waterbomb(3, 1.0).unwrap()))
    }

    // ------------------------------------------------------------ la barra

    /// GARANTIZA: la barra solo cuenta como «al 100 %» en el extremo, y la rueda la acota.
    #[test]
    fn the_bar_is_at_the_end_only_at_one_and_scrolling_is_clamped() {
        assert!(at_end(1.0));
        assert!(!at_end(0.999));
        assert!(!at_end(0.0));
        assert!((scrolled(0.5, 2.0) - (0.5 + 2.0 * SCROLL_PER_LINE)).abs() < 1e-12);
        assert_eq!(scrolled(0.99, 10.0), 1.0, "no pasa de 1");
        assert_eq!(scrolled(0.01, -10.0), 0.0, "no baja de 0");
    }

    /// GARANTIZA: al adoptar la pista la barra conserva su valor y su reproducción.
    #[test]
    fn adopting_the_track_keeps_the_bar_value_and_playback() {
        assert_eq!(adoption(0.37, true), Adoption { bar: 0.37, play: true });
        assert_eq!(adoption(0.37, false), Adoption { bar: 0.37, play: false });
        assert_eq!(adoption(1.5, false).bar, 1.0);
        assert_eq!(adoption(-0.2, false).bar, 0.0);
    }

    /// GARANTIZA: la pose identidad (pista parcial) coincide con la pose calculada de una pista
    /// cuyo fotograma plano ya está sobre el papel: no mueve nada y conserva el espejo de z.
    #[test]
    fn the_identity_pose_matches_a_track_already_lying_on_the_paper() {
        let mut flat = miura().clone();
        // El fotograma 0 sobre el papel (x, y, 0): el ajuste rígido es la identidad.
        let n = flat.node_count();
        for i in 0..n {
            flat.frames[3 * i] = flat.paper[i][0];
            flat.frames[3 * i + 1] = flat.paper[i][1];
            flat.frames[3 * i + 2] = 0.0;
        }
        let fitted = TrackPose::of(&flat).unwrap();
        let identity = TrackPose::identity();
        for p in [[0.3, 0.4, 0.0], [0.1, 0.9, 0.02], [0.7, 0.2, -0.05]] {
            let (a, b) = (fitted.render(p), identity.render(p));
            assert!((a - b).length() < 1e-4, "{a:?} {b:?}");
        }
    }

    // ------------------------------------------------------------ el recorrido

    /// GARANTIZA: Miura 4×4 tiene pista completa (la premisa de los demás tests).
    #[test]
    fn miura_has_a_complete_track() {
        assert_eq!(miura().status, TrackStatus::Complete);
        assert!(miura().frame_count() > 10);
    }

    /// GARANTIZA: con la barra al 100 % se ve EXACTAMENTE el último fotograma de la pista (la
    /// figura certificada), sin interpolar.
    #[test]
    fn the_bar_at_one_is_exactly_the_certified_last_frame() {
        let t = miura();
        let pose = TrackPose::of(t).unwrap();
        let shown = frame_positions(t, &pose, 1.0).unwrap();
        let last = t.frame(t.frame_count() - 1);
        for (i, p) in shown.iter().enumerate() {
            let expect = pose.render([
                f64::from(last[3 * i]),
                f64::from(last[3 * i + 1]),
                f64::from(last[3 * i + 2]),
            ]);
            assert_eq!(*p, expect, "nodo {i}");
        }
    }

    /// GARANTIZA: con la barra a 0 el papel está plano sobre el plano del visor y en su sitio.
    #[test]
    fn the_bar_at_zero_is_the_flat_paper_in_place() {
        let t = miura();
        let pose = TrackPose::of(t).unwrap();
        let shown = frame_positions(t, &pose, 0.0).unwrap();
        let tol = 2e-3 * t.diagonal as f32;
        for (p, paper) in shown.iter().zip(&t.paper) {
            assert!(p.y.abs() < tol, "plano: y de render = {}", p.y);
            assert!((p.x - paper[0]).abs() < tol && (p.z + paper[1]).abs() < tol, "en su sitio");
        }
    }

    /// GARANTIZA: entre dos posiciones de la barra los puntos son continuos (sin saltos a ojo).
    #[test]
    fn nearby_bar_positions_move_the_paper_a_little() {
        let t = miura();
        let pose = TrackPose::of(t).unwrap();
        let a = frame_positions(t, &pose, 0.50).unwrap();
        let b = frame_positions(t, &pose, 0.51).unwrap();
        let worst = a.iter().zip(&b).map(|(p, q)| p.distance(*q)).fold(0.0_f32, f32::max);
        assert!(worst < 0.05 * t.diagonal as f32, "salto de {worst}");
    }

    /// Ángulo diedro con signo en el pliegue `(v0, v1)` entre las caras `fa` y `fb`, con `normal(f)`
    /// la normal de cada cara y `pos(v)` la posición de cada vértice (invariante a movimientos
    /// rígidos, cambia de signo en un espejo).
    fn signed_dihedral(
        cp: &CreasePattern,
        crease: (usize, usize),
        pos: &dyn Fn(usize) -> Vec3,
        normal: &dyn Fn(usize) -> Vec3,
    ) -> Option<f32> {
        let consecutive = |verts: &[usize], a, b| {
            let n = verts.len();
            (0..n).find(|&i| verts[i] == a && verts[(i + 1) % n] == b)
        };
        let (a, b) = crease;
        let fa = cp.faces.iter().position(|f| consecutive(&f.vertices, a, b).is_some())?;
        let fb = cp.faces.iter().position(|f| consecutive(&f.vertices, b, a).is_some())?;
        let e = (pos(b) - pos(a)).normalize();
        let (na, nb) = (normal(fa), normal(fb));
        Some(na.cross(nb).dot(e).atan2(na.dot(nb)))
    }

    /// GARANTIZA (convenio de z): montaña y valle tienen el MISMO sentido en pantalla en la pista
    /// que en el plegado de siempre (a mitad de plegado; al 100 % el diedro es ±π y su signo es
    /// ruido): el signo del diedro de cada pliegue
    /// coincide.
    #[test]
    fn mountains_and_valleys_keep_their_on_screen_sense() {
        let doc = miura_doc();
        let cp = doc.to_crease_pattern().unwrap();
        let rigid = {
            let mut m = FoldModel::from_cp(cp.clone()).expect("el rigido pliega el Miura");
            m.set_fraction(0.4);
            m.current_positions()
        };
        let t = miura();
        let pose = TrackPose::of(t).unwrap();
        let shown = frame_positions(t, &pose, 0.4).unwrap();
        // vértice del patrón -> nodo de la pista (por su posición en el papel)
        let node_of: Vec<usize> = cp
            .vertices
            .iter()
            .map(|v| {
                t.paper
                    .iter()
                    .position(|p| {
                        (f64::from(p[0]) - v.position.x).abs() < 1e-4
                            && (f64::from(p[1]) - v.position.y).abs() < 1e-4
                    })
                    .expect("cada vertice del patron es un nodo de la pista")
            })
            .collect();
        let rigid_normal = |f: usize| {
            let v = &cp.faces[f].vertices;
            (rigid[v[1]] - rigid[v[0]]).cross(rigid[v[2]] - rigid[v[0]]).normalize()
        };
        let track_normal = |f: usize| {
            let tri =
                t.tri_face.iter().position(|&x| x as usize == f).expect("cara con triangulos");
            let n = t.triangles[tri].map(|i| shown[i as usize]);
            (n[1] - n[0]).cross(n[2] - n[0]).normalize()
        };
        let mut checked = 0;
        for c in cp.creases.iter().filter(|c| c.assignment.is_fold()) {
            let r = signed_dihedral(&cp, (c.v0, c.v1), &|v| rigid[v], &rigid_normal);
            let k = signed_dihedral(&cp, (c.v0, c.v1), &|v| shown[node_of[v]], &track_normal);
            let (Some(r), Some(k)) = (r, k) else { continue };
            let mid = |a: f32| (0.15..2.9).contains(&a.abs());
            if !mid(r) || !mid(k) {
                continue;
            }
            assert_eq!(r.signum(), k.signum(), "pliegue {:?}: rigido {r}, pista {k}", c.assignment);
            checked += 1;
        }
        assert!(checked >= 10, "se comprobaron pocos pliegues: {checked}");
        // y hay de las dos clases
        assert!(cp.creases.iter().any(|c| c.assignment == CreaseAssignment::Mountain));
        assert!(cp.creases.iter().any(|c| c.assignment == CreaseAssignment::Valley));
    }

    // ------------------------------------------------------------ traspaso

    /// GARANTIZA: los triángulos que se atraviesan son los del fotograma más cercano, y con la
    /// barra al 100 % no hay ninguno.
    #[test]
    fn penetration_follows_the_nearest_frame_and_is_empty_at_the_end() {
        let t = wb3();
        let k = (0..t.frame_count()).find(|&k| !t.penetrating(k).is_empty()).expect("wb3 traspasa");
        assert_eq!(penetrating_at(t, f64::from(t.arc[k])), t.penetrating(k));
        assert!(penetrating_at(t, 1.0).is_empty(), "en la figura final nunca hay rojo");
    }

    /// GARANTIZA: `frame_positions_into` da lo mismo que `frame_positions` y REUSA el búfer: no
    /// reserva memoria nueva al mover la barra; sin fotogramas no toca nada.
    #[test]
    fn frame_positions_into_reuses_the_buffer_and_matches() {
        let t = miura();
        let pose = TrackPose::of(t).unwrap();
        let mut buf = Vec::new();
        assert!(frame_positions_into(t, &pose, 0.3, &mut buf));
        assert_eq!(buf, frame_positions(t, &pose, 0.3).unwrap());
        let (ptr, cap) = (buf.as_ptr(), buf.capacity());
        assert!(frame_positions_into(t, &pose, 0.7, &mut buf));
        assert_eq!(buf, frame_positions(t, &pose, 0.7).unwrap());
        assert_eq!((buf.as_ptr(), buf.capacity()), (ptr, cap), "sin reservar de nuevo");
        let empty = FoldTrack { frames: vec![], fold_t: vec![], arc: vec![], ..t.clone() };
        let before = buf.clone();
        assert!(!frame_positions_into(&empty, &pose, 0.5, &mut buf));
        assert_eq!(buf, before);
    }

    // ------------------------------------------------------------ pliegues sobre la pista

    /// GARANTIZA: cada pliegue que se dibuja del documento queda cubierto por tramos de la malla
    /// de la pista que lo recorren de punta a punta (la suma de sus longitudes es la del pliegue),
    /// sin tramos repetidos y con la asignación del pliegue.
    #[test]
    fn every_drawn_crease_is_covered_end_to_end_by_track_edges() {
        let cp = miura_doc().to_crease_pattern().unwrap();
        let t = miura();
        let edges = crease_edges(t, &cp);
        let len = |a: u32, b: u32| {
            let (p, q) = (t.paper[a as usize], t.paper[b as usize]);
            (f64::from(p[0] - q[0]).powi(2) + f64::from(p[1] - q[1]).powi(2)).sqrt()
        };
        let mut seen = std::collections::HashSet::new();
        for e in &edges {
            assert!(
                seen.insert((e.a.min(e.b), e.a.max(e.b), e.assignment as u8)),
                "repetido {e:?}"
            );
        }
        let mut drawn = 0;
        for c in cp.creases.iter().filter(|c| crease_base_color(c.assignment).is_some()) {
            let (p, q) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
            let want = ((p.x - q.x).powi(2) + (p.y - q.y).powi(2)).sqrt();
            // Los tramos de este pliegue: los que caen sobre su segmento con su asignación.
            let covered: f64 = edges
                .iter()
                .filter(|e| e.assignment == c.assignment)
                .filter(|e| {
                    let on = |n: u32| {
                        let s = t.paper[n as usize];
                        let cross = (q.x - p.x) * (f64::from(s[1]) - p.y)
                            - (q.y - p.y) * (f64::from(s[0]) - p.x);
                        cross.abs() / want < 1e-4
                            && (f64::from(s[0]) - p.x) * (q.x - p.x)
                                + (f64::from(s[1]) - p.y) * (q.y - p.y)
                                >= -1e-4
                            && (f64::from(s[0]) - q.x) * (p.x - q.x)
                                + (f64::from(s[1]) - q.y) * (p.y - q.y)
                                >= -1e-4
                    };
                    on(e.a) && on(e.b)
                })
                .map(|e| len(e.a, e.b))
                .sum();
            assert!((covered - want).abs() < 1e-3 * want.max(1.0), "{covered} frente a {want}");
            drawn += 1;
        }
        assert!(drawn >= 20, "pocos pliegues comprobados: {drawn}");
    }

    /// GARANTIZA: hay tramos de las dos clases (montaña y valle) y ninguno de aristas auxiliares.
    #[test]
    fn crease_edges_carry_mountains_and_valleys_but_no_flat_edges() {
        let cp = miura_doc().to_crease_pattern().unwrap();
        let edges = crease_edges(miura(), &cp);
        assert!(edges.iter().any(|e| e.assignment == CreaseAssignment::Mountain));
        assert!(edges.iter().any(|e| e.assignment == CreaseAssignment::Valley));
        assert!(edges.iter().all(|e| e.assignment != CreaseAssignment::Flat));
        assert!(edges.iter().all(|e| (e.a as usize) < miura().node_count()));
    }

    /// GARANTIZA: un patrón que no es el de la pista no inventa tramos (sin nodos sobre sus
    /// pliegues no hay nada que dibujar).
    #[test]
    fn a_foreign_pattern_maps_to_few_or_no_edges() {
        let other = generators::waterbomb(3, 1.0).unwrap().to_crease_pattern().unwrap();
        let foreign = crease_edges(miura(), &other).len();
        let own = crease_edges(miura(), &miura_doc().to_crease_pattern().unwrap()).len();
        assert!(foreign < own, "{foreign} !< {own}");
    }

    /// GARANTIZA: los índices de triángulo son los de la pista, en el mismo orden.
    #[test]
    fn the_triangle_indices_are_the_tracks() {
        let t = miura();
        let tris = triangle_indices(t);
        assert_eq!(tris.len(), t.triangles.len());
        assert_eq!(tris[0], t.triangles[0].map(|i| i as usize));
    }
}
