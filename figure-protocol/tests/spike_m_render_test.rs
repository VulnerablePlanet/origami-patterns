//! SPIKE `tope-por-etapa` (NO se fusiona): pinta fotogramas de pistas volcadas por el banco
//! (`SPIKE_VOLCADO`) a un PNG en rejilla, sin ventana. Una FILA por volcado (p. ej. base y M) y
//! una COLUMNA por posición dentro de la etapa (fracción de su arco en la barra).
//!
//! ```text
//! SPIKE_R_DUMPS=base;m SPIKE_R_STAGE=1 SPIKE_R_FRACS=0,0.25,0.5,0.75,1 SPIKE_R_OUT=x.png \
//!   [SPIKE_R_FRAMES=k,k;k,k] [SPIKE_R_CELL=360] [SPIKE_R_TILT=40] [SPIKE_R_SPIN=30] \
//!   cargo test -p figure-protocol --profile ci --test spike_m_render_test -- --ignored
//! ```
//!
//! Vista ortográfica oblicua respecto del plano del hito de llegada de la etapa (la misma en
//! todas las celdas), pintor por profundidad del triángulo. Cara de delante crema, de detrás azul;
//! en ROJO los triángulos que la pista marca con traspaso en ese fotograma. Líneas: pliegues y
//! borde. Debajo de cada celda, una barra roja: fracción de triángulos marcados (ancho completo =
//! 10 %). A la izquierda de cada fila, una franja: gris la primera fila, naranja la segunda.

use nalgebra::{Matrix3, Vector3};
use std::collections::HashMap;
use tiny_skia::{Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

type V = Vector3<f64>;

struct Dump {
    nodes: usize,
    tris: Vec<[usize; 3]>,
    tri_face: Vec<u32>,
    arc: Vec<f64>,
    pen_offsets: Vec<usize>,
    pen_tris: Vec<u32>,
    ms_frames: Vec<usize>,
    frames: Vec<f32>,
}

impl Dump {
    fn load(prefix: &str) -> Dump {
        let meta: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(format!("{prefix}.json")).unwrap())
                .unwrap();
        let arr = |k: &str| meta[k].as_array().unwrap().clone();
        let bytes = std::fs::read(format!("{prefix}.f32")).unwrap();
        let frames: Vec<f32> =
            bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        Dump {
            nodes: meta["nodes"].as_u64().unwrap() as usize,
            tris: arr("triangles")
                .iter()
                .map(|t| {
                    let t = t.as_array().unwrap();
                    [0, 1, 2].map(|i| t[i].as_u64().unwrap() as usize)
                })
                .collect(),
            tri_face: arr("tri_face").iter().map(|v| v.as_u64().unwrap() as u32).collect(),
            arc: arr("arc").iter().map(|v| v.as_f64().unwrap()).collect(),
            pen_offsets: arr("pen_offsets").iter().map(|v| v.as_u64().unwrap() as usize).collect(),
            pen_tris: arr("pen_tris").iter().map(|v| v.as_u64().unwrap() as u32).collect(),
            ms_frames: arr("milestones")
                .iter()
                .map(|m| m["frame"].as_u64().unwrap() as usize)
                .collect(),
            frames,
        }
    }

    fn pos(&self, k: usize) -> Vec<V> {
        let f = &self.frames[3 * self.nodes * k..3 * self.nodes * (k + 1)];
        (0..self.nodes)
            .map(|i| V::new(f64::from(f[3 * i]), f64::from(f[3 * i + 1]), f64::from(f[3 * i + 2])))
            .collect()
    }

    fn marked(&self, k: usize) -> &[u32] {
        match (self.pen_offsets.get(k), self.pen_offsets.get(k + 1)) {
            (Some(&a), Some(&b)) => &self.pen_tris[a..b],
            _ => &[],
        }
    }

    /// Fotogramas `[primero, último]` de la etapa `j` (1 = del papel al primer hito).
    fn stage(&self, j: usize) -> (usize, usize) {
        (self.ms_frames[j - 1], self.ms_frames[j])
    }

    /// El fotograma de la etapa `j` más cercano a la fracción `f` de su arco.
    fn at(&self, j: usize, f: f64) -> usize {
        let (a, b) = self.stage(j);
        let want = self.arc[a] + f * (self.arc[b] - self.arc[a]);
        (a..=b)
            .min_by(|&x, &y| (self.arc[x] - want).abs().total_cmp(&(self.arc[y] - want).abs()))
            .unwrap()
    }
}

