//! Cómo se pliega el papel entero, dada la colocación de las puntas.
//!
//! # La construcción
//!
//! Sean `a_i` la posición de la punta `i` y `d_i` su distancia a la raíz del árbol. Cada punto
//! `p` del papel va a parar, en la figura plegada, a la altura
//!
//! ```text
//! g(p) = max_i ( d_i − ‖p − a_i‖∞ )
//! ```
//!
//! que es su distancia a la raíz medida en el árbol. La coordenada que no interviene en
//! `‖·‖∞` va en zigzag de ancho uno. Toda la figura cae así en una tira de ancho uno.
//!
//! # Por qué cierra
//!
//! * **Dentro de una zona** `g` avanza a ritmo ±1 por un eje y el zigzag a ritmo ±1 por el
//!   otro: cada trozo se mueve sin deformarse.
//! * **Entre zonas**: aquí la unidad es MEDIA unidad de rejilla, así que todos los `a_i` y
//!   `d_i` son pares. Dos fórmulas con el mismo eje coinciden donde `2x` vale un número par:
//!   una línea de la rejilla. Con ejes distintos, donde `±x ± y` es par: una diagonal que pasa
//!   por los nodos de suma par, que son las diagonales que parten las celdas. A los dos lados
//!   de esa diagonal el zigzag toma el mismo valor: en un nodo vale la paridad de su
//!   coordenada, y donde `x + y` es par las dos coordenadas tienen la misma. (Con unidades
//!   enteras la frontera puede caer a media
//!   celda: medido, solo cerraban 10 de 69 árboles.)
//! * **Es el árbol**: donde `g` lo alcanzan dos puntas `i` y `j`,
//!   `2g = d_i + d_j − ‖p−a_i‖ − ‖p−a_j‖ ≤ d_i + d_j − d_ij`, o sea, `g` no pasa del nodo donde
//!   se separan sus caminos. Cada punto del papel tiene un único sitio en el árbol.
//!
//! [`Folding::new`] comprueba además la coincidencia en cada lado de cada celda.

use std::ops::Range;

use super::{GridTree, Layers, Placement};
use crate::planar::Segment;

/// Cómo se mueve un triángulo de papel: `altura = c + s·(coordenada del eje)` y
/// `zigzag = o + z·(la otra coordenada)`, con `s` y `z` iguales a ±1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Motion {
    along_x: bool,
    s: i32,
    c: i32,
    z: i32,
    o: i32,
}

impl Motion {
    fn at(&self, [x, y]: [i32; 2]) -> [i32; 2] {
        let (along, across) = if self.along_x { (x, y) } else { (y, x) };
        [self.c + self.s * along, self.o + self.z * across]
    }

    /// ¿Queda del revés?
    fn flipped(&self) -> bool {
        (self.s * self.z < 0) == self.along_x
    }
}

/// Un lado de celda por el que pasa un pliegue, entre las caras `faces`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnitCrease {
    pub ends: [[i32; 2]; 2],
    pub faces: [u32; 2],
    /// Los extremos en la figura plegada, ordenados.
    pub folded: [[i32; 2]; 2],
    /// A qué lado del lado plegado queda el papel: el triángulo plegado de las dos caras.
    pub cell: u32,
}

/// El papel plegado, en medias unidades de rejilla.
#[derive(Debug, Clone, PartialEq)]
pub struct Folding {
    /// Lado del papel en medias unidades.
    pub side: i32,
    /// Las columnas de celdas que hay: todas, o una mitad del papel (ver [`super::wide`]). Los
    /// triángulos van por filas, dos por celda.
    pub columns: Range<i32>,
    /// Cara (trozo de papel sin pliegues dentro) de cada triángulo.
    pub face_of: Vec<u32>,
    /// Punta a la que pertenece cada triángulo.
    pub owner_of: Vec<u32>,
    /// Triángulo de la figura plegada donde cae cada triángulo del papel.
    pub cell_of: Vec<u32>,
    /// ¿Queda del revés cada cara?
    pub flipped: Vec<bool>,
    pub creases: Vec<UnitCrease>,
    /// Lados de celda SIN pliegue: por la cara `0` pasa de largo el lado plegado `1`.
    pub flats: Vec<(u32, [[i32; 2]; 2])>,
}

