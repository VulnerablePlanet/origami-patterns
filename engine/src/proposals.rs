//! Propuestas (D7 del diseño): lo que el motor SUGIERE cuando lo dibujado no tiene solución.
//!
//! Regla de oro: el motor PROPONE, nunca aplica. Nada de este módulo mueve, funde, rompe ni
//! borra geometría del autor: trabaja sobre copias y devuelve propuestas (coordenadas e índices
//! de la entrada) que `editor-core` acepta una a una, cada una con su Ctrl+Z.
//!
//! La REJILLA entra como parámetro ([`Lattice`]): la infiere `editor-core` (con ruido,
//! `infer_noisy_lattice`), y el motor no depende de `editor-core`.

use crate::cp::{CreaseAssignment, CreaseId, CreasePattern, VertexId};

type P = (f64, f64);

/// Rejilla detectada: los puntos `origin + (i·cell.0, j·cell.1)` y las direcciones de sus rectas
/// (horizontal, vertical y, con `diagonals`, las dos diagonales de la celda).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lattice {
    pub origin: (f64, f64),
    pub cell: (f64, f64),
    pub diagonals: bool,
}

impl Lattice {
    /// Las direcciones (unitarias, en los dos sentidos) de las rectas de la rejilla.
    fn directions(&self) -> Vec<P> {
        let mut d = vec![(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)];
        if self.diagonals {
            let (cx, cy) = self.cell;
            let n = cx.hypot(cy);
            let (ux, uy) = (cx / n, cy / n);
            d.extend([(ux, uy), (-ux, -uy), (ux, -uy), (-ux, uy)]);
        }
        d
    }
}

/// Un tramo candidato a completación: de lo dibujado a lo dibujado por una dirección de la
/// rejilla. `a < b` en orden lexicográfico (orientación canónica). `level` 1 = sale de un vértice
/// defectuoso; 2 = sale del extremo interior de uno de nivel 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate {
    pub a: (f64, f64),
    pub b: (f64, f64),
    pub level: u8,
}

/// Tolerancia de longitud: relativa a la extensión del patrón (como `planar`, pero holgada: la
/// geometría viene ya planarizada y aquí solo se decide «toca o no toca»).
fn length_tolerance(cp: &CreasePattern) -> f64 {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for v in &cp.vertices {
        x0 = x0.min(v.position.x);
        y0 = y0.min(v.position.y);
        x1 = x1.max(v.position.x);
        y1 = y1.max(v.position.y);
    }
    ((x1 - x0).max(y1 - y0)).max(f64::MIN_POSITIVE) * 1e-9
}

fn pos(cp: &CreasePattern, v: VertexId) -> P {
    let p = cp.vertices[v].position;
    (p.x, p.y)
}

fn cross(a: P, b: P) -> f64 {
    a.0 * b.1 - a.1 * b.0
}

fn sub(a: P, b: P) -> P {
    (a.0 - b.0, a.1 - b.1)
}

fn unit(a: P) -> P {
    let n = a.0.hypot(a.1);
    (a.0 / n, a.1 / n)
}

/// Lo que toca un rayo.
#[derive(Debug, Clone, Copy)]
struct Hit {
    point: P,
    /// El vértice existente tocado (el rayo acaba en él).
    vertex: Option<VertexId>,
    /// El pliegue tocado por su interior (punto en T), si no es un vértice.
    crease: Option<CreaseId>,
    /// Lo tocado es borde del papel.
    border: bool,
}

