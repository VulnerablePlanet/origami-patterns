//! La pista de plegado por el cable: cabecera + trozos de fotogramas + estado final.
//!
//! Una pista pesa cientos de KB (Miura 73 KB, waterbomb 5 ~1 MB en f32): no cabe en UN mensaje
//! comodo, asi que sale en `TrackHeader` (la malla), varios `TrackChunk` (fotogramas
//! consecutivos, a lo sumo [`TRACK_CHUNK_FLOATS`] floats de posicion cada uno) y un `TrackDone`
//! con el veredicto y las metricas. Una pista sin fotogramas (`Unavailable`) sale con una
//! cabecera vacia y `TrackDone`. [`TrackAssembler`] reconstruye la [`FoldTrack`] del otro lado, BIT A BIT (los
//! f32 viajan como sus 4 bytes).

use crate::WorkerMsg;
use engine::fold_track::{FoldTrack, TrackMetrics, TrackStatus};
use serde::{Deserialize, Serialize};

/// Floats de posicion por trozo (256 KB). Un trozo lleva al menos un fotograma.
pub const TRACK_CHUNK_FLOATS: usize = 64 * 1024;

/// La malla comun de la pista.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackHeader {
    pub diagonal: f64,
    pub frame_count: u32,
    pub paper: Vec<[f32; 2]>,
    pub triangles: Vec<[u32; 3]>,
    pub tri_face: Vec<u32>,
}

/// Fotogramas consecutivos desde `first`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackChunk {
    pub first: u32,
    pub fold_t: Vec<f32>,
    pub arc: Vec<f32>,
    /// `3 * nodos` valores por fotograma.
    pub positions: Vec<f32>,
    /// Triangulos que se atraviesan por fotograma (vacio si no se midio).
    pub pen_counts: Vec<u32>,
    pub pen_tris: Vec<u32>,
}

/// Los mensajes de una pista terminada, en orden: cabecera, trozos, `TrackDone`.
pub fn track_messages(job: u64, track: &FoldTrack) -> Vec<WorkerMsg> {
    let mut out = Vec::new();
    let n = track.frame_count();
    {
        out.push(WorkerMsg::TrackHeader {
            job,
            header: Box::new(TrackHeader {
                diagonal: track.diagonal,
                frame_count: n as u32,
                paper: track.paper.clone(),
                triangles: track.triangles.clone(),
                tri_face: track.tri_face.clone(),
            }),
        });
    }
    if n > 0 {
        let per = (TRACK_CHUNK_FLOATS / (3 * track.node_count().max(1))).max(1);
        let mut first = 0;
        while first < n {
            let end = (first + per).min(n);
            let width = 3 * track.node_count();
            let measured = !track.pen_offsets.is_empty();
            let (pen_counts, pen_tris) = if measured {
                let a = track.pen_offsets[first] as usize;
                let b = track.pen_offsets[end] as usize;
                (
                    (first..end).map(|k| track.pen_offsets[k + 1] - track.pen_offsets[k]).collect(),
                    track.pen_tris[a..b].to_vec(),
                )
            } else {
                (Vec::new(), Vec::new())
            };
            out.push(WorkerMsg::TrackChunk {
                job,
                chunk: Box::new(TrackChunk {
                    first: first as u32,
                    fold_t: track.fold_t[first..end].to_vec(),
                    arc: track.arc[first..end].to_vec(),
                    positions: track.frames[first * width..end * width].to_vec(),
                    pen_counts,
                    pen_tris,
                }),
            });
            first = end;
        }
    }
    out.push(WorkerMsg::TrackDone {
        job,
        status: track.status.clone(),
        metrics: Box::new(track.metrics.clone()),
    });
    out
}

/// Los mensajes de una pista PROVISIONAL completa: los de [`track_messages`], cerrados con
/// `TrackPreview` en vez de `TrackDone`.
pub fn preview_messages(job: u64, track: &FoldTrack) -> Vec<WorkerMsg> {
    let mut out = track_messages(job, track);
    out.pop();
    out.push(WorkerMsg::TrackPreview { job, metrics: Box::new(track.metrics.clone()) });
    out
}

/// Reconstruye una [`FoldTrack`] a partir de sus mensajes.
#[derive(Debug, Default)]
pub struct TrackAssembler {
    job: Option<u64>,
    header: Option<TrackHeader>,
    track: Option<FoldTrack>,
    pen_measured: bool,
}

impl TrackAssembler {
    pub fn new() -> TrackAssembler {
        TrackAssembler::default()
    }

    /// Acepta un mensaje de pista. Devuelve la pista cuando llega `TrackDone` (o la provisional con
    /// `TrackPreview`; despues admite otra del mismo trabajo). Un mensaje de
    /// otro `job`, fuera de orden o ajeno a la pista se ignora (`None`); un trozo que no
    /// continua al anterior descarta lo acumulado.
    pub fn push(&mut self, msg: &WorkerMsg) -> Option<FoldTrack> {
        match msg {
            WorkerMsg::TrackHeader { job, header } => {
                self.job = Some(*job);
                self.pen_measured = false;
                self.track = Some(FoldTrack {
                    status: TrackStatus::Complete,
                    metrics: TrackMetrics::default(),
                    diagonal: header.diagonal,
                    paper: header.paper.clone(),
                    triangles: header.triangles.clone(),
                    tri_face: header.tri_face.clone(),
                    frames: Vec::new(),
                    fold_t: Vec::new(),
                    arc: Vec::new(),
                    pen_offsets: Vec::new(),
                    pen_tris: Vec::new(),
                });
                self.header = Some((**header).clone());
                None
            }
            WorkerMsg::TrackChunk { job, chunk } => {
                if self.job != Some(*job) {
                    return None;
                }
                let t = self.track.as_mut()?;
                if chunk.first as usize != t.fold_t.len() {
                    self.track = None;
                    self.header = None;
                    return None;
                }
                t.fold_t.extend_from_slice(&chunk.fold_t);
                t.arc.extend_from_slice(&chunk.arc);
                t.frames.extend_from_slice(&chunk.positions);
                if !chunk.pen_counts.is_empty() {
                    if t.pen_offsets.is_empty() {
                        t.pen_offsets.push(0);
                    }
                    self.pen_measured = true;
                    for c in &chunk.pen_counts {
                        let last = t.pen_offsets.last().copied().unwrap_or(0);
                        t.pen_offsets.push(last + c);
                    }
                    t.pen_tris.extend_from_slice(&chunk.pen_tris);
                }
                None
            }
            WorkerMsg::TrackPreview { job, metrics } => self.push(&WorkerMsg::TrackDone {
                job: *job,
                status: TrackStatus::Complete,
                metrics: metrics.clone(),
            }),
            WorkerMsg::TrackDone { job, status, metrics } => {
                if self.job != Some(*job) {
                    return None;
                }
                let mut t = self.track.take()?;
                let expected = self.header.as_ref().map_or(0, |h| h.frame_count as usize);
                self.header = None;
                self.job = None;
                if t.fold_t.len() != expected {
                    return None;
                }
                t.status = status.clone();
                t.metrics = (**metrics).clone();
                Some(t)
            }
            _ => None,
        }
    }
}
