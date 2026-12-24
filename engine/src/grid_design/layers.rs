//! Montes, valles y orden de capas de un [`Folding`], con las puntas SEPARABLES.
//!
//! # Qué se busca
//!
//! Un orden «qué cara va encima» para cada dos caras que se tapan, tal que:
//!
//! 1. en cada triángulo de la figura las caras forman una pila;
//! 2. una cara que pasa de largo por un pliegue no queda entre sus dos hojas;
//! 3. dos pliegues que caen en el mismo sitio y lado se anidan o se apilan, sin cruzarse;
//! 4. **separación**: más allá del nodo donde se bifurca el árbol, todo lo de una rama va
//!    encima de todo lo de la otra. Es lo que permite girar cada punta por su nodo sin arrastrar
//!    a las demás, como las páginas de un libro.
//!
//! La cuarta tiene un precio en papel. Si unas puntas rodean por completo a otra (o a un hueco),
//! el contacto que cierra el anillo tendría que abrazar a todas las demás, y alguna queda
//! atrapada: esas colocaciones son IMPOSIBLES y aquí se demuestra que lo son. Por eso
//! [`super::placement`] ofrece también colocaciones por el borde del papel.
//!
//! Las tres primeras son las condiciones de siempre de un plegado plano; la cuarta es la que
//! distingue una base útil de un papel aplastado que no se puede abrir.
//!
//! # Cómo
//!
//! Con un solucionador SAT. La 2 y la 4 son IGUALDADES entre variables: se funden antes de
//! empezar, y con eso desaparece casi todo el problema. La 1 (transitividad) son demasiadas
//! cláusulas para darlas de entrada: se añaden solo las que la solución propuesta incumple, y
//! se repite.
//!
//! El monte o valle de cada pliegue se LEE del orden: qué hoja quedó encima.

use super::folding::{cell_height, UnitCrease};
use super::{Folding, GridTree};
use crate::assignment::sat::{Lit, SatResult, SatSolver};
use crate::tree::NodeId;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Conflictos entre consultas a `keep_going`.
const CHUNK: u64 = 200;
/// Ciclos que se prohíben por vuelta y pila: bastan para avanzar sin inundar al solucionador.
const CYCLES_PER_STACK: usize = 2_000;

/// Por qué una colocación no da capas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LayerFailure {
    /// Demostrado: esta colocación no admite un plegado con las puntas separables.
    #[error("no admite un orden de capas con las puntas separadas")]
    Impossible,
    #[error("se agotó el tope de búsqueda de capas")]
    Budget,
    #[error("cancelado")]
    Cancelled,
}

/// El orden de capas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layers {
    /// Por triángulo plegado (ver [`Folding::cell_of`]), sus caras de abajo arriba.
    pub stacks: Vec<Vec<u32>>,
}

impl Layers {
    fn height(&self, cell: u32, face: u32) -> Option<usize> {
        self.stacks.get(cell as usize)?.iter().position(|&f| f == face)
    }

    /// Doblar hacia arriba un papel que mira hacia arriba es un valle.
    pub(super) fn is_mountain(&self, folding: &Folding, crease: &UnitCrease) -> bool {
        let [a, b] = crease.faces;
        let below = self.height(crease.cell, a) < self.height(crease.cell, b);
        below == folding.flipped[a as usize]
    }

