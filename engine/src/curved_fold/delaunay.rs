//! Triangulación de Delaunay con aristas obligadas, en aritmética EXACTA.
//!
//! Los puntos se llevan a una rejilla de enteros (una parte en 2²⁵ del papel): con eso orientación
//! y círculo son cuentas exactas y no hay tolerancias que ajustar.

/// Punto en la rejilla de enteros.
pub(super) type P = [i64; 2];

/// Lado de la rejilla de enteros.
pub(super) const GRID: f64 = (1u64 << 25) as f64;

/// Vecino que no existe.
const NONE: usize = usize::MAX;

fn orient(a: P, b: P, c: P) -> i64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// ¿Está `d` dentro del círculo del triángulo antihorario `abc`?
fn in_circle(a: P, b: P, c: P, d: P) -> bool {
    let v = |p: P| [i128::from(p[0] - d[0]), i128::from(p[1] - d[1])];
    let (a, b, c) = (v(a), v(b), v(c));
    let q = |p: [i128; 2]| p[0] * p[0] + p[1] * p[1];
    let x = |p: [i128; 2], r: [i128; 2]| p[0] * r[1] - p[1] * r[0];
    q(a) * x(b, c) + q(b) * x(c, a) + q(c) * x(a, b) > 0
}

struct Mesh {
    p: Vec<P>,
    /// Vértices en orden antihorario; el vecino `i` es el de enfrente del vértice `i`.
    t: Vec<[usize; 3]>,
    n: Vec<[usize; 3]>,
    /// Un triángulo de cada vértice.
    of: Vec<usize>,
    last: usize,
}

impl Mesh {
    fn slot(&self, t: usize, v: usize) -> usize {
        self.t[t].iter().position(|&x| x == v).unwrap_or(0)
    }

    /// El vecino de `t` que antes era `old` pasa a ser `new`.
    fn relink(&mut self, t: usize, old: usize, new: usize) {
        if t != NONE {
            if let Some(i) = self.n[t].iter().position(|&x| x == old) {
                self.n[t][i] = new;
            }
        }
    }

    fn set(&mut self, t: usize, v: [usize; 3], n: [usize; 3]) {
        (self.t[t], self.n[t]) = (v, n);
        for x in v {
            self.of[x] = t;
        }
    }

    /// Cambia la diagonal entre `t` y su vecino de enfrente del vértice `i`. Los dos triángulos
    /// quedan con el vértice `t[t][i]` en la posición 0.
    fn flip(&mut self, t: usize, i: usize) -> usize {
        let u = self.n[t][i];
        let (a, b, c) = (self.t[t][i], self.t[t][(i + 1) % 3], self.t[t][(i + 2) % 3]);
        let j = (self.slot(u, b) + 1) % 3;
        let d = self.t[u][j];
        let (ab, ca) = (self.n[t][(i + 2) % 3], self.n[t][(i + 1) % 3]);
        let (bd, dc) = (self.n[u][(j + 1) % 3], self.n[u][(j + 2) % 3]);
        self.set(t, [a, b, d], [bd, u, ab]);
        self.set(u, [a, d, c], [dc, ca, t]);
        self.relink(bd, u, t);
        self.relink(ca, t, u);
        u
    }

