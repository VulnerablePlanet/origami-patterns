//! Dónde cae cada punta en el papel.
//!
//! Dos puntas deben quedar en el papel a una distancia `max(|dx|,|dy|)` no menor que la que
//! tienen en el árbol: el papel no se estira. Encontrar el papel más pequeño es NP-duro
//! (Demaine, Fekete y Lang, 2010), así que esto es una búsqueda voraz con reintentos: prueba
//! órdenes al azar en rejillas cada vez mayores y se queda con la primera que cabe.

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
    let mut random = Random::new(seed);
    let tries = match style {
        Style::Compact => COMPACT_TRIES,
        Style::Border => BORDER_TRIES,
    };
    let smallest = tree.between.iter().flatten().copied().max().unwrap_or(1);
    for grid in smallest.max(from)..=MAX_GRID {
        for _ in 0..tries {
            if !keep_going() {
                return Err(GridDesignError::Cancelled);
            }
            let tips = match style {
                Style::Compact => compact(tree, grid, &mut random),
                Style::Border => around(tree, grid, &mut random),
            };
            if let Some(tips) = tips {
                return Ok(Placement { grid, tips });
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
