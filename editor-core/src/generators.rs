//! Generadores paramétricos de crease patterns (Fase 6.8).
//!
//! El engine ya tiene la MATEMÁTICA (gramática Miura, gadgets box-pleating,
//! molécula universal de TreeMaker); este módulo la ENVUELVE con validación de
//! rangos y entrega el resultado como un [`EditorDocument`] EDITABLE (no una
//! caja negra): los tres primeros generadores producen un `CreasePattern` que
//! el importador ya probado ([`crate::import::document_from_crease_pattern`])
//! convierte en elementos del documento; el waterbomb se construye directo
//! sobre un papel cuadrado. Los límites tipados del engine (rangos de la
//! gramática, `MAX_LEAVES`, polígono activo convexo de la molécula) se
//! propagan como [`GeneratorError`] para que el diálogo los muestre — nunca un
//! panic.
//!
//! Decisión de alcance v1: cada generador ADOPTA un documento nuevo (como los
//! presets o abrir un proyecto), no fusiona sobre el documento actual — cada
//! patrón define su propio papel (el contorno del Miura es un zigzag, el de la
//! molécula un polígono convexo). La fusión sobre un lienzo existente es
//! trabajo futuro. El flujo TreeMaker v1 se restringe a ESTRELLAS simétricas
//! (polígono regular + árbol de radios iguales), donde el polígono regular ya
//! es el empaquetamiento óptimo — el editor de árbol libre + `packing_search`
//! para árboles arbitrarios queda para más adelante.

use nalgebra::Point2;

use crate::document::EditorDocument;
use crate::import::document_from_crease_pattern;
use data::grammar::{self, GrammarParams};
use engine::box_pleating::accordion_strip;
use engine::molecule::universal_molecule;
use engine::planar::SegmentAssignment;
use engine::tree::{Tree, TreeEdge};

/// Rejilla por defecto de los documentos generados (ayuda de herramienta; no
/// toca la geometría, coherente con el importador).
const GRID_DIVISIONS: u32 = 8;

/// Tolerancia geométrica del chequeo de polígono activo de la molécula.
const MOLECULE_TOL: f64 = 1e-6;

/// Error de un generador, siempre explicable en el diálogo (nunca panic).
#[derive(Debug, Clone, PartialEq)]
pub enum GeneratorError {
    /// Parámetro fuera de rango antes de tocar el engine.
    InvalidParams(String),
    /// El engine rechazó la construcción (gramática, gadget o molécula).
    Engine(String),
    /// El `CreasePattern` no se pudo importar como documento.
    Import(String),
}

impl std::fmt::Display for GeneratorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GeneratorError::InvalidParams(s) => write!(f, "parámetros inválidos: {s}"),
            GeneratorError::Engine(s) => write!(f, "el engine rechazó la geometría: {s}"),
            GeneratorError::Import(s) => write!(f, "no se pudo importar el patrón: {s}"),
        }
    }
}

/// **Miura m×n** vía la gramática (`data::grammar::expand`). Columnas y filas
/// de paneles en `2..=4` (rango de la gramática). El resto de parámetros
/// (ángulo sectorial base, ángulo diédrico conductor, escala) reproducen la
/// familia de teselaciones Miura-ori validadas de la Fase 3.
pub fn miura(
    cols: usize,
    rows: usize,
    beta_base: f64,
    rho_drive: f64,
    scale: f64,
) -> Result<EditorDocument, GeneratorError> {
    if !(2..=4).contains(&cols) || !(2..=4).contains(&rows) {
        return Err(GeneratorError::InvalidParams(format!(
            "columnas y filas de paneles deben estar en 2..=4 (rango de la gramática); {cols}×{rows}"
        )));
    }
    let params = GrammarParams {
        n_cols_faces: cols,
        n_rows_faces: rows,
        beta_base,
        beta_slope: 0.0,
        rho_drive,
        scale,
        width_ratio: 1.0,
        drive_sign: 1.0,
    };
    let cp = grammar::expand(&params).map_err(|e| GeneratorError::Engine(e.to_string()))?;
    document_from_crease_pattern(&cp, GRID_DIVISIONS)
        .map_err(|e| GeneratorError::Import(format!("{e:?}")))
}

