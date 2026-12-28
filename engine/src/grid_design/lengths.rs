//! El árbol en unidades enteras de rejilla, con lo que las otras etapas necesitan de él.

use crate::tree::{NodeId, Tree};

/// Error relativo de longitud que se acepta al redondear (criterio 6 de la propuesta).
pub const MAX_LENGTH_ERROR: f64 = 0.05;
/// Unidades de punta a punta a partir de las cuales deja de merecer la pena: cada unidad más son
/// más pliegues, y con longitudes dibujadas a ojo salían papeles de 700 caras que nadie dobla.
const COMFORTABLE_SPAN: f64 = 24.0;
/// Error que se acepta para no pasar de [`COMFORTABLE_SPAN`].
const MAX_COARSE_ERROR: f64 = 0.25;
/// En cuántas unidades se parte como mucho el hueso más corto para cumplirlo.
const MAX_SUBDIVISION: f64 = 20.0;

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
        GridTree::with_hidden(tree, &[]).0
    }

    /// Con huesos más largos de lo que se verán: a cada `(hueso, parte)` se le suma esa parte de su
    /// longitud. Devuelve también las unidades sumadas a cada uno, al menos una. La unidad se elige
    /// sin contarlas, así que pedir papel escondido no hace más fina la rejilla.
    pub(super) fn with_hidden(tree: &Tree, hidden: &[(usize, f64)]) -> (GridTree, Vec<i32>) {
        let (mut lengths, length_error, _) = whole_lengths(tree);
        let extra: Vec<i32> = hidden
            .iter()
            .map(|&(bone, part)| (part * f64::from(lengths[bone])).round().max(1.0) as i32)
            .collect();
        for (&(bone, _), more) in hidden.iter().zip(&extra) {
            lengths[bone] += more;
        }
        let n = tree.node_count();
        let mut next: Vec<Vec<(NodeId, i32)>> = vec![Vec::new(); n];
        for (e, &l) in tree.edges().iter().zip(&lengths) {
            next[e.a].push((e.b, l));
            next[e.b].push((e.a, l));
        }
        let leaves = tree.leaves().to_vec();
        let to_all: Vec<Vec<i32>> = leaves.iter().map(|&l| walk(&next, l).0).collect();
        let between = to_all.iter().map(|d| leaves.iter().map(|&l| d[l]).collect()).collect();
        let (depth, parent) = walk(&next, 0);
        let tree = GridTree { leaves, depth, parent, between, length_error };
        let center = tree.center();
        (tree.rooted_at(center), extra)
    }

    /// ¿Está `node` más allá de `from`, visto desde la raíz (o es él)?
    pub(super) fn hangs_from(&self, node: NodeId, from: NodeId) -> bool {
        self.to_root(node).contains(&from)
    }

    /// El nodo cuya punta más lejana está más cerca: la raíz de partida.
    pub fn center(&self) -> NodeId {
        let next = self.neighbours();
        let to_all: Vec<Vec<i32>> = self.leaves.iter().map(|&l| walk(&next, l).0).collect();
        (0..next.len()).min_by_key(|&v| to_all.iter().map(|d| d[v]).max()).unwrap_or(0)
    }

    pub fn root(&self) -> NodeId {
        self.parent.iter().enumerate().find(|(n, p)| n == *p).map_or(0, |(n, _)| n)
    }

    pub fn children(&self) -> Vec<Vec<NodeId>> {
        let mut children = vec![Vec::new(); self.parent.len()];
        for (n, &p) in self.parent.iter().enumerate().filter(|(n, p)| n != *p) {
            children[p].push(n);
        }
        children
    }

    /// Los vecinos de cada nodo y a qué distancia.
    pub(super) fn neighbours(&self) -> Vec<Vec<(NodeId, i32)>> {
        let mut next = vec![Vec::new(); self.parent.len()];
        for (n, &p) in self.parent.iter().enumerate().filter(|(n, p)| n != *p) {
            next[n].push((p, self.depth[n] - self.depth[p]));
            next[p].push((n, self.depth[n] - self.depth[p]));
        }
        next
    }

    /// El mismo árbol visto desde otro nodo.
    pub fn rooted_at(self, root: NodeId) -> GridTree {
        let (depth, parent) = walk(&self.neighbours(), root);
        GridTree { depth, parent, ..self }
    }

    /// Dónde se juntan, camino de la raíz, los de `a` y `b`.
    pub(super) fn meets(&self, a: NodeId, b: NodeId) -> NodeId {
        let other = self.to_root(b);
        self.to_root(a).into_iter().find(|n| other.contains(n)).unwrap_or(self.root())
    }

    /// Alarga el hueso de una punta que no es la raíz.
    pub(super) fn lengthen(&mut self, tip: NodeId, more: i32) {
        self.depth[tip] += more;
        let Some(i) = self.leaves.iter().position(|&l| l == tip) else { return };
        for j in (0..self.leaves.len()).filter(|&j| j != i) {
            self.between[i][j] += more;
            self.between[j][i] += more;
        }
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

/// `length` del árbol en unidades enteras, con la misma escala que sus huesos. Al menos una.
pub(super) fn in_units(tree: &Tree, length: f64) -> i32 {
    (length * whole_lengths(tree).2).round().clamp(1.0, 1e6) as i32
}

/// La distancia de cada nodo a `root` y su padre, visto desde ahí.
fn walk(next: &[Vec<(NodeId, i32)>], root: NodeId) -> (Vec<i32>, Vec<NodeId>) {
    let (mut depth, mut parent) = (vec![0; next.len()], vec![root; next.len()]);
    let mut stack = vec![root];
    while let Some(i) = stack.pop() {
        let up = parent[i];
        for &(j, l) in next[i].iter().filter(|(j, _)| *j != up) {
            (depth[j], parent[j]) = (depth[i] + l, i);
            stack.push(j);
        }
    }
    (depth, parent)
}

/// Longitudes enteras (mínimo 1) y el error que cuesta: la unidad más GRUESA con la que ningún
/// hueso se aparta más de [`MAX_LENGTH_ERROR`]. Cuanto más gruesa, menos pliegues. Si para eso hay
/// que pasar de [`COMFORTABLE_SPAN`], la que menos error dé sin pasar.
/// Lo último es cuántas unidades vale cada una del árbol.
fn whole_lengths(tree: &Tree) -> (Vec<i32>, f64, f64) {
    let lengths: Vec<f64> = tree.edges().iter().map(|e| e.length).collect();
    let shortest = lengths.iter().copied().fold(f64::INFINITY, f64::min);
    // Al engrosar la unidad, la condición deja de cumplirse justo cuando un hueso de `w`
    // unidades llega al error máximo: solo hay que probar esas.
    let finest = shortest / MAX_SUBDIVISION;
    let mut units = vec![finest];
    for &l in &lengths {
        let most = l * (1.0 + MAX_LENGTH_ERROR);
        let mut w = 1.0;
        while most / w > finest && w < 1e4 {
            units.push(most / w);
            w += 1.0;
        }
    }
    units.sort_unstable_by(|a, b| b.total_cmp(a));
    let mut best: Option<(Vec<i32>, f64, f64)> = None;
    let tips = tree.leaves();
    let span = tips
        .iter()
        .flat_map(|&a| tips.iter().filter_map(move |&b| tree.path_length(a, b).ok()))
        .fold(0.0, f64::max);
    for unit in units {
        if span / unit > COMFORTABLE_SPAN && best.as_ref().is_some_and(|b| b.1 <= MAX_COARSE_ERROR)
        {
            break;
        }
        let whole: Vec<f64> = lengths.iter().map(|l| (l / unit).round().clamp(1.0, 1e6)).collect();
        // Con esos enteros, la escala que reparte el error por igual entre el que más se alarga
        // y el que más se acorta.
        let (low, high) = whole
            .iter()
            .zip(&lengths)
            .map(|(w, l)| w / l)
            .fold((f64::INFINITY, 0.0_f64), |(a, b), r| (a.min(r), b.max(r)));
        let error = (high - low) / (high + low);
        if best.as_ref().is_none_or(|b| error < b.1 - 1e-12) {
            best = Some((whole.iter().map(|&w| w as i32).collect(), error, (low + high) / 2.0));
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
        // Un 3 % de diferencia no merece otra rejilla: se reparte entre los dos y se dice.
        let g = GridTree::new(&tree(4, &[(0, 1, 1.0), (0, 2, 1.03), (0, 3, 1.0)]));
        assert_eq!(g.between[0][1], 2);
        assert!((g.length_error - 0.03 / 2.03).abs() < 1e-9, "{}", g.length_error);
    }

    /// Longitudes a ojo: antes que una rejilla enorme, una aproximación, y se dice cuánto.
    #[test]
    fn lengths_drawn_by_eye_do_not_blow_up_the_grid() {
        let g = GridTree::new(&tree(
            6,
            &[(0, 1, 3.13), (0, 2, 1.37), (0, 3, 2.71), (0, 4, 1.93), (0, 5, 3.61)],
        ));
        let span = g.between.iter().flatten().max().unwrap();
        assert!(*span <= 25, "{span} unidades");
        assert!(g.length_error > 0.0 && g.length_error <= MAX_COARSE_ERROR, "{}", g.length_error);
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