    /// Comprueba las cuatro condiciones sobre las pilas terminadas. A propósito NO usa nada de
    /// la búsqueda: es el certificado.
    pub fn check(&self, tree: &GridTree, folding: &Folding) -> Result<(), String> {
        // 1. Cada pila tiene justo sus caras, y dos caras no cambian de orden entre pilas.
        let mut there: Vec<Vec<(u32, u32)>> = vec![Vec::new(); self.stacks.len()];
        for (t, &cell) in folding.cell_of.iter().enumerate() {
            there
                .get_mut(cell as usize)
                .ok_or("falta una pila")?
                .push((folding.face_of[t], folding.owner_of[t]));
        }
        let mut order: HashMap<(u32, u32), bool> = HashMap::new();
        let mut flaps: BTreeMap<(NodeId, NodeId, NodeId), bool> = BTreeMap::new();
        for (cell, (stack, faces)) in self.stacks.iter().zip(&there).enumerate() {
            let mut owners = vec![None; stack.len()];
            for &(face, owner) in faces {
                let h = self.height(cell as u32, face).ok_or("falta una cara en su pila")?;
                if owners[h].replace(owner).is_some() {
                    return Err("una cara cae dos veces en el mismo sitio".into());
                }
            }
            if owners.iter().any(Option::is_none) {
                return Err("sobra una cara en una pila".into());
            }
            let height = cell_height(cell as u32, folding.side);
            for (h, &above) in stack.iter().enumerate() {
                for (l, &below) in stack[..h].iter().enumerate() {
                    let key = (above.min(below), above.max(below));
                    if *order.entry(key).or_insert(above < below) != (above < below) {
                        return Err(format!("las caras {key:?} se atraviesan"));
                    }
                    // 4. Más allá de la bifurcación, una rama entera encima de la otra.
                    let (Some(a), Some(b)) = (owners[h], owners[l]) else { continue };
                    let Some((v, a, b)) = branches(tree, height, a, b) else { continue };
                    let key = (v, a.min(b), a.max(b));
                    if *flaps.entry(key).or_insert(a < b) != (a < b) {
                        return Err(format!("las ramas {key:?} quedan entrelazadas"));
                    }
                }
            }
        }
        no_cycles(&flaps)?;
        // 2 y 3, en cada lado plegado.
        for place in places(folding).values() {
            for (k, c) in place.creases.iter().enumerate() {
                let c = &folding.creases[*c];
                let leaves = |c: &UnitCrease| -> Result<(usize, usize), String> {
                    let h = c.faces.map(|f| self.height(c.cell, f));
                    match h {
                        [Some(a), Some(b)] => Ok((a.min(b), a.max(b))),
                        _ => Err("un pliegue sin sus hojas".into()),
                    }
                };
                let (low, high) = leaves(c)?;
                let inside = |h: usize| low < h && h < high;
                for &face in &place.flats {
                    let h = self.height(c.cell, face).ok_or("falta una cara que pasa de largo")?;
                    if inside(h) {
                        return Err(format!("la cara {face} atraviesa un pliegue"));
                    }
                }
                for d in place.creases[k + 1..].iter().map(|&d| &folding.creases[d]) {
                    if d.cell == c.cell {
                        let (l, h) = leaves(d)?;
                        if inside(l) != inside(h) {
                            return Err("dos pliegues se cruzan".into());
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// Las dos ramas distintas a las que pertenece el papel de las puntas `a` y `b` a esa altura
/// (el nodo donde se separan y el hijo de cada una), o `None` si aún van juntas.
fn branches(tree: &GridTree, height: i32, a: u32, b: u32) -> Option<(NodeId, NodeId, NodeId)> {
    if a == b {
        return None;
    }
    tree.split(a as usize, b as usize).filter(|&(v, _, _)| height >= 2 * tree.depth[v])
}

/// Las ramas de cada nodo se pueden ordenar: ninguna cadena «encima de» vuelve al principio.
fn no_cycles(flaps: &BTreeMap<(NodeId, NodeId, NodeId), bool>) -> Result<(), String> {
    let mut pending: Vec<(NodeId, NodeId, NodeId)> = flaps
        .iter()
        .map(|(&(v, a, b), &a_above)| if a_above { (v, a, b) } else { (v, b, a) })
        .collect();
    loop {
        // Se quita toda relación cuya rama de arriba ya no tiene a nadie encima.
        let covered: HashSet<(NodeId, NodeId)> = pending.iter().map(|&(v, _, b)| (v, b)).collect();
        let before = pending.len();
        pending.retain(|&(v, a, _)| covered.contains(&(v, a)));
        if pending.is_empty() {
            return Ok(());
        }
        if pending.len() == before {
            return Err("las ramas de un nodo no se pueden ordenar".into());
        }
    }
}

/// Lo que coincide en un lado de la figura plegada.
#[derive(Default)]
struct Place {
    creases: Vec<usize>,
    flats: Vec<u32>,
}

fn places(folding: &Folding) -> BTreeMap<[[i32; 2]; 2], Place> {
    let mut out: BTreeMap<_, Place> = BTreeMap::new();
    for (k, c) in folding.creases.iter().enumerate() {
        out.entry(c.folded).or_default().creases.push(k);
    }
    for &(face, at) in &folding.flats {
        // Donde no hay pliegues no hay nada que atravesar.
        if let Some(place) = out.get_mut(&at) {
            place.flats.push(face);
        }
    }
    out
}

/// Literal durante la fusión: `2·variable + negado`.
type Raw = u32;

/// Las variables y sus igualdades.
struct Variables {
    faces: usize,
    /// Variable de cada par de caras que se tapan (`a < b`), en una tabla `caras × caras`.
    pair: Vec<u32>,
    /// A qué literal equivale cada variable.
    same: Vec<Raw>,
}

impl Variables {
    fn fresh(&mut self) -> Raw {
        let v = self.same.len() as u32;
        self.same.push(2 * v);
        2 * v
    }

    /// El literal «`a` encima de `b`».
    fn above(&mut self, a: u32, b: u32) -> Raw {
        let slot = a.min(b) as usize * self.faces + a.max(b) as usize;
        if self.pair[slot] == u32::MAX {
            self.pair[slot] = self.fresh() / 2;
        }
        2 * self.pair[slot] + u32::from(a > b)
    }

    fn root(&mut self, lit: Raw) -> Raw {
        let up = self.same[(lit / 2) as usize];
        if up / 2 == lit / 2 {
            return lit;
        }
        let top = self.root(up);
        self.same[(lit / 2) as usize] = top;
        top ^ (lit & 1)
    }

    /// Exige `a == b`. `false` si es imposible.
    fn join(&mut self, a: Raw, b: Raw) -> bool {
        let (a, b) = (self.root(a), self.root(b));
        if a / 2 == b / 2 {
            return a == b;
        }
        // La de número menor manda, para que el resultado no dependa del orden.
        let (keep, drop) = if a / 2 < b / 2 { (a, b) } else { (b, a) };
        self.same[(drop / 2) as usize] = keep ^ (drop & 1);
        true
    }
}

/// Busca el orden de capas. Devuelve también los conflictos gastados. Con `twin` (la cara
/// reflejada de cada una), solo valen los que dan montes y valles simétricos: ver
/// [`super::symmetry`].
pub fn solve(
    tree: &GridTree,
    folding: &Folding,
    twin: Option<&[u32]>,
    max_conflicts: u64,
    keep_going: &mut dyn FnMut() -> bool,
) -> Result<(Layers, u64), (LayerFailure, u64)> {
    let faces = folding.faces();
    let mut vars = Variables { faces, pair: vec![u32::MAX; faces * faces], same: Vec::new() };
    let mut cells: Vec<Vec<(u32, u32)>> = Vec::new();
    for (t, &cell) in folding.cell_of.iter().enumerate() {
        if cells.len() <= cell as usize {
            cells.resize(cell as usize + 1, Vec::new());
        }
        cells[cell as usize].push((folding.face_of[t], folding.owner_of[t]));
    }
    let impossible = Err((LayerFailure::Impossible, 0));

    // 4. Separación: el orden de dos caras de ramas distintas ES el orden de sus ramas.
    let tips = tree.leaves.len();
    let splits: Vec<_> = (0..tips * tips).map(|k| tree.split(k / tips, k % tips)).collect();
    let mut flaps: BTreeMap<(NodeId, NodeId, NodeId), Raw> = BTreeMap::new();
    for &(v, a, b) in splits.iter().flatten() {
        flaps.entry((v, a.min(b), a.max(b))).or_insert_with(|| vars.fresh());
    }
    // Para cada dos puntas: desde qué altura van en ramas distintas y qué literal las ordena.
    let split_of: Vec<Option<(i32, Raw)>> = splits
        .iter()
        .map(|s| {
            s.map(|(v, a, b)| {
                (2 * tree.depth[v], flaps[&(v, a.min(b), a.max(b))] ^ u32::from(a > b))
            })
        })
        .collect();
    for (cell, faces) in cells.iter().enumerate() {
        let height = cell_height(cell as u32, folding.side);
        for (k, &(f, of)) in faces.iter().enumerate() {
            for &(g, og) in &faces[..k] {
                let Some((from, flap)) = split_of[of as usize * tips + og as usize] else {
                    continue;
                };
                if height < from {
                    continue;
                }
                let order = vars.above(f, g);
                if !vars.join(order, flap) {
                    return impossible;
                }
            }
        }
    }
    // Simetría: la pila se invierte al reflejarla.
    if let Some(twin) = twin {
        for faces in &cells {
            for (k, &(f, _)) in faces.iter().enumerate() {
                for &(g, _) in &faces[..k] {
                    let here = vars.above(f, g);
                    let there = vars.above(twin[g as usize], twin[f as usize]);
                    if !vars.join(here, there) {
                        return impossible;
                    }
                }
            }
        }
    }
    // 2. Una cara que pasa de largo queda al mismo lado de las dos hojas del pliegue.
    let mut crossings: Vec<[u32; 4]> = Vec::new();
    let mut seen = HashSet::new();
    for place in places(folding).values() {
        for (k, &c) in place.creases.iter().enumerate() {
            let c = &folding.creases[c];
            let [a, b] = c.faces;
            for &t in &place.flats {
                let (x, y) = (vars.above(a, t), vars.above(b, t));
                if !vars.join(x, y) {
                    return impossible;
                }
            }
            for d in place.creases[k + 1..].iter().map(|&d| &folding.creases[d]) {
                let key = [a, b, d.faces[0], d.faces[1]];
                if d.cell == c.cell && seen.insert(key) {
                    crossings.push(key);
                }
            }
        }
    }

    // Al solucionador solo llegan las variables que quedan tras fundir.
    let mut sat = Sat { solver: SatSolver::new(), of: HashMap::new() };
    // 3. Prohibido alternar hojas de dos pliegues: a, c, b, d de arriba abajo.
    for [a, b, c, d] in crossings {
        for (a, b) in [(a, b), (b, a)] {
            for (c, d) in [(c, d), (d, c)] {
                for [p, q, r, s] in [[a, c, b, d], [c, a, d, b]] {
                    let chain = [vars.above(p, q), vars.above(q, r), vars.above(r, s)];
                    sat.forbid(&mut vars, &chain);
                }
            }
        }
    }
    // Las ramas de un nodo tienen un orden: sin ciclos de tres.
    let known: Vec<_> = flaps.keys().copied().collect();
    for (k, &(v, a, b)) in known.iter().enumerate() {
        for &(_, _, c) in known[k + 1..].iter().take_while(|n| (n.0, n.1) == (v, a)) {
            if let Some(&bc) = flaps.get(&(v, b, c)) {
                let (ab, ac) = (flaps[&(v, a, b)], flaps[&(v, a, c)]);
                sat.forbid(&mut vars, &[ab, bc, ac ^ 1]);
                sat.forbid(&mut vars, &[ab ^ 1, bc ^ 1, ac]);
            }
        }
    }

    // 1. Transitividad, a medida que hace falta. Muchos triángulos seguidos tienen las mismas
    // caras: basta uno.
    let mut stacks: Vec<Vec<u32>> = cells
        .iter()
        .map(|c| {
            let mut s: Vec<u32> = c.iter().map(|&(f, _)| f).collect();
            s.sort_unstable();
            s
        })
        .collect();
    let mut distinct = stacks.clone();
    distinct.sort_unstable();
    distinct.dedup();
    loop {
        let left = max_conflicts.saturating_sub(sat.solver.conflicts());
        if left == 0 {
            return Err((LayerFailure::Budget, sat.solver.conflicts()));
        }
        if !keep_going() {
            return Err((LayerFailure::Cancelled, sat.solver.conflicts()));
        }
        match sat.solver.solve(&[], Some(left.min(CHUNK))) {
            SatResult::Unsat => return Err((LayerFailure::Impossible, sat.solver.conflicts())),
            SatResult::Undef => continue,
            SatResult::Sat => {}
        }
        let model = sat.solver.model();
        let mut chains = Vec::new();
        for stack in &distinct {
            cycles(stack, &mut |a, b| sat.value(&mut vars, &model, a, b), &mut chains);
        }
        if chains.is_empty() {
            for stack in &mut stacks {
                let n = stack.len();
                let mut sorted = vec![0; n];
                for &f in stack.iter() {
                    let below = stack
                        .iter()
                        .filter(|&&g| g != f && sat.value(&mut vars, &model, f, g))
                        .count();
                    sorted[below] = f;
                }
                *stack = sorted;
            }
            return Ok((Layers { stacks }, sat.solver.conflicts()));
        }
        for [a, b, c] in chains {
            let chain = [vars.above(a, b), vars.above(b, c), vars.above(c, a)];
            sat.forbid(&mut vars, &chain);
            sat.forbid(&mut vars, &chain.map(|l| l ^ 1));
        }
    }
}

struct Sat {
    solver: SatSolver,
    /// Variable del solucionador de cada variable fundida.
    of: HashMap<u32, usize>,
}

impl Sat {
    fn lit(&mut self, vars: &mut Variables, raw: Raw) -> Lit {
        let root = vars.root(raw);
        let v = *self.of.entry(root / 2).or_insert_with(|| self.solver.new_var(false));
        if root & 1 == 0 {
            Lit::pos(v)
        } else {
            Lit::neg(v)
        }
    }

    /// No pueden cumplirse todos a la vez.
    fn forbid(&mut self, vars: &mut Variables, all: &[Raw; 3]) {
        let clause = all.map(|l| !self.lit(vars, l));
        self.solver.add_clause(&clause);
    }

    /// ¿Queda `a` encima de `b`? Lo que ninguna cláusula menciona vale «no»: es libre.
    fn value(&self, vars: &mut Variables, model: &[bool], a: u32, b: u32) -> bool {
        let raw = vars.above(a, b);
        let root = vars.root(raw);
        let on = self.of.get(&(root / 2)).and_then(|&v| model.get(v)).copied().unwrap_or(false);
        on != (root & 1 == 1)
    }
}

/// Añade a `out` ciclos `a > b > c > a` de una pila; ninguno si ya es un orden total.
fn cycles(stack: &[u32], above: &mut dyn FnMut(u32, u32) -> bool, out: &mut Vec<[u32; 3]>) {
    let n = stack.len();
    let mut wins = vec![false; n * n];
    let mut score = vec![0usize; n];
    for i in 0..n {
        for j in 0..i {
            let up = above(stack[i], stack[j]);
            (wins[i * n + j], wins[j * n + i]) = (up, !up);
            score[if up { i } else { j }] += 1;
        }
    }
    let mut taken = vec![false; n];
    if score.iter().all(|&s| !std::mem::replace(&mut taken[s], true)) {
        return;
    }
    let start = out.len();
    for i in 0..n {
        for j in (i + 1)..n {
            for k in (i + 1)..n {
                // `i` es el menor de los tres: cada ciclo sale una vez.
                if k != j && wins[i * n + j] && wins[j * n + k] && wins[k * n + i] {
                    out.push([stack[i], stack[j], stack[k]]);
                    if out.len() - start >= CYCLES_PER_STACK {
                        return;
                    }
                }
            }
        }
    }
}
