//! Operaciones de alto nivel sobre el boceto de árbol: ramas, copias, simetría y encaje.
//!
//! `tree_sketch` tiene los gestos elementales (crecer, unir, mover, borrar una punta). Aquí
//! están los que ahorran trabajo al dibujar una figura: duplicar una pata, reflejarla al
//! otro lado, repetirla en círculo, copiarla a otro nodo, fijar una longitud exacta.
//!
//! # El cuerpo y las ramas
//!
//! El nodo 0 es el CUERPO: la raíz desde la que se entiende el muñeco. La RAMA de un nodo es
//! él y todo lo que cuelga de él alejándose del cuerpo. Es una regla visible (el cuerpo se
//! pinta distinto y se puede cambiar con [`TreeSketch::set_body`]) en vez de una heurística
//! que cambie de opinión mientras se dibuja.
//!
//! Módulo PURO. Toda operación o se aplica entera o no toca el boceto.

use crate::tree_sketch::{SketchEdge, SketchError, TreeSketch};
use nalgebra::{Point2, Vector2};
use std::f64::consts::{PI, TAU};

/// El nodo del cuerpo.
pub const BODY: usize = 0;
/// Dos puntos más cerca que esto (en unidades del árbol) son el mismo sitio.
pub const SAME_PLACE: f64 = 1e-6;
/// Paso de ángulo al dibujar con encaje.
pub const ANGLE_STEP: f64 = PI / 12.0;
/// Ángulo mínimo entre una copia y los huesos que ya salen del mismo nodo.
const MIN_COPY_GAP: f64 = PI / 12.0 - 1e-9;

/// Por qué una operación de rama no se aplica. El texto se enseña tal cual.
#[derive(Debug, Clone, PartialEq)]
pub enum OpError {
    Sketch(SketchError),
    /// La operación necesita una rama y el cuerpo no lo es.
    BodyIsNotABranch,
    /// En el sitio de la copia ya hay un nodo.
    Occupied,
    /// No queda hueco alrededor del nodo para otra copia.
    NoRoom,
    InvalidLength(f64),
    /// Repetir necesita al menos dos en total.
    TooFewCopies,
    /// El cuerpo une varias ramas: borrarlo dejaría trozos sueltos.
    BodyHoldsBranches,
    /// Se pidió una pareja en un nodo que no tiene otro igual enfrente.
    NoTwin,
    /// Una rama no puede colgar de sí misma.
    IntoItself,
}

impl std::fmt::Display for OpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpError::Sketch(e) => write!(f, "{e}"),
            OpError::BodyIsNotABranch => {
                write!(f, "elige una punta o una rama: el cuerpo no se puede copiar")
            }
            OpError::Occupied => write!(f, "ya hay una rama en ese sitio"),
            OpError::NoRoom => write!(f, "no queda hueco alrededor de ese nodo para otra copia"),
            OpError::InvalidLength(l) => write!(f, "la longitud debe ser mayor que cero ({l})"),
            OpError::TooFewCopies => write!(f, "para repetir hacen falta al menos 2 en total"),
            OpError::NoTwin => write!(f, "ese nodo no tiene pareja al otro lado"),
            OpError::IntoItself => write!(f, "una rama no puede colgar de sí misma"),
            OpError::BodyHoldsBranches => {
                write!(f, "el cuerpo une varias ramas: bórralas antes o elige otro cuerpo")
            }
        }
    }
}

impl std::error::Error for OpError {}

impl From<SketchError> for OpError {
    fn from(e: SketchError) -> Self {
        OpError::Sketch(e)
    }
}

/// Dirección en la que se refleja una rama, respecto a la recta que pasa por su nodo de unión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mirror {
    /// Izquierda ↔ derecha.
    LeftRight,
    /// Arriba ↔ abajo.
    UpDown,
}

impl Mirror {
    fn apply(self, v: Vector2<f64>) -> Vector2<f64> {
        match self {
            Mirror::LeftRight => Vector2::new(-v.x, v.y),
            Mirror::UpDown => Vector2::new(v.x, -v.y),
        }
    }
}