/// Base ortonormal de la cámara a partir de un estado (casi) plano: normal = autovector menor.
fn camera(x: &[V], tilt: f64, spin: f64) -> (V, V, V) {
    let c = x.iter().sum::<V>() / x.len() as f64;
    let mut m = Matrix3::zeros();
    for p in x {
        let d = p - c;
        m += d * d.transpose();
    }
    let e = m.symmetric_eigen();
    let mut idx = [0usize, 1, 2];
    idx.sort_by(|&a, &b| e.eigenvalues[a].total_cmp(&e.eigenvalues[b]));
    let n: V = e.eigenvectors.column(idx[0]).into();
    let a1: V = e.eigenvectors.column(idx[2]).into();
    let a2 = n.cross(&a1);
    // eje en el plano girado `spin`; la vista se inclina `tilt` desde la normal hacia él
    let (ss, cs) = spin.to_radians().sin_cos();
    let h = a1 * cs + a2 * ss;
    let (st, ct) = tilt.to_radians().sin_cos();
    let dir = (n * ct + h * st).normalize();
    let right = n.cross(&h).normalize();
    let up = dir.cross(&right).normalize();
    (dir, right, up)
}

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok()
}

#[test]
#[ignore = "spike: pinta pistas volcadas"]
fn pinta_fotogramas() {
    let Some(dumps) = env("SPIKE_R_DUMPS") else {
        eprintln!("OMITIDO: falta SPIKE_R_DUMPS");
        return;
    };
    let dumps: Vec<Dump> = dumps.split(';').map(Dump::load).collect();
    let j: usize = env("SPIKE_R_STAGE").map_or(1, |v| v.parse().unwrap());
    let cell: u32 = env("SPIKE_R_CELL").map_or(360, |v| v.parse().unwrap());
    let tilt: f64 = env("SPIKE_R_TILT").map_or(40.0, |v| v.parse().unwrap());
    let spin: f64 = env("SPIKE_R_SPIN").map_or(30.0, |v| v.parse().unwrap());
    let out = env("SPIKE_R_OUT").expect("SPIKE_R_OUT");
    let rows: Vec<Vec<usize>> = match env("SPIKE_R_FRAMES") {
        Some(s) => s
            .split(';')
            .map(|r| r.split(',').map(|k| k.trim().parse().unwrap()).collect())
            .collect(),
        None => {
            let fr: Vec<f64> = env("SPIKE_R_FRACS")
                .unwrap_or("0,0.2,0.4,0.6,0.8,1".into())
                .split(',')
                .map(|v| v.trim().parse().unwrap())
                .collect();
            dumps.iter().map(|d| fr.iter().map(|&f| d.at(j, f)).collect()).collect()
        }
    };
    // cámara: el hito de llegada de la etapa en el primer volcado
    let (dir, right, up) = camera(&dumps[0].pos(dumps[0].stage(j).1), tilt, spin);
    // escala común: la mayor extensión proyectada de todas las celdas
    let mut ext = 0.0f64;
    for (d, row) in dumps.iter().zip(&rows) {
        for &k in row {
            let x = d.pos(k);
            let c = x.iter().sum::<V>() / x.len() as f64;
            for p in &x {
                let q = p - c;
                ext = ext.max(q.dot(&right).abs()).max(q.dot(&up).abs());
            }
        }
    }
    let scale = 0.46 * f64::from(cell) / ext.max(1e-12);
    let ncol = rows.iter().map(Vec::len).max().unwrap_or(1) as u32;
    let bar = 10u32;
    let w = ncol * cell + 8;
    let h = rows.len() as u32 * (cell + bar + 4);
    let mut pm = Pixmap::new(w, h).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(250, 250, 248, 255));
    let light = (dir * 0.8 + up * 0.5 + right * 0.3).normalize();
    for (ri, (d, row)) in dumps.iter().zip(&rows).enumerate() {
        // aristas de pliegue y de borde (una vez por par de triángulos)
        let mut edge_tris: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for (ti, t) in d.tris.iter().enumerate() {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                edge_tris.entry((a.min(b), a.max(b))).or_default().push(ti);
            }
        }
        let mut tri_lines: Vec<Vec<(usize, usize)>> = vec![Vec::new(); d.tris.len()];
        for (&(a, b), ts) in &edge_tris {
            let line = ts.len() == 1 || (ts.len() == 2 && d.tri_face[ts[0]] != d.tri_face[ts[1]]);
            if line {
                tri_lines[ts[0]].push((a, b));
            }
        }
        let y0 = ri as u32 * (cell + bar + 4);
        let strip = if ri == 0 { (150, 150, 150) } else { (240, 140, 30) };
        let mut paint = Paint::default();
        paint.set_color_rgba8(strip.0, strip.1, strip.2, 255);
        pm.fill_rect(
            Rect::from_xywh(0.0, y0 as f32, 6.0, cell as f32).unwrap(),
            &paint,
            Transform::identity(),
            None,
        );
        for (ci, &k) in row.iter().enumerate() {
            let x = d.pos(k);
            let c = x.iter().sum::<V>() / x.len() as f64;
            let ox = 8.0 + f64::from(ci as u32 * cell) + f64::from(cell) / 2.0;
            let oy = f64::from(y0) + f64::from(cell) / 2.0;
            let pr = |p: &V| {
                let q = p - c;
                ((ox + q.dot(&right) * scale) as f32, (oy - q.dot(&up) * scale) as f32)
            };
            let marked: std::collections::HashSet<u32> = d.marked(k).iter().copied().collect();
            let mut order: Vec<(f64, usize)> = d
                .tris
                .iter()
                .enumerate()
                .map(|(ti, t)| ((x[t[0]] + x[t[1]] + x[t[2]] - c * 3.0).dot(&dir), ti))
                .collect();
            order.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut line = Paint::default();
            line.anti_alias = true;
            line.set_color_rgba8(40, 40, 50, 150);
            let stroke = Stroke { width: 0.6, ..Stroke::default() };
            for &(_, ti) in &order {
                let t = d.tris[ti];
                let nrm = (x[t[1]] - x[t[0]]).cross(&(x[t[2]] - x[t[0]]));
                let nn = nrm.norm();
                let nrm = if nn > 0.0 { nrm / nn } else { dir };
                let front = nrm.dot(&dir) >= 0.0;
                let shade = 0.45 + 0.55 * nrm.dot(&light).abs();
                let base = if marked.contains(&(ti as u32)) {
                    (225.0, 35.0, 35.0)
                } else if front {
                    (238.0, 226.0, 196.0)
                } else {
                    (110.0, 155.0, 205.0)
                };
                let mut p = Paint::default();
                p.anti_alias = true;
                p.set_color_rgba8(
                    (base.0 * shade) as u8,
                    (base.1 * shade) as u8,
                    (base.2 * shade) as u8,
                    255,
                );
                let mut pb = PathBuilder::new();
                let (a, b, q) = (pr(&x[t[0]]), pr(&x[t[1]]), pr(&x[t[2]]));
                pb.move_to(a.0, a.1);
                pb.line_to(b.0, b.1);
                pb.line_to(q.0, q.1);
                pb.close();
                if let Some(path) = pb.finish() {
                    pm.fill_path(
                        &path,
                        &p,
                        tiny_skia::FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
                if !tri_lines[ti].is_empty() {
                    let mut pb = PathBuilder::new();
                    for &(a, b) in &tri_lines[ti] {
                        let (pa, pb2) = (pr(&x[a]), pr(&x[b]));
                        pb.move_to(pa.0, pa.1);
                        pb.line_to(pb2.0, pb2.1);
                    }
                    if let Some(path) = pb.finish() {
                        pm.stroke_path(&path, &line, &stroke, Transform::identity(), None);
                    }
                }
            }
            // barra de traspaso: fracción de triángulos marcados (lleno = 10 %)
            let frac = (marked.len() as f64 / d.tris.len() as f64 / 0.10).min(1.0);
            let bx = 8.0 + (ci as u32 * cell) as f32 + 4.0;
            let by = (y0 + cell + 2) as f32;
            let mut gray = Paint::default();
            gray.set_color_rgba8(225, 225, 225, 255);
            pm.fill_rect(
                Rect::from_xywh(bx, by, cell as f32 - 8.0, bar as f32).unwrap(),
                &gray,
                Transform::identity(),
                None,
            );
            if frac > 0.0 {
                let mut red = Paint::default();
                red.set_color_rgba8(210, 30, 30, 255);
                let wd = ((cell as f32 - 8.0) * frac as f32).max(1.0);
                pm.fill_rect(
                    Rect::from_xywh(bx, by, wd, bar as f32).unwrap(),
                    &red,
                    Transform::identity(),
                    None,
                );
            }
            // separador de columnas
            let mut sep = Paint::default();
            sep.set_color_rgba8(200, 200, 200, 255);
            pm.fill_rect(
                Rect::from_xywh(
                    8.0 + ((ci as u32 + 1) * cell) as f32 - 1.0,
                    y0 as f32,
                    1.0,
                    cell as f32,
                )
                .unwrap(),
                &sep,
                Transform::identity(),
                None,
            );
            println!(
                "fila {ri} col {ci}: fotograma {k} arco {:.4} marcados {}",
                d.arc[k],
                marked.len()
            );
        }
    }
    pm.save_png(&out).unwrap();
    println!("escrito {out}");
}
