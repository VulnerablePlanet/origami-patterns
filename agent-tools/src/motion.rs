//! El papel A MEDIO PLEGAR, en 3D, como imagen: en cualquier punto del movimiento y desde donde se
//! quiera. No necesita la ventana del usuario ni la toca.
//!
//! El movimiento es la pista rápida del motor ([`quick_track`]): la figura final es exacta y por el
//! camino, si el papel tiene que flexionar, se dice cuánto lo estira.

use std::sync::{Arc, Mutex};

use editor_core::document::EditorDocument;
use engine::flat_figure::{FinalFigureJob, FinalFigureOutcome, FinalFigureParams, FinalStatus};
use engine::fold_track::{default_threads, quick_track, FoldTrack, TrackStatus};
use serde::Serialize;
use tiny_skia::{Pixmap, PremultipliedColorU8};

use crate::error::{ErrorCode, ToolError};
use crate::fold;
use crate::picture::{Notes, Picture, PictureRequest, BACK, FACE, LONG_SIDE, MARGIN};
use crate::view::{revision, Region};

/// Se pinta al doble y se reduce: así los bordes salen suaves.
const FINE: usize = 2;
/// Unidades de trabajo entre dos miradas a si hay que parar.
const CHUNK: u64 = 64;
/// Lo que se ve sin pedir nada: a medio plegar, algo ladeado y desde arriba.
const HALFWAY: f64 = 50.0;
const TURN: f64 = 30.0;
const TILT: f64 = 50.0;
/// Hacia el que mira, algo a la izquierda y desde arriba.
const LIGHT: [f64; 3] = [-0.35, 0.45, 0.82];

const LEGEND: &str = "the paper in 3D at that moment of the folding. cream = front of the paper, \
                      blue = back of the paper, black = creases and edges in sight";

/// Con más números que estos, un movimiento no se guarda: son 32 MB.
const KEEP: usize = 8_000_000;

/// El último movimiento, para mirarlo en varios momentos y desde varios sitios sin repetir el
/// cálculo. Cualquier cambio del documento lo deja sin efecto.
#[derive(Debug, Default)]
pub struct LastMotion(Mutex<Option<(String, Arc<FoldTrack>)>>);

impl LastMotion {
    fn of(
        &self,
        doc: &EditorDocument,
        going: &(dyn Fn() -> bool + Sync),
    ) -> Result<Arc<FoldTrack>, ToolError> {
        let now = revision(doc);
        let last = || self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, track)) = last().as_ref().filter(|(of, _)| *of == now) {
            return Ok(Arc::clone(track));
        }
        let track = Arc::new(track(doc, going)?);
        *last() = (track.frames.len() <= KEEP).then(|| (now, Arc::clone(&track)));
        Ok(track)
    }
}

/// Lo que se cuenta del movimiento.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct MotionNotes {
    pub fold_percent: f64,
    pub turn: f64,
    pub tilt: f64,
    /// Lo que se llega a estirar el papel en TODO el movimiento (percentil 99). Con 0 pliega como
    /// placas rígidas; si no, tiene que flexionar.
    pub stretch_percent: f64,
    /// Triángulos del papel que se atraviesan en este momento.
    pub crossing_here: usize,
    /// Parte del movimiento en la que el papel se atraviesa.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crossing_percent: Option<f64>,
}

fn angle(value: Option<f64>, default: f64, name: &str, most: f64) -> Result<f64, ToolError> {
    let v = value.unwrap_or(default);
    if v.is_finite() && v.abs() <= most {
        return Ok(v);
    }
    Err(ToolError::invalid(format!("{name} debe estar entre {} y {most}", -most)))
}

pub(crate) fn motion(
    doc: &EditorDocument,
    ask: &PictureRequest,
    last: &LastMotion,
    going: &(dyn Fn() -> bool + Sync),
) -> Result<Picture, ToolError> {
    if ask.flaps || ask.problems || !ask.highlight.is_empty() {
        return Err(ToolError::invalid(
            "highlight, flaps y problems no valen para el papel en 3D (what=motion)",
        ));
    }
    let percent = ask.fold.unwrap_or(HALFWAY);
    if !(0.0..=100.0).contains(&percent) {
        return Err(ToolError::invalid("fold va de 0 (papel plano) a 100 (figura)"));
    }
    let turn = angle(ask.turn, TURN, "turn", 360.0)?;
    let tilt = angle(ask.tilt, TILT, "tilt", 180.0)?;
    let track = last.of(doc, going)?;
    let points = seen(&track, percent / 100.0, turn, tilt)
        .ok_or_else(|| ToolError::new(ErrorCode::Internal, "el plegado no tiene fotogramas"))?;
    let map = draw(&track, &points, ask.region)?;
    let png = map.encode_png().map_err(|e| {
        ToolError::new(ErrorCode::Internal, format!("no se pudo crear la imagen: {e}"))
    })?;
    let (near, far, a) = track.locate((percent / 100.0) as f32).unwrap_or((0, 0, 0.0));
    let here = if a < 0.5 { near } else { far };
    let crossed = |k: usize| match track.pen_offsets.get(k..k + 2) {
        Some(&[from, to]) => (to - from) as usize,
        _ => 0,
    };
    let frames = track.frame_count();
    let crossing_percent = (!track.pen_offsets.is_empty()).then(|| {
        let bad = (0..frames).filter(|&k| crossed(k) > 0).count();
        tenths(100.0 * bad as f64 / frames as f64)
    });
    let notes = Notes {
        motion: Some(MotionNotes {
            fold_percent: percent,
            turn,
            tilt,
            stretch_percent: tenths(100.0 * track.metrics.strain_motion_p99_max),
            crossing_here: crossed(here),
            crossing_percent,
        }),
        ..Notes::of(map.width(), map.height(), LEGEND)
    };
    Ok(Picture { png, notes })
}

