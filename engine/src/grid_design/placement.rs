//! Dónde cae cada punta en el papel.
//!
//! Dos puntas deben quedar en el papel a una distancia `max(|dx|,|dy|)` no menor que la que
//! tienen en el árbol: el papel no se estira. Encontrar el papel más pequeño es NP-duro
//! (Demaine, Fekete y Lang, 2010), así que esto es una búsqueda voraz con reintentos: prueba
//! órdenes al azar en rejillas cada vez mayores y se queda con la primera que cabe.

use super::symmetry::{fits, half_contour, Axis, Mirror};
use super::wide::Spine;
use super::{GridDesignError, GridTree};

/// Repartos que se prueban en cada tamaño de rejilla antes de pasar al siguiente. Los del borde
/// son mucho más baratos.
const COMPACT_TRIES: usize = 60;
const BORDER_TRIES: usize = 2_000;
/// Cuánto puede entrar en el papel, en unidades, una punta del borde.
const MAX_INSET: usize = 5;
/// Lado máximo, en unidades. Por encima, el patrón no es plegable por una persona y el coste
/// de las capas se dispara.
pub const MAX_GRID: i32 = 200;

/// Las puntas en una rejilla de `grid` unidades de lado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    pub grid: i32,
    /// Posición de cada punta, en el orden de [`GridTree::leaves`].
    pub tips: Vec<[i32; 2]>,
}

/// `max(|dx|,|dy|)`.
pub(super) fn chebyshev(a: [i32; 2], b: [i32; 2]) -> i32 {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs())
}

/// Generador propio (xorshift64): el mismo en todas las plataformas.
struct Random(u64);

impl Random {
    fn new(seed: u64) -> Random {
        Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % n as u64) as usize
    }
}

/// Cómo se reparten las puntas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Donde menos papel gasten, también en el centro. Con muchas puntas, unas rodean a otras y
    /// no se pueden separar (ver [`super::layers`]).
    Compact,
    /// Por el borde del papel, en el orden en que las encuentra quien camina alrededor del
    /// árbol: así las de cada rama quedan seguidas y el anillo no se cierra. En la mitad de los
    /// repartos alguna entra un poco en el papel, que es lo que más papel ahorra.
    Border,
}

/// La rejilla más pequeña que se encuentra, de `from` unidades en adelante.
pub fn place(
    tree: &GridTree,
    style: Style,
    from: i32,
    seed: u64,
    keep_going: &mut dyn FnMut() -> bool,
) -> Result<Placement, GridDesignError> {
    search(tree, style, from..=MAX_GRID, seed, keep_going, |grid, random| match style {
        Style::Compact => compact(tree, grid, random),
        Style::Border => around(tree, grid, random),
    })
    .map(|(grid, tips)| Placement { grid, tips })
}

/// Como [`place`], con las puntas en espejo respecto a un eje del papel.
pub fn place_mirrored(
    tree: &GridTree,
    mirror: &Mirror,
    style: Style,
    from: i32,
    seed: u64,
    keep_going: &mut dyn FnMut() -> bool,
) -> Result<(Placement, Axis), GridDesignError> {
    let twin = mirror.tips(tree);
    search(tree, style, from..=MAX_GRID, seed, keep_going, |grid, random| {
        let axis = if random.below(2) == 0 { Axis::Middle } else { Axis::Diagonal };
        let tips = match style {
            Style::Compact => compact_mirrored(tree, &twin, axis, grid, random),
            Style::Border => around_mirrored(tree, mirror, &twin, axis, grid, random),
        };
        Some((tips?, axis))
    })
    .map(|(grid, (tips, axis))| (Placement { grid, tips }, axis))
}

