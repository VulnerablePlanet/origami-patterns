//! Retocar el árbol nombrando sus partes, sin coordenadas: para quien lo describe con palabras.
//!
//! Con el ratón el sitio de un hueso lo pone el usuario; aquí hay que buscarlo. Con `symmetric`,
//! lo que se hace a un lado se hace en su pareja, como en la pestaña Árbol.
//!
//! Como en `tree_ops`: o se aplica entero o no toca el boceto.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use nalgebra::{Point2, Rotation2, Vector2};

use crate::tree_ops::{OpError, BODY, SAME_PLACE};
use crate::tree_parts::BODY_NAME;
use crate::tree_sketch::{Rings, SketchEdge, SketchError, TreeSketch};

/// Direcciones que se prueban para un hueso nuevo, repartidas en la vuelta entera.
const DIRECTIONS: usize = 72;
/// Lo separado que basta que quede un hueso, en tanto por uno de su longitud: más no lo mejora.
const ROOMY: f64 = 0.5;

/// El nombre de uno de los dos de una pareja, según el lado del eje.
pub(crate) fn sided(name: &str, x: f64) -> String {
    format!("{name} ({})", if x < 0.0 { "left" } else { "right" })
}

fn direction(angle: f64) -> Vector2<f64> {
    Vector2::new(angle.cos(), angle.sin())
}

