//! Anillos: dobleces que cruzan TODAS las capas de un hueso ya plegado, para que parezca segmentado
//! (una cola, una antena, un cuerpo de insecto).
//!
//! Cada anillo son dos pliegues seguidos a distintas alturas del hueso, y esconde dos veces lo que hay
//! entre ellos. Por eso el hueso se diseña más largo ([`GridTree::with_hidden`]) y al plegar los
//! anillos se queda como se dibujó.
//!
//! En el papel, un pliegue a la altura `h` es la curva de nivel `g = h` (ver [`super::folding`])
//! dentro del papel de ese hueso. Doblar hacia un lado un montón de hojas es monte en las que están
//! del derecho y valle en las que están del revés: los montes y valles que ya había no cambian.
//!
//! Que la figura entera pliegue con ellos lo comprueba después el resolvedor de capas, que no sabe
//! nada de esto. Medidas y límites en `docs/estudio-texturas.md`.

use super::folding::{cell_height, corners};
use super::placement::chebyshev;
use super::{Axis, Folding, GridTree, Layers, Placement};
use crate::planar::Segment;
use crate::tree::NodeId;

/// Los que se piden para un hueso del árbol.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RingsAsked {
    /// Índice del hueso en [`crate::tree::Tree::edges`].
    pub bone: usize,
    pub count: u32,
    /// Cuánto papel esconden entre todos, como parte de la longitud del hueso. De 0 a 1: con más,
    /// el último doblez se saldría del hueso.
    pub hidden: f64,
}

/// Los de un hueso del árbol en rejilla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Rings {
    pub bone: (NodeId, NodeId),
    pub count: u32,
    /// Unidades de rejilla que esconden entre todos.
    pub hidden: i32,
}

/// Las distancias se cuentan en 1/64 de media unidad: todo es exacto.
const FINE: i32 = 64;
/// Lo menos que se acerca un anillo a una línea de la rejilla. SOBRE ella puede haber ya un pliegue
/// (donde el papel da la vuelta), y muy cerca los tramos son tan cortos que el redondeo se nota.
const CLEARANCE: i32 = 8;

/// Un tramo de pliegue nuevo, en 1/64 de media unidad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Piece {
    vertical: bool,
    line: i32,
    face: u32,
    from: i32,
    to: i32,
    mountain: bool,
}

impl Piece {
    fn ends(&self) -> [[i32; 2]; 2] {
        [self.from, self.to].map(|v| if self.vertical { [self.line, v] } else { [v, self.line] })
    }

    fn segment(&self) -> Segment {
        let [p, q] = self.ends().map(|p| {
            let real = |c: i32| f64::from(c) / f64::from(FINE);
            (real(p[0]), real(p[1]))
        });
        if self.mountain {
            Segment::mountain(p, q)
        } else {
            Segment::valley(p, q)
        }
    }
}

/// Las alturas de los pliegues de un hueso de `length` unidades, desde su extremo lejano: por parejas,
/// una por anillo. En 1/64 de media unidad.
fn distances(length: i32, count: u32, hidden: i32) -> Vec<[i32; 2]> {
    let halves = |units: i32| 2.0 * f64::from(units) * f64::from(FINE);
    let gap = halves(length - hidden) / f64::from(count + 1);
    let depth = halves(hidden) / f64::from(2 * count);
    let place = |r: f64| {
        let r = r.round() as i32;
        r - r % FINE + (r % FINE).clamp(CLEARANCE, FINE - CLEARANCE)
    };
    (0..count)
        .map(|k| {
            let near = gap + f64::from(k) * (gap + 2.0 * depth);
            [place(near), place(near + depth)]
        })
        .collect()
}

/// Los pliegues de todos los anillos, en medias unidades de rejilla, y las capas del montón más
/// grueso que forman.
pub(super) fn creases(
    tree: &GridTree,
    placement: &Placement,
    folding: &Folding,
    layers: &Layers,
    axis: Option<Axis>,
    rings: &[Rings],
) -> (Vec<Segment>, usize) {
    let mut done: Vec<Vec<Piece>> = Vec::new();
    let mut thickest = 0;
    for r in rings {
        let (a, b) = r.bone;
        let end = if tree.parent[a] == b { a } else { b };
        let (top, low) = (tree.depth[end], tree.depth[tree.parent[end]]);
        let beyond: Vec<bool> = tree.leaves.iter().map(|&l| tree.hangs_from(l, end)).collect();
        let mut pieces = Vec::new();
        for [near, far] in distances(top - low, r.count, r.hidden) {
            pieces.extend(contour(tree, placement, folding, &beyond, 2 * top * FINE - near, false));
            pieces.extend(contour(tree, placement, folding, &beyond, 2 * top * FINE - far, true));
        }
        // Dos huesos gemelos se doblan cada uno hacia su lado: así el patrón sigue simétrico.
        if let (Some(axis), Some(first)) = (axis, pieces.first().copied()) {
            let mirror = |p: [i32; 2]| axis.reflect(p, folding.side * FINE);
            let twin = |p: &&Piece| {
                let ends = p.ends().map(mirror);
                ends == first.ends() || [ends[1], ends[0]] == first.ends()
            };
            if done.iter().flatten().find(twin).is_some_and(|p| p.mountain != first.mountain) {
                pieces.iter_mut().for_each(|p| p.mountain = !p.mountain);
            }
        }
        done.push(pieces);

        let mut owner = vec![0; folding.flipped.len()];
        for (&face, &tip) in folding.face_of.iter().zip(&folding.owner_of) {
            owner[face as usize] = tip as usize;
        }
        let inside = (0_u32..)
            .zip(&layers.stacks)
            .filter(|&(cell, _)| (2 * low..2 * top).contains(&cell_height(cell, folding.side)));
        let own = |stack: &Vec<u32>| stack.iter().filter(|&&f| beyond[owner[f as usize]]).count();
        thickest = thickest.max(3 * inside.map(|(_, stack)| own(stack)).max().unwrap_or(0));
    }
    (done.iter().flatten().map(Piece::segment).collect(), thickest)
}