/// Como [`place_mirrored`] respecto a la recta vertical, dejando libres `cut` medias unidades a cada
/// lado y con el eje plegado en línea recta. El árbol es el de [`super::wide::roots`].
pub(super) fn place_wide(
    tree: &GridTree,
    mirror: &Mirror,
    cut: i32,
    style: Style,
    grids: std::ops::RangeInclusive<i32>,
    seed: u64,
    keep_going: &mut dyn FnMut() -> bool,
) -> Result<Placement, GridDesignError> {
    let twin = mirror.tips(tree);
    // Con las puntas del tronco en el eje, el papel es par.
    let grids = (cut + 2).max(*grids.start())..=*grids.end();
    search(tree, style, grids, seed, keep_going, |grid, random| {
        (grid % 2 == 0)
            .then(|| beside_the_spine(tree, mirror, &twin, style, grid, cut, random))
            .flatten()
    })
    .map(|(grid, tips)| Placement { grid, tips })
}

/// El tronco en el eje vertical y las patas por parejas: cada una donde más aprovecha o, con
/// [`Style::Border`], por el borde del papel que quedará al recortar los lados, en el orden en que
/// salen del tronco.
fn beside_the_spine(
    tree: &GridTree,
    mirror: &Mirror,
    twin: &[usize],
    style: Style,
    grid: i32,
    cut: i32,
    random: &mut Random,
) -> Option<Vec<[i32; 2]>> {
    let mut ends: Vec<usize> = (0..twin.len()).filter(|&i| i == twin[i]).collect();
    if random.below(2) == 0 {
        ends.reverse();
    }
    let depth = |i: usize| tree.depth[tree.leaves[i]];
    if ends.len() > 2 {
        return ridged(tree, mirror, twin, style, grid, cut, random);
    }
    let &[a, b] = &ends[..] else { return None };
    // Las puntas del tronco, a lo justo o con papel de sobra en medio, y pegadas al borde o no.
    let apart = tree.between[a][b];
    let mut upto = |most: i32| random.below(most as usize + 1) as i32;
    let (y, z) = match upto(3) {
        0 => (0, grid),
        1 => (0, apart),
        _ => {
            let y = upto(grid - apart);
            (y, y + apart + upto(grid - apart - y))
        }
    };
    let spine = Spine::new(grid, &[(y, depth(a)), (z, depth(b))]);
    let placed = vec![(a, [grid / 2, y]), (b, [grid / 2, z])];
    let from_first = tree.leaves[a] == mirror.spine[0];
    legs(tree, mirror, twin, style, grid, cut, random, &spine, placed, from_first)
}

/// PROTOTIPO: con crestas, puntas del eje entre la cabeza y la cola, en su orden.
fn ridged(
    tree: &GridTree,
    mirror: &Mirror,
    twin: &[usize],
    style: Style,
    grid: i32,
    cut: i32,
    random: &mut Random,
) -> Option<Vec<[i32; 2]>> {
    let first = mirror.spine[0];
    let from = tree.clone().rooted_at(first);
    let last = *mirror.spine.last()?;
    let mut ends: Vec<usize> = (0..twin.len()).filter(|&i| i == twin[i]).collect();
    ends.sort_by_key(|&i| {
        let l = tree.leaves[i];
        (l == last, if l == first { -1 } else { from.depth[from.meets(l, last)] })
    });
    let from_first = random.below(2) == 0;
    if !from_first {
        ends.reverse();
    }
    let gaps: Vec<i32> = ends.windows(2).map(|w| tree.between[w[0]][w[1]]).collect();
    let mut spare = grid - gaps.iter().sum::<i32>();
    if spare < 0 {
        return None;
    }
    let mode = random.below(4);
    let mut y = if mode < 2 { 0 } else { random.below(spare as usize + 1) as i32 };
    spare -= y;
    let lump = if mode == 1 { usize::MAX } else { random.below(gaps.len()) };
    let more = if mode == 0 { spare } else { random.below(spare as usize + 1) as i32 };
    let mut placed = vec![(ends[0], [grid / 2, y])];
    for (k, gap) in gaps.iter().enumerate() {
        y += gap + if k == lump { more } else { 0 };
        placed.push((ends[k + 1], [grid / 2, y]));
    }
    let on: Vec<(i32, i32)> =
        placed.iter().map(|&(i, p)| (p[1], tree.depth[tree.leaves[i]])).collect();
    let spine = Spine::new(grid, &on);
    legs(tree, mirror, twin, style, grid, cut, random, &spine, placed, from_first)
}

