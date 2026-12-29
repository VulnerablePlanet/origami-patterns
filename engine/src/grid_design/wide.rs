//! Un cuerpo ANCHO: una franja de papel liso a lo largo de la espalda.
//!
//! # La construcción
//!
//! El plegado de [`super::folding`] cae entero en una tira de media unidad. Con el tronco (de la
//! cabeza a la cola) en el eje del papel, el eje se pliega como una recta en el BORDE de esa tira. Se
//! corta el papel por ahí, se abren las dos mitades y se intercala una franja: queda extendida, con
//! media figura a cada lado y las patas saliendo de sus bordes. En un papel cuadrado, la franja
//! ocupa lo que las puntas dejan libre a los lados, que se recorta.
//!
//! # Qué hace falta
//!
//! * **El eje se pliega recto** ([`Spine`]): en cada tramo manda una punta por su distancia A LO
//!   LARGO del eje. Si no, el eje iría en zigzag y la franja no podría seguirlo.
//! * **Media figura tiene orden de capas**, contando con que el papel sigue por el eje. La otra media es
//!   su reflejo y no la toca. Mirar la figura entera no sirve: las patas rodean al tronco.
//!
//! # Las crestas
//!
//! Una punta corta SOBRE el eje ([`Ridge`]) deja papel reservado en la espalda: su pliegue cruza la franja
//! de lado a lado, como una fila de escamas. Acorta la espalda y no los lados, que asoman más
//! ([`GridDesign::sides_past`](super::GridDesign::sides_past)). Ver `docs/estudio-escamas-lomo.md`.
//!
//! Que la figura terminada pliega lo comprueba después el resolvedor de capas general. Medidas y límites
//! en `docs/estudio-zonas-anchas.md`.

use super::folding::{cell_height, Folding};
use super::placement::{place_wide, Placement, Style, MAX_GRID};
use super::{GridDesignError, GridTree, Mirror};
use crate::planar::{Segment, SegmentAssignment};
use crate::tree::NodeId;

/// Lo que se recorta por cada lado, en medias unidades, para un cuerpo de `width` unidades: la
/// franja mide otro tanto en unidades, y cada mitad de la figura pone media más.
pub(super) fn cut(width: i32) -> i32 {
    width - 1
}

/// Una cresta del tronco, en las unidades de longitud del árbol.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ridge {
    /// El hueso del tronco en el que está.
    pub bone: [NodeId; 2],
    /// Dónde: la parte del hueso recorrida desde `bone[0]`, entre 0 y 1.
    pub at: f64,
    /// Cuánto sobresale. Gasta el doble de espalda.
    pub height: f64,
}

/// Una cresta ya puesta, en unidades de rejilla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlacedRidge {
    /// Su punta, que no está en el árbol de partida: va detrás de sus nodos.
    pub tip: NodeId,
    /// A qué distancia de `bone[0]`, y lo que mide el hueso.
    pub at: i32,
    pub of: i32,
    pub height: i32,
}

/// Pone las crestas en el árbol y en su simetría, con `scale` unidades de rejilla por unidad de longitud.
/// Cada una va a la unidad más cercana que quede libre: así la rejilla no se afina por ellas, que
/// engordaría la figura entera. Salen en el orden de `ridges`.
pub(super) fn add_ridges(
    tree: &mut GridTree,
    mirror: &mut Mirror,
    ridges: &[Ridge],
    scale: f64,
) -> Result<Vec<PlacedRidge>, GridDesignError> {
    let mut placed = vec![PlacedRidge { tip: 0, at: 0, of: 0, height: 0 }; ridges.len()];
    // Por huesos, contando siempre desde el extremo que va antes en el tronco.
    let on = |r: &Ridge| {
        let k = |n: NodeId| mirror.spine.iter().position(|&s| s == n);
        match (k(r.bone[0]), k(r.bone[1])) {
            (Some(a), Some(b)) if a + 1 == b => Some((a, r.at)),
            (Some(a), Some(b)) if b + 1 == a => Some((b, 1.0 - r.at)),
            _ => None,
        }
    };
    let mut order = Vec::new();
    for (i, r) in ridges.iter().enumerate() {
        if !(r.at > 0.0 && r.at < 1.0 && r.height > 0.0 && r.height.is_finite()) {
            return Err(GridDesignError::InvalidRidge);
        }
        let (bone, at) = on(r).ok_or(GridDesignError::RidgeOffTrunk)?;
        order.push((bone, at, i));
    }
    order.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let trunk = mirror.spine.clone();
    for group in order.chunk_by(|a, b| a.0 == b.0) {
        let (mut from, to) = (trunk[group[0].0], trunk[group[0].0 + 1]);
        let length = (tree.depth[from] - tree.depth[to]).abs();
        if group.len() as i32 >= length {
            return Err(GridDesignError::RidgesDontFit { room: length - 1 });
        }
        let mut last = 0;
        for (k, &(_, at, i)) in group.iter().enumerate() {
            let after = (group.len() - 1 - k) as i32;
            let spot = (at * f64::from(length)).round() as i32;
            let spot = spot.clamp(last + 1, length - 1 - after);
            let height = (ridges[i].height * scale).round().clamp(1.0, 1e6) as i32;
            let (joint, tip) = tree.sprout([from, to], spot - last, height);
            mirror.twin.extend([joint, tip]);
            let before = mirror.spine.iter().position(|&n| n == to).unwrap_or(0);
            mirror.spine.insert(before, joint);
            let ahead = trunk[group[0].0] == ridges[i].bone[0];
            let at = if ahead { spot } else { length - spot };
            placed[i] = PlacedRidge { tip, at, of: length, height };
            (from, last) = (joint, spot);
        }
    }
    Ok(placed)
}