/// Altura (en medias unidades, contando desde `−side`) de un triángulo plegado: por encima de
/// ella queda todo él.
pub fn cell_height(cell: u32, side: i32) -> i32 {
    (cell / 4) as i32 - side
}

/// Los vértices de un triángulo del papel. Cada celda se parte por la diagonal que une sus
/// nodos de suma par; el triángulo 0 contiene el lado de abajo y el 1, el de arriba.
fn corners(cx: i32, cy: i32, which: usize) -> [[i32; 2]; 3] {
    let [a, b, c, d] = [[cx, cy], [cx + 1, cy], [cx + 1, cy + 1], [cx, cy + 1]];
    match ((cx + cy) % 2 == 0, which) {
        (true, 0) => [a, b, c],
        (true, _) => [a, c, d],
        (false, 0) => [a, b, d],
        (false, _) => [b, c, d],
    }
}

impl Folding {
    /// Error solo si la construcción se contradice (no debe ocurrir: ver el módulo).
    pub fn new(tree: &GridTree, placement: &Placement) -> Result<Folding, String> {
        Folding::of(tree, placement, 0..2 * placement.grid)
    }

    /// Solo el papel que va de `cut` medias unidades al eje vertical, abierto por el eje: allí el papel
    /// sigue recto, y ningún otro pliegue puede cerrarle el paso.
    pub(super) fn half(
        tree: &GridTree,
        placement: &Placement,
        cut: i32,
    ) -> Result<Folding, String> {
        Folding::of(tree, placement, cut..placement.grid)
    }

