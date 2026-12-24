//! Figuras de partida para el editor de árbol: nadie debería empezar un cuadrúpedo por una
//! hoja en blanco. Longitudes enteras y simétricas respecto al cuerpo, para que se puedan
//! retocar con la simetría activada.

use crate::tree_ops::BODY;
use crate::tree_sketch::TreeSketch;
use nalgebra::{Point2, Vector2};

/// Una figura de partida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeTemplate {
    Star(usize),
    Quadruped,
    Bird,
    Insect,
    Person,
}

impl TreeTemplate {
    /// Las que se ofrecen al empezar.
    pub const ALL: [TreeTemplate; 6] = [
        TreeTemplate::Quadruped,
        TreeTemplate::Bird,
        TreeTemplate::Insect,
        TreeTemplate::Person,
        TreeTemplate::Star(4),
        TreeTemplate::Star(5),
    ];

    pub fn label(self) -> String {
        match self {
            TreeTemplate::Star(n) => format!("Estrella de {n}"),
            TreeTemplate::Quadruped => "Cuadrúpedo".to_string(),
            TreeTemplate::Bird => "Pájaro".to_string(),
            TreeTemplate::Insect => "Insecto".to_string(),
            TreeTemplate::Person => "Persona".to_string(),
        }
    }

    pub fn build(self) -> TreeSketch {
        let mut s = TreeSketch::new();
        s.add_node(Point2::origin());
        match self {
            TreeTemplate::Star(n) => {
                for k in 0..n {
                    ray(&mut s, BODY, 90.0 + 360.0 * k as f64 / n as f64, 3.0);
                }
            }
            TreeTemplate::Quadruped => {
                ray(&mut s, BODY, 90.0, 2.0);
                let hip = ray(&mut s, BODY, -90.0, 3.0);
                ray(&mut s, hip, -90.0, 2.0);
                pair(&mut s, BODY, 15.0, 3.0);
                pair(&mut s, hip, -15.0, 3.0);
            }
            TreeTemplate::Bird => {
                ray(&mut s, BODY, 90.0, 3.0);
                let hip = ray(&mut s, BODY, -90.0, 1.0);
                ray(&mut s, hip, -90.0, 2.0);
                pair(&mut s, BODY, 15.0, 4.0);
                pair(&mut s, hip, -45.0, 2.0);
            }
            TreeTemplate::Insect => {
                let head = ray(&mut s, BODY, 90.0, 1.0);
                let tail = ray(&mut s, BODY, -90.0, 1.0);
                pair(&mut s, head, 75.0, 2.0);
                pair(&mut s, head, 30.0, 4.0);
                pair(&mut s, BODY, 0.0, 4.0);
                pair(&mut s, tail, -30.0, 4.0);
                ray(&mut s, tail, -90.0, 3.0);
            }
            TreeTemplate::Person => {
                ray(&mut s, BODY, 90.0, 1.0);
                let hip = ray(&mut s, BODY, -90.0, 2.0);
                pair(&mut s, BODY, 0.0, 3.0);
                pair(&mut s, hip, -75.0, 4.0);
            }
        }
        s
    }
}

/// Una rama recta de `length` a `degrees` (0 = derecha, 90 = arriba).
fn ray(s: &mut TreeSketch, from: usize, degrees: f64, length: f64) -> usize {
    let a = degrees.to_radians();
    let to = s.nodes()[from] + Vector2::new(a.cos(), a.sin()) * length;
    // Sin el ruido de `cos(90°)`: lo vertical es vertical exacto, y el archivo se lee.
    let to = to.map(|v| (v * 1e12).round() / 1e12);
    s.grow_from(from, to).expect("el nodo de partida existe")
}

/// La misma rama a los dos lados.
fn pair(s: &mut TreeSketch, from: usize, degrees: f64, length: f64) {
    ray(s, from, degrees, length);
    ray(s, from, 180.0 - degrees, length);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_is_a_valid_symmetric_tree_with_whole_lengths() {
        for t in TreeTemplate::ALL {
            let s = t.build();
            assert!(s.status().is_ready(), "{t:?}: {:?}", s.status());
            for i in 0..s.edges().len() {
                let l = s.edge_length(i).unwrap();
                assert!((l - l.round()).abs() < 1e-9, "{t:?}: longitud {l}");
            }
            assert!((0..s.nodes().len()).all(|i| s.twin(i).is_some()), "{t:?} no es simétrica");
        }
    }

    #[test]
    fn templates_have_the_tips_their_name_promises() {
        let tips = |t: TreeTemplate| t.build().to_tree().unwrap().leaves().len();
        assert_eq!(tips(TreeTemplate::Star(5)), 5);
        assert_eq!(tips(TreeTemplate::Quadruped), 6, "4 patas, cabeza y cola");
        assert_eq!(tips(TreeTemplate::Bird), 6, "2 alas, 2 patas, cabeza y cola");
        assert_eq!(tips(TreeTemplate::Insect), 9, "6 patas, 2 antenas y abdomen");
        assert_eq!(tips(TreeTemplate::Person), 5);
    }
}
