//! Árbol simétrico, patrón simétrico.
//!
//! # Qué se exige
//!
//! Que el patrón entero, con sus montes y valles, quede igual al reflejarlo en un eje del papel:
//! la recta vertical del centro o la diagonal ([`Axis`]).
//!
//! # Por qué basta con dos cosas
//!
//! 1. **Las puntas se colocan en espejo.** La altura `g` y el zigzag de [`super::folding`] solo
//!    dependen de distancias y paridades que el reflejo conserva: un punto y su reflejo caen en el
//!    MISMO sitio de la figura, y sus dos caras, una del derecho y otra del revés. De ahí que las
//!    líneas salgan simétricas y que el eje entero sea un pliegue.
//! 2. **La pila de capas se invierte al reflejarla**: `f` encima de `g` si y solo si `g'` encima
//!    de `f'`. Un pliegue es monte o valle según qué hoja queda encima y si está del revés; al
//!    reflejar cambian las dos cosas, así que se queda como estaba. Es lo que pasa al doblar un
//!    papel por la mitad: la segunda mitad queda debajo y en orden contrario.
//!
//! # Qué árboles pueden
//!
//! Los nodos que caen en el eje tienen que formar UNA columna sin ramificar. Dos ramas centrales
//! que salieran del mismo nodo tendrían que estar cada una encima de la otra. Con la raíz en un
//! extremo de la columna (y no en el centro del árbol) la cabeza y la cola van en sentidos
//! opuestos y no se estorban.

use super::folding::UnitCrease;
use super::placement::chebyshev;
use super::{Folding, GridTree, Layers};
use crate::tree::NodeId;
use std::collections::{BTreeMap, HashMap};

/// El eje del papel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// La recta vertical del centro.
    Middle,
    /// La diagonal que sale del origen.
    Diagonal,
}

impl Axis {
    /// El reflejo de `p` en un papel de lado `side`.
    pub fn reflect(self, [x, y]: [i32; 2], side: i32) -> [i32; 2] {
        match self {
            Axis::Middle => [side - x, y],
            Axis::Diagonal => [y, x],
        }
    }

    /// La mitad del borde del papel, de un extremo del eje al otro. `None` si el eje no pasa por
    /// los nodos de la rejilla y alguna punta tiene que ir en él.
    pub(super) fn half_border(self, grid: i32, on_axis: bool) -> Option<Vec<[i32; 2]>> {
        let start = match self {
            Axis::Middle if on_axis && grid % 2 == 1 => return None,
            Axis::Middle => (grid + 1) / 2,
            Axis::Diagonal => 0,
        };
        let end = if self == Axis::Middle { start } else { grid };
        let mut path: Vec<[i32; 2]> = (start..=grid).map(|x| [x, 0]).collect();
        path.extend((1..=grid).map(|y| [grid, y]));
        path.extend((end..grid).rev().map(|x| [x, grid]));
        Some(path)
    }
}

/// La simetría de un árbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mirror {
    /// La pareja de cada nodo; los del eje son su propia pareja.
    pub twin: Vec<NodeId>,
    /// Los nodos del eje, de un extremo al otro.
    pub spine: Vec<NodeId>,
}

impl Mirror {
    /// La simetría con menos ramas en el eje, si el árbol tiene alguna que valga.
    pub fn find(tree: &GridTree) -> Option<Mirror> {
        Mirror::new(tree, Mirror::twins(tree))
    }

