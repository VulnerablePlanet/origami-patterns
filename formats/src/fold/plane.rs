//! Criterio de plano de un FOLD (F2): ¿los vértices viven en un plano?
//!
//! Funciones PURAS, sin dependencias y sin aleatoriedad: el plano pasa por
//! tres vértices elegidos por un criterio geométrico determinista (desempate
//! por menor índice), de modo que el resultado es reproducible entre Windows,
//! Linux y wasm. Ver el criterio completo en el doc-comment de
//! [`super::from_fold`].

/// Resultado del ajuste: el plano por tres vértices y cuánto se alejan de él
/// todos los vértices.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PlaneFit {
    /// Normal unitaria con signo canónico.
    pub normal: [f64; 3],
    /// Distancia MÁXIMA de los vértices al plano.
    pub spread: f64,
    /// Diagonal de la caja envolvente 3D de los vértices.
    pub length: f64,
}

impl PlaneFit {
    /// `spread` relativo a la diagonal del papel.
    pub fn relative(&self) -> f64 {
        self.spread / self.length
    }
}

/// Tolerancia relativa de «exactamente plano» (ruido de coma flotante).
pub(crate) const EXACT_RATIO: f64 = 1e-12;

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn scale(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

/// Índice del punto que maximiza `medida`; en un empate gana el MENOR índice
/// (comparación estricta), que es lo que hace el resultado determinista.
fn argmax(points: &[V3], medida: impl Fn(V3) -> f64) -> usize {
    let mut best = 0;
    let mut best_val = f64::NEG_INFINITY;
    for (i, &p) in points.iter().enumerate() {
        let v = medida(p);
        if v > best_val {
            best = i;
            best_val = v;
        }
    }
    best
}

/// Invierte la normal para que su primera componente significativa, en el
/// orden z, y, x, sea POSITIVA: la misma superficie da siempre la misma normal
/// (y por tanto la misma proyección) sea cual sea el orden de A, B, C.
fn canonical_sign(n: V3) -> V3 {
    for axis in [2, 1, 0] {
        if n[axis].abs() > 1e-9 {
            return if n[axis] > 0.0 { n } else { scale(n, -1.0) };
        }
    }
    n
}

/// Normal de un plano que contiene la recta de dirección `d`: la componente
/// de +z perpendicular a `d` (si `d` es casi vertical, la de +y). Para una
/// recta horizontal sale EXACTAMENTE +z.
fn normal_through_line(d: V3) -> V3 {
    let dn = scale(d, 1.0 / norm(d));
    for eje in [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0]] {
        let p = sub(eje, scale(dn, dot(eje, dn)));
        let l = norm(p);
        if l > 1e-9 {
            return canonical_sign(scale(p, 1.0 / l));
        }
    }
    [0.0, 0.0, 1.0]
}

/// Ajusta el plano por tres vértices (A lejano del centroide, B lejano de A,
/// C lejano de la recta AB) y mide la distancia máxima de TODOS al plano.
/// `None` si no hay puntos o la diagonal de su caja es 0 / no finita.
pub(crate) fn fit_plane(points: &[V3]) -> Option<PlaneFit> {
    let first = *points.first()?;
    let (mut lo, mut hi) = (first, first);
    let mut centroid = [0.0; 3];
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
            centroid[k] += p[k];
        }
    }
    let length = norm(sub(hi, lo));
    if !length.is_finite() || length <= 0.0 {
        return None;
    }
    let centroid = scale(centroid, 1.0 / points.len() as f64);

    let a = points[argmax(points, |p| norm(sub(p, centroid)))];
    let b = points[argmax(points, |p| norm(sub(p, a)))];
    let d = sub(b, a);
    let dn = norm(d);
    // `length > 0` garantiza algun punto distinto de A, luego dn > 0.
    let dist_to_line = |p: V3| norm(cross(sub(p, a), d)) / dn;
    let c = points[argmax(points, dist_to_line)];
    if dist_to_line(c) <= EXACT_RATIO * length {
        // Todos colineales: no hay plano propio, pero sí uno que contiene la
        // recta (la proyección es una isometría). Spread = 0 por definición.
        return Some(PlaneFit { normal: normal_through_line(d), spread: 0.0, length });
    }
    let n = canonical_sign(scale(cross(d, sub(c, a)), 1.0 / norm(cross(d, sub(c, a)))));
    let spread = points.iter().map(|&p| dot(n, sub(p, a)).abs()).fold(0.0, f64::max);
    Some(PlaneFit { normal: n, spread, length })
}

