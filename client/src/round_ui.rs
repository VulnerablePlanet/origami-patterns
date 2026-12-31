//! Herramientas para patrones REDONDOS: repetir alrededor del centro lo que se dibuja, y círculos y
//! óvalos en cualquier hoja.
//!
//! La geometría es de `editor_core::round`; aquí está lo que el usuario elige y qué trazos deja un
//! gesto. Lo que se previsualiza y lo que se guarda salen de la misma cuenta ([`pending`]).

use bevy::prelude::Resource;
use bevy_egui::egui;
use editor_core::document::{segment_lies_on_border, EditorDocument, ElementId};
use editor_core::round::{inside_paper, oval, ring, Circle, Radial, Stroke, CIRCLE_SIDES};
use editor_core::snapping::SnapKind;
use engine::planar::SegmentAssignment;

use crate::editor_ui::{snapped_stroke, DrawGesture, EditorTool, BORDER_OVERLAP_RATIO};

/// Lo elegido en «Simetría radial y círculos».
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct RoundToolsRes {
    /// Repetir alrededor del centro lo que se dibuja, se borra o cambia de montaña a valle.
    pub repeat: bool,
    pub copies: u32,
    pub mirror: bool,
    /// Con la herramienta Círculo: un óvalo en vez de un círculo.
    pub oval: bool,
    /// Lados de los círculos y óvalos que se dibujan.
    pub sides: u32,
    /// Cuántos se dibujan, uno dentro de otro, alternando montaña y valle.
    pub nested: u32,
}

impl Default for RoundToolsRes {
    fn default() -> Self {
        RoundToolsRes { repeat: false, copies: 8, mirror: false, oval: false, sides: 16, nested: 1 }
    }
}

impl RoundToolsRes {
    /// Las copias elegidas, alrededor del centro del papel.
    pub fn radial(&self, document: &EditorDocument) -> Radial {
        Radial { center: document.paper_center(), copies: self.copies, mirror: self.mirror }
    }

    /// `id` y, con la simetría puesta, sus copias.
    pub fn with_twins(&self, document: &EditorDocument, id: ElementId) -> Vec<ElementId> {
        if self.repeat {
            self.radial(document).twins(document, id)
        } else {
            vec![id]
        }
    }
}

/// Lo que quedaría si se soltara el botón ahora.
pub struct Pending {
    /// El arrastre, ya ajustado: de dónde a dónde.
    pub from: (f64, f64),
    pub to: (f64, f64),
    pub snap: SnapKind,
    /// Los trazos, copias incluidas y recortados al papel, y con qué pluma sale cada uno.
    pub strokes: Vec<(Stroke, SegmentAssignment)>,
}

/// La otra pluma de plegado.
fn opposite(pen: SegmentAssignment) -> SegmentAssignment {
    match pen {
        SegmentAssignment::Mountain => SegmentAssignment::Valley,
        SegmentAssignment::Valley => SegmentAssignment::Mountain,
        other => other,
    }
}

/// Los círculos u óvalos de un arrastre del centro hacia fuera, sin copias y sin recortar.
fn nested_rings(round: &RoundToolsRes, (center, to): Stroke) -> Vec<Vec<Stroke>> {
    let sides = round.sides as usize;
    let n = round.nested.max(1);
    (1..=n)
        .rev()
        .map(|k| {
            let k = f64::from(k) / f64::from(n);
            let to = (center.0 + k * (to.0 - center.0), center.1 + k * (to.1 - center.1));
            if round.oval {
                oval(center, to, sides)
            } else {
                ring(center, to, sides)
            }
        })
        .collect()
}

