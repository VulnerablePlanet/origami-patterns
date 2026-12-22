//! El árbol en unidades enteras de rejilla, con lo que las otras etapas necesitan de él.

use crate::tree::{NodeId, Tree};

/// Error relativo de longitud que se acepta al redondear (criterio 6 de la propuesta).
pub const MAX_LENGTH_ERROR: f64 = 0.05;
/// En cuántas unidades se parte como mucho el hueso más corto para cumplirlo.
const MAX_SUBDIVISION: u32 = 20;

/// El árbol con longitudes enteras, visto desde su centro.
#[derive(Debug, Clone, PartialEq)]
pub struct GridTree {
    /// Las puntas, en el orden de [`Tree::leaves`]. Las demás listas «por punta» lo siguen.
    pub leaves: Vec<NodeId>,
    /// Distancia de cada nodo a la raíz.
    pub depth: Vec<i32>,
    /// Padre de cada nodo; la raíz es su propio padre.
    pub parent: Vec<NodeId>,
    /// Distancia entre cada dos puntas.
    pub between: Vec<Vec<i32>>,
    /// Mayor error relativo de longitud de un hueso.
    pub length_error: f64,
}

impl GridTree {
    pub fn new(tree: &Tree) -> GridTree {
        let (lengths, length_error) = whole_lengths(tree);
        let n = tree.node_count();
        let mut next: Vec<Vec<(NodeId, i32)>> = vec![Vec::new(); n];
        for (e, &l) in tree.edges().iter().zip(&lengths) {
            next[e.a].push((e.b, l));
            next[e.b].push((e.a, l));
        }
        let from = |root: NodeId| {
            let (mut depth, mut parent) = (vec![0; n], vec![root; n]);
            let mut stack = vec![root];
            while let Some(i) = stack.pop() {
                let up = parent[i];
                for &(j, l) in next[i].iter().filter(|(j, _)| *j != up) {
                    (depth[j], parent[j]) = (depth[i] + l, i);
                    stack.push(j);
                }
            }
            (depth, parent)
        };
        let leaves = tree.leaves().to_vec();
        let to_all: Vec<Vec<i32>> = leaves.iter().map(|&l| from(l).0).collect();
        // La raíz es el centro: el nodo cuya punta más lejana está más cerca.
        let root = (0..n)
            .min_by_key(|&v| to_all.iter().map(|d| d[v]).max())
            .expect("un árbol tiene nodos");
        let (depth, parent) = from(root);
        let between = to_all.iter().map(|d| leaves.iter().map(|&l| d[l]).collect()).collect();
        GridTree { leaves, depth, parent, between, length_error }
    }

    /// Camino de `node` a la raíz, los dos incluidos.
    fn to_root(&self, mut node: NodeId) -> Vec<NodeId> {
        let mut path = vec![node];
        while self.parent[node] != node {
            node = self.parent[node];
            path.push(node);
        }
        path
    }

    /// Dónde se separan dos puntas: el nodo, y el hijo por el que sigue cada una. `None` si una
    /// está en el camino de la otra (la raíz es una punta).
    pub fn split(&self, a: usize, b: usize) -> Option<(NodeId, NodeId, NodeId)> {
        let (pa, pb) = (self.to_root(self.leaves[a]), self.to_root(self.leaves[b]));
        let same = pa.iter().rev().zip(pb.iter().rev()).take_while(|(x, y)| x == y).count();
        let below = |p: &[NodeId]| p.len().checked_sub(same + 1).map(|k| p[k]);
        Some((pa[pa.len() - same], below(&pa)?, below(&pb)?))
    }
}

/// Longitudes enteras (mínimo 1) y el error que cuesta: el número MENOR de unidades con el que
/// ningún hueso se aparta más de [`MAX_LENGTH_ERROR`]; si no lo hay, el mejor de los probados.
fn whole_lengths(tree: &Tree) -> (Vec<i32>, f64) {
    let shortest = tree.edges().iter().map(|e| e.length).fold(f64::INFINITY, f64::min);
    let mut best: Option<(Vec<i32>, f64)> = None;
    for k in 1..=MAX_SUBDIVISION {
        let unit = shortest / f64::from(k);
        let whole: Vec<i32> =
            tree.edges().iter().map(|e| (e.length / unit).round().clamp(1.0, 1e6) as i32).collect();
        let error = tree
            .edges()
            .iter()
            .zip(&whole)
            .map(|(e, &w)| (f64::from(w) * unit / e.length - 1.0).abs())
            .fold(0.0, f64::max);
        if best.as_ref().is_none_or(|b| error < b.1 - 1e-12) {
            best = Some((whole, error));
        }
        if best.as_ref().is_some_and(|b| b.1 <= MAX_LENGTH_ERROR) {
            break;
        }
    }
    best.expect("se prueba al menos una unidad")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::TreeEdge;

    fn tree(n: usize, edges: &[(usize, usize, f64)]) -> Tree {
        let edges: Vec<TreeEdge> = edges.iter().map(|&(a, b, l)| TreeEdge::new(a, b, l)).collect();
        Tree::new(n, &edges).unwrap()
    }

    #[test]
    fn proportions_survive_and_the_error_is_reported() {
        // 2 : 3 no cabe en unidades del hueso más corto; con media, sí.
        let g = GridTree::new(&tree(4, &[(0, 1, 0.2), (0, 2, 0.3), (0, 3, 0.2)]));
        assert_eq!(g.between[0][1], 5);
        assert!(g.length_error < 1e-9);
        let g = GridTree::new(&tree(4, &[(0, 1, 1.0), (0, 2, 1.03), (0, 3, 1.0)]));
        assert_eq!(g.between[0][1], 2);
        assert!((g.length_error - 0.03 / 1.03).abs() < 1e-9, "{}", g.length_error);
    }

    #[test]
    fn the_split_of_two_tips_is_where_their_paths_part() {
        //  1 - 0 - 3 - 4, con 2 colgando de 0 y 5 de 3
        let g = GridTree::new(&tree(
            6,
            &[(0, 1, 2.0), (0, 2, 2.0), (0, 3, 1.0), (3, 4, 2.0), (3, 5, 2.0)],
        ));
        let at = |n: usize| g.leaves.iter().position(|&l| l == n).unwrap();
        assert_eq!(g.split(at(4), at(5)), Some((3, 4, 5)));
        let (v, a, b) = g.split(at(1), at(4)).unwrap();
        assert!(v == 0 || v == 3, "se separan en la raíz: {v}");
        assert_ne!(a, b);
        assert_eq!(g.between[at(1)][at(4)], 5);
    }
}