/// Una rama copiada: posiciones relativas al nodo de unión y, por nodo, su padre dentro de
/// la rama (`None` = cuelga del nodo de unión). Los padres van siempre antes que sus hijos.
#[derive(Debug, Clone, PartialEq)]
pub struct BranchClip {
    nodes: Vec<(Vector2<f64>, Option<usize>)>,
}

impl BranchClip {
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    fn map(&self, f: impl Fn(Vector2<f64>) -> Vector2<f64>) -> BranchClip {
        BranchClip { nodes: self.nodes.iter().map(|(v, p)| (f(*v), *p)).collect() }
    }

    fn rotated(&self, angle: f64) -> BranchClip {
        let r = nalgebra::Rotation2::new(angle);
        self.map(|v| r * v)
    }
}

/// Distancia entre dos direcciones, en [0, π].
fn angle_between(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(TAU);
    d.min(TAU - d)
}

fn direction(v: Vector2<f64>) -> f64 {
    v.y.atan2(v.x)
}

fn near(a: Point2<f64>, b: Point2<f64>) -> bool {
    (a - b).norm() <= SAME_PLACE
}

impl TreeSketch {
    fn neighbours(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        self.edges.iter().filter_map(move |e| {
            if e.a == i {
                Some(e.b)
            } else if e.b == i {
                Some(e.a)
            } else {
                None
            }
        })
    }

    /// Padre de cada nodo camino del cuerpo. Un trozo suelto toma como raíz su nodo menor.
    fn parents(&self) -> Vec<Option<usize>> {
        let n = self.nodes.len();
        let (mut parent, mut seen) = (vec![None; n], vec![false; n]);
        for root in 0..n {
            if seen[root] {
                continue;
            }
            seen[root] = true;
            let mut stack = vec![root];
            while let Some(i) = stack.pop() {
                for j in self.neighbours(i) {
                    if !seen[j] {
                        seen[j] = true;
                        parent[j] = Some(i);
                        stack.push(j);
                    }
                }
            }
        }
        parent
    }

    /// Nodo del que cuelga `i`; `None` para el cuerpo.
    pub fn parent(&self, i: usize) -> Option<usize> {
        self.parents().get(i).copied().flatten()
    }

    /// El extremo de un hueso que queda más lejos del cuerpo: el que lo «posee».
    pub fn bone_child(&self, bone: usize) -> Option<usize> {
        let e = self.edges.get(bone)?;
        Some(if self.parent(e.a) == Some(e.b) { e.a } else { e.b })
    }

    /// El hueso que une `i` con su padre.
    pub fn bone_of(&self, i: usize) -> Option<usize> {
        self.edge_between(i, self.parent(i)?)
    }

    /// `i` y todo lo que cuelga de él, con los padres antes que los hijos.
    pub fn branch(&self, i: usize) -> Vec<usize> {
        if i >= self.nodes.len() {
            return Vec::new();
        }
        let parents = self.parents();
        let mut out = vec![i];
        let mut k = 0;
        while k < out.len() {
            let at = out[k];
            out.extend((0..self.nodes.len()).filter(|&j| parents[j] == Some(at)));
            k += 1;
        }
        out
    }

    /// Convierte `i` en el cuerpo. No mueve nada: solo cambia desde dónde se cuentan las
    /// ramas. Los índices `0` e `i` se intercambian.
    pub fn set_body(&mut self, i: usize) -> Result<(), OpError> {
        if i >= self.nodes.len() {
            return Err(SketchError::UnknownNode(i).into());
        }
        self.nodes.swap(BODY, i);
        self.names.swap(BODY, i);
        for e in &mut self.edges {
            for end in [&mut e.a, &mut e.b] {
                *end = match *end {
                    n if n == i => BODY,
                    BODY => i,
                    n => n,
                };
            }
        }
        self.renumber_ridges(|n| {
            Some(match n {
                n if n == i => BODY,
                BODY => i,
                n => n,
            })
        });
        Ok(())
    }