/// Las tres primeras componentes de un vértice; una ausente cuenta como 0.
fn point3(c: &[f64]) -> V3 {
    let g = |i: usize| c.get(i).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
    [g(0), g(1), g(2)]
}

/// Criterio de plano sobre las coordenadas de un frame. `None` = sin
/// comprobación: ningún vértice trae altura (todos de 2 componentes: el
/// camino de siempre) o el papel no tiene tamaño. Los vértices con alguna
/// componente no finita, o con menos de 2 componentes (los rechaza luego
/// `BadCoordinate`), no cuentan.
pub(crate) fn planarity(coords: &[Vec<f64>]) -> Option<PlaneFit> {
    if !coords.iter().any(|c| c.len() >= 3) {
        return None;
    }
    let points: Vec<V3> = coords
        .iter()
        .filter(|c| c.len() >= 2 && c.iter().take(3).all(|v| v.is_finite()))
        .map(|c| point3(c))
        .collect();
    fit_plane(&points)
}

/// Coordenadas 2D del plano ajustado. Con la normal en +z (a 1e-12) son las
/// (x, y) LITERALES, sin aritmética que altere un solo bit (el caso de hoy:
/// z = const y el FOLD laxo `[x, y, 0]`). Si no, la base (u, v, n) es
/// ortonormal y DIESTRA (u = eje x proyectado al plano, o el y si la normal
/// es casi paralela a x; v = n × u): una isometría que conserva longitudes y
/// ángulos, a diferencia de tomar (x, y) a ciegas.
pub(crate) fn project_to_plane(coords: &[Vec<f64>], normal: V3) -> Vec<[f64; 2]> {
    let casi_z = (normal[0].abs() <= 1e-12) && (normal[1].abs() <= 1e-12) && normal[2] > 0.0;
    if casi_z {
        return coords
            .iter()
            .map(|c| [c.first().copied().unwrap_or(0.0), c.get(1).copied().unwrap_or(0.0)])
            .collect();
    }
    let eje = if normal[0].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let u0 = sub(eje, scale(normal, dot(eje, normal)));
    let u = scale(u0, 1.0 / norm(u0));
    let v = cross(normal, u);
    coords
        .iter()
        .map(|c| {
            let p = point3(c);
            [dot(p, u), dot(p, v)]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c3(p: [f64; 3]) -> Vec<f64> {
        p.to_vec()
    }

    /// Generador congruencial propio (sin dependencias): [0,1).
    fn lcg(seed: &mut u64) -> f64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((*seed >> 11) as f64) / ((1u64 << 53) as f64)
    }

    /// Puntos irregulares (sin empates de distancia) sobre z = a·x + b·y + c.
    fn lamina(n: usize, a: f64, b: f64, c: f64) -> Vec<Vec<f64>> {
        let mut seed = 42;
        (0..n)
            .map(|_| {
                let (x, y) = (lcg(&mut seed) * 10.0, lcg(&mut seed) * 7.0);
                c3([x, y, a * x + b * y + c])
            })
            .collect()
    }

    fn fit(coords: &[Vec<f64>]) -> PlaneFit {
        planarity(coords).expect("hay comprobacion")
    }

    #[test]
    fn z_constante_tiene_spread_cero_exacto() {
        let f = fit(&lamina(30, 0.0, 0.0, 5.0));
        assert_eq!(f.spread, 0.0);
        assert_eq!(f.normal, [0.0, 0.0, 1.0], "normal canonica +z, sin aritmetica extra");
    }

    #[test]
    fn laminas_inclinadas_exactas_son_planas() {
        for (a, b) in [(1.0, 0.0), (0.3, 0.2), (-2.0, 1.5)] {
            let f = fit(&lamina(40, a, b, 1.0));
            assert!(f.spread <= EXACT_RATIO * f.length, "a={a} b={b}: {}", f.relative());
        }
    }

    #[test]
    fn plano_vertical_es_plano() {
        // y = 0 constante: x,z irregulares.
        let mut seed = 7;
        let coords: Vec<_> =
            (0..20).map(|_| c3([lcg(&mut seed) * 4.0, 0.0, lcg(&mut seed) * 3.0])).collect();
        let f = fit(&coords);
        assert!(f.spread <= EXACT_RATIO * f.length);
    }

    #[test]
    fn colineales_dan_cero_sin_nan() {
        let coords: Vec<_> =
            (0..6).map(|i| c3([i as f64, 2.0 * i as f64, 3.0 * i as f64])).collect();
        let f = fit(&coords);
        assert_eq!(f.spread, 0.0);
        assert!(f.normal.iter().all(|c| c.is_finite()));
        let n = f.normal;
        let norma = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        assert!((norma - 1.0).abs() < 1e-12);
        // La normal es perpendicular a la recta: la proyeccion es una isometria.
        let d = [1.0, 2.0, 3.0];
        assert!((n[0] * d[0] + n[1] * d[1] + n[2] * d[2]).abs() < 1e-12);
    }

    #[test]
    fn colineales_horizontales_conservan_la_normal_z() {
        let coords: Vec<_> = (0..4).map(|i| c3([i as f64, 1.0, 2.0])).collect();
        assert_eq!(fit(&coords).normal, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn todos_con_dos_componentes_no_se_comprueban() {
        let coords = vec![vec![0.0, 0.0], vec![1.0, 0.0], vec![1.0, 1.0]];
        assert!(planarity(&coords).is_none());
    }

    #[test]
    fn diagonal_nula_no_se_comprueba() {
        let coords = vec![c3([1.0, 1.0, 1.0]), c3([1.0, 1.0, 1.0])];
        assert!(planarity(&coords).is_none());
    }

    #[test]
    fn ruido_de_altura_se_mide_con_su_magnitud() {
        // Rejilla 5x5 con z = ±eps alternando; eps = 1e-4 de la diagonal xy.
        let eps = 1e-4 * (4.0f64 * 4.0 + 4.0 * 4.0).sqrt();
        let coords: Vec<_> = (0..25)
            .map(|k| {
                let (i, j) = ((k / 5) as f64, (k % 5) as f64);
                let signo = if (k / 5 + k % 5) % 2 == 0 { 1.0 } else { -1.0 };
                c3([i, j, signo * eps])
            })
            .collect();
        let rel = fit(&coords).relative();
        assert!((1e-4 / 3.0..=1e-4 * 3.0).contains(&rel), "relative = {rel}");
    }

    #[test]
    fn modelo_plegado_no_es_plano() {
        // Cuatro vertices del cuadrado con alturas distintas: no coplanares.
        let coords = vec![
            c3([0.0, 0.0, 0.0]),
            c3([1.0, 0.0, 0.0]),
            c3([1.0, 1.0, 0.3]),
            c3([0.0, 1.0, 0.0]),
        ];
        assert!(fit(&coords).relative() >= 0.05);
    }

    #[test]
    fn el_resultado_no_depende_del_orden_de_los_vertices() {
        // Lamina con una protuberancia: spread > 0 y sin empates de distancia.
        let mut base = lamina(30, 0.3, 0.2, 0.0);
        base[11][2] += 0.4;
        let a = fit(&base);
        assert!(a.spread > 0.1, "la protuberancia se mide");
        let mut invertido = base.clone();
        invertido.reverse();
        let mut barajado = base.clone();
        let mut seed = 99;
        for i in (1..barajado.len()).rev() {
            barajado.swap(i, (lcg(&mut seed) * (i + 1) as f64) as usize);
        }
        for otro in [fit(&invertido), fit(&barajado)] {
            assert!(
                (a.spread - otro.spread).abs() <= 1e-9 * a.length,
                "{} vs {}",
                a.spread,
                otro.spread
            );
        }
    }

    #[test]
    fn vertices_no_finitos_se_ignoran() {
        let mut coords = lamina(10, 0.0, 0.0, 0.0);
        coords.push(c3([f64::NAN, 0.0, 9.0]));
        coords.push(c3([0.5, 0.5, f64::INFINITY]));
        let f = fit(&coords);
        assert_eq!(f.spread, 0.0);
    }

    #[test]
    fn vertice_de_dos_componentes_cuenta_con_z_cero() {
        let mut coords = lamina(10, 0.0, 0.0, 0.0);
        coords.push(vec![3.0, 3.0]);
        assert_eq!(fit(&coords).spread, 0.0);
        // ... y si el resto esta a z = 5, el de 2 componentes (z = 0) rompe el plano.
        let mut alto = lamina(10, 0.0, 0.0, 5.0);
        alto.push(vec![3.0, 3.0]);
        assert!(fit(&alto).relative() >= 0.05, "el vertice a z = 0 rompe el plano z = 5");
    }

    // ---- F2.5: proyeccion ---------------------------------------------------

    fn dist2(a: [f64; 2], b: [f64; 2]) -> f64 {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
    }

    #[test]
    fn plano_horizontal_proyecta_con_xy_literales() {
        let coords = lamina(20, 0.0, 0.0, 3.0);
        let f = fit(&coords);
        let p = project_to_plane(&coords, f.normal);
        assert_eq!(p.len(), coords.len());
        for (c, q) in coords.iter().zip(&p) {
            assert_eq!(q[0], c[0], "bits identicos");
            assert_eq!(q[1], c[1], "bits identicos");
        }
    }

    #[test]
    fn cuadrado_inclinado_sale_2_por_2() {
        // Cuadrado de lado 2 en el plano z = x: el lado en x mide 2 en 3D.
        let s = std::f64::consts::SQRT_2;
        let coords = vec![
            c3([0.0, 0.0, 0.0]),
            c3([2.0 / s, 0.0, 2.0 / s]),
            c3([2.0 / s, 2.0, 2.0 / s]),
            c3([0.0, 2.0, 0.0]),
        ];
        let f = fit(&coords);
        assert!(f.spread <= EXACT_RATIO * f.length);
        let p = project_to_plane(&coords, f.normal);
        for k in 0..4 {
            let l = dist2(p[k], p[(k + 1) % 4]);
            assert!((l - 2.0).abs() < 1e-9, "arista {k}: {l}");
        }
        // Angulos rectos: producto escalar de aristas contiguas = 0.
        let e0 = [p[1][0] - p[0][0], p[1][1] - p[0][1]];
        let e1 = [p[2][0] - p[1][0], p[2][1] - p[1][1]];
        assert!((e0[0] * e1[0] + e0[1] * e1[1]).abs() < 1e-9);
    }

    #[test]
    fn plano_vertical_conserva_longitudes() {
        let coords = vec![
            c3([0.0, 0.0, 0.0]),
            c3([3.0, 0.0, 0.0]),
            c3([3.0, 0.0, 4.0]),
            c3([0.0, 0.0, 4.0]),
        ];
        let f = fit(&coords);
        let p = project_to_plane(&coords, f.normal);
        let lados: Vec<f64> = (0..4).map(|k| dist2(p[k], p[(k + 1) % 4])).collect();
        for (l, esperado) in lados.iter().zip([3.0, 4.0, 3.0, 4.0]) {
            assert!((l - esperado).abs() < 1e-9, "{lados:?}");
        }
    }

    #[test]
    fn la_proyeccion_es_determinista() {
        let coords = lamina(25, 0.3, 0.2, 1.0);
        let f = fit(&coords);
        assert_eq!(project_to_plane(&coords, f.normal), project_to_plane(&coords, f.normal));
    }

    #[test]
    fn la_base_uvn_es_diestra() {
        // Triangulo (A,B,C) con n = (B-A)x(C-A) normalizada y de signo
        // canonico: si la base (u,v,n) es diestra, el area con signo del
        // triangulo en (u,v) tiene el mismo signo que (cruz . n).
        let coords = vec![c3([0.0, 0.0, 0.0]), c3([1.0, 0.0, 1.0]), c3([0.0, 1.0, 0.0])];
        let f = fit(&coords);
        let p = project_to_plane(&coords, f.normal);
        let area2 =
            (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
        let (b, c) = ([1.0 - 0.0, 0.0, 1.0 - 0.0], [0.0, 1.0, 0.0]);
        let cruz =
            [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]];
        let signo = cruz[0] * f.normal[0] + cruz[1] * f.normal[1] + cruz[2] * f.normal[2];
        assert!(area2.abs() > 1e-9);
        assert_eq!(area2.signum(), signo.signum());
    }
}