#[allow(clippy::too_many_arguments)]
fn legs(
    tree: &GridTree,
    mirror: &Mirror,
    twin: &[usize],
    style: Style,
    grid: i32,
    cut: i32,
    random: &mut Random,
    spine: &Spine,
    mut placed: Vec<(usize, [i32; 2])>,
    from_first: bool,
) -> Option<Vec<[i32; 2]>> {
    let depth = |i: usize| tree.depth[tree.leaves[i]];
    let margin = (cut + 1) / 2;
    let ok = |i: usize, p: [i32; 2], placed: &[(usize, [i32; 2])]| {
        fits(tree, placed, (i, p), (twin[i], [grid - p[0], p[1]])) && spine.clear(p, depth(i))
    };
    if style == Style::Border {
        let mut order = half_contour(tree, mirror, &mut |n| random.below(n));
        if !from_first {
            order.reverse();
        }
        let mut path: Vec<[i32; 2]> = (margin..grid / 2).rev().map(|x| [x, 0]).collect();
        path.extend((1..grid).map(|y| [margin, y]));
        path.extend((margin..grid / 2).map(|x| [x, grid]));
        let inward = random.below(2) == 0;
        let mut s = 0;
        for i in order {
            while !ok(i, *path.get(s)?, &placed) {
                s += 1;
            }
            let mut p = path[s];
            if inward && random.below(3) == 0 {
                let inset = (margin + 1 + random.below(MAX_INSET) as i32).min(grid / 2 - 1);
                let q = [p[0].max(inset), p[1]];
                if ok(i, q, &placed) {
                    p = q;
                }
            }
            put(&mut placed, (i, twin[i]), p, Axis::Middle, grid);
        }
        return Some(in_order(placed));
    }
    let mut order: Vec<usize> = (0..twin.len()).filter(|&i| i < twin[i]).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, random.below(i + 1));
    }
    let mut best = Vec::new();
    for &i in &order {
        best.clear();
        let mut best_score = -1;
        for x in margin..=grid / 2 {
            for y in 0..=grid {
                let edges = i32::from(x == margin) + i32::from(y == 0 || y == grid);
                let p = [x, y];
                if !ok(i, p, &placed) {
                    continue;
                }
                let tight =
                    placed.iter().filter(|(k, at)| chebyshev(p, *at) == tree.between[i][*k]);
                let score = 2 * edges + tight.count() as i32;
                if score > best_score {
                    best_score = score;
                    best.clear();
                }
                if score == best_score {
                    best.push(p);
                }
            }
        }
        if best.is_empty() {
            return None;
        }
        put(&mut placed, (i, twin[i]), best[random.below(best.len())], Axis::Middle, grid);
    }
    Some(in_order(placed))
}

/// Prueba repartos en rejillas cada vez mayores hasta que uno cabe.
fn search<T>(
    tree: &GridTree,
    style: Style,
    grids: std::ops::RangeInclusive<i32>,
    seed: u64,
    keep_going: &mut dyn FnMut() -> bool,
    mut attempt: impl FnMut(i32, &mut Random) -> Option<T>,
) -> Result<(i32, T), GridDesignError> {
    let mut random = Random::new(seed);
    let tries = match style {
        Style::Compact => COMPACT_TRIES,
        Style::Border => BORDER_TRIES,
    };
    let smallest = tree.between.iter().flatten().copied().max().unwrap_or(1);
    for grid in smallest.max(*grids.start())..=*grids.end() {
        for _ in 0..tries {
            if !keep_going() {
                return Err(GridDesignError::Cancelled);
            }
            if let Some(found) = attempt(grid, &mut random) {
                return Ok((grid, found));
            }
        }
    }
    Err(GridDesignError::TooLarge { max: MAX_GRID })
}