    /// Copia la rama de `i` (con el hueso que la une a su padre).
    pub fn copy_branch(&self, i: usize) -> Result<BranchClip, OpError> {
        if i >= self.nodes.len() {
            return Err(SketchError::UnknownNode(i).into());
        }
        let anchor = self.parent(i).ok_or(OpError::BodyIsNotABranch)?;
        let (ids, parents) = (self.branch(i), self.parents());
        let origin = self.nodes[anchor];
        let nodes = ids
            .iter()
            .map(|&n| {
                let up = parents[n].and_then(|p| ids.iter().position(|&m| m == p));
                (self.nodes[n] - origin, up)
            })
            .collect();
        Ok(BranchClip { nodes })
    }

    /// Cuelga `clip` de `at` tal cual. Devuelve el primer nodo nuevo.
    fn attach(&mut self, at: usize, clip: &BranchClip) -> Result<usize, OpError> {
        let origin = *self.nodes.get(at).ok_or(SketchError::UnknownNode(at))?;
        let clash = |v: &Vector2<f64>| self.nodes.iter().any(|&q| near(q, origin + v));
        if clip.nodes.iter().any(|(v, _)| clash(v)) {
            return Err(OpError::Occupied);
        }
        let base = self.nodes.len();
        for (k, (v, up)) in clip.nodes.iter().enumerate() {
            self.add_node(origin + v);
            self.edges.push(SketchEdge { a: up.map_or(at, |p| base + p), b: base + k });
        }
        Ok(base)
    }

    /// Cuelga `clip` de `at` girado lo MÍNIMO para no pisar los huesos que ya salen de ahí.
    /// `skip_zero`: aunque su sitio original esté libre, buscar otro (duplicar).
    fn attach_nearby(
        &mut self,
        at: usize,
        clip: &BranchClip,
        skip_zero: bool,
    ) -> Result<usize, OpError> {
        let origin = *self.nodes.get(at).ok_or(SketchError::UnknownNode(at))?;
        let Some((first, _)) = clip.nodes.first() else { return Err(OpError::NoRoom) };
        let taken: Vec<f64> =
            self.neighbours(at).map(|n| direction(self.nodes[n] - origin)).collect();
        let start = direction(*first);
        let half_turn = (PI / ANGLE_STEP).round() as i32;
        // Primero 30°, 60°… y luego los pasos de 15° intermedios: una copia a 30° se ve
        // mejor que pegada, pero si hay poco sitio 15° sigue siendo legible.
        let evens = (0..=half_turn).filter(|k| k % 2 == 0);
        let odds = (0..=half_turn).filter(|k| k % 2 != 0);
        for k in evens.chain(odds) {
            if k == 0 && skip_zero {
                continue;
            }
            for sign in [-1.0, 1.0] {
                let turn = sign * f64::from(k) * ANGLE_STEP;
                if taken.iter().all(|&t| angle_between(t, start + turn) >= MIN_COPY_GAP) {
                    if let Ok(new) = self.attach(at, &clip.rotated(turn)) {
                        return Ok(new);
                    }
                }
            }
        }
        Err(OpError::NoRoom)
    }

    /// Pega una rama copiada en otro nodo, girándola si su sitio está ocupado.
    pub fn paste_branch(&mut self, at: usize, clip: &BranchClip) -> Result<usize, OpError> {
        self.attach_nearby(at, clip, false)
    }

    /// Duplica la rama de `i` junto a la original, en el primer hueco libre.
    pub fn duplicate_branch(&mut self, i: usize) -> Result<usize, OpError> {
        let clip = self.copy_branch(i)?;
        let at = self.parent(i).ok_or(OpError::BodyIsNotABranch)?;
        self.attach_nearby(at, &clip, true)
    }

    /// Refleja la rama de `i` al otro lado de su nodo de unión.
    pub fn mirror_branch(&mut self, i: usize, mirror: Mirror) -> Result<usize, OpError> {
        let clip = self.copy_branch(i)?.map(|v| mirror.apply(v));
        let at = self.parent(i).ok_or(OpError::BodyIsNotABranch)?;
        self.attach(at, &clip)
    }