    fn insert(&mut self, v: usize) -> Option<()> {
        let p = self.p[v];
        // se camina hacia el punto
        let (mut t, mut steps) = (self.last, 0);
        'walk: loop {
            for i in 0..3 {
                let (a, b) = (self.t[t][(i + 1) % 3], self.t[t][(i + 2) % 3]);
                if orient(self.p[a], self.p[b], p) < 0 && self.n[t][i] != NONE {
                    t = self.n[t][i];
                    steps += 1;
                    if steps > 4 * self.t.len() + 16 {
                        return None;
                    }
                    continue 'walk;
                }
            }
            break;
        }
        let [a, b, c] = self.t[t];
        let [na, nb, nc] = self.n[t];
        let (u, w) = (self.t.len(), self.t.len() + 1);
        self.t.extend([[0; 3]; 2]);
        self.n.extend([[NONE; 3]; 2]);
        self.set(t, [v, a, b], [nc, u, w]);
        self.set(u, [v, b, c], [na, w, t]);
        self.set(w, [v, c, a], [nb, t, u]);
        self.relink(na, t, u);
        self.relink(nb, t, w);
        self.last = t;
        // un punto sobre una arista deja un triángulo plano: el cambio de diagonal lo quita
        let mut pending = vec![t, u, w];
        while let Some(t) = pending.pop() {
            let i = self.slot(t, v);
            let o = self.n[t][i];
            if o == NONE {
                continue;
            }
            let [_, b, c] = [v, self.t[t][(i + 1) % 3], self.t[t][(i + 2) % 3]];
            let d = self.t[o][(self.slot(o, b) + 1) % 3];
            let flat = orient(p, self.p[b], self.p[c]) == 0;
            // por el triángulo de enfrente, que nunca es plano
            if flat || in_circle(self.p[c], self.p[b], self.p[d], p) {
                let u = self.flip(t, i);
                pending.extend([t, u]);
            }
        }
        Some(())
    }

    /// Los triángulos alrededor de `v`, con la posición de `v` en cada uno.
    fn around(&self, v: usize) -> Vec<(usize, usize)> {
        let start = self.of[v];
        let (mut out, mut t) = (Vec::new(), start);
        loop {
            let i = self.slot(t, v);
            out.push((t, i));
            t = self.n[t][(i + 1) % 3];
            if t == start || t == NONE || out.len() > self.t.len() {
                return out;
            }
        }
    }

    fn has_edge(&self, a: usize, b: usize) -> bool {
        self.around(a).iter().any(|&(t, _)| self.t[t].contains(&b))
    }

    /// Hace que `a`-`b` sea una arista cambiando diagonales (Sloan).
    fn force(&mut self, a: usize, b: usize, depth: usize) -> Option<()> {
        if a == b || self.has_edge(a, b) {
            return Some(());
        }
        let (pa, pb) = (self.p[a], self.p[b]);
        let on = |p: P| {
            orient(pa, pb, p) == 0
                && (p[0] - pa[0]) * (p[0] - pb[0]) + (p[1] - pa[1]) * (p[1] - pb[1]) < 0
        };
        for _ in 0..8 * self.t.len() {
            if self.has_edge(a, b) {
                return Some(());
            }
            // el triángulo de `a` por el que sale el segmento
            let mut exit = None;
            for (t, i) in self.around(a) {
                let (r, l) = (self.t[t][(i + 1) % 3], self.t[t][(i + 2) % 3]);
                for v in [r, l] {
                    if on(self.p[v]) && depth < 64 {
                        self.force(a, v, depth + 1)?;
                        return self.force(v, b, depth + 1);
                    }
                }
                if orient(pa, pb, self.p[r]) < 0 && orient(pa, pb, self.p[l]) > 0 {
                    let forward = orient(self.p[r], self.p[l], pb) < 0;
                    if forward {
                        exit = Some((t, i));
                    }
                }
            }
            let (mut t, mut i) = exit?;
            // se avanza por las aristas cruzadas hasta una que se pueda cambiar
            loop {
                let (r, l) = (self.t[t][(i + 1) % 3], self.t[t][(i + 2) % 3]);
                let u = self.n[t][i];
                if u == NONE {
                    return None;
                }
                let s = self.t[t][i];
                let d = self.t[u][(self.slot(u, r) + 1) % 3];
                let convex = orient(self.p[s], self.p[r], self.p[d]) > 0
                    && orient(self.p[d], self.p[l], self.p[s]) > 0;
                if convex {
                    self.flip(t, i);
                    break;
                }
                if on(self.p[d]) && depth < 64 {
                    self.force(a, d, depth + 1)?;
                    return self.force(d, b, depth + 1);
                }
                // la siguiente arista cruzada: enfrente del vértice que queda al otro lado
                let side = orient(pa, pb, self.p[d]);
                let keep = if side > 0 { l } else { r };
                (t, i) = (u, self.slot(u, keep));
                if d == b {
                    return None;
                }
            }
        }
        None
    }
}

