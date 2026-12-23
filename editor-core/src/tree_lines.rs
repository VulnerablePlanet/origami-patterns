//! Dibujar el árbol con LÍNEAS LIBRES: cada línea empieza donde el usuario pulsa.
//!
//! Una línea son dos puntos. Un extremo que cae sobre un nodo se une a él; sobre un hueso,
//! le pone una articulación; en vacío, crea un nodo. Los trozos sueltos son un estado
//! legítimo a mitad de dibujo ([`SketchStatus::Incomplete`]): se unen más tarde trazando
//! otra línea entre ellos.
//!
//! Módulo PURO. Como en `tree_ops`, o se aplica entero o no toca el boceto.
//!
//! [`SketchStatus::Incomplete`]: crate::tree_sketch::SketchStatus::Incomplete

use crate::tree_ops::{OpError, BODY, SAME_PLACE};
use crate::tree_sketch::TreeSketch;
use nalgebra::Point2;

fn same(a: Point2<f64>, b: Point2<f64>) -> bool {
    (a - b).norm() <= SAME_PLACE
}

impl TreeSketch {
    /// Traza una línea de `a` a `b` y devuelve el nodo de su final. Con `symmetric` traza
    /// también su reflejo, salvo que ya esté, coincida con ella o fuese a cerrar un ciclo.
    pub fn draw_line(
        &mut self,
        a: Point2<f64>,
        b: Point2<f64>,
        symmetric: bool,
    ) -> Result<usize, OpError> {
        let mut next = self.clone();
        let end = next.join_points(a, b)?;
        if symmetric {
            // El eje se lee DESPUÉS: en un lienzo vacío lo define el arranque de esta línea.
            let (ra, rb) = (next.reflected(a), next.reflected(b));
            let itself = (same(a, ra) && same(b, rb)) || (same(a, rb) && same(b, ra));
            if !itself {
                let mut both = next.clone();
                if both.join_points(ra, rb).is_ok() {
                    next = both;
                }
            }
        }
        *self = next;
        Ok(end)
    }

    fn join_points(&mut self, a: Point2<f64>, b: Point2<f64>) -> Result<usize, OpError> {
        let from = self.node_at(a);
        let to = self.node_at(b);
        self.connect(from, to)?;
        Ok(to)
    }

    /// El nodo que hay en `p`. Si no lo hay, lo crea: dividiendo el hueso que pasa por ahí o,
    /// en vacío, suelto.
    pub fn node_at(&mut self, p: Point2<f64>) -> usize {
        if let Some(i) = self.nearest_node(p, SAME_PLACE) {
            return i;
        }
        let through = self.edges().iter().enumerate().find_map(|(k, e)| {
            let (from, to) = (self.nodes()[e.a], self.nodes()[e.b]);
            let v = to - from;
            let t = (p - from).dot(&v) / v.norm_squared().max(f64::MIN_POSITIVE);
            ((0.0..=1.0).contains(&t) && same(from + v * t, p)).then_some((k, t))
        });
        through
            .and_then(|(bone, t)| self.split_bone(bone, t).ok())
            .unwrap_or_else(|| self.add_node(p))
    }

    /// ¿Está cada nodo unido al cuerpo? Los que no, son trozos sueltos por unir.
    pub fn joined_to_body(&self) -> Vec<bool> {
        let mut joined = vec![false; self.nodes().len()];
        for i in self.branch(BODY) {
            joined[i] = true;
        }
        joined
    }

    /// Quita los nodos sin ningún hueso, salvo el cuerpo: un punto suelto no es una figura.
    pub fn drop_lone_nodes(&mut self) {
        for i in (BODY + 1..self.nodes().len()).rev() {
            if self.degree(i) == 0 {
                let _ = self.remove_node(i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree_sketch::SketchStatus;

    fn p(x: f64, y: f64) -> Point2<f64> {
        Point2::new(x, y)
    }

    fn body() -> TreeSketch {
        let mut s = TreeSketch::new();
        s.add_node(p(0.0, 0.0));
        s
    }

    #[test]
    fn lines_start_anywhere_and_join_later() {
        let mut s = TreeSketch::new();
        s.draw_line(p(0.0, 0.0), p(0.0, 3.0), false).unwrap();
        s.draw_line(p(4.0, 0.0), p(4.0, 2.0), false).unwrap();
        assert!(matches!(s.status(), SketchStatus::Incomplete { .. }));
        assert_eq!(s.joined_to_body(), [true, true, false, false]);
        s.draw_line(p(4.0, 0.0), p(0.0, 0.0), false).unwrap();
        assert!(s.status().is_ready(), "{:?}", s.status());
        assert_eq!((s.nodes().len(), s.edges().len()), (4, 3));
    }

    #[test]
    fn an_end_on_a_bone_adds_a_joint() {
        let mut s = body();
        s.draw_line(p(0.0, 0.0), p(4.0, 0.0), false).unwrap();
        s.draw_line(p(2.0, 0.0), p(2.0, 3.0), false).unwrap();
        s.draw_line(p(5.0, 5.0), p(2.0, 1.0), false).unwrap();
        assert!(s.status().is_ready(), "{:?}", s.status());
        assert_eq!((s.nodes().len(), s.edges().len()), (6, 5));
    }

    #[test]
    fn symmetry_mirrors_the_line_even_when_it_is_loose() {
        let mut s = body();
        s.draw_line(p(1.0, 1.0), p(3.0, 1.0), true).unwrap();
        assert_eq!((s.nodes().len(), s.edges().len()), (5, 2));
        assert!((0..5).all(|i| s.twin(i).is_some()));
        // En el eje, y cruzándolo de lado a lado, la línea es su propio reflejo.
        s.draw_line(p(0.0, 0.0), p(0.0, 2.0), true).unwrap();
        s.draw_line(p(-1.0, 5.0), p(1.0, 5.0), true).unwrap();
        assert_eq!(s.edges().len(), 4);
    }

    #[test]
    fn on_an_empty_canvas_the_first_point_sets_the_axis() {
        let mut s = TreeSketch::new();
        s.draw_line(p(2.0, 0.0), p(4.0, 0.0), true).unwrap();
        assert_eq!(s.nodes(), [p(2.0, 0.0), p(4.0, 0.0), p(0.0, 0.0)]);
    }

    #[test]
    fn a_line_that_closes_a_loop_changes_nothing() {
        let mut s = body();
        s.draw_line(p(0.0, 0.0), p(4.0, 0.0), false).unwrap();
        s.draw_line(p(4.0, 0.0), p(4.0, 4.0), false).unwrap();
        let before = s.clone();
        assert!(s.draw_line(p(4.0, 4.0), p(1.0, 0.0), false).is_err());
        assert!(s.draw_line(p(9.0, 9.0), p(9.0, 9.0), false).is_err());
        assert_eq!(s, before);
    }

    #[test]
    fn lone_nodes_go_but_the_body_stays() {
        let mut s = body();
        s.add_node(p(3.0, 3.0));
        s.drop_lone_nodes();
        assert_eq!(s.nodes(), [p(0.0, 0.0)]);
    }
}