/// Los trazos de un gesto de dibujo. `None` si soltarlo ahora no haría nada.
pub fn pending(
    document: &EditorDocument,
    tool: EditorTool,
    pen: SegmentAssignment,
    round: &RoundToolsRes,
    gesture: DrawGesture,
    ctrl: bool,
) -> Option<Pending> {
    let (from, to, snap) = snapped_stroke(document, gesture, ctrl)?;
    let outline = document.paper_outline();
    let radial = round.radial(document);
    let plain = |strokes: Vec<Stroke>| strokes.into_iter().map(|s| (s, pen)).collect::<Vec<_>>();
    let strokes = match (tool, pen) {
        // Las tijeras cortan una vez, por donde se arrastra.
        (EditorTool::Circle, SegmentAssignment::Cut) if round.oval => {
            plain(oval(from, to, CIRCLE_SIDES))
        }
        (EditorTool::Circle, SegmentAssignment::Cut) => plain(ring(from, to, CIRCLE_SIDES)),
        (_, SegmentAssignment::Cut) => plain(vec![(from, to)]),
        (EditorTool::Circle, _) => {
            let tolerance = 1e-7 * document.paper_size();
            let mut out: Vec<(Stroke, SegmentAssignment)> = Vec::new();
            // Un círculo centrado en el centro de simetría, o en su eje, es su propia copia.
            let mut centers: Vec<(f64, f64)> = Vec::new();
            let copies = if round.repeat { radial.copies_of(from, to) } else { vec![(from, to)] };
            for (i, (center, _)) in copies.into_iter().enumerate() {
                let near = |c: &(f64, f64)| (c.0 - center.0).hypot(c.1 - center.1) <= tolerance;
                if !round.oval && centers.iter().any(near) {
                    continue;
                }
                centers.push(center);
                for (k, ring) in nested_rings(round, (from, to)).into_iter().enumerate() {
                    let pen = if k % 2 == 0 { pen } else { opposite(pen) };
                    // La copia de un óvalo es el óvalo girado: se gira trazo a trazo.
                    let copy = ring.into_iter().map(|(a, b)| match i {
                        0 => (a, b),
                        i => radial.copies_of(a, b)[i],
                    });
                    for piece in copy.flat_map(|(a, b)| inside_paper(&outline, a, b)) {
                        if !out.iter().any(|&(s, _)| same(s, piece, tolerance)) {
                            out.push((piece, pen));
                        }
                    }
                }
            }
            out
        }
        _ => {
            plain(
                inside_paper(&outline, from, to)
                    .into_iter()
                    .flat_map(|(a, b)| {
                        if round.repeat {
                            radial.strokes(&outline, a, b)
                        } else {
                            vec![(a, b)]
                        }
                    })
                    .collect(),
            )
        }
    };
    Some(Pending { from, to, snap, strokes })
}

fn same(s: Stroke, t: Stroke, tolerance: f64) -> bool {
    let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1) <= tolerance;
    (near(s.0, t.0) && near(s.1, t.1)) || (near(s.0, t.1) && near(s.1, t.0))
}

/// Aplica al documento un gesto de dibujo ya soltado. `None`: no había nada que hacer. `Err`: lo
/// que hay que decirle al usuario; el documento no cambia.
pub fn finish(
    document: &mut EditorDocument,
    tool: EditorTool,
    pen: SegmentAssignment,
    round: &RoundToolsRes,
    gesture: DrawGesture,
    ctrl: bool,
) -> Option<Result<(), String>> {
    use editor_core::paper_cut::CutError;
    let Pending { from, to, strokes, .. } = pending(document, tool, pen, round, gesture, ctrl)?;
    // La pluma de corte son TIJERAS: cambian la hoja, no dejan un trazo (ADR-0003 + Fase 8).
    if pen == SegmentAssignment::Cut {
        if tool == EditorTool::Circle {
            let radius = (to.0 - from.0).hypot(to.1 - from.1);
            let cut = if round.oval {
                document.cut_to_oval(from, to)
            } else {
                document.cut_to_circle(Circle { center: from, radius })
            };
            return Some(cut.map_err(|e| format!("Corte inválido: {e}")));
        }
        return Some(document.cut_paper(from, to).map_err(|e| {
            match e {
                // Un trazo interior dejaba antes una línea púrpura (ranura kirigami) que se leía como
                // un fallo: habías pedido cortar y el papel seguía entero.
                CutError::NotBorderToBorder => "Corte inválido: solo se corta de borde a borde. \
                                            Arrastra cruzando el papel de un lado al otro."
                    .to_string(),
                e => format!("Corte inválido: {e}"),
            }
        }));
    }
    // Un trazo sobre el borde no es un pliegue: ese tramo ya es el canto del papel. Pasa sin
    // buscarlo, porque el imán del borde y el de la rejilla llevan los extremos al contorno; y si
    // se guardara, reventaría al simular con un error que señala un punto aparentemente vacío.
    let tolerance = document.paper_size() * BORDER_OVERLAP_RATIO;
    if tool != EditorTool::Circle
        && segment_lies_on_border(&document.paper_outline(), from, to, tolerance)
    {
        return Some(Err(
            "Ese trazo cae sobre el borde del papel: el borde no es un pliegue".to_string()
        ));
    }
    if strokes.is_empty() {
        return Some(Err("Eso queda fuera del papel".to_string()));
    }
    let mut added = 0;
    for (stroke, pen) in strokes {
        added += document.add_creases(&[stroke], pen).ok()?.len();
    }
    (added > 0).then_some(Ok(()))
}