/// Los pliegues `lines` (de la rejilla) partidos donde les llega un anillo, y los anillos. Así las
/// líneas solo se tocan en sus extremos: al planarizar, aquí o en el editor con otro tamaño de papel,
/// no hay cruces que recalcular, y un mismo punto no puede salir en dos sitios por redondeo.
pub(super) fn join(lines: Vec<Segment>, rings: &[Segment]) -> Vec<Segment> {
    let ends: Vec<(f64, f64)> = rings.iter().flat_map(|r| [r.p1, r.p2]).collect();
    let mut out = Vec::new();
    for line in lines {
        let ((ax, ay), (bx, by)) = (line.p1, line.p2);
        let (dx, dy) = (bx - ax, by - ay);
        // Exacto: son enteros y 64avos.
        let along = |p: &(f64, f64)| (p.0 - ax) * dx + (p.1 - ay) * dy;
        let on = |p: &&(f64, f64)| (p.0 - ax) * dy == (p.1 - ay) * dx;
        let whole = dx * dx + dy * dy;
        let mut stops: Vec<(f64, f64)> = ends
            .iter()
            .filter(on)
            .filter(|p| along(p) > 0.0 && along(p) < whole)
            .copied()
            .chain([line.p1, line.p2])
            .collect();
        stops.sort_by(|p, q| along(p).total_cmp(&along(q)));
        stops.dedup();
        out.extend(stops.windows(2).map(|w| Segment { p1: w[0], p2: w[1], ..line }));
    }
    out.extend_from_slice(rings);
    out
}

/// La curva de nivel `height` en el papel de las puntas `beyond`, partida donde cambia de cara.
fn contour(
    tree: &GridTree,
    placement: &Placement,
    folding: &Folding,
    beyond: &[bool],
    height: i32,
    other_way: bool,
) -> Vec<Piece> {
    let tips = || placement.tips.iter().zip(&tree.leaves);
    let g = |p: [i32; 2]| {
        let from = tips().map(|(a, &l)| 2 * tree.depth[l] - chebyshev(p, a.map(|c| 2 * c)));
        FINE * from.max().unwrap_or(0)
    };
    let side = folding.side;
    let mut pieces = Vec::new();
    for cy in 0..side {
        for cx in 0..side {
            for which in 0..2 {
                let t = 2 * (cy * side + cx) as usize + which;
                if !beyond[folding.owner_of[t] as usize] {
                    continue;
                }
                let at = corners(cx, cy, which).map(|p| (p, g(p)));
                // En un triángulo la altura es lineal y sube de 0 a 1 entre dos vértices vecinos.
                let mut cut = Vec::new();
                for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                    let ((p, hp), (q, hq)) = (at[i], at[j]);
                    if (hp < height) != (hq < height) {
                        let along = (height - hp) / (hq - hp).signum();
                        cut.push([0, 1].map(|k| FINE * p[k] + along * (q[k] - p[k])));
                    }
                }
                if let [p, q] = cut[..] {
                    let vertical = p[0] == q[0];
                    let k = usize::from(vertical);
                    let face = folding.face_of[t];
                    pieces.push(Piece {
                        vertical,
                        line: p[1 - k],
                        face,
                        from: p[k].min(q[k]),
                        to: p[k].max(q[k]),
                        mountain: folding.flipped[face as usize] == other_way,
                    });
                }
            }
        }
    }
    pieces.sort_unstable();
    // Los trozos seguidos de una misma cara son un solo pliegue.
    pieces.dedup_by(|next, last| {
        let same = (last.vertical, last.line, last.face, last.to)
            == (next.vertical, next.line, next.face, next.from);
        if same {
            last.to = next.to;
        }
        same
    });
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rings_fit_in_their_bone_and_never_overlap() {
        for visible in 1..=12 {
            for hidden in 1..=visible {
                for count in 1..=6 {
                    let length = visible + hidden;
                    let all = distances(length, count, hidden).concat();
                    let what = format!("{visible} {hidden} {count}: {all:?}");
                    assert!(all.windows(2).all(|w| w[0] < w[1]), "{what}");
                    assert!(all[0] > 0 && all[all.len() - 1] < 2 * length * FINE, "{what}");
                    assert!(all.iter().all(|r| (8..=56).contains(&(r % FINE))), "{what}");
                }
            }
        }
    }
}