    /// PROTOTIPO: con crestas. El tronco es el camino más largo del eje; lo demás del eje, puntas sueltas.
    pub fn ridged(tree: &GridTree, twin: Option<Vec<NodeId>>) -> Option<Mirror> {
        let twin = twin.unwrap_or_else(|| Mirror::twins(tree));
        let on: Vec<usize> =
            (0..tree.leaves.len()).filter(|&i| twin[tree.leaves[i]] == tree.leaves[i]).collect();
        let (_, a, b) = on
            .iter()
            .flat_map(|&a| on.iter().map(move |&b| (tree.between[a][b], a, b)))
            .max_by_key(|&(l, a, b)| (l, std::cmp::Reverse((a, b))))?;
        let from = tree.clone().rooted_at(tree.leaves[a]);
        let mut spine = vec![tree.leaves[b]];
        while from.parent[*spine.last()?] != *spine.last()? {
            spine.push(from.parent[*spine.last()?]);
        }
        let whole = (0..twin.len()).all(|n| {
            twin[n] != n
                || spine.contains(&n)
                || (tree.leaves.contains(&n) && spine.contains(&from.parent[n]))
        });
        (whole && twin.iter().enumerate().any(|(a, &b)| a != b)).then_some(Mirror { twin, spine })
    }

    fn twins(tree: &GridTree) -> Vec<NodeId> {
        let children = tree.children();
        let mut names = BTreeMap::new();
        let mut class = vec![0; tree.parent.len()];
        name(tree, &children, tree.root(), &mut names, &mut class);
        let mut twin: Vec<NodeId> = (0..class.len()).collect();
        let key = |n: NodeId| (tree.depth[n], class[n]);
        let sorted = |n: NodeId| {
            let mut c = children[n].clone();
            c.sort_by_key(|&n| key(n));
            c
        };
        let mut central = vec![tree.root()];
        while let Some(n) = central.pop() {
            let c = sorted(n);
            let mut i = 0;
            while i < c.len() {
                if i + 1 < c.len() && key(c[i]) == key(c[i + 1]) {
                    // Dos ramas iguales: cada nodo de una con el suyo de la otra.
                    let mut pairs = vec![(c[i], c[i + 1])];
                    while let Some((a, b)) = pairs.pop() {
                        (twin[a], twin[b]) = (b, a);
                        pairs.extend(sorted(a).into_iter().zip(sorted(b)));
                    }
                    i += 2;
                } else {
                    central.push(c[i]);
                    i += 1;
                }
            }
        }
        twin
    }

    /// La simetría que empareja cada nodo con `twin`. `None` si no lo es de verdad (longitudes
    /// distintas, un nodo sin pareja) o si en el eje queda más de una columna.
    pub fn new(tree: &GridTree, twin: Vec<NodeId>) -> Option<Mirror> {
        let n = tree.parent.len();
        let next = tree.neighbours();
        let whole = twin.len() == n
            && twin.iter().enumerate().any(|(a, &b)| a != b)
            && twin.iter().enumerate().all(|(a, &b)| b < n && twin[b] == a)
            && (0..n).all(|a| next[a].iter().all(|&(b, l)| next[twin[a]].contains(&(twin[b], l))));
        if !whole {
            return None;
        }
        let central = |a: NodeId| next[a].iter().map(|n| n.0).filter(|&b| twin[b] == b);
        let axis: Vec<NodeId> = (0..n).filter(|&a| twin[a] == a).collect();
        if axis.iter().any(|&a| central(a).count() > 2) {
            return None;
        }
        let mut spine = vec![axis.iter().copied().find(|&a| central(a).count() < 2)?];
        while let Some(b) = central(*spine.last()?).find(|b| !spine.contains(b)) {
            spine.push(b);
        }
        (spine.len() == axis.len()).then_some(Mirror { twin, spine })
    }

    /// La pareja de cada punta, por su índice en [`GridTree::leaves`].
    pub(super) fn tips(&self, tree: &GridTree) -> Vec<usize> {
        let at = |n: NodeId| tree.leaves.iter().position(|&l| l == n);
        tree.leaves.iter().map(|&l| at(self.twin[l]).unwrap_or_default()).collect()
    }
}