/// Lo que los lados asoman más allá de la espalda, contando los dos extremos, en medias unidades. `half`
/// es media figura: su última columna de papel es la que toca la espalda.
pub(super) fn sides_past(half: &Folding) -> i32 {
    let width = (half.columns.end - half.columns.start) as usize;
    let span = |cells: &mut dyn Iterator<Item = u32>| {
        let heights = cells.map(|c| cell_height(c, half.side));
        heights.fold((i32::MAX, i32::MIN), |(a, b), h| (a.min(h), b.max(h)))
    };
    let all = span(&mut half.cell_of.iter().copied());
    let back =
        span(&mut half.cell_of.chunks(2 * width).flat_map(|row| &row[2 * width - 2..]).copied());
    (all.1 - all.0) - (back.1 - back.0)
}

/// El árbol visto desde un nodo del tronco.
#[derive(Debug, Clone)]
pub(super) struct Rooted {
    pub tree: GridTree,
    /// Las puntas del tronco que se han alargado, y cuántas unidades.
    pub longer: Vec<(NodeId, i32)>,
}

/// Las raíces que se prueban. La primera siempre tiene solución, con la cabeza y la cola alargadas si
/// hace falta; las demás, sin alargar, pueden gastar menos papel o no salir. `None` si el tronco no
/// acaba en dos puntas.
///
/// Con la raíz en `r`, la altura del eje es la distancia a `r`. Para no estorbarla ([`Spine::clear`])
/// sin contar con el borde del papel, la punta de una pata que sale más allá de `r` tiene que ir tan
/// lejos de `r` como mide su camino, y ahí tiene que haber tronco: la pata no puede ser más larga que lo
/// que queda de él.
pub(super) fn roots(tree: &GridTree, mirror: &Mirror) -> Option<Vec<Rooted>> {
    let (first, last) = (*mirror.spine.first()?, *mirror.spine.last()?);
    if mirror.spine.len() < 3 || ![first, last].iter().all(|n| tree.leaves.contains(n)) {
        return None;
    }
    let inner = &mirror.spine[1..mirror.spine.len() - 1];
    let tree = tree.clone().rooted_at(first);
    let whole = tree.depth[last];
    // Hasta dónde llega lo que sale de cada nodo del tronco: `(altura, longitud)`.
    let reach: Vec<(i32, i32)> = inner
        .iter()
        .map(|&n| {
            // Las crestas van en el eje, como el tronco: no son patas.
            let off = |&&l: &&NodeId| mirror.twin[l] != l && tree.meets(l, last) == n;
            let far = tree.leaves.iter().filter(off).map(|&l| tree.depth[l] - tree.depth[n]);
            (tree.depth[n], far.max().unwrap_or(0))
        })
        .collect();
    let missing = |r: usize| {
        let head = reach[..r].iter().map(|&(h, l)| l - h).max();
        let tail = reach[r + 1..].iter().map(|&(h, l)| h + l - whole).max();
        [head, tail].map(|m| m.unwrap_or(0).max(0))
    };
    let off_center = |r: usize| (2 * reach[r].0 - whole).abs();
    let best = (0..reach.len()).min_by_key(|&r| (missing(r).iter().sum::<i32>(), off_center(r)))?;
    let mut sure = tree.clone().rooted_at(inner[best]);
    let longer: Vec<(NodeId, i32)> =
        [first, last].into_iter().zip(missing(best)).filter(|m| m.1 > 0).collect();
    for &(tip, more) in &longer {
        sure.lengthen(tip, more);
    }
    let others = (0..inner.len()).filter(|&r| r != best || !longer.is_empty());
    let plain =
        others.map(|r| Rooted { tree: tree.clone().rooted_at(inner[r]), longer: Vec::new() });
    let plain: Vec<Rooted> = plain.collect();
    Some(std::iter::once(Rooted { tree: sure, longer }).chain(plain).collect())
}

/// La búsqueda de un cuerpo ancho: qué se prueba y en qué rejilla.
#[derive(Debug, Clone)]
pub(super) struct WidePlan {
    pub cut: i32,
    roots: Vec<Rooted>,
    /// Cada raíz y estilo que caben, con la rejilla más pequeña en la que lo hacen. Vacío hasta el
    /// primer paso.
    ways: Vec<(usize, Style, i32)>,
}