/// La ventanita de la barra.
pub fn panel(ui: &mut egui::Ui, round: &mut RoundToolsRes) {
    ui.checkbox(&mut round.repeat, "Repetir alrededor del centro")
        .on_hover_text("Lo que dibujes, borres o cambies con C se hace en todas las copias");
    ui.add_enabled_ui(round.repeat, |ui| {
        number_with_presets(ui, "Copias", &mut round.copies, 2..=64, &[4, 5, 6, 8, 12, 16]);
        ui.checkbox(&mut round.mirror, "Y en espejo")
            .on_hover_text("Cada copia, además, reflejada: pétalos simétricos");
    });
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Con la tecla O");
        ui.selectable_value(&mut round.oval, false, "Círculo");
        ui.selectable_value(&mut round.oval, true, "Óvalo");
    });
    let sides = 3..=CIRCLE_SIDES as u32;
    number_with_presets(ui, "Lados", &mut round.sides, sides, &[6, 8, 12, 16, 24, 48]);
    number_with_presets(ui, "Concéntricos", &mut round.nested, 1..=32, &[1, 3, 5, 8]);
    ui.weak(if round.oval {
        "Arrastra del centro a la esquina de la caja del óvalo. Con la pluma de corte, recorta la \
         hoja."
    } else {
        "Arrastra desde el centro. Con la pluma de corte, recorta la hoja en redondo."
    });
}