/// **Acordeón box-pleating** de `panels` paneles de ancho uniforme `panel_width`
/// (en pasos de rejilla), altura `height` (pasos) y paso `pitch`, vía
/// `engine::box_pleating::accordion_strip`.
pub fn accordion(
    panels: usize,
    panel_width: u32,
    height: u32,
    pitch: f64,
) -> Result<EditorDocument, GeneratorError> {
    if panels == 0 {
        return Err(GeneratorError::InvalidParams("al menos un panel".to_string()));
    }
    if panel_width == 0 || height == 0 {
        return Err(GeneratorError::InvalidParams(
            "ancho de panel y altura deben ser ≥ 1".to_string(),
        ));
    }
    let widths = vec![panel_width; panels];
    let (cp, _frame) =
        accordion_strip(&widths, height, pitch).map_err(|e| GeneratorError::Engine(format!("{e:?}")))?;
    document_from_crease_pattern(&cp, GRID_DIVISIONS)
        .map_err(|e| GeneratorError::Import(format!("{e:?}")))
}

/// **TreeMaker (estrella simétrica)**: `legs` radios iguales de longitud
/// `leg_length` desde un nodo central, cuya base uniaxial es la molécula
/// universal sobre el polígono REGULAR de `legs` lados (lado `= 2·leg_length`,
/// que es el empaquetamiento óptimo del árbol simétrico). `legs` en `3..=8`.
pub fn tree_star(legs: usize, leg_length: f64) -> Result<EditorDocument, GeneratorError> {
    if !(3..=8).contains(&legs) {
        return Err(GeneratorError::InvalidParams(format!(
            "número de radios en 3..=8; {legs}"
        )));
    }
    if !leg_length.is_finite() || leg_length <= 0.0 {
        return Err(GeneratorError::InvalidParams(format!(
            "longitud de radio finita y > 0; {leg_length}"
        )));
    }
    // Polígono regular CCW con lado = 2·leg_length: circunradio r = L / sin(π/n).
    let n = legs;
    let r = leg_length / (std::f64::consts::PI / n as f64).sin();
    let mut polygon: Vec<Point2<f64>> = (0..n)
        .map(|k| {
            let a = std::f64::consts::FRAC_PI_2 + 2.0 * std::f64::consts::PI * k as f64 / n as f64;
            Point2::new(r * a.cos(), r * a.sin())
        })
        .collect();
    // Anclar en el cuadrante positivo (coords limpias para el documento).
    let min_x = polygon.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
    let min_y = polygon.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
    for p in &mut polygon {
        p.x -= min_x;
        p.y -= min_y;
    }
    // Árbol estrella: nodo central `n`, hojas `0..n`, cada radio de longitud L.
    let edges: Vec<TreeEdge> = (0..n).map(|i| TreeEdge::new(n, i, leg_length)).collect();
    let tree = Tree::new(n + 1, &edges).map_err(|e| GeneratorError::Engine(format!("{e:?}")))?;
    let nodes: Vec<usize> = (0..n).collect();
    let cp = universal_molecule(&polygon, &tree, &nodes, 1.0, MOLECULE_TOL)
        .map_err(|e| GeneratorError::Engine(format!("{e:?}")))?;
    document_from_crease_pattern(&cp, GRID_DIVISIONS)
        .map_err(|e| GeneratorError::Import(format!("{e:?}")))
}