    /// Reparte `total` copias de la rama de `i` (contando la original) en una vuelta entera.
    pub fn repeat_around(&mut self, i: usize, total: usize) -> Result<Vec<usize>, OpError> {
        if total < 2 {
            return Err(OpError::TooFewCopies);
        }
        let clip = self.copy_branch(i)?;
        let at = self.parent(i).ok_or(OpError::BodyIsNotABranch)?;
        let mut next = self.clone();
        let made = (1..total)
            .map(|k| next.attach(at, &clip.rotated(TAU * k as f64 / total as f64)))
            .collect::<Result<Vec<_>, _>>()?;
        *self = next;
        Ok(made)
    }

    /// Fija la longitud de un hueso moviendo la rama ENTERA que cuelga de él, sin deformarla.
    pub fn set_bone_length(&mut self, bone: usize, length: f64) -> Result<(), OpError> {
        if !length.is_finite() || length <= SAME_PLACE {
            return Err(OpError::InvalidLength(length));
        }
        let child = self.bone_child(bone).ok_or(OpError::InvalidLength(length))?;
        let anchor = self.parent(child).ok_or(OpError::BodyIsNotABranch)?;
        let v = self.nodes[child] - self.nodes[anchor];
        let unit = v.try_normalize(SAME_PLACE).unwrap_or_else(Vector2::x);
        let shift = unit * length - v;
        for n in self.branch(child) {
            self.nodes[n] += shift;
        }
        Ok(())
    }

    /// Mete una articulación en un hueso, a la fracción `t` de su recorrido. Devuelve el nodo.
    pub fn split_bone(&mut self, bone: usize, t: f64) -> Result<usize, OpError> {
        let e = *self.edges.get(bone).ok_or(OpError::InvalidLength(0.0))?;
        let (a, b) = (self.nodes[e.a], self.nodes[e.b]);
        let p = a + (b - a) * t;
        if near(p, a) || near(p, b) {
            return Err(OpError::Occupied);
        }
        let new = self.add_node(p);
        self.edges[bone].b = new;
        self.edges.push(SketchEdge { a: new, b: e.b });
        self.split_ridges([e.a, e.b], new, t);
        Ok(new)
    }

    /// Borra nodos SIN dejar trozos sueltos: una punta se quita, una articulación de paso se
    /// quita uniendo sus dos vecinos, y una unión de tres o más se lleva su rama entera.
    /// Devuelve cuántos nodos se han ido.
    pub fn delete_nodes(&mut self, picked: &[usize]) -> Result<usize, OpError> {
        let before = self.nodes.len();
        let picked: Vec<usize> = (0..before).filter(|i| picked.contains(i)).collect();
        if picked.len() == before {
            *self = TreeSketch::new();
            return Ok(before);
        }
        if picked.contains(&BODY) && self.degree(BODY) >= 3 {
            return Err(OpError::BodyHoldsBranches);
        }
        let mut next = self.clone();
        // `alive[k]` = índice original del nodo que hoy ocupa el sitio `k`.
        let mut alive: Vec<usize> = (0..before).collect();
        let mut doomed: Vec<usize> = picked
            .iter()
            .filter(|&&i| i != BODY && self.degree(i) >= 3)
            .flat_map(|&i| self.branch(i))
            .collect();
        doomed.extend(&picked);
        doomed.sort_unstable();
        doomed.dedup();
        while !doomed.is_empty() {
            let place = |orig: usize, alive: &[usize]| alive.iter().position(|&o| o == orig);
            // Las puntas primero: al irse, lo que las sujetaba pasa a ser punta.
            let k = doomed
                .iter()
                .position(|&o| place(o, &alive).is_some_and(|i| next.degree(i) <= 1))
                .unwrap_or(0);
            let i = place(doomed.remove(k), &alive).expect("sigue vivo hasta que se borra");
            let around: Vec<usize> = next.neighbours(i).collect();
            next.edges.retain(|e| e.a != i && e.b != i);
            if let [a, b] = around[..] {
                next.edges.push(SketchEdge { a, b });
            }
            next.remove_node(i)?;
            alive.remove(i);
        }
        *self = next;
        Ok(before - self.nodes.len())
    }

