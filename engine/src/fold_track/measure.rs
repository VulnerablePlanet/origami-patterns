//! Medidas de una pista: traspaso (Möller estricto), estirado, desplazamiento y planitud.

use super::math::V3;
use super::mesh::SimMesh;
use crate::collision::{moller_intersect, IntersectResult};
use nalgebra::{Matrix3, Point3};
use std::collections::BTreeMap;

fn p3(x: &[V3]) -> Vec<Point3<f64>> {
    x.iter().map(|v| Point3::from(*v)).collect()
}

/// Pares de triángulos NO vecinos (sin nodo común) que se ATRAVIESAN (Möller, eps 1e-12; tocarse
/// no cuenta), ordenados, con rejilla 3D.
pub(crate) fn penetrating_pairs(tris: &[[usize; 3]], x: &[V3]) -> Vec<(usize, usize)> {
    let pos = p3(x);
    let n = tris.len();
    if n == 0 {
        return Vec::new();
    }
    let bx: Vec<[f64; 6]> = tris
        .iter()
        .map(|t| {
            let mut b = [f64::MAX, f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN];
            for &v in t {
                let p = pos[v];
                for i in 0..3 {
                    b[i] = b[i].min(p[i]);
                    b[i + 3] = b[i + 3].max(p[i]);
                }
            }
            b
        })
        .collect();
    let mut ext = 0.0;
    for b in &bx {
        ext += (b[3] - b[0]).max(b[4] - b[1]).max(b[5] - b[2]);
    }
    let cell = (ext / n as f64).max(1e-9);
    let key = |v: f64| (v / cell).floor() as i64;
    let mut grid: BTreeMap<(i64, i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, b) in bx.iter().enumerate() {
        for gx in key(b[0])..=key(b[3]) {
            for gy in key(b[1])..=key(b[4]) {
                for gz in key(b[2])..=key(b[5]) {
                    grid.entry((gx, gy, gz)).or_default().push(i);
                }
            }
        }
    }
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (&(gx, gy, gz), list) in &grid {
        for i in 0..list.len() {
            for j in i + 1..list.len() {
                let (a, b) = (list[i], list[j]);
                let (ba, bb) = (&bx[a], &bx[b]);
                if bb[0] > ba[3]
                    || ba[0] > bb[3]
                    || bb[1] > ba[4]
                    || ba[1] > bb[4]
                    || bb[2] > ba[5]
                    || ba[2] > bb[5]
                {
                    continue;
                }
                // cada par se cuenta solo en la celda donde empieza su solape
                if (key(ba[0].max(bb[0])), key(ba[1].max(bb[1])), key(ba[2].max(bb[2])))
                    != (gx, gy, gz)
                {
                    continue;
                }
                let (ta, tb) = (tris[a], tris[b]);
                if ta.iter().any(|v| tb.contains(v)) {
                    continue;
                }
                let t0 = [pos[ta[0]], pos[ta[1]], pos[ta[2]]];
                let t1 = [pos[tb[0]], pos[tb[1]], pos[tb[2]]];
                if moller_intersect(&t0, &t1, 1e-12) == IntersectResult::Penetrating {
                    out.push((a.min(b), a.max(b)));
                }
            }
        }
    }
    out.sort_unstable();
    out
}

/// Triángulos distintos que forman parte de algún par que se atraviesa, ordenados.
pub(crate) fn penetrating_triangles(tris: &[[usize; 3]], x: &[V3]) -> Vec<u32> {
    let mut v: Vec<u32> =
        penetrating_pairs(tris, x).into_iter().flat_map(|(a, b)| [a as u32, b as u32]).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Percentil 99 del estirado relativo de las aristas (ignorando las de papel < `min_len`).
pub(crate) fn strain_p99(mesh: &SimMesh, x: &[V3], min_len: f64) -> f64 {
    let mut v: Vec<f64> = mesh
        .edges
        .iter()
        .filter(|e| e.lp >= min_len)
        .map(|e| (((x[e.a] - x[e.b]).norm() - e.lp) / e.lp).abs())
        .collect();
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() as f64 * 0.99) as usize).min(v.len() - 1)]
}

/// Desplazamiento máximo de un nodo entre dos fotogramas.
pub(crate) fn max_displacement(a: &[V3], b: &[V3]) -> f64 {
    a.iter().zip(b).map(|(p, q)| (p - q).norm()).fold(0.0, f64::max)
}