/// Coloca las puntas en un orden al azar, cada una en el nodo libre que más aprovecha: primero
/// esquinas y bordes (donde una punta gasta menos papel) y luego los que más ajustan.
fn compact(tree: &GridTree, grid: i32, random: &mut Random) -> Option<Vec<[i32; 2]>> {
    let mut order: Vec<usize> = (0..tree.leaves.len()).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, random.below(i + 1));
    }
    let mut tips = vec![[0; 2]; order.len()];
    let mut best = Vec::new();
    for (m, &i) in order.iter().enumerate() {
        best.clear();
        let mut best_score = -1;
        for x in 0..=grid {
            'node: for y in 0..=grid {
                let edges = i32::from(x == 0 || x == grid) + i32::from(y == 0 || y == grid);
                let mut score = 2 * edges;
                for &j in &order[..m] {
                    match chebyshev([x, y], tips[j]).cmp(&tree.between[i][j]) {
                        std::cmp::Ordering::Less => continue 'node,
                        std::cmp::Ordering::Equal => score += 1,
                        std::cmp::Ordering::Greater => {}
                    }
                }
                if score > best_score {
                    best_score = score;
                    best.clear();
                }
                if score == best_score {
                    best.push([x, y]);
                }
            }
        }
        if best.is_empty() {
            return None;
        }
        tips[i] = best[random.below(best.len())];
    }
    Some(tips)
}

/// Coloca las puntas a lo largo del borde del papel en el orden en que las encuentra quien
/// camina alrededor del árbol, cada una en cuanto cabe; a veces, metida hacia dentro.
fn around(tree: &GridTree, grid: i32, random: &mut Random) -> Option<Vec<[i32; 2]>> {
    let nodes = tree.parent.len();
    let mut children = vec![Vec::new(); nodes];
    let mut root = 0;
    for (n, &p) in tree.parent.iter().enumerate() {
        if n == p {
            root = n;
        } else {
            children[p].push(n);
        }
    }
    let mut order = Vec::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        if let Some(i) = tree.leaves.iter().position(|&l| l == n) {
            order.push(i);
        }
        let mut c = std::mem::take(&mut children[n]);
        while !c.is_empty() {
            stack.push(c.swap_remove(random.below(c.len())));
        }
    }
    let k = order.len();
    order.rotate_left(random.below(k));
    let round = 4 * grid;
    let start = if random.below(2) == 0 { 0 } else { random.below(grid as usize) as i32 };
    let at = |s: i32| {
        let (side, along) = (s / grid, s % grid);
        match side {
            0 => [along, 0],
            1 => [grid, along],
            2 => [grid - along, grid],
            _ => [0, grid - along],
        }
    };
    let inward = random.below(2) == 0;
    let mut tips = vec![[0; 2]; k];
    let mut s = 0;
    for (m, &i) in order.iter().enumerate() {
        while order[..m]
            .iter()
            .any(|&j| chebyshev(at((start + s) % round), tips[j]) < tree.between[i][j])
        {
            s += 1;
            if s >= round {
                return None;
            }
        }
        let mut p = at((start + s) % round);
        if inward && random.below(3) == 0 {
            let inset = (1 + random.below(MAX_INSET) as i32).min(grid / 2);
            let q = p.map(|c| c.clamp(inset, grid - inset));
            if order[..m].iter().all(|&j| chebyshev(q, tips[j]) >= tree.between[i][j]) {
                p = q;
            }
        }
        tips[i] = p;
    }
    Some(tips)
}