    // -- simetría izquierda ↔ derecha respecto al cuerpo ----------------------

    /// Abscisa del eje de simetría: la vertical que pasa por el cuerpo.
    pub fn axis_x(&self) -> f64 {
        self.nodes.first().map_or(0.0, |p| p.x)
    }

    /// `p` visto al otro lado del eje.
    pub fn reflected(&self, p: Point2<f64>) -> Point2<f64> {
        Point2::new(2.0 * self.axis_x() - p.x, p.y)
    }

    pub fn on_axis(&self, i: usize) -> bool {
        self.nodes.get(i).is_some_and(|p| (p.x - self.axis_x()).abs() <= SAME_PLACE)
    }

    /// La pareja de `i` al otro lado: él mismo si está en el eje, `None` si no tiene.
    pub fn twin(&self, i: usize) -> Option<usize> {
        if self.on_axis(i) {
            return Some(i);
        }
        let p = self.reflected(*self.nodes.get(i)?);
        self.nodes.iter().position(|&q| near(p, q))
    }

    /// Copia la rama de `i` al otro lado del eje si allí no está ya. `false` = no hacía
    /// falta o no hay de dónde colgarla.
    pub fn complete_twin(&mut self, i: usize) -> bool {
        if self.twin(i).is_some() {
            return false;
        }
        let Some(at) = self.parent(i).and_then(|p| self.twin(p)) else { return false };
        let Ok(clip) = self.copy_branch(i) else { return false };
        self.attach(at, &clip.map(|v| Mirror::LeftRight.apply(v))).is_ok()
    }

    /// Completa TODA la figura: cada rama sin pareja se copia al otro lado. Devuelve cuántas.
    pub fn complete_symmetry(&mut self) -> usize {
        let order = self.branch(BODY);
        order.into_iter().filter(|&i| self.complete_twin(i)).count()
    }
}

/// Encaje al dibujar: ángulos de 15° y longitudes múltiplo de `step` desde `from`. La
/// longitud nunca baja de un paso, así que nunca sale un hueso nulo.
pub fn snap_polar(from: Point2<f64>, p: Point2<f64>, step: f64) -> Point2<f64> {
    let v = p - from;
    let length = ((v.norm() / step).round() * step).max(step);
    let angle = (direction(v) / ANGLE_STEP).round() * ANGLE_STEP;
    from + Vector2::new(angle.cos(), angle.sin()) * length
}