/// Lo PRIMERO que toca el rayo `from + t·dir` (t > 0) entre los pliegues de `cp` (de cualquier
/// tipo, borde incluido), sin contar el vértice `skip_vertex` ni el pliegue `skip_crease` de los
/// que sale. `None` si no toca nada (el rayo sale del papel).
fn cast(
    cp: &CreasePattern,
    from: P,
    dir: P,
    skip_vertex: Option<VertexId>,
    skip_crease: Option<CreaseId>,
    tol: f64,
) -> Option<Hit> {
    let mut mejor: Option<(f64, CreaseId)> = None;
    for (i, c) in cp.creases.iter().enumerate() {
        if Some(i) == skip_crease || skip_vertex.is_some_and(|s| c.v0 == s || c.v1 == s) {
            continue;
        }
        let (a, b) = (pos(cp, c.v0), pos(cp, c.v1));
        let e = sub(b, a);
        let largo = e.0.hypot(e.1);
        let w = sub(a, from);
        let denom = cross(dir, e);
        let t = if denom.abs() > 1e-12 * largo {
            let t = cross(w, e) / denom;
            let s = cross(w, dir) / denom;
            let margen = tol / largo;
            (s >= -margen && s <= 1.0 + margen).then_some(t)
        } else if cross(w, dir).abs() <= tol {
            // Colineal: lo primero es el extremo más cercano por delante.
            let ta = w.0 * dir.0 + w.1 * dir.1;
            let wb = sub(b, from);
            let tb = wb.0 * dir.0 + wb.1 * dir.1;
            [ta, tb].into_iter().filter(|&t| t > tol).min_by(f64::total_cmp)
        } else {
            None
        };
        if let Some(t) = t.filter(|&t| t > tol) {
            if mejor.is_none_or(|(m, _)| t < m) {
                mejor = Some((t, i));
            }
        }
    }
    let (t, crease) = mejor?;
    let point = (from.0 + t * dir.0, from.1 + t * dir.1);
    let c = &cp.creases[crease];
    let vertex = [c.v0, c.v1].into_iter().find(|&v| {
        let q = pos(cp, v);
        (q.0 - point.0).hypot(q.1 - point.1) <= 10.0 * tol
    });
    let border = c.assignment == CreaseAssignment::Border
        || vertex.is_some_and(|v| cp.vertices[v].is_boundary);
    Some(match vertex {
        Some(v) => Hit { point: pos(cp, v), vertex: Some(v), crease: None, border },
        None => Hit { point, vertex: None, crease: Some(crease), border },
    })
}

/// Direcciones ya ocupadas en `v` por un pliegue suyo (de cualquier tipo).
fn occupied_at_vertex(cp: &CreasePattern, v: VertexId) -> Vec<P> {
    cp.creases
        .iter()
        .filter_map(|c| {
            let otro = if c.v0 == v {
                c.v1
            } else if c.v1 == v {
                c.v0
            } else {
                return None;
            };
            Some(unit(sub(pos(cp, otro), pos(cp, v))))
        })
        .collect()
}

fn same_direction(a: P, b: P) -> bool {
    a.0 * b.0 + a.1 * b.1 > 1.0 - 1e-9
}

/// Clave canónica de un tramo para no repetirlo (extremos redondeados a la tolerancia).
fn segment_key(a: P, b: P, tol: f64) -> ((i64, i64), (i64, i64)) {
    let k = |p: P| ((p.0 / tol).round() as i64, (p.1 / tol).round() as i64);
    let (ka, kb) = (k(a), k(b));
    if ka <= kb {
        (ka, kb)
    } else {
        (kb, ka)
    }
}