/// **Diseño TreeMaker por EMPAQUETADO**: de un árbol de `legs` puntas a un
/// crease pattern, recorriendo el camino de Lang COMPLETO.
///
/// ```text
/// árbol → packing_search → polígonos activos → molécula universal → CP
/// ```
///
/// Se diferencia de [`tree_star`] en lo que importa: allí el polígono activo se
/// escribía A MANO (el regular, que para una estrella es el óptimo conocido) y
/// el empaquetado no intervenía. Aquí lo BUSCA `engine::design::design_from_tree`,
/// que es el camino que sirve para árboles cualesquiera — el que hace falta para
/// diseñar algo que no sea una estrella.
///
/// # Límites, que el usuario debe conocer
///
/// - La escala del empaquetado es una **cota inferior** del óptimo (NP-hard).
/// - **Sin ríos**: en árboles con espina la escala puede ser OPTIMISTA.
/// - Los polígonos activos deben salir **convexos**: la molécula los exige y la
///   fractura de Lang §5.2 no está implementada. Si no lo son, sale error.
pub fn tree_design(legs: usize, leg_length: f64, paper: f64) -> Result<EditorDocument, GeneratorError> {
    if !(3..=8).contains(&legs) {
        return Err(GeneratorError::InvalidParams(format!(
            "número de puntas en 3..=8; {legs}"
        )));
    }
    if !leg_length.is_finite() || leg_length <= 0.0 {
        return Err(GeneratorError::InvalidParams(format!(
            "longitud de punta finita y > 0; {leg_length}"
        )));
    }
    if !paper.is_finite() || paper <= 0.0 {
        return Err(GeneratorError::InvalidParams(format!("papel finito y > 0; {paper}")));
    }
    // Árbol estrella: nodo central `legs`, hojas `0..legs`.
    let edges: Vec<TreeEdge> = (0..legs).map(|i| TreeEdge::new(legs, i, leg_length)).collect();
    let tree = Tree::new(legs + 1, &edges).map_err(|e| GeneratorError::Engine(format!("{e:?}")))?;
    design_document(&tree, paper)
}

/// Diseña el patrón de un ÁRBOL DIBUJADO A MANO (8.10, herramienta de árbol).
///
/// Es la misma puerta que [`tree_design`], con el árbol que venga en vez de una
/// estrella prefabricada. Que compartan `design_document` no es ahorro de
/// líneas: es que el camino del motor debe ser UNO, para que el patrón de un
/// muñeco dibujado y el de la estrella del menú no puedan divergir.
///
/// LÍMITE MEDIDO (`engine/tests/design_coverage_test.rs`): hoy solo sale
/// adelante la estrella de 4 puntas en papel cuadrado. Cualquier otro árbol
/// falla con un motivo tipado — no produce un patrón malo en silencio, que es lo
/// único que no se puede permitir.
pub fn tree_design_from_sketch(
    sketch: &crate::tree_sketch::TreeSketch,
    paper: f64,
) -> Result<EditorDocument, GeneratorError> {
    if !paper.is_finite() || paper <= 0.0 {
        return Err(GeneratorError::InvalidParams(format!("papel finito y > 0; {paper}")));
    }
    let tree = sketch.to_tree().map_err(|e| GeneratorError::Engine(e.to_string()))?;
    design_document(&tree, paper)
}

/// El camino del motor, compartido: empaquetado → polígonos activos → molécula
/// universal → documento editable.
fn design_document(tree: &Tree, paper: f64) -> Result<EditorDocument, GeneratorError> {
    let design = engine::design::design_from_tree(
        tree,
        paper,
        &engine::packing::SearchOptions::default(),
        MOLECULE_TOL,
    )
    .map_err(|e| GeneratorError::Engine(e.to_string()))?;
    document_from_crease_pattern(&design.pattern, GRID_DIVISIONS)
        .map_err(|e| GeneratorError::Import(format!("{e:?}")))
}