/// Encaje a la cuadrícula, para mover uniones.
pub fn snap_grid(p: Point2<f64>, step: f64) -> Point2<f64> {
    Point2::new((p.x / step).round() * step, (p.y / step).round() * step)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree_sketch::SketchStatus;

    fn p(x: f64, y: f64) -> Point2<f64> {
        Point2::new(x, y)
    }

    /// Cuerpo con cabeza arriba y una pata a la derecha de dos tramos.
    fn figure() -> TreeSketch {
        let mut s = TreeSketch::new();
        s.add_node(p(0.0, 0.0));
        s.grow_from(0, p(0.0, 3.0)).unwrap(); // 1 cabeza
        let knee = s.grow_from(0, p(2.0, 0.0)).unwrap(); // 2 rodilla
        s.grow_from(knee, p(2.0, -1.0)).unwrap(); // 3 pie
        s
    }

    fn lengths(s: &TreeSketch) -> Vec<i64> {
        let mut l: Vec<i64> = (0..s.edges().len())
            .map(|i| (s.edge_length(i).unwrap() * 1e6).round() as i64)
            .collect();
        l.sort_unstable();
        l
    }

    fn is_tree(s: &TreeSketch) {
        assert!(matches!(s.status(), SketchStatus::Ready { .. }), "{:?}", s.status());
    }

    #[test]
    fn a_branch_is_everything_that_hangs_away_from_the_body() {
        let s = figure();
        assert_eq!(s.branch(2), vec![2, 3]);
        assert_eq!(s.branch(1), vec![1]);
        assert_eq!(s.branch(BODY).len(), 4);
        assert_eq!((s.parent(3), s.parent(BODY)), (Some(2), None));
    }

    #[test]
    fn duplicating_keeps_the_lengths_and_never_lands_on_another_bone() {
        let mut s = figure();
        let new = s.duplicate_branch(2).unwrap();
        is_tree(&s);
        assert_eq!(s.nodes().len(), 6);
        assert_eq!(lengths(&s), vec![1_000_000, 1_000_000, 2_000_000, 2_000_000, 3_000_000]);
        assert_eq!(s.parent(new), Some(BODY), "cuelga del mismo sitio");
        for a in s.neighbours(BODY) {
            for b in s.neighbours(BODY).filter(|&b| b != a) {
                let gap = angle_between(direction(s.nodes[a].coords), direction(s.nodes[b].coords));
                assert!(gap >= MIN_COPY_GAP, "copia encima de otra: {gap}");
            }
        }
    }

    #[test]
    fn duplicating_until_it_is_full_says_so_and_leaves_the_sketch_alone() {
        let mut s = TreeSketch::new();
        s.add_node(p(0.0, 0.0));
        s.grow_from(0, p(1.0, 0.0)).unwrap();
        for _ in 1..24 {
            s.duplicate_branch(1).unwrap();
        }
        let full = s.clone();
        assert_eq!(s.duplicate_branch(1), Err(OpError::NoRoom));
        assert_eq!(s, full);
    }

    #[test]
    fn mirroring_puts_the_branch_on_the_other_side_once() {
        let mut s = figure();
        let new = s.mirror_branch(2, Mirror::LeftRight).unwrap();
        assert_eq!(s.nodes()[new], p(-2.0, 0.0));
        assert_eq!(s.nodes()[new + 1], p(-2.0, -1.0));
        is_tree(&s);
        assert_eq!(s.mirror_branch(2, Mirror::LeftRight), Err(OpError::Occupied));
        assert_eq!(s.mirror_branch(BODY, Mirror::UpDown), Err(OpError::BodyIsNotABranch));
    }

    #[test]
    fn repeating_around_spreads_the_copies_evenly_or_does_nothing() {
        let mut s = TreeSketch::new();
        s.add_node(p(1.0, 1.0));
        s.grow_from(0, p(3.0, 1.0)).unwrap();
        assert_eq!(s.repeat_around(1, 5).unwrap().len(), 4);
        assert_eq!(s.degree(BODY), 5);
        assert!(lengths(&s).iter().all(|&l| l == 2_000_000));
        // Otra vuelta de 5 cae encima de lo que ya hay: ni una copia a medias.
        let before = s.clone();
        assert_eq!(s.repeat_around(1, 5), Err(OpError::Occupied));
        assert_eq!(s, before);
        assert_eq!(s.repeat_around(1, 1), Err(OpError::TooFewCopies));
    }

    #[test]
    fn a_copied_leg_can_be_pasted_on_another_node() {
        let mut s = figure();
        let clip = s.copy_branch(2).unwrap();
        let new = s.paste_branch(1, &clip).unwrap();
        assert_eq!(s.nodes()[new], p(2.0, 3.0), "misma orientación si el sitio está libre");
        // En el nodo original el sitio está ocupado: se gira.
        let turned = s.paste_branch(BODY, &clip).unwrap();
        assert_ne!(s.nodes()[turned], p(2.0, 0.0));
        is_tree(&s);
    }

    #[test]
    fn setting_a_length_moves_the_whole_branch_without_bending_it() {
        let mut s = figure();
        let bone = s.bone_of(2).unwrap();
        s.set_bone_length(bone, 5.0).unwrap();
        assert_eq!(s.nodes()[2], p(5.0, 0.0));
        assert_eq!(s.nodes()[3], p(5.0, -1.0), "el pie acompaña a la rodilla");
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(s.set_bone_length(bone, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn splitting_a_bone_keeps_its_total_length() {
        let mut s = figure();
        let new = s.split_bone(s.bone_of(1).unwrap(), 0.25).unwrap();
        is_tree(&s);
        assert_eq!(s.degree(new), 2);
        assert_eq!(lengths(&s).iter().sum::<i64>(), 6_000_000);
        assert!(s.split_bone(0, 0.0).is_err());
    }

    #[test]
    fn deleting_never_leaves_loose_pieces() {
        // Articulación de paso: los vecinos se unen.
        let mut s = figure();
        assert_eq!(s.delete_nodes(&[2]), Ok(1));
        is_tree(&s);
        assert_eq!(s.nodes().len(), 3);

        // Unión de tres: se lleva su rama.
        let mut s = figure();
        s.grow_from(2, p(3.0, 1.0)).unwrap();
        assert_eq!(s.delete_nodes(&[2]), Ok(3));
        assert_eq!(s.nodes(), &[p(0.0, 0.0), p(0.0, 3.0)]);

        // Varios a la vez, en cualquier orden.
        let mut s = figure();
        assert_eq!(s.delete_nodes(&[3, 2]), Ok(2));
        is_tree(&s);

        // El cuerpo con tres ramas no; todo seleccionado, sí.
        let mut s = figure();
        s.grow_from(BODY, p(-2.0, 0.0)).unwrap();
        assert_eq!(s.delete_nodes(&[BODY]), Err(OpError::BodyHoldsBranches));
        assert_eq!(s.delete_nodes(&[0, 1, 2, 3, 4]), Ok(5));
        assert!(s.is_empty());
    }

    #[test]
    fn changing_the_body_moves_nothing_and_keeps_every_bone() {
        let mut s = figure();
        let before = lengths(&s);
        s.set_body(2).unwrap();
        assert_eq!(s.nodes()[BODY], p(2.0, 0.0));
        assert_eq!(lengths(&s), before);
        assert_eq!(s.branch(BODY).len(), 4);
        is_tree(&s);
    }

    #[test]
    fn symmetry_completes_only_what_is_missing() {
        let mut s = figure();
        assert_eq!(s.twin(1), Some(1), "la cabeza está en el eje");
        assert_eq!(s.twin(2), None);
        assert_eq!(s.complete_symmetry(), 1, "la pata entera cuenta como una");
        assert_eq!(s.nodes().len(), 6);
        assert!((0..6).all(|i| s.twin(i).is_some()));
        assert_eq!(s.complete_symmetry(), 0, "repetirlo no añade nada");
        is_tree(&s);
    }

    #[test]
    fn snapping_gives_whole_lengths_at_any_angle() {
        let q = snap_polar(p(0.0, 0.0), p(2.1, 1.3), 1.0);
        assert!((q.coords.norm() - 2.0).abs() < 1e-12);
        assert!((direction(q.coords) - PI / 6.0).abs() < 1e-12);
        // Pegado al origen: un paso, nunca cero.
        assert!((snap_polar(p(0.0, 0.0), p(0.0, 0.0), 0.5).coords.norm() - 0.5).abs() < 1e-12);
        assert_eq!(snap_grid(p(0.7, -0.2), 0.5), p(0.5, 0.0));
    }

    #[test]
    fn the_file_round_trips_and_rejects_a_broken_tree() {
        let s = figure();
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<TreeSketch>(&json).unwrap(), s);
        for bad in [
            r#"{"nodes":[[0,0],[1,0]],"bones":[[0,7]]}"#,
            r#"{"nodes":[[0,0],[1,0],[1,1]],"bones":[[0,1],[1,2],[2,0]]}"#,
        ] {
            assert!(serde_json::from_str::<TreeSketch>(bad).is_err(), "{bad}");
        }
    }
}