/// Triangula `points` (distintos) con las aristas `forced`. Los triángulos salen antihorarios y
/// cubren la envolvente: quien llama descarta los de fuera del papel. `None` si no se puede.
pub(super) fn triangulate(points: &[P], forced: &[[usize; 2]]) -> Option<Vec<[usize; 3]>> {
    let n = points.len();
    let far = 1i64 << 28;
    let mut p = points.to_vec();
    p.extend([[-far, -far], [far, -far], [0, far]]);
    let mut m =
        Mesh { of: vec![0; p.len()], p, t: vec![[n, n + 1, n + 2]], n: vec![[NONE; 3]], last: 0 };
    for v in 0..n {
        m.insert(v)?;
    }
    for &[a, b] in forced {
        m.force(a, b, 0)?;
    }
    // las aristas obligadas pueden haber dejado triángulos peores de lo necesario
    let fixed: std::collections::HashSet<[usize; 2]> =
        forced.iter().map(|&[a, b]| [a.min(b), a.max(b)]).collect();
    for _ in 0..50 {
        let mut changed = false;
        for t in 0..m.t.len() {
            for i in 0..3 {
                let u = m.n[t][i];
                if u == NONE {
                    continue;
                }
                let (a, b, c) = (m.t[t][i], m.t[t][(i + 1) % 3], m.t[t][(i + 2) % 3]);
                let d = m.t[u][(m.slot(u, b) + 1) % 3];
                if !fixed.contains(&[b.min(c), b.max(c)])
                    && in_circle(m.p[a], m.p[b], m.p[c], m.p[d])
                {
                    m.flip(t, i);
                    changed = true;
                    break;
                }
            }
        }
        if !changed {
            break;
        }
    }
    Some(m.t.into_iter().filter(|t| t.iter().all(|&v| v < n)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(p: &[P], t: &[[usize; 3]]) -> i64 {
        t.iter().map(|&[a, b, c]| orient(p[a], p[b], p[c])).sum()
    }

    /// GARANTIZA que una rejilla (todo cocircular y con puntos sobre aristas) se triangula entera,
    /// sin triángulos del revés ni planos.
    #[test]
    fn una_rejilla_se_cubre_entera() {
        let p: Vec<P> = (0..8).flat_map(|i| (0..8).map(move |j| [1000 * i, 1000 * j])).collect();
        let t = triangulate(&p, &[]).unwrap();
        assert_eq!(t.len(), 2 * 49);
        assert!(t.iter().all(|&[a, b, c]| orient(p[a], p[b], p[c]) > 0));
        assert_eq!(area(&p, &t), 2 * 49_000_000);
    }

    /// GARANTIZA que una arista obligada que Delaunay no pondría queda en la malla, también si pasa
    /// justo por otros puntos.
    #[test]
    fn las_aristas_obligadas_quedan() {
        let mut p: Vec<P> =
            (0..10).flat_map(|i| (0..6).map(move |j| [1000 * i + 37 * j, 1000 * j])).collect();
        let (a, b) = (p.len(), p.len() + 1);
        p.extend([[150, 430], [9100, 4620]]);
        let long = [0, 54];
        let t = triangulate(&p, &[[a, b], long]).unwrap();
        let has = |x: usize, y: usize| t.iter().any(|t| t.contains(&x) && t.contains(&y));
        assert!(has(a, b));
        assert!((0..9).all(|i| has(6 * i, 6 * (i + 1))), "pasa por los puntos de la fila");
        assert!(t.iter().all(|&[a, b, c]| orient(p[a], p[b], p[c]) > 0));
    }
}