/// [`compact`] por parejas: cada punta y su reflejo a la vez.
fn compact_mirrored(
    tree: &GridTree,
    twin: &[usize],
    axis: Axis,
    grid: i32,
    random: &mut Random,
) -> Option<Vec<[i32; 2]>> {
    let mut order: Vec<usize> = (0..twin.len()).filter(|&i| i <= twin[i]).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, random.below(i + 1));
    }
    let mut placed: Vec<(usize, [i32; 2])> = Vec::new();
    let mut best = Vec::new();
    for &i in &order {
        best.clear();
        let mut best_score = -1;
        for x in 0..=grid {
            for y in 0..=grid {
                let (p, q) = ([x, y], axis.reflect([x, y], grid));
                if (p == q) != (i == twin[i]) || !fits(tree, &placed, (i, p), (twin[i], q)) {
                    continue;
                }
                let edges = i32::from(x == 0 || x == grid) + i32::from(y == 0 || y == grid);
                let tight =
                    placed.iter().filter(|(k, at)| chebyshev(p, *at) == tree.between[i][*k]);
                let own = p != q && chebyshev(p, q) == tree.between[i][twin[i]];
                let score = 2 * edges + tight.count() as i32 + i32::from(own);
                if score > best_score {
                    best_score = score;
                    best.clear();
                }
                if score == best_score {
                    best.push(p);
                }
            }
        }
        if best.is_empty() {
            return None;
        }
        put(&mut placed, (i, twin[i]), best[random.below(best.len())], axis, grid);
    }
    Some(in_order(placed))
}

/// [`around`] por medio borde: la columna en el eje y, entre sus extremos, las ramas de un lado.
fn around_mirrored(
    tree: &GridTree,
    mirror: &Mirror,
    twin: &[usize],
    axis: Axis,
    grid: i32,
    random: &mut Random,
) -> Option<Vec<[i32; 2]>> {
    let tip_at = |n: usize| tree.leaves.iter().position(|&l| l == n);
    let ends = [mirror.spine.first(), mirror.spine.last()].map(|n| n.and_then(|&n| tip_at(n)));
    let ends = if mirror.spine.len() == 1 { [ends[0], None] } else { ends };
    let path = axis.half_border(grid, ends.iter().any(Option::is_some))?;
    let inward = random.below(2) == 0;
    let inset = |p: [i32; 2], random: &mut Random| {
        if !inward || random.below(3) != 0 {
            return p;
        }
        let inset = (1 + random.below(MAX_INSET) as i32).min(grid / 2);
        p.map(|c| c.clamp(inset, grid - inset))
    };
    let mut placed: Vec<(usize, [i32; 2])> = Vec::new();
    for (end, at) in ends.into_iter().zip([path[0], path[path.len() - 1]]) {
        let Some(i) = end else { continue };
        let p =
            [inset(at, random), at].into_iter().find(|&p| fits(tree, &placed, (i, p), (i, p)))?;
        placed.push((i, p));
    }
    let mut s = if random.below(2) == 0 { 0 } else { random.below(grid as usize) };
    for i in half_contour(tree, mirror, &mut |n| random.below(n)) {
        let ok = |p: [i32; 2], placed: &[(usize, [i32; 2])]| {
            fits(tree, placed, (i, p), (twin[i], axis.reflect(p, grid)))
        };
        while !ok(*path.get(s)?, &placed) {
            s += 1;
        }
        let q = inset(path[s], random);
        let p = if ok(q, &placed) { q } else { path[s] };
        put(&mut placed, (i, twin[i]), p, axis, grid);
    }
    Some(in_order(placed))
}

fn put(
    placed: &mut Vec<(usize, [i32; 2])>,
    (i, j): (usize, usize),
    p: [i32; 2],
    axis: Axis,
    grid: i32,
) {
    placed.push((i, p));
    if j != i {
        placed.push((j, axis.reflect(p, grid)));
    }
}

fn in_order(mut placed: Vec<(usize, [i32; 2])>) -> Vec<[i32; 2]> {
    placed.sort_unstable();
    placed.into_iter().map(|(_, p)| p).collect()
}