/// Pone el mismo número a las ramas iguales (misma forma y longitudes, contadas desde la raíz).
fn name(
    tree: &GridTree,
    children: &[Vec<NodeId>],
    node: NodeId,
    names: &mut BTreeMap<Vec<(i32, usize)>, usize>,
    class: &mut [usize],
) {
    let mut shape = Vec::new();
    for &c in &children[node] {
        name(tree, children, c, names, class);
        shape.push((tree.depth[c] - tree.depth[node], class[c]));
    }
    shape.sort_unstable();
    let next = names.len();
    class[node] = *names.entry(shape).or_insert(next);
}

/// La cara reflejada de cada cara.
pub(super) fn twin_faces(folding: &Folding, axis: Axis) -> Result<Vec<u32>, String> {
    let side = folding.side;
    let mut twin = vec![u32::MAX; folding.faces()];
    let key = |mut t: [[i32; 2]; 3]| {
        t.sort_unstable();
        t
    };
    let at: HashMap<[[i32; 2]; 3], u32> =
        (0..folding.face_of.len()).map(|t| (key(folding.corners(t)), t as u32)).collect();
    for t in 0..folding.face_of.len() {
        let there = key(folding.corners(t).map(|p| axis.reflect(p, side)));
        let other = *at.get(&there).ok_or("el reflejo no cae en la rejilla")? as usize;
        let slot = &mut twin[folding.face_of[t] as usize];
        let face = folding.face_of[other];
        if folding.cell_of[t] != folding.cell_of[other] || (*slot != u32::MAX && *slot != face) {
            return Err(format!("el plegado no es simétrico en el triángulo {t}"));
        }
        *slot = face;
    }
    Ok(twin)
}

/// El certificado: cada pliegue tiene su reflejo, y del mismo tipo.
pub(super) fn check(folding: &Folding, layers: &Layers, axis: Axis) -> Result<(), String> {
    let place = |c: &UnitCrease, reflect: bool| {
        let mut ends = if reflect { c.ends.map(|p| axis.reflect(p, folding.side)) } else { c.ends };
        ends.sort_unstable();
        ends
    };
    let kinds: HashMap<_, _> =
        folding.creases.iter().map(|c| (place(c, false), layers.is_mountain(folding, c))).collect();
    match folding
        .creases
        .iter()
        .find(|c| kinds.get(&place(c, true)) != Some(&layers.is_mountain(folding, c)))
    {
        Some(c) => Err(format!("el pliegue {:?} no tiene reflejo", c.ends)),
        None => Ok(()),
    }
}

/// Las puntas de un lado del eje en el orden en que las encuentra quien lo recorre: por cada nodo
/// de la columna, una rama de cada pareja. `pick(n)` elige al azar entre `n`.
pub(super) fn half_contour(
    tree: &GridTree,
    mirror: &Mirror,
    pick: &mut dyn FnMut(usize) -> usize,
) -> Vec<usize> {
    let children = tree.children();
    let mut order = Vec::new();
    for &n in &mirror.spine {
        let mut sides: Vec<NodeId> = Vec::new();
        for &c in children[n].iter().filter(|&&c| c < mirror.twin[c]) {
            sides.push(if pick(2) == 0 { c } else { mirror.twin[c] });
        }
        let mut stack = shuffled(sides, pick);
        while let Some(n) = stack.pop() {
            order.extend(tree.leaves.iter().position(|&l| l == n));
            stack.extend(shuffled(children[n].clone(), pick));
        }
    }
    order
}

fn shuffled(mut v: Vec<NodeId>, pick: &mut dyn FnMut(usize) -> usize) -> Vec<NodeId> {
    for i in (1..v.len()).rev() {
        v.swap(i, pick(i + 1));
    }
    v
}