    fn of(tree: &GridTree, placement: &Placement, columns: Range<i32>) -> Result<Folding, String> {
        let side = 2 * placement.grid;
        let width = columns.end - columns.start;
        let tips: Vec<([i32; 2], i32)> = placement
            .tips
            .iter()
            .zip(&tree.leaves)
            .map(|(p, &l)| (p.map(|c| 2 * c), 2 * tree.depth[l]))
            .collect();
        let count = (2 * width * side) as usize;
        let mut motions = Vec::with_capacity(count);
        let mut owner_of = Vec::with_capacity(count);
        let mut cell_of = Vec::with_capacity(count);
        for cy in 0..side {
            for cx in columns.clone() {
                for which in 0..2 {
                    let t = corners(cx, cy, which);
                    let (motion, owner) = motion(&tips, cx, cy, &t);
                    motions.push(motion);
                    owner_of.push(owner);
                    cell_of.push(folded_cell(&motion, &t, side)?);
                }
            }
        }

        // Cada lado interior: o los dos triángulos se mueven igual, o hay pliegue.
        let mut union: Vec<u32> = (0..count as u32).collect();
        let mut edges = Vec::new();
        let id = |cx: i32, cy: i32, which: usize| {
            (2 * (cy * width + cx - columns.start)) as usize + which
        };
        // El borde por el que el papel sigue.
        let mut open = Vec::new();
        for cy in 0..side {
            for cx in columns.clone() {
                let main = (cx + cy) % 2 == 0;
                let diagonal =
                    if main { [[cx, cy], [cx + 1, cy + 1]] } else { [[cx + 1, cy], [cx, cy + 1]] };
                edges.push((id(cx, cy, 0), id(cx, cy, 1), diagonal));
                // El lado derecho es del 0 si la diagonal es la principal; la celda vecina tiene
                // la otra diagonal.
                let which = usize::from(!main);
                let right = [[cx + 1, cy], [cx + 1, cy + 1]];
                if cx + 1 < columns.end {
                    edges.push((id(cx, cy, which), id(cx + 1, cy, which), right));
                } else if cx + 1 < side {
                    open.push((id(cx, cy, which), right));
                }
                if cy + 1 < side {
                    edges.push((
                        id(cx, cy, 1),
                        id(cx, cy + 1, 0),
                        [[cx, cy + 1], [cx + 1, cy + 1]],
                    ));
                }
            }
        }
        for &(a, b, ends) in &edges {
            if ends.iter().any(|&p| motions[a].at(p) != motions[b].at(p)) {
                return Err(format!("el plegado no casa en {ends:?}"));
            }
            if motions[a] == motions[b] {
                let (ra, rb) = (find(&mut union, a as u32), find(&mut union, b as u32));
                union[ra.max(rb) as usize] = ra.min(rb);
            }
        }
        // Caras numeradas por su primer triángulo.
        let mut number = vec![u32::MAX; count];
        let (mut face_of, mut flipped) = (Vec::with_capacity(count), Vec::new());
        for (t, motion) in motions.iter().enumerate() {
            let root = find(&mut union, t as u32) as usize;
            if number[root] == u32::MAX {
                number[root] = flipped.len() as u32;
                flipped.push(motion.flipped());
            }
            face_of.push(number[root]);
        }
        let (mut creases, mut flats) = (Vec::new(), Vec::new());
        for (a, b, ends) in edges {
            let mut folded = ends.map(|p| motions[a].at(p));
            folded.sort_unstable();
            if motions[a] == motions[b] {
                flats.push((face_of[a], folded));
            } else {
                if cell_of[a] != cell_of[b] || face_of[a] == face_of[b] {
                    return Err(format!("pliegue mal formado en {ends:?}"));
                }
                creases.push(UnitCrease {
                    ends,
                    faces: [face_of[a], face_of[b]],
                    folded,
                    cell: cell_of[a],
                });
            }
        }
        for (t, ends) in open {
            let mut folded = ends.map(|p| motions[t].at(p));
            folded.sort_unstable();
            if folded[0][0] == folded[1][0] {
                return Err(format!("el eje no se pliega recto en {ends:?}"));
            }
            flats.push((face_of[t], folded));
        }
        Ok(Folding { side, columns, face_of, owner_of, cell_of, flipped, creases, flats })
    }

    /// Los vértices en el papel del triángulo `t`.
    pub(super) fn corners(&self, t: usize) -> [[i32; 2]; 3] {
        let (cell, width) = ((t / 2) as i32, self.columns.end - self.columns.start);
        corners(self.columns.start + cell % width, cell / width, t % 2)
    }

    /// Capas de papel donde más hay. Con la mitad del papel, solo las suyas.
    pub fn thickness(&self) -> usize {
        if std::env::var("PROTO_SPAN").is_ok() {
            let h = |c: &u32| c / 4;
            let (a, b) = (self.cell_of.iter().map(h).min(), self.cell_of.iter().map(h).max());
            return (b.unwrap_or(0) - a.unwrap_or(0)) as usize;
        }
        let mut count = std::collections::BTreeMap::new();
        for cell in &self.cell_of {
            *count.entry(cell).or_insert(0) += 1;
        }
        count.into_values().max().unwrap_or(0)
    }

    pub fn faces(&self) -> usize {
        self.flipped.len()
    }