fn tenths(v: f64) -> f64 {
    (10.0 * v).round() / 10.0
}

/// El movimiento entero del documento.
fn track(doc: &EditorDocument, going: &(dyn Fn() -> bool + Sync)) -> Result<FoldTrack, ToolError> {
    fold::decided(doc)?;
    let mut job = FinalFigureJob::new(&fold::pattern(doc)?, FinalFigureParams::default());
    while let FinalStatus::Running { .. } = job.step(CHUNK) {
        if !going() {
            return Err(fold::cancelled());
        }
    }
    let convex = job.convex_input().cloned();
    let (Some(FinalFigureOutcome::Figure(figure)), Some(convex)) = (job.into_outcome(), convex)
    else {
        return Err(ToolError::new(
            ErrorCode::Unsolvable,
            "el patrón no llega a una figura plegada: validate y view_picture con what=folded \
             dicen por qué",
        ));
    };
    let track =
        quick_track(&convex, &figure, default_threads(), going).ok_or_else(fold::cancelled)?;
    match track.status {
        TrackStatus::Complete => Ok(track),
        _ if convex.faces.len() > figure_protocol::REFINE_MAX_FACES => Err(ToolError::new(
            ErrorCode::Unsolvable,
            "la figura pliega, pero no se ha podido calcular su movimiento y el patrón es demasiado \
             grande para simularlo; view_picture con what=folded enseña la figura",
        )),
        _ => Err(ToolError::new(
            ErrorCode::Unsolvable,
            "la figura pliega, pero su movimiento no se puede dibujar así; simulate_3d lo calcula \
             con la física",
        )),
    }
}

/// Los nodos como se ven: `x` a la derecha, `y` hacia arriba y `z` hacia el que mira.
///
/// Con `tilt` 0 se mira de frente el papel sin plegar, tal como se dibuja el patrón; con 90, de
/// canto; con 180, por detrás.
fn seen(track: &FoldTrack, at: f64, turn: f64, tilt: f64) -> Option<Vec<[f64; 3]>> {
    let (rot, trans) = track.rigid_to_paper()?;
    let (k0, k1, a) = track.locate(at as f32)?;
    let (f0, f1, a) = (track.frame(k0), track.frame(k1), f64::from(a));
    let (st, ct) = turn.to_radians().sin_cos();
    let (si, ci) = tilt.to_radians().sin_cos();
    let point = |i: usize| {
        let p: [f64; 3] = std::array::from_fn(|c| {
            let (u, v) = (f64::from(f0[3 * i + c]), f64::from(f1[3 * i + c]));
            u + a * (v - u)
        });
        let [x, y, z]: [f64; 3] = std::array::from_fn(|r| {
            rot[r].iter().zip(p).map(|(m, p)| m * p).sum::<f64>() + trans[r]
        });
        // La figura está en espejo en z respecto a lo que se ve (`TrackPose::render` del visor).
        let z = -z;
        let (x, y) = (ct * x - st * y, st * x + ct * y);
        [x, ci * y + si * z, ci * z - si * y]
    };
    Some((0..track.node_count()).map(point).collect())
}

/// Los nodos que hay que encuadrar: los de los triángulos que tocan esa zona del papel.
fn framed(track: &FoldTrack, region: Option<Region>) -> Result<Vec<usize>, ToolError> {
    let all = track.triangles.iter();
    let Some(Region { min, max }) = region else {
        return Ok(all.flatten().map(|&v| v as usize).collect());
    };
    let touches = |t: &&[u32; 3]| {
        let ends = |c: usize| {
            let v = t.map(|i| f64::from(track.paper[i as usize][c]));
            (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]))
        };
        let (x, y) = (ends(0), ends(1));
        x.0 < max.x && x.1 > min.x && y.0 < max.y && y.1 > min.y
    };
    let nodes: Vec<usize> = all.filter(touches).flatten().map(|&v| v as usize).collect();
    if nodes.is_empty() {
        return Err(ToolError::invalid("region debe tocar el papel sin plegar"));
    }
    Ok(nodes)
}