/// RMS entre `x` e `y` tras el mejor movimiento RÍGIDO propio (Kabsch, sin reflexión).
pub(crate) fn rms_aligned(x: &[V3], y: &[V3]) -> f64 {
    let n = x.len() as f64;
    if x.is_empty() {
        return 0.0;
    }
    let cx = x.iter().fold(V3::zeros(), |a, p| a + p) / n;
    let cy = y.iter().fold(V3::zeros(), |a, p| a + p) / n;
    let mut hm = Matrix3::zeros();
    for (p, q) in x.iter().zip(y) {
        hm += (p - cx) * (q - cy).transpose();
    }
    let svd = hm.svd(true, true);
    let (Some(u), Some(vt)) = (svd.u, svd.v_t) else { return f64::INFINITY };
    let mut d = Matrix3::identity();
    if (vt.transpose() * u.transpose()).determinant() < 0.0 {
        d[(2, 2)] = -1.0;
    }
    let r = vt.transpose() * d * u.transpose();
    let s: f64 = x.iter().zip(y).map(|(p, q)| (r * (p - cx) - (q - cy)).norm_squared()).sum();
    (s / n).sqrt()
}

/// Movimiento rígido `(R, t)` que lleva `src` sobre `dst` (Kabsch, sin reflexión): `dst ≈ R·src + t`.
pub(crate) fn kabsch(src: &[V3], dst: &[V3]) -> Option<(Matrix3<f64>, V3)> {
    let n = src.len() as f64;
    if src.is_empty() {
        return None;
    }
    let cs = src.iter().fold(V3::zeros(), |a, p| a + p) / n;
    let cd = dst.iter().fold(V3::zeros(), |a, p| a + p) / n;
    let mut hm = Matrix3::zeros();
    for (p, q) in src.iter().zip(dst) {
        hm += (p - cs) * (q - cd).transpose();
    }
    let svd = hm.svd(true, true);
    let (u, vt) = (svd.u?, svd.v_t?);
    let mut d = Matrix3::identity();
    if (vt.transpose() * u.transpose()).determinant() < 0.0 {
        d[(2, 2)] = -1.0;
    }
    let r = vt.transpose() * d * u.transpose();
    Some((r, cd - r * cs))
}

/// Ángulo de cada pliegue (máximo |θ| entre sus bisagras) por índice de crease del patrón.
pub(crate) fn crease_angles(mesh: &SimMesh, x: &[V3]) -> BTreeMap<usize, f64> {
    use super::math::dihedral;
    use super::mesh::HKind;
    let mut per: BTreeMap<usize, f64> = BTreeMap::new();
    for h in &mesh.hinges {
        if let HKind::Crease(c) = h.kind {
            let th = dihedral(&x[h.c], &x[h.d], &x[h.a], &x[h.b]).map_or(9.0, |v| v.0.abs());
            let e = per.entry(c).or_insert(0.0);
            *e = e.max(th);
        }
    }
    per
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f64, y: f64, z: f64) -> V3 {
        V3::new(x, y, z)
    }

    #[test]
    fn dos_triangulos_que_se_cruzan_se_detectan_y_los_vecinos_o_los_separados_no() {
        // 0-1-2 en el plano z = 0; 3-4-5 lo atraviesa de arriba abajo; 6-7-8 esta lejos
        let x = vec![
            v(0.0, 0.0, 0.0),
            v(2.0, 0.0, 0.0),
            v(0.0, 2.0, 0.0),
            v(0.5, 0.5, -1.0),
            v(0.5, 0.5, 1.0),
            v(1.5, 0.5, 1.0),
            v(0.0, 0.0, 5.0),
            v(1.0, 0.0, 5.0),
            v(0.0, 1.0, 5.0),
        ];
        let tris = vec![[0, 1, 2], [3, 4, 5], [6, 7, 8]];
        assert_eq!(penetrating_pairs(&tris, &x), vec![(0, 1)]);
        assert_eq!(penetrating_triangles(&tris, &x), vec![0, 1]);
        // si comparten un nodo son vecinos: no cuenta
        let tris_vecinos = vec![[0, 1, 2], [0, 4, 5]];
        assert!(penetrating_pairs(&tris_vecinos, &x).is_empty());
        // tocarse (z = 0 exacto, sin cruzar) no cuenta
        let mut y = x.clone();
        y[3] = v(0.5, 0.5, 0.0);
        y[4] = v(0.5, 0.5, 1.0);
        y[5] = v(1.5, 0.5, 1.0);
        assert!(penetrating_pairs(&tris, &y).is_empty());
    }

    #[test]
    fn rms_aligned_ignora_el_movimiento_rigido_y_ve_la_deformacion() {
        let base: Vec<V3> = (0..6).map(|i| v(i as f64, (i * i) as f64 * 0.1, 0.0)).collect();
        let rot = nalgebra::Rotation3::from_euler_angles(0.3, -0.5, 1.1);
        let moved: Vec<V3> = base.iter().map(|p| rot * p + v(4.0, -2.0, 7.0)).collect();
        assert!(rms_aligned(&moved, &base) < 1e-12);
        let mut bent = moved.clone();
        bent[2] += v(0.0, 0.0, 0.5);
        assert!(rms_aligned(&bent, &base) > 0.05);
    }
}
