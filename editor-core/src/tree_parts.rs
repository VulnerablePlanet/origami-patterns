//! Del árbol DESCRITO («cabeza de 2 que sale del cuello, dos patas de 3») al árbol DIBUJADO.
//!
//! Quien describe una figura con palabras (un agente, y más adelante el chat) no debería hacer
//! trigonometría: con coordenadas inventadas las longitudes no salen enteras ni los lados iguales.
//! Aquí se le pone sitio a cada hueso. El dibujo sigue siendo el modelo (`tree_sketch`): lo que
//! sale es un boceto normal, que el usuario ve y retoca en la pestaña Árbol.
//!
//! Lo que va por parejas se dibuja en espejo EXACTO respecto a la vertical del cuerpo, que es lo
//! que `TreeSketch::twin` reconoce y el diseño aprovecha para dar un patrón simétrico.

use std::collections::HashMap;
use std::f64::consts::FRAC_PI_2;

use nalgebra::{Point2, Vector2};

use crate::tree_edit::sided;
use crate::tree_ops::BODY;
use crate::tree_sketch::TreeSketch;

/// El nombre del nodo del que sale todo.
pub const BODY_NAME: &str = "body";

/// Un hueso de la figura. Si nada sale de él, es una punta.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub name: String,
    /// De qué parte sale; tiene que estar ANTES en la lista. `None` = del cuerpo.
    pub from: Option<String>,
    pub length: f64,
    /// Uno a cada lado. Lo que sale de una pareja ya va a los dos lados, se marque o no.
    pub pair: bool,
}

/// Cómo está puesto un nodo.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    /// En el eje, y hacia dónde sigue (`1` arriba, `-1` abajo, `0` el cuerpo).
    Axis(f64),
    /// A un lado; su pareja es ese otro nodo.
    Paired(usize),
    /// A un lado y sin pareja: la figura no es simétrica.
    Lone,
}

struct Node<'a> {
    name: &'a str,
    /// Es el único con ese nombre.
    single: bool,
    from: usize,
    length: f64,
    place: Place,
}

/// Dibuja la figura. El error se enseña tal cual.
pub fn sketch_from_parts(parts: &[Part]) -> Result<TreeSketch, String> {
    let nodes = nodes(parts)?;
    // Con pocas formas de abrir el abanico basta: se queda la que menos huesos cruza y, a igualdad,
    // la que más separa los nodos.
    let at = [35.0, 20.0, 50.0, 5.0]
        .into_iter()
        .flat_map(|tilt| [1.0, 0.75, 0.5, 1.25].map(|spread| (tilt, spread)))
        .map(|(tilt, spread)| positions(&nodes, f64::to_radians(tilt), spread))
        .min_by(|a, b| {
            let fewer = crossings(&nodes, a).cmp(&crossings(&nodes, b));
            fewer.then(separation(b).total_cmp(&separation(a)))
        })
        .unwrap_or_default();
    let mut sketch = TreeSketch::new();
    for (p, node) in at.into_iter().zip(&nodes) {
        let i = sketch.add_node(p);
        // Los dos de una pareja se distinguen por el lado en el que quedan.
        let name = match node.place {
            Place::Axis(_) => node.name.to_string(),
            _ if node.single => node.name.to_string(),
            _ => sided(node.name, p.x),
        };
        sketch.set_name(i, name);
    }
    for (i, n) in nodes.iter().enumerate().skip(1) {
        sketch.connect(n.from, i).map_err(|e| e.to_string())?;
    }
    Ok(sketch)
}