const NOTHING: u32 = u32::MAX;

fn draw(
    track: &FoldTrack,
    points: &[[f64; 3]],
    region: Option<Region>,
) -> Result<Pixmap, ToolError> {
    let nodes = framed(track, region)?;
    let range = |c: usize| {
        nodes
            .iter()
            .fold((f64::MAX, f64::MIN), |(lo, hi), &i| (lo.min(points[i][c]), hi.max(points[i][c])))
    };
    let (x, y) = (range(0), range(1));
    // El papel de canto no tiene alto: la imagen sigue siendo cuadrada.
    let size = (x.1 - x.0).max(y.1 - y.0).max(1e-9);
    let side = LONG_SIDE as usize * FINE;
    let scale = (side as f64 - 2.0 * MARGIN * FINE as f64) / size;
    let middle = [0.5 * (x.0 + x.1), 0.5 * (y.0 + y.1)];
    let half = 0.5 * side as f64;
    let at = |i: u32| {
        let p = points[i as usize];
        [half + (p[0] - middle[0]) * scale, half - (p[1] - middle[1]) * scale, p[2] * scale]
    };

    // Qué cara se ve en cada punto, por profundidad.
    let mut depth = vec![f64::MIN; side * side];
    let mut sheet = vec![NOTHING; side * side];
    let mut color = vec![[255u8; 3]; side * side];
    for (tri, &face) in track.triangles.iter().zip(&track.tri_face) {
        let [a, b, c] = tri.map(at);
        // Positiva si se ve el anverso: la `y` de la imagen va hacia abajo.
        let area = -((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]));
        if area.abs() < 1e-9 {
            continue; // de canto
        }
        let shade = {
            let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
            let n =
                [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            let (long, light) = (norm(n), norm(LIGHT));
            // Con la `y` hacia abajo, la luz también; una cara da la misma luz por los dos lados.
            let dot = n[0] * LIGHT[0] - n[1] * LIGHT[1] + n[2] * LIGHT[2];
            0.5 + 0.5 * dot.abs() / (long * light)
        };
        let paper = if area > 0.0 { FACE } else { BACK };
        let paper = paper.map(|v| (f64::from(v) * shade).round() as u8);
        let span = |c0: f64, c1: f64, c2: f64| {
            let lo = c0.min(c1).min(c2).floor().max(0.0) as usize;
            let hi = c0.max(c1).max(c2).ceil().clamp(0.0, side as f64) as usize;
            lo..hi
        };
        for j in span(a[1], b[1], c[1]) {
            for i in span(a[0], b[0], c[0]) {
                let p = [i as f64 + 0.5, j as f64 + 0.5];
                let edge = |u: [f64; 3], v: [f64; 3]| {
                    -((v[0] - u[0]) * (p[1] - u[1]) - (v[1] - u[1]) * (p[0] - u[0])) / area
                };
                let k = [edge(b, c), edge(c, a), edge(a, b)];
                if k.iter().any(|&k| k < 0.0) {
                    continue;
                }
                let z = k[0] * a[2] + k[1] * b[2] + k[2] * c[2];
                let cell = j * side + i;
                if z > depth[cell] {
                    (depth[cell], sheet[cell], color[cell]) = (z, face, paper);
                }
            }
        }
    }

    // Una línea donde cambia lo que se ve: pliegues y bordes, sin asomar lo que queda debajo.
    let mut line = vec![false; side * side];
    for j in 0..side - 1 {
        for i in 0..side - 1 {
            let cell = j * side + i;
            for next in [cell + 1, cell + side] {
                if sheet[cell] != sheet[next] {
                    (line[cell], line[next]) = (true, true);
                }
            }
        }
    }
    let out = LONG_SIDE as usize;
    let mut map = Pixmap::new(LONG_SIDE, LONG_SIDE)
        .ok_or_else(|| ToolError::new(ErrorCode::Internal, "no se pudo crear la imagen"))?;
    for (n, pixel) in map.pixels_mut().iter_mut().enumerate() {
        let (i, j) = (n % out * FINE, n / out * FINE);
        let mut sum = [0usize; 3];
        for cell in (0..FINE * FINE).map(|k| (j + k / FINE) * side + i + k % FINE) {
            if !line[cell] {
                for (s, v) in sum.iter_mut().zip(color[cell]) {
                    *s += usize::from(v);
                }
            }
        }
        let [r, g, b] = sum.map(|s| (s / (FINE * FINE)) as u8);
        if let Some(c) = PremultipliedColorU8::from_rgba(r, g, b, 255) {
            *pixel = c;
        }
    }
    Ok(map)
}

fn norm(v: [f64; 3]) -> f64 {
    v.iter().map(|c| c * c).sum::<f64>().sqrt()
}