/// Candidatas a completación (D7): rayos desde cada vértice `defective` por las direcciones de la
/// rejilla que no ocupa ya un pliegue suyo, cada uno hasta lo PRIMERO que toca (un vértice, el
/// interior de un pliegue o el borde); y un SEGUNDO nivel desde los extremos de esos rayos que no
/// están en el borde (un extremo interior cambia de grado: puede necesitar seguir), sin volver por
/// donde vino. Nunca hay tercer nivel. Los rayos se miden contra lo DIBUJADO, no contra otras
/// candidatas: dos candidatas pueden cruzarse (el planarizado las parte después).
pub fn candidate_rays(
    cp: &CreasePattern,
    defective: &[VertexId],
    lattice: &Lattice,
) -> Vec<Candidate> {
    let tol = length_tolerance(cp);
    let dirs = lattice.directions();
    let mut out: Vec<Candidate> = Vec::new();
    let mut vistos = std::collections::HashSet::new();
    let mut anadir = |a: P, b: P, level: u8, out: &mut Vec<Candidate>| {
        // Repetida (p. ej. el mismo tramo desde sus dos extremos): se queda la de nivel menor.
        if !vistos.insert(segment_key(a, b, tol)) {
            return;
        }
        let (a, b) = if (a.0, a.1) <= (b.0, b.1) { (a, b) } else { (b, a) };
        out.push(Candidate { a, b, level });
    };
    let mut siguientes: Vec<(Hit, P)> = Vec::new();
    for &v in defective {
        let ocupadas = occupied_at_vertex(cp, v);
        let desde = pos(cp, v);
        for &d in &dirs {
            if ocupadas.iter().any(|&o| same_direction(o, d)) {
                continue;
            }
            if let Some(hit) = cast(cp, desde, d, Some(v), None, tol) {
                anadir(desde, hit.point, 1, &mut out);
                if !hit.border {
                    siguientes.push((hit, d));
                }
            }
        }
    }
    for (hit, llegada) in siguientes {
        let mut ocupadas = match (hit.vertex, hit.crease) {
            (Some(v), _) => occupied_at_vertex(cp, v),
            (None, Some(c)) => {
                let c = &cp.creases[c];
                let e = unit(sub(pos(cp, c.v1), pos(cp, c.v0)));
                vec![e, (-e.0, -e.1)]
            }
            (None, None) => Vec::new(),
        };
        // Sin volver por donde vino (daría el mismo tramo de nivel 1: ahorra un rayo).
        ocupadas.push((-llegada.0, -llegada.1));
        for &d in &dirs {
            if ocupadas.iter().any(|&o| same_direction(o, d)) {
                continue;
            }
            if let Some(h) = cast(cp, hit.point, d, hit.vertex, hit.crease, tol) {
                anadir(hit.point, h.point, 2, &mut out);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cp::CreasePattern;
    use crate::planar::{planarize, Segment};

    type P = (f64, f64);

    fn cerca(a: P, b: P) -> bool {
        (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9
    }

    /// Índice del vértice en `p`.
    fn v(cp: &CreasePattern, p: P) -> usize {
        cp.vertices
            .iter()
            .position(|x| cerca((x.position.x, x.position.y), p))
            .unwrap_or_else(|| panic!("no hay vértice en {p:?}"))
    }

    /// Papel `n`×`n` con las rectas x = 1..n-1 e y = 1..n-1 (un plisado cruzado), SIN los
    /// tramos de `quitar` (cada uno entre dos vértices vecinos de la rejilla).
    pub(crate) fn plisado(n: usize, quitar: &[(P, P)]) -> CreasePattern {
        let mut segs = Vec::new();
        for k in 1..n {
            let k = k as f64;
            for j in 0..n {
                let (j0, j1) = (j as f64, j as f64 + 1.0);
                for (a, b) in [((k, j0), (k, j1)), ((j0, k), (j1, k))] {
                    let fuera = quitar.iter().any(|&(p, q)| {
                        (cerca(p, a) && cerca(q, b)) || (cerca(p, b) && cerca(q, a))
                    });
                    if !fuera {
                        segs.push(Segment::valley(a, b));
                    }
                }
            }
        }
        planarize(n as f64, &segs).expect("planariza")
    }

    fn tiene(c: &[Candidate], a: P, b: P, level: u8) -> bool {
        c.iter().any(|x| {
            x.level == level
                && ((cerca(x.a, a) && cerca(x.b, b)) || (cerca(x.a, b) && cerca(x.b, a)))
        })
    }

    #[test]
    fn candidatas_rayos_por_direcciones_de_rejilla() {
        let ortogonal = Lattice { origin: (0.0, 0.0), cell: (1.0, 1.0), diagonals: false };
        let con_diagonales = Lattice { diagonals: true, ..ortogonal };

        // (1) Plisado 4×4 sin el tramo (1,2)-(2,2): sus dos extremos son impares. Con la rejilla
        // ortogonal la ÚNICA dirección libre de cada uno es la del tramo que falta, y el rayo se
        // para en el SIGUIENTE vértice: una sola candidata (las dos coinciden), de nivel 1.
        let cp = plisado(4, &[((1.0, 2.0), (2.0, 2.0))]);
        let defectuosos = [v(&cp, (1.0, 2.0)), v(&cp, (2.0, 2.0))];
        let c = candidate_rays(&cp, &defectuosos, &ortogonal);
        assert_eq!(c.len(), 1, "{c:?}");
        assert!(tiene(&c, (1.0, 2.0), (2.0, 2.0), 1));

        // (2) Un rayo que choca con el INTERIOR de un pliegue se para ahí (punto en T, nuevo
        // vértice impar) y sigue un nivel más, hasta el siguiente pliegue; NO hay tercer nivel.
        let cp = planarize(
            4.0,
            &[
                Segment::valley((2.0, 0.0), (2.0, 4.0)),
                Segment::valley((0.0, 1.0), (2.0, 1.0)),
                Segment::valley((3.0, 0.0), (3.0, 4.0)),
                Segment::valley((3.5, 0.0), (3.5, 4.0)),
            ],
        )
        .expect("planariza");
        let c = candidate_rays(&cp, &[v(&cp, (2.0, 1.0))], &ortogonal);
        assert_eq!(c.len(), 2, "{c:?}");
        assert!(tiene(&c, (2.0, 1.0), (3.0, 1.0), 1));
        assert!(tiene(&c, (3.0, 1.0), (3.5, 1.0), 2));

        // (3) Con diagonales: las ocho direcciones de la rejilla, cada rayo hasta lo PRIMERO que
        // toca (vértice, pliegue o borde), y el segundo nivel desde los extremos interiores.
        let cp = plisado(4, &[((1.0, 2.0), (2.0, 2.0))]);
        let defectuosos = [v(&cp, (1.0, 2.0)), v(&cp, (2.0, 2.0))];
        let c = candidate_rays(&cp, &defectuosos, &con_diagonales);
        for (a, b) in [
            ((1.0, 2.0), (2.0, 2.0)),
            ((1.0, 2.0), (2.0, 3.0)),
            ((1.0, 2.0), (2.0, 1.0)),
            ((1.0, 2.0), (0.0, 3.0)),
            ((1.0, 2.0), (0.0, 1.0)),
            ((2.0, 2.0), (3.0, 3.0)),
            ((2.0, 2.0), (3.0, 1.0)),
            ((2.0, 2.0), (1.0, 3.0)),
            ((2.0, 2.0), (1.0, 1.0)),
        ] {
            assert!(tiene(&c, a, b, 1), "falta {a:?}-{b:?} de nivel 1: {c:?}");
        }
        assert_eq!(c.iter().filter(|x| x.level == 1).count(), 9, "{c:?}");
        // Desde (2,3), extremo interior de un nivel 1: las diagonales que no son la de vuelta.
        assert!(tiene(&c, (2.0, 3.0), (3.0, 4.0), 2));
        assert!(tiene(&c, (2.0, 3.0), (1.0, 4.0), 2));
        assert!(tiene(&c, (2.0, 3.0), (3.0, 2.0), 2));
        // Desde un extremo en el BORDE no sale nada.
        assert!(!c
            .iter()
            .any(|x| x.level == 2 && (cerca(x.a, (0.0, 3.0)) || cerca(x.b, (0.0, 3.0)))));
        // Todas por direcciones de la rejilla, de un solo paso (ningún pliegue las corta por
        // dentro) y con los extremos sobre lo dibujado.
        for x in &c {
            let (dx, dy) = (x.b.0 - x.a.0, x.b.1 - x.a.1);
            assert!(dx.abs() < 1e-9 || dy.abs() < 1e-9 || (dx.abs() - dy.abs()).abs() < 1e-9);
            assert!(x.level == 1 || x.level == 2);
            for p in [x.a, x.b] {
                assert!((p.0 - p.0.round()).abs() < 1e-9 && (p.1 - p.1.round()).abs() < 1e-9);
            }
            let largo = dx.abs().max(dy.abs());
            assert!((largo - 1.0).abs() < 1e-9, "en este plisado todo rayo mide una celda: {x:?}");
        }
    }
}