fn number_with_presets(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    presets: &[u32],
) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(value).range(range));
        for &n in presets {
            ui.selectable_value(value, n, n.to_string());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use SegmentAssignment::{Cut, Mountain, Valley};

    fn redondo() -> EditorDocument {
        EditorDocument::with_round_paper(2.0).unwrap()
    }

    fn con_copias(copies: u32, mirror: bool) -> RoundToolsRes {
        RoundToolsRes { repeat: true, copies, mirror, ..Default::default() }
    }

    fn arrastrar(
        doc: &mut EditorDocument,
        tool: EditorTool,
        pen: SegmentAssignment,
        round: &RoundToolsRes,
        (start, current): Stroke,
    ) -> Option<Result<(), String>> {
        finish(doc, tool, pen, round, DrawGesture { start, current }, false)
    }

    /// Sin simetría, dibujar es lo de siempre: un trazo, con sus extremos en la rejilla.
    #[test]
    fn sin_simetria_un_arrastre_es_un_trazo() {
        let mut d = EditorDocument::default();
        let r = RoundToolsRes::default();
        let hecho = arrastrar(&mut d, EditorTool::Draw, Mountain, &r, ((0.51, 0.0), (0.49, 1.99)));
        assert_eq!(hecho, Some(Ok(())));
        assert_eq!(d.elements()[0].kind.endpoints(), ((0.5, 0.0), (0.5, 2.0)));
        // Un clic suelto no hace nada, y sobre el borde se avisa.
        assert_eq!(
            arrastrar(&mut d, EditorTool::Draw, Mountain, &r, ((1.0, 1.0), (1.0, 1.0))),
            None
        );
        let borde = arrastrar(&mut d, EditorTool::Draw, Mountain, &r, ((0.0, 0.0), (2.0, 0.0)));
        assert!(borde.unwrap().unwrap_err().contains("borde"));
        assert_eq!(d.len(), 1);
    }

    /// Una estrella entera con un solo gesto, y lista para plegar.
    #[test]
    fn un_radio_con_simetria_dibuja_la_estrella() {
        let mut d = redondo();
        let hecho = arrastrar(
            &mut d,
            EditorTool::Draw,
            Valley,
            &con_copias(5, false),
            ((1.01, 1.0), (1.0, 1.99)),
        );
        assert_eq!(hecho, Some(Ok(())));
        assert_eq!(d.len(), 5);
        assert_eq!(d.to_crease_pattern().unwrap().faces.len(), 5);
        // Repetir el mismo gesto se ve, pero borrar uno los borra todos.
        let id = d.elements()[2].id;
        let todos = con_copias(5, false).with_twins(&d, id);
        assert_eq!(todos.len(), 5);
        assert_eq!(RoundToolsRes::default().with_twins(&d, id), [id]);
    }

    #[test]
    fn lo_que_sale_del_papel_redondo_se_recorta() {
        let mut d = redondo();
        // De esquina a esquina de la caja: por fuera del círculo no queda nada.
        let r = RoundToolsRes::default();
        arrastrar(&mut d, EditorTool::Draw, Mountain, &r, ((0.0, 0.0), (2.0, 2.0)));
        let (a, b) = d.elements()[0].kind.endpoints();
        assert!(((b.0 - a.0).hypot(b.1 - a.1) - 2.0).abs() < 0.01, "{a:?} {b:?}");
        assert!(d.to_crease_pattern().is_ok());
        let fuera = arrastrar(&mut d, EditorTool::Draw, Mountain, &r, ((0.0, 0.0), (0.0, 0.1)));
        assert!(fuera.is_none_or(|r| r.is_err()));
        assert_eq!(d.len(), 1);
    }

    #[test]
    fn el_circulo_tiene_los_lados_elegidos_y_no_se_repite_en_el_centro() {
        let mut d = redondo();
        let r = RoundToolsRes { sides: 12, ..con_copias(8, true) };
        arrastrar(&mut d, EditorTool::Circle, Valley, &r, ((1.0, 1.0), (1.0, 1.5)));
        assert_eq!(d.len(), 12);
        assert_eq!(d.to_crease_pattern().unwrap().faces.len(), 3, "se une solo al papel");
        // Fuera del centro, uno por copia; en el eje del espejo no salen dos encima.
        let mut d = redondo();
        arrastrar(&mut d, EditorTool::Circle, Valley, &r, ((1.0, 1.5), (1.0, 1.625)));
        assert_eq!(d.len(), 8 * 12);
    }

    /// Óvalos uno dentro de otro en una hoja rectangular: alternan montaña y valle y, aunque no
    /// tocan el borde, forman un patrón.
    #[test]
    fn ovalos_concentricos_en_una_hoja_rectangular() {
        let mut d = EditorDocument::with_rect_paper(3.0, 2.0, 8).unwrap();
        let r = RoundToolsRes { oval: true, nested: 3, sides: 24, ..Default::default() };
        let caja = ((1.5, 1.0), (2.625, 1.75));
        assert_eq!(arrastrar(&mut d, EditorTool::Circle, Mountain, &r, caja), Some(Ok(())));
        assert_eq!(d.len(), 3 * 24);
        let montes = d.elements().iter().filter(|e| {
            matches!(
                e.kind,
                editor_core::document::ElementKind::Crease { assignment: Mountain, .. }
            )
        });
        assert_eq!(montes.count(), 2 * 24, "el de fuera y el de dentro");
        assert_eq!(d.to_crease_pattern().unwrap().faces.len(), 7);
    }

    /// Un óvalo centrado se repite girado, como una flor; en un arrastre recto no hay óvalo.
    #[test]
    fn los_ovalos_se_repiten_girados() {
        let mut d = redondo();
        let r = RoundToolsRes { oval: true, sides: 16, ..con_copias(4, false) };
        arrastrar(&mut d, EditorTool::Circle, Valley, &r, ((1.0, 1.0), (1.75, 1.25)));
        // A 180 grados es él mismo: quedan dos óvalos cruzados.
        assert_eq!(d.len(), 2 * 16);
        let plano = arrastrar(&mut d, EditorTool::Circle, Valley, &r, ((1.0, 1.0), (1.75, 1.0)));
        assert!(plano.is_none_or(|r| r.is_err()));
    }

    #[test]
    fn cortar_con_el_circulo_deja_la_hoja_redonda() {
        let mut d = EditorDocument::default();
        let r = RoundToolsRes::default();
        let cabe = ((1.0, 1.0), (1.0, 1.75));
        assert_eq!(arrastrar(&mut d, EditorTool::Circle, Cut, &r, cabe), Some(Ok(())));
        assert!((d.round_paper().unwrap().radius - 0.75).abs() < 1e-9);
        let mut d = EditorDocument::default();
        let oval = RoundToolsRes { oval: true, ..r };
        let ancho = ((1.0, 1.0), (1.75, 1.5));
        assert_eq!(arrastrar(&mut d, EditorTool::Circle, Cut, &oval, ancho), Some(Ok(())));
        assert_eq!(d.paper_extent(), (1.5, 1.0));
        let mut d = EditorDocument::default();
        let sale = ((0.25, 0.25), (1.0, 0.25));
        assert!(arrastrar(&mut d, EditorTool::Circle, Cut, &r, sale).unwrap().is_err());
        assert_eq!(d, EditorDocument::default());
    }
}
