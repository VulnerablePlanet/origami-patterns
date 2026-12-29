//! Qué ALETA es cada zona del papel, cuando el patrón sale de un árbol (`engine::grid_design`).
//!
//! En ese plegado la aleta de una punta es el cuadrado centrado en ella con medio lado igual a su
//! longitud, recortado por el papel: `g(p) = d_i − ‖p − a_i‖∞` baja desde la punta y llega a la
//! bisagra justo a esa distancia. Basta con guardar la punta y la longitud. (Si la raíz con la que se
//! plegó es una punta, su aleta puede tener además papel de fuera de su cuadrado.)
//!
//! El mapa vale mientras las LÍNEAS sean las que salieron del diseño. Al editarlas caduca solo (no
//! hay que acordarse de borrarlo) y al deshacer vuelve a valer. Cambiar montes por valles no mueve
//! las aletas.

use engine::grid_design::GridDesign;
use serde::{Deserialize, Serialize};

use crate::document::{EditorDocument, ElementKind};

/// La aleta de una punta, en unidades de papel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Flap {
    pub name: String,
    /// La articulación de la que sale.
    pub joins: String,
    pub tip: [f64; 2],
    pub length: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct FlapMap {
    /// La huella de las líneas a las que corresponde.
    lines: u64,
    flaps: Vec<Flap>,
}

impl FlapMap {
    pub(crate) fn new(doc: &EditorDocument, flaps: Vec<Flap>) -> FlapMap {
        FlapMap { lines: lines_hash(doc), flaps }
    }

    pub(crate) fn of(&self, doc: &EditorDocument) -> &[Flap] {
        if self.lines == lines_hash(doc) {
            &self.flaps
        } else {
            &[]
        }
    }
}