/// ¿Cabe la punta `i` en `p`, y su pareja en el reflejo, sin acercarse a las ya puestas?
pub(super) fn fits(
    tree: &GridTree,
    placed: &[(usize, [i32; 2])],
    (i, p): (usize, [i32; 2]),
    (j, q): (usize, [i32; 2]),
) -> bool {
    (i == j || chebyshev(p, q) >= tree.between[i][j])
        && placed.iter().all(|&(k, at)| {
            // Lo ya puesto es simétrico: comprobar una de las dos es comprobar las dos.
            chebyshev(p, at) >= tree.between[i][k]
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::{Tree, TreeEdge};

    fn tree(n: usize, edges: &[(usize, usize, f64)]) -> GridTree {
        let edges: Vec<TreeEdge> = edges.iter().map(|&(a, b, l)| TreeEdge::new(a, b, l)).collect();
        GridTree::new(&Tree::new(n, &edges).unwrap())
    }

    /// Cabeza (2) y cola (3) en la columna 0-1; dos pares de patas.
    fn quadruped() -> GridTree {
        let legs = [(0, 4, 2.0), (0, 5, 2.0), (1, 6, 2.0), (1, 7, 2.0)];
        tree(8, &[&[(0, 1, 2.0), (0, 2, 1.0), (1, 3, 3.0)][..], &legs[..]].concat())
    }

    #[test]
    fn a_figure_with_a_head_and_a_tail_has_them_on_the_axis() {
        let m = Mirror::find(&quadruped()).unwrap();
        assert_eq!(m.twin, [0, 1, 2, 3, 5, 4, 7, 6]);
        assert!(m.spine == [2, 0, 1, 3] || m.spine == [3, 1, 0, 2], "{:?}", m.spine);
    }

    #[test]
    fn only_a_true_symmetry_with_one_column_is_accepted() {
        // Tres patas distintas: no hay ninguna.
        assert_eq!(Mirror::find(&tree(4, &[(0, 1, 1.0), (0, 2, 2.0), (0, 3, 3.0)])), None);
        let star = tree(6, &[(0, 1, 1.0), (0, 2, 1.0), (0, 3, 1.0), (0, 4, 1.0), (0, 5, 1.0)]);
        assert!(Mirror::new(&star, vec![0, 2, 1, 4, 3, 5]).is_some());
        // Tres puntas en el eje.
        assert_eq!(Mirror::new(&star, vec![0, 2, 1, 3, 4, 5]), None);
        // Ni la identidad, ni una lista que no empareja, ni parejas de otra longitud.
        assert_eq!(Mirror::new(&star, vec![0, 1, 2, 3, 4, 5]), None);
        assert_eq!(Mirror::new(&star, vec![0, 2, 3, 1, 4, 5]), None);
        assert_eq!(Mirror::new(&star, vec![0, 9, 1, 2, 3, 4]), None);
        assert_eq!(Mirror::new(&quadruped(), vec![0, 1, 3, 2, 5, 4, 7, 6]), None);
    }

    #[test]
    fn changing_the_root_keeps_every_distance() {
        let t = quadruped();
        let moved = t.clone().rooted_at(3);
        assert_eq!((moved.root(), &moved.between), (3, &t.between));
        for (i, &l) in moved.leaves.iter().enumerate() {
            let tail = moved.leaves.iter().position(|&l| l == 3).unwrap();
            assert_eq!(moved.depth[l], t.between[tail][i]);
        }
        assert_eq!(moved.rooted_at(t.root()), t);
    }

    #[test]
    fn half_the_border_goes_from_one_end_of_the_axis_to_the_other() {
        for (axis, grid) in [(Axis::Middle, 6), (Axis::Middle, 5), (Axis::Diagonal, 5)] {
            let path = axis.half_border(grid, false).unwrap();
            let mut all: Vec<_> = path.iter().flat_map(|&p| [p, axis.reflect(p, grid)]).collect();
            all.sort_unstable();
            all.dedup();
            assert_eq!(all.len(), 4 * grid as usize, "{axis:?} {grid}");
        }
        assert_eq!(Axis::Middle.half_border(5, true), None);
    }
}