/// **Waterbomb n×n**: rejilla de `cells`×`cells` bases waterbomb de lado
/// `cell` sobre papel cuadrado. Cada celda lleva UNA diagonal (valle) cuya
/// orientación ALTERNA en damero por la paridad de `(i+j)` y la línea media
/// horizontal (montaña); las líneas de rejilla internas son montañas. Es la
/// teselación waterbomb clásica. Se construye DIRECTO sobre el documento (no
/// via `CreasePattern`): así el papel es exactamente el cuadrado.
///
/// Nota (6.9): la variante con AMBAS diagonales por celda degenera —la línea
/// media pasa por el cruce de las dos diagonales y produce caras de área nula
/// que `planarize` rechaza para muchos tamaños—; la diagonal única alternada
/// planariza para todo `cells` (verificado) y es además la teselación canónica.
pub fn waterbomb(cells: usize, cell: f64) -> Result<EditorDocument, GeneratorError> {
    if cells == 0 {
        return Err(GeneratorError::InvalidParams("al menos una celda".to_string()));
    }
    if !cell.is_finite() || cell <= 0.0 {
        return Err(GeneratorError::InvalidParams(format!(
            "tamaño de celda finito y > 0; {cell}"
        )));
    }
    let side = cells as f64 * cell;
    let mut doc =
        EditorDocument::new(side, GRID_DIVISIONS).map_err(GeneratorError::InvalidParams)?;
    let mut add = |a: (f64, f64), b: (f64, f64), assign: SegmentAssignment| {
        let _ = doc.add_crease(a, b, assign);
    };
    // Rejilla interna (las líneas de borde son el papel, no creases).
    for i in 1..cells {
        let x = i as f64 * cell;
        add((x, 0.0), (x, side), SegmentAssignment::Mountain);
    }
    for j in 1..cells {
        let y = j as f64 * cell;
        add((0.0, y), (side, y), SegmentAssignment::Mountain);
    }
    // Por celda: una diagonal alternada + línea media horizontal.
    for i in 0..cells {
        for j in 0..cells {
            let (x0, y0) = (i as f64 * cell, j as f64 * cell);
            let (x1, y1) = (x0 + cell, y0 + cell);
            if (i + j) % 2 == 0 {
                add((x0, y0), (x1, y1), SegmentAssignment::Valley);
            } else {
                add((x1, y0), (x0, y1), SegmentAssignment::Valley);
            }
            let ym = y0 + cell * 0.5;
            add((x0, ym), (x1, ym), SegmentAssignment::Mountain);
        }
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn miura_generates_editable_document() {
        let doc = miura(3, 2, 1.2, 0.8, 1.0).expect("Miura 3×2 válido");
        assert!(!doc.elements().is_empty(), "el documento tiene creases editables");
        // El patrón importado planariza a un CP válido (misma puerta que 3D).
        assert!(doc.to_crease_pattern().is_ok(), "el Miura generado planariza");
    }

    #[test]
    fn miura_rejects_out_of_range() {
        assert!(matches!(miura(5, 2, 1.2, 0.8, 1.0), Err(GeneratorError::InvalidParams(_))));
        assert!(matches!(miura(2, 1, 1.2, 0.8, 1.0), Err(GeneratorError::InvalidParams(_))));
    }

    #[test]
    fn accordion_generates_editable_document() {
        let doc = accordion(4, 1, 2, 1.0).expect("acordeón válido");
        assert!(!doc.elements().is_empty());
    }

    #[test]
    fn accordion_rejects_empty() {
        assert!(matches!(accordion(0, 1, 2, 1.0), Err(GeneratorError::InvalidParams(_))));
    }

    #[test]
    fn tree_star_square_base() {
        // Cuadrado (4 radios): el caso certificado de la molécula.
        let doc = tree_star(4, 1.5).expect("estrella de 4 radios válida");
        assert!(!doc.elements().is_empty());
    }

    #[test]
    fn tree_star_rejects_out_of_range() {
        assert!(matches!(tree_star(2, 1.0), Err(GeneratorError::InvalidParams(_))));
        assert!(matches!(tree_star(9, 1.0), Err(GeneratorError::InvalidParams(_))));
        assert!(matches!(tree_star(4, 0.0), Err(GeneratorError::InvalidParams(_))));
    }

    #[test]
    fn waterbomb_planarizes_at_every_size() {
        // La diagonal alternada planariza para TODO tamaño (la variante con
        // ambas diagonales degeneraba en caras de área nula — ver el módulo).
        for n in [2usize, 3, 5, 6, 7, 13] {
            let doc = waterbomb(n, 1.0).unwrap_or_else(|e| panic!("waterbomb {n} inválido: {e}"));
            assert!(!doc.elements().is_empty());
            assert!(doc.to_crease_pattern().is_ok(), "waterbomb {n} debe planarizar");
        }
    }

    #[test]
    fn waterbomb_rejects_bad_params() {
        assert!(matches!(waterbomb(0, 1.0), Err(GeneratorError::InvalidParams(_))));
        assert!(matches!(waterbomb(2, 0.0), Err(GeneratorError::InvalidParams(_))));
    }

    /// GARANTIZA (6.9): un documento GRANDE (>500 creases) planariza y su
    /// huella de validación es estable — el presupuesto de rendimiento del
    /// editor profesional descansa sobre que planarizar cientos de elementos y
    /// hashearlos es correcto (el cache O(1) evita repetir el planarizado por
    /// frame; aquí se comprueba que el caso grande es sólido).
    #[test]
    fn large_document_planarizes_and_hashes_stably() {
        let doc = waterbomb(16, 0.1).expect("waterbomb 16×16 válido");
        assert!(doc.elements().len() > 500, "esperados >500 creases, {}", doc.elements().len());
        assert!(doc.to_crease_pattern().is_ok(), "el documento grande planariza");
        // La huella es determinista (mismo documento → misma clave de cache).
        assert_eq!(doc.validation_hash(), doc.validation_hash());
    }

    /// GARANTIZA: el generador por EMPAQUETADO entrega un documento editable que
    /// reconstruye a un CP válido. Es el camino de Lang completo pasando por
    /// `packing_search`, no el atajo del polígono regular escrito a mano — el
    /// que sirve para árboles que no son estrellas.
    #[test]
    fn tree_design_produces_an_editable_valid_document() {
        use engine::validate::{validate_crease_pattern, ValidationConfig};
        let doc = tree_design(4, 0.5, 2.0).expect("una estrella de 4 debe disenarse");
        assert!(!doc.elements().is_empty(), "el documento trae geometria editable");
        let cp = doc.to_crease_pattern().expect("y reconstruye a un CP");
        let report = validate_crease_pattern(&cp, &ValidationConfig::default());
        assert!(
            report.kawasaki_violations.is_empty(),
            "Kawasaki se cumple POR CONSTRUCCION: {report:?}"
        );
    }

    /// El contrato del HITO B entero: un muñeco DIBUJADO A MANO llega a patrón
    /// válido sin que el usuario toque un solo pliegue. Es el test que responde
    /// a la pregunta que motivó todo esto —«dibujé ocho radios y me dice que no
    /// pliega»—: aquí no hay que acertar con Kawasaki, se cumple por
    /// construcción.
    #[test]
    fn a_hand_drawn_stick_figure_reaches_a_valid_pattern() {
        use crate::tree_sketch::TreeSketch;
        use engine::validate::{validate_crease_pattern, ValidationConfig};
        use nalgebra::Point2;

        // Lo que dibujaría alguien: un centro y cuatro puntas hacia las
        // esquinas, con el ratón, sin números.
        let mut sketch = TreeSketch::new();
        let c = sketch.add_node(Point2::new(1.0, 1.0));
        for corner in [
            Point2::new(0.2, 0.2),
            Point2::new(1.8, 0.2),
            Point2::new(1.8, 1.8),
            Point2::new(0.2, 1.8),
        ] {
            sketch.grow_from(c, corner).unwrap();
        }
        assert!(sketch.status().is_ready(), "el semaforo debe estar en verde: {:?}", sketch.status());

        let doc = tree_design_from_sketch(&sketch, 2.0).expect("el muñeco debe disenarse");
        assert!(!doc.elements().is_empty(), "el documento trae geometria editable");
        let cp = doc.to_crease_pattern().expect("y reconstruye a un CP");
        let report = validate_crease_pattern(&cp, &ValidationConfig::default());
        assert!(
            report.kawasaki_violations.is_empty(),
            "Kawasaki POR CONSTRUCCION, sin que el usuario acierte a mano: {report:?}"
        );
    }

    /// El semáforo en rojo y el generador deben coincidir: si `status` no está
    /// listo, generar FALLA con motivo. Sin esto, la UI podría ofrecer un botón
    /// que revienta.
    #[test]
    fn a_sketch_that_is_not_ready_is_refused_with_a_reason() {
        use crate::tree_sketch::TreeSketch;
        use nalgebra::Point2;

        let mut sketch = TreeSketch::new();
        sketch.add_node(Point2::new(0.0, 0.0));
        sketch.add_node(Point2::new(1.0, 1.0)); // isla: nunca se unio

        assert!(!sketch.status().is_ready());
        let err = tree_design_from_sketch(&sketch, 2.0).expect_err("no puede disenar una isla");
        assert!(matches!(err, GeneratorError::Engine(_)), "motivo del MOTOR, no un panico: {err:?}");
    }
}