fn nodes(parts: &[Part]) -> Result<Vec<Node<'_>>, String> {
    if parts.is_empty() {
        return Err("la figura no tiene ninguna parte".to_string());
    }
    let mut nodes =
        vec![Node { name: "", single: true, from: BODY, length: 0.0, place: Place::Axis(0.0) }];
    // Los nodos de cada nombre: dos si va por parejas.
    let mut named: HashMap<&str, Vec<usize>> = HashMap::from([(BODY_NAME, vec![BODY])]);
    for p in parts {
        if !p.length.is_finite() || p.length <= 0.0 {
            return Err(format!("«{}»: la longitud debe ser mayor que 0", p.name));
        }
        if named.contains_key(p.name.as_str()) {
            return Err(format!("«{}» está repetido: cada parte necesita su nombre", p.name));
        }
        let from = p.from.as_deref().unwrap_or(BODY_NAME);
        let bases = named.get(from).cloned().ok_or_else(|| {
            format!("«{}» sale de «{from}», que no está antes en la lista", p.name)
        })?;
        let new = nodes.len();
        let (first, last) = (bases[0], bases[bases.len() - 1]);
        let made = if first == last && !p.pair {
            let way = free_axis(&nodes, first);
            vec![(first, way.map_or(Place::Lone, Place::Axis))]
        } else if nodes[first].place == Place::Lone {
            vec![(first, Place::Lone), (last, Place::Lone)]
        } else {
            vec![(first, Place::Paired(new + 1)), (last, Place::Paired(new))]
        };
        named.insert(&p.name, (new..new + made.len()).collect());
        let single = made.len() == 1;
        nodes.extend(made.into_iter().map(|(from, place)| Node {
            name: &p.name,
            single,
            from,
            length: p.length,
            place,
        }));
    }
    Ok(nodes)
}