fn to_segment(p: Point2<f64>, a: Point2<f64>, b: Point2<f64>) -> f64 {
    let v = b - a;
    let t = ((p - a).dot(&v) / v.norm_squared().max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
    (a + v * t - p).norm()
}

fn cross(a: Point2<f64>, b: Point2<f64>, c: Point2<f64>, d: Point2<f64>) -> bool {
    let side = |p: Point2<f64>, q: Point2<f64>, r: Point2<f64>| (q - p).perp(&(r - p));
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

impl TreeSketch {
    /// El nombre guardado de un nodo; vacío si no tiene.
    pub fn name(&self, i: usize) -> &str {
        self.names.get(i).map_or("", String::as_str)
    }

    pub fn set_name(&mut self, i: usize, name: impl Into<String>) {
        if let Some(slot) = self.names.get_mut(i) {
            *slot = name.into();
        }
    }

    /// Con qué nombre referirse a un nodo SIN ambigüedad: el suyo si nadie más lo lleva; si no,
    /// su número (`#7`).
    pub fn handle(&self, i: usize) -> String {
        let name = self.name(i);
        let shared = self.names.iter().enumerate().any(|(k, n)| k != i && n == name);
        let taken = i != BODY && name == BODY_NAME;
        match (name.is_empty(), i) {
            (true, BODY) => BODY_NAME.to_string(),
            (false, _) if !shared && !taken => name.to_string(),
            _ => format!("#{i}"),
        }
    }

    /// El nodo con ese [`handle`](Self::handle). `body` es siempre el cuerpo.
    pub fn find(&self, handle: &str) -> Option<usize> {
        if handle == BODY_NAME && !self.is_empty() {
            return Some(BODY);
        }
        (0..self.nodes.len()).find(|&i| self.handle(i) == handle)
    }

    /// La pareja de `i` al otro lado, si es otro nodo.
    pub fn other_side(&self, i: usize) -> Option<usize> {
        self.twin(i).filter(|&t| t != i)
    }

    /// Lo holgado que queda un hueso de `at` a `p` entre lo que ya hay, en unidades del árbol.
    /// Cero si cruza algo. `ignored`: nodos que se van a mover.
    fn room(&self, at: usize, p: Point2<f64>, ignored: &[usize]) -> f64 {
        let origin = self.nodes[at];
        let mut room = f64::INFINITY;
        for (i, &q) in self.nodes.iter().enumerate() {
            if i != at && !ignored.contains(&i) {
                room = room.min(to_segment(q, origin, p));
            }
        }
        for e in &self.edges {
            if ignored.contains(&e.a) || ignored.contains(&e.b) {
                continue;
            }
            let (a, b) = (self.nodes[e.a], self.nodes[e.b]);
            if e.a != at && e.b != at && cross(origin, p, a, b) {
                return 0.0;
            }
            room = room.min(to_segment(p, a, b));
        }
        room
    }

    /// Hacia dónde sacar un hueso de `at`. `half` = solo a la derecha del eje, con su reflejo.
    fn free_direction(&self, at: usize, length: f64, half: bool) -> Option<f64> {
        let origin = self.nodes[at];
        let away = self.parent(at).map(|p| origin - self.nodes[p]);
        let away = away.and_then(|v| v.try_normalize(SAME_PLACE));
        let score = |angle: f64| {
            let p = origin + direction(angle) * length;
            let mut room = self.room(at, p, &[]);
            if half {
                room = room.min(2.0 * (p.x - self.axis_x()));
            }
            let outward = away.map_or(0.0, |v| v.dot(&direction(angle)));
            (room > 0.05 * length).then(|| room.min(ROOMY * length) / length + 0.05 * outward)
        };
        (0..DIRECTIONS)
            .map(|k| TAU * k as f64 / DIRECTIONS as f64)
            .filter_map(|angle| Some((angle, score(angle)?)))
            .fold(None, |best: Option<(f64, f64)>, now| match best {
                Some(b) if b.1 >= now.1 - 1e-9 => Some(b),
                _ => Some(now),
            })
            .map(|(angle, _)| angle)
    }

    /// Saca un hueso nuevo de `at`, donde quepa. Con `symmetric`, uno por lado: si `at` tiene
    /// pareja, o si se pide `pair` y está en el eje. Devuelve los nodos nuevos.
    pub fn grow_part(
        &mut self,
        name: &str,
        at: usize,
        length: f64,
        pair: bool,
        symmetric: bool,
    ) -> Result<Vec<usize>, OpError> {
        if at >= self.nodes.len() {
            return Err(SketchError::UnknownNode(at).into());
        }
        if !length.is_finite() || length <= SAME_PLACE {
            return Err(OpError::InvalidLength(length));
        }
        let origin = self.nodes[at];
        let twin = self.other_side(at).filter(|_| symmetric || pair);
        let both = twin.is_some() || (pair && self.on_axis(at));
        if pair && !both {
            return Err(OpError::NoTwin);
        }
        // Uno suelto en el eje sigue por el eje si cabe: así la figura no pierde la simetría.
        let straight = [FRAC_PI_2, -FRAC_PI_2].into_iter().find(|&a| {
            let p = origin + direction(a) * length;
            self.room(at, p, &[]) > 0.05 * length
        });
        let angle = match straight.filter(|_| !both && self.on_axis(at)) {
            Some(angle) => angle,
            None => {
                self.free_direction(at, length, both && twin.is_none()).ok_or(OpError::NoRoom)?
            }
        };
        let p = origin + direction(angle) * length;
        let mut next = self.clone();
        let first = next.grow_from(at, p)?;
        let mut made = vec![first];
        if both {
            let second = next.grow_from(twin.unwrap_or(at), self.reflected(p))?;
            made.push(second);
            for &i in &made {
                next.set_name(i, sided(name, next.nodes[i].x - next.axis_x()));
            }
        } else {
            next.set_name(first, name);
        }
        *self = next;
        Ok(made)
    }

    /// La longitud del hueso que sostiene `i`, y la de su pareja con `symmetric`.
    pub fn set_part_length(
        &mut self,
        i: usize,
        length: f64,
        symmetric: bool,
    ) -> Result<(), OpError> {
        let mut next = self.clone();
        for n in std::iter::once(i).chain(self.other_side(i).filter(|_| symmetric)) {
            let bone = next.bone_of(n).ok_or(OpError::BodyIsNotABranch)?;
            next.set_bone_length(bone, length)?;
        }
        *self = next;
        Ok(())
    }

    /// Los anillos del hueso que sostiene `i`, y los de su pareja con `symmetric`. `None` los quita.
    pub fn set_part_rings(
        &mut self,
        i: usize,
        rings: Option<Rings>,
        symmetric: bool,
    ) -> Result<(), OpError> {
        let bone = self.bone_of(i).ok_or(OpError::BodyIsNotABranch)?;
        let twin = self.other_side(i).filter(|_| symmetric).and_then(|t| self.bone_of(t));
        for b in std::iter::once(bone).chain(twin) {
            self.edges[b].rings = rings;
        }
        Ok(())
    }

    /// Los anillos del hueso que sostiene `i`.
    pub fn part_rings(&self, i: usize) -> Option<Rings> {
        self.edges[self.bone_of(i)?].rings
    }

    /// Quita `i` con todo lo que cuelga de él, y su pareja con `symmetric`.
    pub fn remove_part(&mut self, i: usize, symmetric: bool) -> Result<usize, OpError> {
        if self.parent(i).is_none() {
            return Err(OpError::BodyIsNotABranch);
        }
        let mut gone = self.branch(i);
        gone.extend(
            self.other_side(i).filter(|_| symmetric).map_or(Vec::new(), |t| self.branch(t)),
        );
        self.delete_nodes(&gone)
    }

    /// Descuelga la rama de `i` y la cuelga de `to`, girada lo mínimo para que quepa. Con
    /// `symmetric` su pareja va a la pareja de `to`.
    pub fn rehang(&mut self, i: usize, to: usize, symmetric: bool) -> Result<(), OpError> {
        let bone = self.bone_of(i).ok_or(OpError::BodyIsNotABranch)?;
        let branch = self.branch(i);
        if to >= self.nodes.len() {
            return Err(SketchError::UnknownNode(to).into());
        }
        if branch.contains(&to) {
            return Err(OpError::IntoItself);
        }
        // Se empareja ANTES de mover nada: después ya no estarían en espejo.
        let mirrored = self.other_side(i).filter(|_| symmetric).and_then(|t| {
            let pairs = branch.iter().map(|&n| Some((n, self.twin(n)?)));
            Some((t, self.twin(to)?, pairs.collect::<Option<Vec<_>>>()?))
        });
        let mut moving = branch.clone();
        if let Some((_, _, pairs)) = &mirrored {
            moving.extend(pairs.iter().map(|&(_, t)| t));
        }
        let anchor = self.nodes[self.parent(i).ok_or(OpError::BodyIsNotABranch)?];
        let (reach, origin) = (self.nodes[i] - anchor, self.nodes[to]);
        let length = reach.norm();
        // En el eje solo hay dos sentidos que conservan la simetría: se prueban antes.
        let straight = self.on_axis(i) && self.on_axis(to);
        let around = (0..=12).flat_map(|k| [1.0, -1.0].map(|s| s * f64::from(k) * PI / 12.0));
        let turns = [0.0, PI].into_iter().filter(|_| straight).chain(around);
        let fits = |turn: &f64| {
            let p = origin + Rotation2::new(*turn) * reach;
            let away = mirrored.is_none() || (p.x - self.axis_x()).abs() > 0.1 * length;
            away && self.room(to, p, &moving) > 0.1 * length
        };
        let mut turns = turns;
        let turn = turns.find(fits).ok_or(OpError::NoRoom)?;
        let mut next = self.clone();
        for &n in &branch {
            next.nodes[n] = origin + Rotation2::new(turn) * (self.nodes[n] - anchor);
        }
        next.edges[bone] = SketchEdge { a: to, b: i, ..self.edges[bone] };
        if let Some((t, twin_to, pairs)) = mirrored {
            let bone = self.bone_of(t).ok_or(OpError::BodyIsNotABranch)?;
            next.edges[bone] = SketchEdge { a: twin_to, b: t, ..self.edges[bone] };
            for (n, t) in pairs {
                next.nodes[t] = self.reflected(next.nodes[n]);
            }
        }
        *self = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree_parts::{sketch_from_parts, Part};

    fn dog() -> TreeSketch {
        let part = |name: &str, from: &str, length, pair| Part {
            name: name.into(),
            from: Some(from.into()),
            length,
            pair,
        };
        sketch_from_parts(&[
            part("head", "body", 2.0, false),
            part("leg", "body", 2.0, true),
            part("hips", "body", 3.0, false),
            part("tail", "hips", 1.0, false),
            part("hind leg", "hips", 2.0, true),
        ])
        .unwrap()
    }

    fn at(s: &TreeSketch, name: &str) -> usize {
        s.find(name).unwrap_or_else(|| panic!("falta {name}: {:?}", s.names))
    }

    fn length(s: &TreeSketch, name: &str) -> f64 {
        s.edge_length(s.bone_of(at(s, name)).unwrap()).unwrap()
    }

    fn symmetric(s: &TreeSketch) -> bool {
        s.status().is_ready() && (0..s.nodes().len()).all(|i| s.twin(i).is_some())
    }

    /// El nombre va con el nodo aunque cambie de número, y el archivo lo guarda.
    #[test]
    fn names_follow_their_nodes() {
        let mut s = dog();
        let tail = s.nodes()[at(&s, "tail")];
        s.remove_part(at(&s, "leg (left)"), true).unwrap();
        assert_eq!(s.nodes()[at(&s, "tail")], tail);
        assert!(s.find("leg (right)").is_none());
        s.set_body(at(&s, "hips")).unwrap();
        assert_eq!((s.handle(0).as_str(), s.find("body")), ("hips", Some(0)));
        let copy = s.duplicate_branch(at(&s, "tail")).unwrap();
        assert_eq!(s.handle(copy), format!("#{copy}"), "una copia no hereda el nombre");
        assert_eq!(s.names.len(), s.nodes().len());
        let read: TreeSketch = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(read, s);
        let plain = crate::tree_templates::TreeTemplate::Star(4).build();
        assert!(!serde_json::to_string(&plain).unwrap().contains("names"));
    }

    /// Los anillos son del hueso: siguen en él aunque cambien los números, el cuerpo o de dónde
    /// cuelga, y el archivo los guarda.
    #[test]
    fn rings_follow_their_bone() {
        let three = Rings::new(3, 50);
        let mut s = dog();
        s.set_part_rings(at(&s, "tail"), three, true).unwrap();
        s.set_part_rings(at(&s, "hind leg (left)"), Rings::new(2, 100), true).unwrap();
        assert_eq!(s.part_rings(at(&s, "hind leg (right)")), Rings::new(2, 100));
        assert_eq!(s.part_rings(at(&s, "leg (right)")), None);
        assert!(s.set_part_rings(0, three, true).is_err(), "el cuerpo no tiene hueso");

        s.remove_part(at(&s, "leg (left)"), true).unwrap();
        s.rehang(at(&s, "tail"), 0, true).unwrap();
        assert_eq!(s.part_rings(at(&s, "tail")), three);
        let copy = s.duplicate_branch(at(&s, "tail")).unwrap();
        assert_eq!(s.part_rings(copy), three, "una copia es igual que el original");
        s.set_body(at(&s, "tail")).unwrap();
        assert_eq!(s.edges().iter().filter(|e| e.rings == three).count(), 2);

        let text = serde_json::to_string(&s).unwrap();
        // Solo los huesos: las posiciones giradas pierden el último decimal en `serde_json`.
        assert_eq!(serde_json::from_str::<TreeSketch>(&text).unwrap().edges(), s.edges());
        for bad in [
            text.replace(r#""count":3"#, r#""count":99"#),
            text.replacen(r#""bone":"#, r#""bone":9"#, 1),
        ] {
            assert!(bad != text && serde_json::from_str::<TreeSketch>(&bad).is_err(), "{bad}");
        }
        assert!(!serde_json::to_string(&dog()).unwrap().contains("rings"));

        assert!(!text.contains("body_width"));
        assert!(s.set_body_width(Some(2.5)) && !s.set_body_width(Some(f64::NAN)));
        assert!(!s.set_body_width(Some(0.0)));
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<TreeSketch>(&text).unwrap().body_width(), Some(2.5));
        assert!(serde_json::from_str::<TreeSketch>(&text.replace("2.5", "-2.5")).is_err());
        assert!([Rings::new(0, 50), Rings::new(7, 50), Rings::new(1, 5), Rings::new(1, 101)]
            .iter()
            .all(Option::is_none));
    }

    #[test]
    fn a_length_changes_on_both_sides() {
        let mut s = dog();
        s.set_part_length(at(&s, "hind leg (left)"), 4.0, true).unwrap();
        assert!((length(&s, "hind leg (right)") - 4.0).abs() < 1e-9);
        assert!((length(&s, "leg (left)") - 2.0).abs() < 1e-9);
        s.set_part_length(at(&s, "hips"), 5.0, true).unwrap();
        assert!((length(&s, "hips") - 5.0).abs() < 1e-9 && symmetric(&s), "{s:?}");
        s.set_part_length(at(&s, "leg (left)"), 3.0, false).unwrap();
        assert!((length(&s, "leg (right)") - 2.0).abs() < 1e-9);
        assert!(s.set_part_length(0, 3.0, true).is_err(), "el cuerpo no tiene hueso");
    }

    #[test]
    fn a_new_part_finds_room_and_keeps_the_symmetry() {
        let mut s = dog();
        let ears = s.grow_part("ear", at(&s, "head"), 1.0, true, true).unwrap();
        assert_eq!(ears.len(), 2);
        assert!((length(&s, "ear (left)") - 1.0).abs() < 1e-9 && symmetric(&s), "{s:?}");
        s.grow_part("toe", at(&s, "leg (right)"), 0.5, false, true).unwrap();
        assert!(s.find("toe (left)").is_some() && symmetric(&s), "{s:?}");
        s.grow_part("snout", at(&s, "head"), 1.0, false, true).unwrap();
        assert!(symmetric(&s), "uno suelto en el eje sigue por el eje: {s:?}");
        let before = s.clone();
        assert!(s.grow_part("x", 0, -1.0, false, true).is_err());
        assert_eq!(s, before);
    }

    #[test]
    fn a_branch_moves_with_what_hangs_from_it() {
        let mut s = dog();
        s.grow_part("toe", at(&s, "leg (right)"), 0.5, false, true).unwrap();
        s.rehang(at(&s, "leg (right)"), at(&s, "hips"), true).unwrap();
        for side in ["left", "right"] {
            let (leg, toe) = (format!("leg ({side})"), format!("toe ({side})"));
            assert_eq!(s.parent(at(&s, &leg)), s.find("hips"), "{s:?}");
            assert_eq!(s.parent(at(&s, &toe)), s.find(&leg));
            assert!((length(&s, &leg) - 2.0).abs() < 1e-9);
            assert!((length(&s, &toe) - 0.5).abs() < 1e-9);
        }
        assert!(symmetric(&s), "{s:?}");
        s.rehang(at(&s, "tail"), 0, true).unwrap();
        assert_eq!(s.parent(at(&s, "tail")), Some(0));
        assert!((length(&s, "tail") - 1.0).abs() < 1e-9 && s.status().is_ready());
        let (hips, leg) = (at(&s, "hips"), at(&s, "hind leg (left)"));
        assert_eq!(s.rehang(hips, leg, true), Err(OpError::IntoItself));
    }
}