    /// Los pliegues como trazos, uniendo los lados de celda seguidos que nada interrumpe. Sin
    /// `layers` salen todos como montes (solo la geometría).
    pub fn strokes(&self, layers: Option<&Layers>) -> Vec<Segment> {
        let nodes = (self.side + 1) as usize;
        let at = |p: [i32; 2]| p[1] as usize * nodes + p[0] as usize;
        let mountain: Vec<bool> =
            self.creases.iter().map(|c| layers.is_none_or(|l| l.is_mountain(self, c))).collect();
        let mut around: Vec<Vec<usize>> = vec![Vec::new(); nodes * nodes];
        for (k, c) in self.creases.iter().enumerate() {
            c.ends.iter().for_each(|&p| around[at(p)].push(k));
        }
        let step = |c: &UnitCrease| [c.ends[1][0] - c.ends[0][0], c.ends[1][1] - c.ends[0][1]];
        // Un pliegue sigue recto por un nodo si en él no hay más que él.
        let follow = |k: usize, p: [i32; 2]| match around[at(p)][..] {
            [a, b] => {
                let other = if a == k { b } else { a };
                (step(&self.creases[a]) == step(&self.creases[b]) && mountain[a] == mountain[b])
                    .then_some(other)
            }
            _ => None,
        };
        let mut out = Vec::new();
        for (k, c) in self.creases.iter().enumerate() {
            if follow(k, c.ends[0]).is_some() {
                continue; // no es el principio del trazo
            }
            let mut last = k;
            while let Some(next) = follow(last, self.creases[last].ends[1]) {
                last = next;
            }
            let real = |p: [i32; 2]| (f64::from(p[0]), f64::from(p[1]));
            let (p, q) = (real(c.ends[0]), real(self.creases[last].ends[1]));
            out.push(if mountain[k] { Segment::mountain(p, q) } else { Segment::valley(p, q) });
        }
        out
    }
}

fn find(union: &mut [u32], mut i: u32) -> u32 {
    while union[i as usize] != i {
        union[i as usize] = union[union[i as usize] as usize];
        i = union[i as usize];
    }
    i
}

/// El movimiento de un triángulo y la punta que lo manda, decididos en su centro (por tres,
/// para seguir en enteros). En el centro nunca empatan dos fórmulas distintas: las fronteras
/// pasan por los lados.
fn motion(tips: &[([i32; 2], i32)], cx: i32, cy: i32, t: &[[i32; 2]; 3]) -> (Motion, u32) {
    let center = [0, 1].map(|k| t.iter().map(|p| p[k]).sum::<i32>());
    let mut best = (i32::MIN, 0);
    for (i, &(a, d)) in tips.iter().enumerate() {
        let r = (center[0] - 3 * a[0]).abs().max((center[1] - 3 * a[1]).abs());
        if 3 * d - r > best.0 {
            best = (3 * d - r, i);
        }
    }
    let (a, d) = tips[best.1];
    let off = [center[0] - 3 * a[0], center[1] - 3 * a[1]];
    let along_x = off[0].abs() > off[1].abs();
    let k = usize::from(!along_x);
    let s = -off[k].signum();
    let row = if along_x { cy } else { cx };
    let (z, o) = if row % 2 == 0 { (1, -row) } else { (-1, row + 1) };
    (Motion { along_x, s, c: d - s * a[k], z, o }, best.1 as u32)
}

/// Número del triángulo plegado: cuatro por unidad de altura, según dónde queda su ángulo
/// recto. De los cuatro se usan dos, porque la diagonal plegada tiene siempre el mismo sentido.
fn folded_cell(motion: &Motion, t: &[[i32; 2]; 3], side: i32) -> Result<u32, String> {
    let f = t.map(|p| motion.at(p));
    let low = [0, 1].map(|k| f.iter().map(|p| p[k]).min().unwrap_or(0));
    // El vértice del ángulo recto comparte una coordenada con cada uno de los otros dos.
    let square = (0..3)
        .find(|&i| (0..3).all(|j| f[i][0] == f[j][0] || f[i][1] == f[j][1]))
        .ok_or("triángulo degenerado")?;
    let corner = 2 * (f[square][0] - low[0]) + (f[square][1] - low[1]);
    let height = low[0] + side;
    if low[1] != 0 || height < 0 {
        return Err(format!("el triángulo {t:?} cae fuera de la tira"));
    }
    Ok((4 * height + corner) as u32)
}