/// Huella del papel y de dónde está cada pliegue, sin su monte o valle. FNV-1a, y no el hash de la
/// biblioteca estándar, porque se guarda en el archivo y aquel puede cambiar entre versiones.
fn lines_hash(doc: &EditorDocument) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    let mut add = |(x, y): (f64, f64)| {
        for byte in [x, y].into_iter().flat_map(|v| v.to_bits().to_le_bytes()) {
            h = (h ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    doc.paper_outline().into_iter().for_each(&mut add);
    for e in doc.elements() {
        if let ElementKind::Crease { p1, p2, .. } = e.kind {
            add(p1);
            add(p2);
        }
    }
    h
}

/// Las aletas de un diseño. `names` va por nodo del árbol.
pub(crate) fn flaps_of(design: &GridDesign, paper: f64, names: &[String]) -> Vec<Flap> {
    let (tree, root) = (&design.tree, design.tree.root());
    let unit = paper / f64::from(design.grid);
    let flap = |&(tip, at): &(usize, nalgebra::Point2<f64>)| {
        // Si la raíz es una punta, su vecino es su único hijo.
        let joins = if tip == root { tree.children()[tip][0] } else { tree.parent[tip] };
        Flap {
            name: names[tip].clone(),
            joins: names[joins].clone(),
            tip: [at.x, at.y],
            length: f64::from((tree.depth[tip] - tree.depth[joins]).abs()) * unit,
        }
    };
    design.tips.iter().map(flap).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generators::tree_pattern;
    use crate::tree_parts::{sketch_from_parts, Part};
    use crate::tree_sketch::TreeSketch;
    use engine::grid_design::folding::cell_height;
    use engine::grid_design::{design_on_grid, GridDesignOptions};
    use engine::planar::SegmentAssignment;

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

    fn pattern() -> EditorDocument {
        tree_pattern(&dog(), 6.0).unwrap().document
    }

    /// Un cuerpo ancho deja las patas a los lados de la espalda, y cada aleta se encuentra en el papel.
    #[test]
    fn a_wide_body_keeps_its_flaps() {
        let mut tree = dog();
        assert!(tree.set_body_width(Some(3.0)));
        for paper in [1.0, 21.0] {
            let made = tree_pattern(&tree, paper).unwrap();
            let cp = made.document.to_crease_pattern().unwrap();
            let bad = engine::flat_fold::local_flat_foldability_check(&cp, 1e-9);
            assert!(bad.is_ok(), "{paper}: {bad:?}");
            assert_eq!(made.symmetric, Some(true));
            let flaps = made.document.flaps();
            assert_eq!(flaps.len(), 6);
            let at = |name: &str| flaps.iter().find(|f| f.name == name).unwrap().tip[0] / paper;
            assert!((at("head") - 0.5).abs() < 1e-9);
            // Tres unidades de cuerpo: dos de franja y media de cada lado.
            let apart = (at("leg (left)") - at("leg (right)")).abs() * f64::from(made.grid);
            assert!(apart > 2.0, "{apart}");
        }
        // Sin una cola no hay por dónde seguir la espalda, y se dice.
        tree.remove_part(tree.find("tail").unwrap(), true).unwrap();
        assert!(tree_pattern(&tree, 1.0).unwrap_err().to_string().contains("cola"));
    }

    /// Las crestas se piden en el árbol y salen como aletas con nombre, en el centro del papel.
    #[test]
    fn ridges_are_flaps_too() {
        use crate::tree_sketch::Ridge;
        let mut tree = dog();
        let hips = tree.find("hips").unwrap();
        let ridge = |at| Ridge { bone: [0, hips], at, height: 1.0 };
        tree.set_ridges(vec![ridge(0.3), ridge(0.6)]).unwrap();
        let narrow = tree_pattern(&tree, 1.0).unwrap_err().to_string();
        assert!(narrow.contains("cuerpo ancho"), "{narrow}");
        assert!(tree.set_body_width(Some(3.0)));
        let made = tree_pattern(&tree, 1.0).unwrap();
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(near(made.ridges[0].at, 1.0 / 3.0) && near(made.ridges[1].at, 2.0 / 3.0));
        assert!(made.sides_past > 0.0);
        let flaps = made.document.flaps();
        assert_eq!(flaps.len(), 8);
        for r in &made.ridges {
            let flap = flaps.iter().find(|f| f.name == r.name).unwrap();
            assert!(near(flap.tip[0], 0.5) && near(flap.length, 1.0 / f64::from(made.grid)));
        }
        tree.set_ridges([0.2, 0.5, 0.8].map(ridge).to_vec()).unwrap();
        let full = tree_pattern(&tree, 1.0).unwrap_err().to_string();
        assert!(full.contains("caben 2"), "{full}");
    }

    /// El cuadrado ES la aleta: el plegado de verdad da cada celda de dentro a esa punta, y a la
    /// altura que le toca.
    #[test]
    fn the_square_is_what_the_folding_gives_to_the_tip() {
        use crate::tree_templates::TreeTemplate;
        for sketch in [dog(), TreeTemplate::Star(5).build(), TreeTemplate::Star(3).build()] {
            let names: Vec<String> = (0..sketch.nodes().len()).map(|i| sketch.handle(i)).collect();
            let tree = sketch.to_tree().unwrap();
            let design =
                design_on_grid(&tree, 1.0, &GridDesignOptions::default(), &mut || true).unwrap();
            let (folding, side) = (&design.folding, design.folding.side);
            for (k, flap) in flaps_of(&design, 1.0, &names).iter().enumerate() {
                let mut cells = 0;
                for cy in 0..side {
                    for cx in 0..side {
                        let middle = |c: i32| (f64::from(c) + 0.5) / f64::from(side);
                        let away = |c: i32, t: f64| (middle(c) - t).abs();
                        if away(cx, flap.tip[0]).max(away(cy, flap.tip[1])) < flap.length {
                            let first = (2 * (cy * side + cx)) as usize;
                            for t in [first, first + 1] {
                                if design.tips[k].0 == design.tree.root() {
                                    // La raíz mide el papel desde las demás: se mira la altura.
                                    let far = f64::from(side) * flap.length;
                                    let height = cell_height(folding.cell_of[t], side);
                                    assert!(f64::from(height).abs() <= far, "{flap:?}");
                                } else {
                                    assert_eq!(folding.owner_of[t] as usize, k, "{flap:?}");
                                }
                            }
                            cells += 1;
                        }
                    }
                }
                assert!(cells > 0, "{flap:?}");
            }
        }
    }

    /// Cada punta sale con su nombre y su articulación, dentro del papel y sin pisar a otra.
    #[test]
    fn every_tip_has_its_own_square_of_paper() {
        let doc = pattern();
        let flaps = doc.flaps();
        let mut names: Vec<&str> = flaps.iter().map(|f| f.name.as_str()).collect();
        names.sort_unstable();
        let want =
            ["head", "hind leg (left)", "hind leg (right)", "leg (left)", "leg (right)", "tail"];
        assert_eq!(names, want);
        for f in flaps {
            let from_hips = f.name == "tail" || f.name.starts_with("hind");
            assert_eq!(f.joins, if from_hips { "hips" } else { "body" }, "{f:?}");
            assert!(f.tip.iter().all(|c| (0.0..=6.0).contains(c)), "{f:?}");
        }
        let length = |name| flaps.iter().find(|f| f.name == name).unwrap().length;
        assert!((length("head") - 2.0 * length("tail")).abs() < 1e-9);
        for (i, a) in flaps.iter().enumerate() {
            for b in &flaps[..i] {
                let apart = (a.tip[0] - b.tip[0]).abs().max((a.tip[1] - b.tip[1]).abs());
                assert!(apart >= a.length + b.length - 1e-9, "{a:?} {b:?}");
            }
        }
    }

    /// Caduca al mover una línea, vuelve al deshacer, y no le importan ni el monte o valle ni el
    /// archivo.
    #[test]
    fn the_map_lives_as_long_as_the_lines_do() {
        let doc = pattern();
        let id = doc.elements()[0].id;
        let mut edited = doc.clone();
        edited.set_assignment_bulk(&[id], SegmentAssignment::Mountain);
        edited.set_assignment_bulk(&[id], SegmentAssignment::Valley);
        assert_eq!(edited.flaps(), doc.flaps());
        edited.delete_elements(&[id]);
        assert!(edited.flaps().is_empty());
        let text = serde_json::to_string(&doc).unwrap();
        let read: EditorDocument = serde_json::from_str(&text).unwrap();
        assert_eq!(read.flaps(), doc.flaps());
        let blank = serde_json::to_string(&EditorDocument::default()).unwrap();
        assert!(!blank.contains("flaps"), "un documento sin aletas no cambia de formato");
    }
}