impl WidePlan {
    pub fn new(cut: i32, roots: Vec<Rooted>) -> WidePlan {
        WidePlan { cut, roots, ways: Vec::new() }
    }

    /// La colocación número `k` de la vuelta `round`, y el árbol con el que se hizo. Cada vuelta cede
    /// dos unidades más de papel: tiene que ser par.
    pub fn place(
        &mut self,
        mirror: &Mirror,
        (k, round): (usize, usize),
        min_grid: i32,
        seed: u64,
        keep_going: &mut dyn FnMut() -> bool,
    ) -> Result<(&Rooted, Placement), GridDesignError> {
        if self.ways.is_empty() {
            let mut most = MAX_GRID;
            for (r, root) in self.roots.iter().enumerate() {
                for style in [Style::Compact, Style::Border] {
                    let grids = 0..=most;
                    match place_wide(&root.tree, mirror, self.cut, style, grids, seed, keep_going) {
                        Ok(p) => self.ways.push((r, style, p.grid)),
                        Err(GridDesignError::TooLarge { .. }) => {}
                        Err(e) => return Err(e),
                    }
                }
                // De las que no es seguro que quepan, solo interesan las que gasten menos.
                most = self.ways.iter().map(|w| w.2).min().unwrap_or(most);
            }
        }
        let least = self.ways.iter().map(|w| w.2).min();
        let least = least.ok_or(GridDesignError::TooLarge { max: MAX_GRID })?.max(min_grid);
        let grid = least + 2 * round as i32;
        let fit: Vec<_> = self.ways.iter().filter(|w| w.2 <= grid).collect();
        let &&(r, style, _) = &fit[k % fit.len()];
        let root = &self.roots[r];
        let grids = grid..=MAX_GRID;
        place_wide(&root.tree, mirror, self.cut, style, grids, seed, keep_going).map(|p| (root, p))
    }
}

/// La altura a la que se pliega el eje vertical del papel, según las puntas del tronco. En cuartos de
/// unidad, en el centro de cada media.
pub(super) struct Spine {
    grid: i32,
    heights: Vec<i32>,
}

impl Spine {
    /// `tips`: a qué altura del papel está cada punta del eje y su distancia a la raíz.
    pub fn new(grid: i32, tips: &[(i32, i32)]) -> Spine {
        let at = |k: i32| tips.iter().map(move |t| 4 * t.1 - (4 * t.0 - (2 * k + 1)).abs()).max();
        let heights = (0..2 * grid).map(|k| at(k).unwrap_or(0)).collect();
        Spine { grid, heights }
    }

    /// ¿Se sigue plegando recto con una punta en `p`? Donde su distancia al eje sea A LO ANCHO, no
    /// puede ganar al tronco.
    pub fn clear(&self, p: [i32; 2], depth: i32) -> bool {
        let across = (4 * p[0] - 2 * self.grid).abs();
        self.heights.iter().zip(0..).all(|(&h, k): (_, i32)| {
            (4 * p[1] - (2 * k + 1)).abs() > across || 4 * depth - across < h
        })
    }
}

/// Los pliegues del papel entero a partir de los de la mitad izquierda, que va de `cut` al eje. Todo en
/// medias unidades. Los que llegan al eje cruzan la franja rectos.
pub(super) fn widen(half: &[Segment], side: i32, cut: i32) -> Result<Vec<Segment>, String> {
    let (side, cut) = (f64::from(side), f64::from(cut));
    let axis = side / 2.0;
    let mut out = Vec::with_capacity(2 * half.len());
    let mut arrive: Vec<(f64, SegmentAssignment)> = Vec::new();
    for s in half {
        for p in [s.p1, s.p2] {
            if p.0 == axis && p.1 > 0.0 && p.1 < side {
                arrive.push((p.1, s.assignment));
            }
        }
        let left = |p: (f64, f64)| (p.0 - cut, p.1);
        let right = |p: (f64, f64)| (side - p.0 + cut, p.1);
        out.push(Segment { p1: left(s.p1), p2: left(s.p2), ..*s });
        out.push(Segment { p1: right(s.p1), p2: right(s.p2), ..*s });
    }
    if cut == 0.0 {
        return Ok(out);
    }
    arrive.sort_by(|a, b| a.0.total_cmp(&b.0));
    for at in arrive.chunk_by(|a, b| a.0 == b.0) {
        // Llega uno, que sigue igual, o tres: el que cruza y dos diagonales. En ese caso el cuarto
        // lo dice Maekawa.
        let mountains = at.iter().filter(|a| a.1 == SegmentAssignment::Mountain).count();
        let make = match (at.len(), mountains) {
            (1, 1) | (3, 0 | 2) => Segment::mountain,
            (1, 0) | (3, 1 | 3) => Segment::valley,
            (n, _) => return Err(format!("al eje llegan {n} pliegues al mismo punto")),
        };
        let y = at[0].0;
        out.push(make((axis - cut, y), (axis + cut, y)));
    }
    Ok(out)
}