/// Hacia dónde puede seguir el eje desde `base`: la columna no se ramifica.
fn free_axis(nodes: &[Node<'_>], base: usize) -> Option<f64> {
    let Place::Axis(along) = nodes[base].place else { return None };
    let ways = if along == 0.0 { vec![1.0, -1.0] } else { vec![along] };
    ways.into_iter()
        .find(|&w| !nodes.iter().skip(1).any(|n| n.from == base && n.place == Place::Axis(w)))
}

fn positions(nodes: &[Node<'_>], tilt: f64, spread: f64) -> Vec<Point2<f64>> {
    let mut children = vec![Vec::new(); nodes.len()];
    for (i, n) in nodes.iter().enumerate().skip(1) {
        children[n.from].push(i);
    }
    let mut at = vec![Point2::origin(); nodes.len()];
    // Primero la columna: el abanico de cada nodo depende de su altura en ella.
    for (i, n) in nodes.iter().enumerate() {
        if let Place::Axis(way) = n.place {
            at[i] = Point2::new(0.0, at[n.from].y + way * n.length);
        }
    }
    let on_axis = |i: &usize| matches!(nodes[*i].place, Place::Axis(_));
    let heights = || (0..nodes.len()).filter(on_axis).map(|i| at[i].y);
    let (low, high) =
        (heights().fold(f64::INFINITY, f64::min), heights().fold(f64::NEG_INFINITY, f64::max));
    let half = 0.5 * (high - low);
    // Dirección y ancho del abanico de cada nodo, de los padres a los hijos.
    let mut fan = vec![(0.0, 0.0); nodes.len()];
    for i in 0..nodes.len() {
        if on_axis(&i) {
            let level = if half > 0.0 { (at[i].y - low - half) / half } else { 0.0 };
            // En los extremos de la columna hay sitio hasta casi la vertical.
            fan[i] = (level * tilt, (2.0 * (FRAC_PI_2 - level.abs() * tilt) - 0.4).min(2.2));
        }
        // La pareja de la izquierda no se calcula: es el reflejo.
        let sides: Vec<usize> = children[i]
            .iter()
            .copied()
            .filter(|&c| match nodes[c].place {
                Place::Axis(_) => false,
                Place::Paired(twin) => c < twin,
                Place::Lone => true,
            })
            .collect();
        let (toward, width) = (fan[i].0, fan[i].1 * spread);
        let share = width / sides.len().max(1) as f64;
        for (k, &c) in sides.iter().enumerate() {
            let angle = toward + 0.5 * width - (k as f64 + 0.5) * share;
            at[c] = at[i] + Vector2::new(angle.cos(), angle.sin()) * nodes[c].length;
            fan[c] = (angle, share.clamp(0.7, 1.6));
            if let Place::Paired(twin) = nodes[c].place {
                at[twin] = Point2::new(-at[c].x, at[c].y);
            }
        }
    }
    at
}

fn separation(at: &[Point2<f64>]) -> f64 {
    let pairs =
        at.iter().enumerate().flat_map(|(i, a)| at[..i].iter().map(move |b| (a - b).norm()));
    pairs.fold(f64::INFINITY, f64::min)
}

fn crossings(nodes: &[Node<'_>], at: &[Point2<f64>]) -> usize {
    let side = |a: Point2<f64>, b: Point2<f64>, c: Point2<f64>| (b - a).perp(&(c - a));
    let column = |i: usize| matches!(nodes[i].place, Place::Axis(_));
    let crossed = |i: usize, j: usize| {
        let (a, b, c, d) = (at[nodes[i].from], at[i], at[nodes[j].from], at[j]);
        let shared = [nodes[i].from, i].iter().any(|v| [nodes[j].from, j].contains(v));
        // Dos huesos de la columna están alineados, no cruzados.
        !shared
            && !(column(i) && column(j))
            && side(a, b, c) * side(a, b, d) <= 0.0
            && side(c, d, a) * side(c, d, b) <= 0.0
    };
    (1..nodes.len()).map(|i| (1..i).filter(|&j| crossed(i, j)).count()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: &str, from: &str, length: f64, pair: bool) -> Part {
        Part { name: name.into(), from: Some(from.into()), length, pair }
    }

    fn lengths(s: &TreeSketch) -> Vec<f64> {
        (0..s.edges().len()).map(|i| s.edge_length(i).unwrap()).collect()
    }

    fn deer() -> Vec<Part> {
        vec![
            part("neck", "body", 2.0, false),
            part("head", "neck", 1.0, false),
            part("antler", "neck", 2.0, true),
            part("prong", "antler", 1.0, false),
            part("prong2", "antler", 1.0, true),
            part("hip", "body", 3.0, false),
            part("tail", "hip", 1.0, false),
            part("front", "body", 3.0, true),
            part("hind", "hip", 3.0, true),
        ]
    }

    /// Las longitudes son las pedidas, cada nodo tiene su sitio y nada se cruza.
    #[test]
    fn a_figure_in_words_becomes_a_clean_symmetric_drawing() {
        let s = sketch_from_parts(&deer()).unwrap();
        assert!(s.status().is_ready());
        assert_eq!((s.nodes().len(), s.edges().len()), (15, 14));
        let mut got = lengths(&s);
        got.sort_by(f64::total_cmp);
        let want = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 3.0, 3.0, 3.0, 3.0, 3.0];
        assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-12), "{got:?}");
        assert!((0..15).all(|i| s.twin(i).is_some_and(|t| s.twin(t) == Some(i))), "{s:?}");
        let deer = deer();
        let nodes = nodes(&deer).unwrap();
        assert_eq!(crossings(&nodes, s.nodes()), 0);
        assert!(separation(s.nodes()) > 0.4, "{}", separation(s.nodes()));
    }

    /// El caso que hace coincidir dos puntas con ángulos fijos: patas iguales arriba y abajo.
    #[test]
    fn equal_legs_along_a_column_do_not_meet() {
        let parts = [
            part("a", "body", 2.0, false),
            part("b", "a", 2.0, false),
            part("l1", "body", 2.0, true),
            part("l2", "a", 2.0, true),
            part("l3", "b", 2.0, true),
        ];
        let s = sketch_from_parts(&parts).unwrap();
        assert!(separation(s.nodes()) > 0.8, "{:?}", s.nodes());
        assert_eq!(crossings(&nodes(&parts).unwrap(), s.nodes()), 0);
    }

    /// Lo que no cabe en la columna se dibuja a un lado: es un árbol válido, sin simetría dibujada.
    #[test]
    fn a_third_single_part_goes_to_one_side() {
        let parts: Vec<Part> =
            ["a", "b", "c"].map(|n| Part { from: None, ..part(n, "", 2.0, false) }).to_vec();
        let s = sketch_from_parts(&parts).unwrap();
        assert!(s.status().is_ready());
        assert_eq!(s.twin(3), None);
        let mut more = parts.clone();
        more.push(part("d", "c", 1.0, true));
        more.push(part("e", "d", 1.0, false));
        let s = sketch_from_parts(&more).unwrap();
        assert_eq!(s.nodes().len(), 8, "d y e salen dos veces");
        assert!(s.status().is_ready() && separation(s.nodes()) > 0.2);
    }

    #[test]
    fn mistakes_name_the_part() {
        let why = |parts: &[Part]| sketch_from_parts(parts).unwrap_err();
        assert!(why(&[]).contains("ninguna parte"));
        assert!(why(&[part("leg", "hip", 1.0, false)]).contains("«hip»"));
        assert!(why(&[part("leg", "body", 0.0, false)]).contains("«leg»"));
        assert!(why(&[part("body", "body", 1.0, false)]).contains("repetido"));
        let twice = part("leg", "body", 1.0, false);
        assert!(why(&[twice.clone(), twice]).contains("repetido"));
    }
}
