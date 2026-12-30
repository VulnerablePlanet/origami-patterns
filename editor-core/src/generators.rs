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
use crate::round::{at_angle, exit_point, ring, PolarGrid, Radial};
use data::grammar::{self, GrammarParams};
use engine::box_pleating::accordion_strip;
use engine::cp::{CreaseAssignment, CreasePattern};
use engine::grid_design::{GridDesign, GridDesignOptions, GridDesigner, Ridge};
use engine::molecule::universal_molecule;
use engine::planar::SegmentAssignment;
use engine::tree::{Tree, TreeEdge};

/// Rejilla por defecto de los documentos generados (ayuda de herramienta; no
/// toca la geometría, coherente con el importador).
const GRID_DIVISIONS: u32 = 8;

/// Rejilla de papel hasta la que el editor enseña también las medias unidades.
const MAX_HALF_UNIT_GRID: u32 = 32;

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

/// Reasigna montaña/valle sobre un Miura de la gramática para que PLIEGUE
/// PLANO, conservando su geometría y las magnitudes de sus ángulos.
///
/// # Por qué hace falta (medido, 8.11)
///
/// `data::grammar` construye la asignación según su especificación
/// (`docs/grammar-three-units.md` §5.2): las horizontales alternan con la
/// COLUMNA (`σ = (−1)^j`) y las verticales son todas del mismo signo. Esa regla
/// garantiza Kawasaki (§5) y Maekawa (§5.4) — y nadie comprobó
/// **Big-Little-Big**, que es una condición ADICIONAL necesaria para plegar
/// plano. El propio `flat_fold::local_flat_foldability_check` avisa de que es
/// «estrictamente más fuerte que kawasaki + maekawa juntos».
///
/// El fallo tiene una causa exacta: en cada vértice interior los sectores son
/// (57°, 57°, 123°, 123°), y BLB exige que la valle solitaria caiga ENTRE los
/// dos sectores pequeños. La posición de esos sectores alterna con la FILA —el
/// zigzag desplaza las filas alternas—, mientras que la asignación alterna con
/// la COLUMNA. Coinciden solo cuando `i` y `j` tienen la misma paridad, así que
/// falla la mitad de los vértices: 0 violaciones en 2×2 (un solo vértice
/// interior), 2 en 3×3, 4 en 4×4.
///
/// # La regla, y por qué es la de aquí y no la de la gramática
///
/// Es la imagen especular de la suya: **las horizontales todas montaña, las
/// verticales alternando por FILA**. Al alternar por fila, las dos verticales de
/// un vértice —la de arriba y la de abajo— caen siempre en filas de paridad
/// distinta y salen opuestas: 2 horizontales montaña + 1 vertical montaña + 1
/// valle = 3M/1V, que es Maekawa. Y la valle queda donde BLB la quiere.
///
/// No se eligió a ojo: se buscó exhaustivamente sobre las 256 reglas
/// paramétricas (horizontal y vertical, cada una por paridad de fila y columna)
/// exigiendo cero violaciones de los tres checks a la vez en 54 configuraciones
/// —tamaños de 2×2 a 4×4 con β y ρ variados—. Sobrevivieron 18; esta es la más
/// simple, y la única que no necesita mirar la columna para nada.
///
/// # Qué NO cambia
///
/// La geometría, las magnitudes de los ángulos (que son cinemáticas, salen de
/// `analytic::collinear_from_zigzag`) y la plegabilidad rígida: medido caso a
/// caso, `bar_hinge_solve` resuelve exactamente los mismos 5 de 9 tamaños antes
/// y después. Solo cambia el SIGNO, que es lo que dice hacia dónde dobla cada
/// pliegue.
///
/// # Por qué aquí y no en `data::grammar`
///
/// Arreglarlo en la gramática invalidaría los datasets ya generados y dejaría el
/// código en desacuerdo con su especificación, que es un documento del proyecto.
/// La gramática sirve al dataset y promete lo que promete; este generador sirve
/// al usuario del editor, que pide un Miura y espera que pliegue. Se deja
/// constancia de que ya NO emiten el mismo patrón.
///
/// La regla se aplica leyendo la GEOMETRÍA de cada pliegue (horizontal = sus dos
/// extremos comparten `y`), no el orden en que `expand` los emite: así un cambio
/// de orden en la gramática no rompe esto en silencio.
fn reassign_for_flat_foldability(cp: &mut CreasePattern, row_height: f64) {
    for crease in cp.creases.iter_mut() {
        if !matches!(crease.assignment, CreaseAssignment::Mountain | CreaseAssignment::Valley) {
            continue; // el marco exterior no se toca
        }
        let (a, b) = (cp.vertices[crease.v0].position, cp.vertices[crease.v1].position);
        let horizontal = (a.y - b.y).abs() <= row_height * 1e-9;
        // Alterna por COLUMNA, y las dos familias en FASES OPUESTAS. La columna es el TECHO
        // (11.0c): un pliegue que arranca en una fila desplazada (x = j + s, con s = cot β > 0 en
        // filas) cae SIEMPRE en la columna siguiente a la de su vecino sin desplazar (x = j). Con
        // `round` eso solo pasaba si s ≥ 0,5, es decir con β < ~1,107: con β 1,2, el valor por
        // defecto del diálogo, las filas desplazadas no cambiaban de fase y la M/V rompía
        // Big-Little-Big. La guardia −1e-9 es para el x = j exacto con ruido de coma flotante por
        // encima, que el techo subiría una columna entera.
        let columna = (a.x.min(b.x) / row_height - 1e-9).ceil() as i64;
        let paridad = if horizontal { 0 } else { 1 };
        let valley = (columna + paridad).rem_euclid(2) == 0;
        crease.assignment =
            if valley { CreaseAssignment::Valley } else { CreaseAssignment::Mountain };
        // El signo del ángulo sigue a la asignación (valle +, montaña −, el
        // convenio de `planar`); la MAGNITUD se conserva porque es la que sale
        // de la cinemática del vértice, y esa no se discute.
        let mag = crease.target_fold_angle.abs();
        crease.target_fold_angle = if valley { mag } else { -mag };
    }
}

/// **Miura m×n** vía la gramática (`data::grammar::expand`). Columnas y filas
/// de paneles en `2..=4` (rango de la gramática). El resto de parámetros
/// (ángulo sectorial base, ángulo diédrico conductor, escala) reproducen la
/// familia de teselaciones Miura-ori validadas de la Fase 3.
///
/// La asignación montaña/valle NO es la que emite la gramática: se recalcula
/// para que el patrón PLIEGUE PLANO. Ver [`reassign_for_flat_foldability`], que
/// explica el porqué y qué se conserva.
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
    let mut cp = grammar::expand(&params).map_err(|e| GeneratorError::Engine(e.to_string()))?;
    reassign_for_flat_foldability(&mut cp, scale);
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
    let (cp, _frame) = accordion_strip(&widths, height, pitch)
        .map_err(|e| GeneratorError::Engine(format!("{e:?}")))?;
    document_from_crease_pattern(&cp, GRID_DIVISIONS)
        .map_err(|e| GeneratorError::Import(format!("{e:?}")))
}

/// **TreeMaker (estrella simétrica)**: `legs` radios iguales de longitud
/// `leg_length` desde un nodo central, cuya base uniaxial es la molécula
/// universal sobre el polígono REGULAR de `legs` lados (lado `= 2·leg_length`,
/// que es el empaquetamiento óptimo del árbol simétrico). `legs` en `3..=8`.
pub fn tree_star(legs: usize, leg_length: f64) -> Result<EditorDocument, GeneratorError> {
    if !(3..=8).contains(&legs) {
        return Err(GeneratorError::InvalidParams(format!("número de radios en 3..=8; {legs}")));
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
/// el empaquetado no intervenía. Aquí lo BUSCA `engine::design::design_from_tree`.
/// Para un árbol cualquiera, [`tree_pattern`]: este camino resuelve muy pocos.
///
/// # Límites, que el usuario debe conocer
///
/// - La escala del empaquetado es una **cota inferior** del óptimo (NP-hard).
/// - **Sin ríos**: en árboles con espina la escala puede ser OPTIMISTA.
/// - Los polígonos activos deben salir **convexos**: la molécula los exige y la
///   fractura de Lang §5.2 no está implementada. Si no lo son, sale error.
pub fn tree_design(
    legs: usize,
    leg_length: f64,
    paper: f64,
) -> Result<EditorDocument, GeneratorError> {
    if !(3..=8).contains(&legs) {
        return Err(GeneratorError::InvalidParams(format!("número de puntas en 3..=8; {legs}")));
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

/// Un patrón sacado de un árbol dibujado, listo para editar.
#[derive(Debug, Clone)]
pub struct TreePattern {
    pub document: EditorDocument,
    /// Lado del papel en unidades de rejilla.
    pub grid: u32,
    /// Lo que más se aparta un hueso de su longitud al llevarlo a la rejilla (0,05 = 5 %).
    pub length_error: f64,
    /// ¿Salió simétrico? `None` si no se pidió o el árbol no lo es.
    pub symmetric: Option<bool>,
    /// Las puntas del tronco que un cuerpo ancho ha obligado a alargar, y cuántas unidades de rejilla.
    pub longer: Vec<(String, u32)>,
    /// Las crestas del tronco, en el orden del árbol.
    pub ridges: Vec<RidgeMade>,
    /// Con el cuerpo ancho, cuánto asoman los lados más allá de la espalda, contando los dos extremos, en
    /// unidades de rejilla.
    pub sides_past: f64,
}

/// Una cresta ya puesta. Va a la unidad de rejilla libre más cercana, así que puede no ser la pedida.
#[derive(Debug, Clone, PartialEq)]
pub struct RidgeMade {
    /// El nombre de su aleta.
    pub name: String,
    /// Dónde ha quedado: la parte del hueso recorrida, desde el mismo extremo que se pidió.
    pub at: f64,
    /// Cuánto sobresale, también en partes del hueso.
    pub height: f64,
}

/// Del ÁRBOL DIBUJADO al patrón, por plegado en rejilla ([`engine::grid_design`]), como trabajo
/// reanudable: con muchas puntas son segundos, y la ventana no puede esperar.
pub struct TreePatternJob {
    designer: GridDesigner,
    /// De cada nodo del árbol, su nombre.
    names: Vec<String>,
}

/// La pareja de cada nodo si el dibujo es simétrico de izquierda a derecha.
fn drawn_twins(sketch: &crate::tree_sketch::TreeSketch) -> Option<Vec<usize>> {
    (0..sketch.nodes().len()).map(|i| sketch.twin(i)).collect()
}

impl TreePatternJob {
    pub fn new(
        sketch: &crate::tree_sketch::TreeSketch,
        paper: f64,
        symmetric: bool,
    ) -> Result<TreePatternJob, GeneratorError> {
        if !paper.is_finite() || paper <= 0.0 {
            return Err(GeneratorError::InvalidParams(format!("papel finito y > 0; {paper}")));
        }
        let tree = sketch.to_tree().map_err(|e| GeneratorError::Engine(e.to_string()))?;
        // Un cuerpo ancho se abre por el eje: sin simetría no lo hay.
        let symmetric = symmetric || sketch.body_width().is_some();
        let options = GridDesignOptions { symmetric, ..Default::default() };
        let designer = GridDesigner::new(&tree, paper, options)
            .map_err(|e| GeneratorError::Engine(e.to_string()))?;
        let mut designer = match drawn_twins(sketch) {
            Some(twins) => designer.with_twins(twins),
            None => designer,
        };
        let ridges: Vec<Ridge> = sketch
            .ridges()
            .iter()
            .map(|r| Ridge { bone: r.bone, at: r.at, height: r.height })
            .collect();
        if let Some(width) = sketch.body_width() {
            designer = designer
                .with_body(&tree, width, &ridges)
                .map_err(|e| GeneratorError::InvalidParams(e.to_string()))?;
        } else if !ridges.is_empty() {
            return Err(GeneratorError::InvalidParams(
                "las crestas cruzan la espalda: hace falta un cuerpo ancho".to_string(),
            ));
        }
        Ok(TreePatternJob {
            designer,
            names: (0..sketch.nodes().len()).map(|i| sketch.handle(i)).collect(),
        })
    }

    /// Una rejilla de al menos `grid` unidades. La figura sale más pequeña y sobra más papel.
    pub fn with_min_grid(mut self, grid: u32) -> TreePatternJob {
        self.designer.set_min_grid(i32::try_from(grid).unwrap_or(i32::MAX));
        self
    }

    /// Los nombres de los nodos con los que añade cada cresta, su punta y de dónde sale, y cómo han quedado.
    fn name_ridges(&self, design: &GridDesign) -> (Vec<String>, Vec<RidgeMade>) {
        let mut names = self.names.clone();
        names.resize(design.tree.parent.len(), String::new());
        let mut free = (1..).map(|k| format!("ridge {k}")).filter(|n| !self.names.contains(n));
        let mut made = Vec::new();
        for placed in &design.ridges {
            let name = free.next().unwrap_or_default();
            let joint = design.tree.parent[placed.tip];
            names[joint] = format!("{name} base");
            names[placed.tip].clone_from(&name);
            made.push(RidgeMade {
                name,
                at: f64::from(placed.at) / f64::from(placed.of),
                height: f64::from(placed.height) / f64::from(placed.of),
            });
        }
        (names, made)
    }

    /// Un paso, de décimas de segundo como mucho. `None` = hay que seguir.
    pub fn step(
        &mut self,
        keep_going: &mut dyn FnMut() -> bool,
    ) -> Option<Result<TreePattern, GeneratorError>> {
        Some(match self.designer.step(keep_going)? {
            Ok(design) => {
                let grid = design.grid.unsigned_abs();
                let (names, ridges) = self.name_ridges(&design);
                // La rejilla del editor pasa por los vértices del patrón, que van de media en
                // media unidad; si quedaría demasiado densa, por las unidades.
                let divisions = if grid <= MAX_HALF_UNIT_GRID { 2 * grid } else { grid };
                document_from_crease_pattern(&design.pattern, divisions)
                    .map(|mut document| {
                        document.set_flaps(crate::flaps::flaps_of(
                            &design,
                            document.paper_size(),
                            &names,
                        ));
                        TreePattern {
                            document,
                            grid,
                            length_error: design.length_error,
                            longer: design
                                .longer
                                .iter()
                                .map(|&(n, by)| (self.names[n].clone(), by.unsigned_abs()))
                                .collect(),
                            ridges,
                            sides_past: f64::from(design.sides_past) / 2.0,
                            symmetric: self
                                .designer
                                .is_symmetric()
                                .then_some(design.axis.is_some()),
                        }
                    })
                    .map_err(|e| GeneratorError::Import(format!("{e:?}")))
            }
            Err(e) => Err(GeneratorError::Engine(e.to_string())),
        })
    }
}

/// [`TreePatternJob`] de una vez, simétrico si el árbol lo es.
pub fn tree_pattern(
    sketch: &crate::tree_sketch::TreeSketch,
    paper: f64,
) -> Result<TreePattern, GeneratorError> {
    let mut job = TreePatternJob::new(sketch, paper, true)?;
    loop {
        if let Some(result) = job.step(&mut || true) {
            return result;
        }
    }
}

/// El camino de los círculos: empaquetado → polígonos activos → molécula universal → documento.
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

/// **Waterbomb n×n**: rejilla de `cells`×`cells` bases waterbomb de lado `cell`
/// sobre papel cuadrado. Cada celda lleva sus DOS diagonales; las líneas de
/// rejilla internas cierran las celdas. Se construye DIRECTO sobre el documento
/// (no vía `CreasePattern`): así el papel es exactamente el cuadrado.
///
/// # La versión anterior no plegaba, y por qué (medido)
///
/// Hasta 8.11 esto ponía UNA diagonal por celda —alternada en damero— más la
/// línea media horizontal. Esa geometría **viola Kawasaki en el centro de cada
/// celda**, y no por poco: la diagonal cruza la media horizontal formando
/// sectores de 45°/135°/45°/135°, y Kawasaki exige que los alternos sumen 180°.
/// 45 + 45 = 90. Medido: 1 violación en 1×1, 4 en 2×2, 9 en 3×3 — una por celda.
/// El patrón no era una waterbomb; era una rejilla con rayas que no pliega.
///
/// La nota antigua decía que la variante con ambas diagonales «degenera y
/// produce caras de área nula». Era cierto **con la línea media**, que pasa por
/// el cruce de las dos diagonales. Sin ella no hay degeneración: los dos
/// vértices que quedan son el centro de celda (4 sectores de 90°) y el cruce de
/// rejilla (8 sectores de 45°), y Kawasaki se cumple en ambos por simetría.
///
/// # La asignación, y por qué es asimétrica
///
/// Todas las líneas de rejilla son VALLE; de las cuatro semidiagonales de cada
/// celda, tres son montaña y la del noroeste valle. Sale así:
///
/// * centro de celda (grado 4): **3M/1V**
/// * cruce de rejilla (grado 8): 4 valles de rejilla más las semidiagonales que
///   llegan de las cuatro celdas vecinas (3M/1V) → **3M/5V**
///
/// Los dos cumplen Maekawa (`|M − V| = 2`). Y esa asimetría —¿por qué el
/// noroeste y no los cuatro iguales?— no es una arbitrariedad que se pueda
/// pulir: Maekawa PROHÍBE la asignación simétrica. Un vértice de grado 4 con dos
/// montañas y dos valles da diferencia 0, y ningún patrón con esa cuenta pliega
/// plano. La simetría del dibujo y la plegabilidad son incompatibles aquí.
///
/// La regla no se eligió a ojo: se buscó exhaustivamente sobre el espacio de
/// reglas paramétricas (diagonal por cuadrante y paridad, rejilla por paridad),
/// exigiendo cero violaciones de Kawasaki, Maekawa y plano-plegabilidad local
/// SIMULTÁNEAMENTE en 1×1, 2×2, 3×3 y 4×4. Sobrevivieron 400; esta es la más
/// simple de todas —la única que no necesita alternar nada en damero— y se
/// verificó después hasta 12×12 y con tamaños de celda de 0.25 a 7.3.
/// # Por qué esta figura NO pliega exacto, y por qué no es la asignación
///
/// El Miura de este mismo módulo se arregló cambiándole la asignación M/V: la
/// tenía mal y por eso el visor lo plegaba por física, deformado. Con el
/// waterbomb ese camino está CERRADO, y se comprobó barriendo el espacio entero
/// en vez de suponerlo.
///
/// Parametrizando las seis familias del patrón —rejilla vertical, rejilla
/// horizontal y las cuatro semidiagonales— más si cada rejilla alterna por
/// fila/columna, salen 256 asignaciones. De ellas pasan Kawasaki, Maekawa y
/// plano-plegabilidad **96 en el 2×2 y 56 en el 3×3**. Y de todas esas:
///
/// - **Ninguna** tiene plegado rígido de un grado de libertad. Las 152 salen
///   `NotSingleDof`. No es un fallo del solver: la teselación waterbomb es un
///   mecanismo de VARIOS grados de libertad, que es precisamente lo que le
///   permite formar superficies curvas.
/// - Por el camino de física, la mejor deforma un **8.29 %** contra el 8.51 %
///   de la que se emite. Dos décimas: no compensa cambiar lo que el usuario ve
///   por eso.
///
/// # Y tampoco pliega el papel entero por la via de VARIOS grados de libertad
///
/// Desde que `bar_hinge` conduce mecanismos multi-GDL, este patrón sí obtiene
/// una trayectoria ISOMÉTRICA —0.00 % de deformación, todos los signos en su
/// sitio— pero solo dobla el 60 % de sus creases. El reparto es revelador:
///
/// | familia          | doblados |
/// |------------------|----------|
/// | líneas de rejilla| **4/4**  |
/// | semidiagonales   | **8/16** |
///
/// Exactamente la mitad de las semidiagonales, dos por celda, y las otras dos se
/// quedan en CERO clavado. La razón está en el centro de cada celda: es una CRUZ
/// SIMÉTRICA —cuatro sectores de 90°, el vértice de grado 4 más degenerado que
/// existe— y su bifurcación no se resuelve con el análisis de segundo orden que
/// sí desatasca el Miura. Sembrar la continuación con esa rama se probó y no
/// cambia una sola cifra.
///
/// Que el papel entero no pueda doblarse ISOMÉTRICAMENTE está medido por el otro
/// lado: la física dobla más creases (16 de 20 contra 12 de la vía rígida) y lo
/// paga con un **9.46 %** de desgarro. Doblarlas todas exige estirar el papel.
///
/// Probado también, y descartado: llevar el centro de celda a GRADO 8 añadiendo
/// las medianas, que es el waterbomb base clásico. Ninguna de las 64
/// combinaciones de asignación por familias pasa siquiera Kawasaki, Maekawa y
/// plano-plegabilidad a la vez.
///
/// Así que el 8.5 % de deformación que el visor avisa en este patrón no viene
/// de cómo esté asignado sino de que el simulador de física no encuentra su
/// forma, y la vía rígida —que sí es exacta— no le sirve. Arreglarlo pasa por
/// que `bar_hinge` sepa conducir mecanismos de más de un grado de libertad, que
/// es otra cosa y está declarada.
pub fn waterbomb(cells: usize, cell: f64) -> Result<EditorDocument, GeneratorError> {
    if cells == 0 {
        return Err(GeneratorError::InvalidParams("al menos una celda".to_string()));
    }
    if !cell.is_finite() || cell <= 0.0 {
        return Err(GeneratorError::InvalidParams(format!("tamaño de celda finito y > 0; {cell}")));
    }
    let side = cells as f64 * cell;
    let mut doc =
        EditorDocument::new(side, GRID_DIVISIONS).map_err(GeneratorError::InvalidParams)?;
    let mut add = |a: (f64, f64), b: (f64, f64), assign: SegmentAssignment| {
        let _ = doc.add_crease(a, b, assign);
    };
    // Rejilla interna (las líneas de borde son el papel, no creases). Se añade
    // TRAMO A TRAMO —celda a celda— y no como línea completa: así cada tramo es
    // una crease propia y el patrón queda dicho con la misma granularidad con la
    // que se verificó.
    for i in 1..cells {
        let x = i as f64 * cell;
        for j in 0..cells {
            add((x, j as f64 * cell), (x, (j + 1) as f64 * cell), SegmentAssignment::Valley);
        }
    }
    for j in 1..cells {
        let y = j as f64 * cell;
        for i in 0..cells {
            add((i as f64 * cell, y), ((i + 1) as f64 * cell, y), SegmentAssignment::Valley);
        }
    }
    // Las cuatro semidiagonales de cada celda, partidas EN EL CENTRO. Van por
    // separado porque cada una lleva su propia asignación: la del noroeste es la
    // que rompe la simetría para cumplir Maekawa.
    for i in 0..cells {
        for j in 0..cells {
            let (x0, y0) = (i as f64 * cell, j as f64 * cell);
            let (x1, y1) = (x0 + cell, y0 + cell);
            let c = (x0 + cell * 0.5, y0 + cell * 0.5);
            add((x0, y0), c, SegmentAssignment::Mountain); // suroeste
            add(c, (x1, y1), SegmentAssignment::Mountain); // noreste
            add((x1, y0), c, SegmentAssignment::Mountain); // sureste
            add(c, (x0, y1), SegmentAssignment::Valley); // NOROESTE: el impar
        }
    }
    Ok(doc)
}

/// **Estrella radial** en papel redondo: `creases` pliegues iguales desde el centro (par, de 4 en
/// adelante). Con ángulos iguales basta con que haya dos montes más que valles para que pliegue
/// plano; los dos de más van juntos y el resto alterna.
pub fn radial_star(creases: u32, diameter: f64) -> Result<EditorDocument, GeneratorError> {
    if !(4..=64).contains(&creases) || !creases.is_multiple_of(2) {
        return Err(GeneratorError::InvalidParams(format!(
            "pliegues: un par en 4..=64; {creases}"
        )));
    }
    let mut doc = round_sheet(diameter, creases)?;
    let (center, outline) = (doc.paper_center(), doc.paper_outline());
    let radial = Radial { center, copies: creases, mirror: false };
    let radios = radial.strokes(&outline, center, at_angle(center, diameter / 2.0, 0.0));
    for (k, &(a, b)) in radios.iter().enumerate() {
        // Impares monte, pares valle, salvo el primero: n/2 + 1 montes y n/2 − 1 valles.
        let kind = if k == 0 || k % 2 == 1 {
            SegmentAssignment::Mountain
        } else {
            SegmentAssignment::Valley
        };
        add(&mut doc, &[(a, b)], kind)?;
    }
    Ok(doc)
}

/// **Giro (twist) redondo**: un polígono regular de `sides` lados en el centro que gira al
/// plegarse, con un pliegue doble que sale de cada lado hasta el borde. `size` es el radio del
/// polígono respecto al del papel, y `turn`, el ángulo en grados entre cada lado y su pliegue.
///
/// Todos los vértices cumplen Kawasaki y Maekawa sea cual sea el ángulo, pero por encima de
/// `90° − 180°/sides` los pliegues se estorban y el giro no se aplana: por eso es el tope.
pub fn round_twist(
    sides: u32,
    size: f64,
    turn: f64,
    diameter: f64,
) -> Result<EditorDocument, GeneratorError> {
    if !(3..=12).contains(&sides) {
        return Err(GeneratorError::InvalidParams(format!("lados en 3..=12; {sides}")));
    }
    if !(0.05..=0.5).contains(&size) {
        return Err(GeneratorError::InvalidParams(format!("tamaño en 0,05..=0,5; {size}")));
    }
    let tope = max_twist_turn(sides);
    if !(10.0..=tope).contains(&turn) {
        return Err(GeneratorError::InvalidParams(format!(
            "con {sides} lados, el giro va de 10° a {tope:.0}°; {turn}°"
        )));
    }
    let mut doc = round_sheet(diameter, sides)?;
    let (center, outline) = (doc.paper_center(), doc.paper_outline());
    let poligono = ring(center, at_angle(center, size * diameter / 2.0, 0.0), sides as usize);
    add(&mut doc, &poligono, SegmentAssignment::Mountain)?;
    for (a, b) in poligono {
        // La dirección del lado, girada hacia fuera.
        let lado = (b.1 - a.1).atan2(b.0 - a.0) - turn.to_radians();
        for (p, kind) in [(a, SegmentAssignment::Valley), (b, SegmentAssignment::Mountain)] {
            let lejos = (p.0 + lado.cos(), p.1 + lado.sin());
            let borde = exit_point(&outline, p, lejos)
                .ok_or_else(|| GeneratorError::Engine("un pliegue no llega al borde".into()))?;
            add(&mut doc, &[(p, borde)], kind)?;
        }
    }
    Ok(doc)
}

/// El mayor ángulo de [`round_twist`] que se aplana, en grados enteros.
pub fn max_twist_turn(sides: u32) -> f64 {
    (90.0 - 180.0 / f64::from(sides) - 1e-9).floor()
}

fn round_sheet(diameter: f64, sectors: u32) -> Result<EditorDocument, GeneratorError> {
    let mut doc =
        EditorDocument::with_round_paper(diameter).map_err(GeneratorError::InvalidParams)?;
    doc.set_polar_grid(Some(PolarGrid { sectors, ..PolarGrid::default() }));
    Ok(doc)
}

fn add(
    doc: &mut EditorDocument,
    strokes: &[((f64, f64), (f64, f64))],
    kind: SegmentAssignment,
) -> Result<(), GeneratorError> {
    doc.add_creases(strokes, kind).map(|_| ()).map_err(|e| GeneratorError::Import(format!("{e:?}")))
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

    /// GARANTIZA (8.11) que el Miura del editor PLIEGA, en todo su rango.
    ///
    /// Antes solo plegaba el 2×2, y por casualidad: es el único tamaño con un
    /// solo vértice interior, así que la mitad que la regla de la gramática
    /// acierta es el 100 %. Del 2×3 en adelante fallaba la mitad de los
    /// vértices, y el test que había solo comprobaba que PLANARIZA — que es
    /// decir que el dibujo es geometría válida, no que el papel pueda adoptarlo.
    #[test]
    fn miura_actually_folds_over_its_whole_range() {
        use engine::flat_fold::local_flat_foldability_check;
        use engine::kawasaki::kawasaki_check;
        use engine::maekawa::maekawa_check;

        for cols in 2..=4 {
            for rows in 2..=4 {
                for (beta, rho) in [(0.4, 0.3), (0.7, 0.5), (1.0, 0.7)] {
                    let cp = miura(cols, rows, beta, rho, 0.3)
                        .unwrap_or_else(|e| panic!("miura {cols}×{rows} inválido: {e}"))
                        .to_crease_pattern()
                        .unwrap_or_else(|e| panic!("miura {cols}×{rows} no planariza: {e:?}"));
                    let ctx = format!("miura {cols}×{rows} β={beta} ρ={rho}");
                    assert!(kawasaki_check(&cp, 1e-9).is_ok(), "{ctx}: Kawasaki violado");
                    assert!(maekawa_check(&cp).is_ok(), "{ctx}: Maekawa violado");
                    assert!(
                        local_flat_foldability_check(&cp, 1e-9).is_ok(),
                        "{ctx}: no pliega plano -> {:?}",
                        local_flat_foldability_check(&cp, 1e-9).err().map(|v| v.len())
                    );
                }
            }
        }
    }

    /// GARANTIZA (11.0c) que el Miura pliega con TODO β del rango de la gramática, que es el del
    /// diálogo (1,05..=1,48; por defecto 1,2), en todos los tamaños, con ρ y escala en sus extremos.
    /// La escala 0,72 está por la guardia −1e-9 del techo: sus múltiplos caen a veces un ulp POR
    /// ENCIMA del entero (x = j exacto se leería como columna j + 1; medido con 4 columnas).
    ///
    /// El test de arriba solo barría β ≤ 1,0, y por eso no vio que con β > ~1,107 (desfase de fila
    /// cot β < 0,5) la columna calculada por `round` no cambiaba de fase en las filas desplazadas:
    /// el Miura POR DEFECTO de la app no plegaba (3×3: 2 vértices rotos; 4×4: 6).
    #[test]
    fn miura_folds_over_the_whole_dialog_beta_range() {
        use engine::flat_fold::local_flat_foldability_check;
        use engine::kawasaki::kawasaki_check;
        use engine::maekawa::maekawa_check;

        let (lo, hi) = grammar::BETA_BASE_RANGE;
        let pasos = 44;
        let mut casos = 0;
        for k in 0..=pasos {
            let beta = lo + (hi - lo) * k as f64 / pasos as f64;
            for cols in 2..=4 {
                for rows in 2..=4 {
                    for rho in [grammar::RHO_DRIVE_RANGE.0, 0.8, grammar::RHO_DRIVE_RANGE.1] {
                        for scale in [grammar::SCALE_RANGE.0, 0.72, 1.0, grammar::SCALE_RANGE.1] {
                            let ctx =
                                format!("miura {cols}×{rows} β={beta} ρ={rho} escala={scale}");
                            let cp = miura(cols, rows, beta, rho, scale)
                                .unwrap_or_else(|e| panic!("{ctx}: inválido: {e}"))
                                .to_crease_pattern()
                                .unwrap_or_else(|e| panic!("{ctx}: no planariza: {e:?}"));
                            assert!(kawasaki_check(&cp, 1e-9).is_ok(), "{ctx}: Kawasaki violado");
                            assert!(maekawa_check(&cp).is_ok(), "{ctx}: Maekawa violado");
                            assert!(
                                local_flat_foldability_check(&cp, 1e-9).is_ok(),
                                "{ctx}: no pliega plano -> {:?}",
                                local_flat_foldability_check(&cp, 1e-9).err().map(|v| v.len())
                            );
                            casos += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(casos, 45 * 9 * 3 * 4, "el barrido cubre lo que dice");
    }

    /// GARANTIZA que la reasignación conserva lo que NO le toca cambiar: la
    /// geometría y las MAGNITUDES de los ángulos, que son cinemáticas
    /// (`analytic::collinear_from_zigzag`) y no cosa de este módulo. Solo el
    /// signo —hacia dónde dobla cada pliegue— es lo que se recalcula.
    #[test]
    fn reassignment_only_flips_signs_never_magnitudes() {
        let params = GrammarParams {
            n_cols_faces: 3,
            n_rows_faces: 3,
            beta_base: 0.7,
            beta_slope: 0.0,
            rho_drive: 0.5,
            scale: 0.3,
            width_ratio: 1.0,
            drive_sign: 1.0,
        };
        let original = grammar::expand(&params).expect("gramática válida");
        let mut reasignado = original.clone();
        reassign_for_flat_foldability(&mut reasignado, params.scale);

        assert_eq!(original.vertices.len(), reasignado.vertices.len());
        for (a, b) in original.vertices.iter().zip(&reasignado.vertices) {
            assert_eq!(a.position, b.position, "la geometría no se toca");
        }
        assert_eq!(original.creases.len(), reasignado.creases.len());
        let mut cambiados = 0;
        for (a, b) in original.creases.iter().zip(&reasignado.creases) {
            assert_eq!((a.v0, a.v1), (b.v0, b.v1), "los extremos no se tocan");
            assert!(
                (a.target_fold_angle.abs() - b.target_fold_angle.abs()).abs() < 1e-12,
                "la MAGNITUD del ángulo es cinemática y debe conservarse: {} vs {}",
                a.target_fold_angle,
                b.target_fold_angle
            );
            // Y el signo del ángulo siempre concuerda con la asignación.
            match b.assignment {
                CreaseAssignment::Mountain => assert!(b.target_fold_angle <= 0.0),
                CreaseAssignment::Valley => assert!(b.target_fold_angle >= 0.0),
                _ => assert_eq!(b.target_fold_angle, 0.0, "el marco no dobla"),
            }
            if a.assignment != b.assignment {
                cambiados += 1;
            }
        }
        assert!(cambiados > 0, "si no cambia nada, la reasignación no está haciendo su trabajo");
        // El marco exterior queda intacto: no es un pliegue.
        let bordes_antes =
            original.creases.iter().filter(|c| c.assignment == CreaseAssignment::Border).count();
        let bordes_despues =
            reasignado.creases.iter().filter(|c| c.assignment == CreaseAssignment::Border).count();
        assert_eq!(bordes_antes, bordes_despues, "el marco no se convierte en pliegue");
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
        for n in [2usize, 3, 5, 6, 7, 13] {
            let doc = waterbomb(n, 1.0).unwrap_or_else(|e| panic!("waterbomb {n} inválido: {e}"));
            assert!(!doc.elements().is_empty());
            assert!(doc.to_crease_pattern().is_ok(), "waterbomb {n} debe planarizar");
        }
    }

    /// GARANTIZA (8.11) lo que de verdad importa de un generador: que lo que
    /// produce PLIEGA. Planarizar solo dice que el dibujo es geometría válida;
    /// no dice nada sobre si el papel puede adoptar esa forma.
    ///
    /// Este test existe porque la versión anterior planarizaba perfectamente y
    /// violaba Kawasaki en el centro de CADA celda —9 violaciones en un 3×3—,
    /// así que el usuario recibía un patrón que no pliega y un aviso a pie de
    /// página. Un generador que emite patrones imposibles es peor que no tener
    /// generador: promete algo que no cumple.
    ///
    /// Los tres oráculos son independientes de este módulo y de la regla que
    /// eligió la asignación: `kawasaki_check` mide ángulos, `maekawa_check`
    /// cuenta montañas y valles, y `local_flat_foldability_check` es
    /// estrictamente más fuerte que los dos juntos.
    #[test]
    fn waterbomb_actually_folds_at_every_size() {
        use engine::flat_fold::local_flat_foldability_check;
        use engine::kawasaki::kawasaki_check;
        use engine::maekawa::maekawa_check;

        for n in [1usize, 2, 3, 4, 5, 8, 12] {
            let cp = waterbomb(n, 1.0)
                .unwrap_or_else(|e| panic!("waterbomb {n} inválido: {e}"))
                .to_crease_pattern()
                .unwrap_or_else(|e| panic!("waterbomb {n} no planariza: {e:?}"));
            assert!(
                kawasaki_check(&cp, 1e-9).is_ok(),
                "waterbomb {n}: Kawasaki violado -> {:?}",
                kawasaki_check(&cp, 1e-9).err().map(|v| v.len())
            );
            assert!(
                maekawa_check(&cp).is_ok(),
                "waterbomb {n}: Maekawa violado -> {:?}",
                maekawa_check(&cp).err().map(|v| v.len())
            );
            assert!(
                local_flat_foldability_check(&cp, 1e-9).is_ok(),
                "waterbomb {n}: no pliega plano -> {:?}",
                local_flat_foldability_check(&cp, 1e-9).err().map(|v| v.len())
            );
        }
    }

    /// GARANTIZA que la plegabilidad no depende de la ESCALA: el tamaño de celda
    /// no entra en Kawasaki (que mide ángulos) ni en Maekawa (que cuenta), pero
    /// sí en las tolerancias del planarizado, y una celda diminuta o enorme es
    /// justo donde un umbral mal puesto se delata.
    #[test]
    fn waterbomb_folds_at_any_cell_size() {
        use engine::flat_fold::local_flat_foldability_check;
        for cell in [0.05f64, 0.25, 1.0, 7.3, 40.0] {
            let cp = waterbomb(4, cell)
                .unwrap_or_else(|e| panic!("celda {cell}: {e}"))
                .to_crease_pattern()
                .unwrap_or_else(|e| panic!("celda {cell} no planariza: {e:?}"));
            assert!(
                local_flat_foldability_check(&cp, 1e-9).is_ok(),
                "celda {cell}: el patrón dejó de plegar"
            );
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
        assert!(
            sketch.status().is_ready(),
            "el semaforo debe estar en verde: {:?}",
            sketch.status()
        );

        let doc = tree_pattern(&sketch, 2.0).expect("el muñeco debe disenarse").document;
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
        let err = tree_pattern(&sketch, 2.0).expect_err("no puede disenar una isla");
        assert!(
            matches!(err, GeneratorError::Engine(_)),
            "motivo del MOTOR, no un panico: {err:?}"
        );
    }

    /// TODAS las plantillas de la pestaña Árbol dan un patrón que pliega plano una vez pasado
    /// por el documento, con sus longitudes exactas y los vértices sobre la rejilla.
    #[test]
    fn every_template_becomes_a_flat_foldable_document() {
        use crate::tree_templates::TreeTemplate;
        use engine::flat_diagnosis::{diagnose_flat, FlatVerdict};
        for template in TreeTemplate::ALL {
            let made = tree_pattern(&template.build(), 1.0)
                .unwrap_or_else(|e| panic!("{}: {e}", template.label()));
            let cp = made.document.to_crease_pattern().unwrap();
            let verdict = diagnose_flat(&cp, &Default::default()).verdict;
            assert_eq!(verdict, FlatVerdict::Flat, "{}", template.label());
            assert_eq!(made.symmetric, Some(true), "{}", template.label());
            assert!(made.length_error < 1e-9, "{}: {}", template.label(), made.length_error);
            let step = 1.0 / f64::from(made.document.grid_divisions());
            for v in &cp.vertices {
                for c in [v.position.x, v.position.y] {
                    assert!(((c / step).round() * step - c).abs() < 1e-6, "{}", template.label());
                }
            }
        }
    }

    /// Lo que decide el motor de capas: ¿se aplana sin que el papel se atraviese?
    fn pliega(doc: &EditorDocument) -> bool {
        use engine::flat_layers::job::{solve_flat_layers, FlatLayers, LayerParams};
        let cp = doc.to_crease_pattern().expect("es un patrón");
        engine::flat_fold::local_flat_foldability_check(&cp, 1e-6).is_ok()
            && matches!(solve_flat_layers(&cp, &LayerParams::default()), Ok(FlatLayers::Solved(_)))
    }

    #[test]
    fn la_estrella_radial_pliega() {
        for n in [4, 6, 10, 16, 24] {
            let doc = radial_star(n, 2.0).unwrap();
            assert!(doc.round_paper().is_some());
            assert_eq!(doc.len(), n as usize);
            assert!(pliega(&doc), "{n} pliegues");
        }
        assert!(radial_star(7, 2.0).is_err());
        assert!(radial_star(8, 0.0).is_err());
    }

    #[test]
    fn el_giro_redondo_pliega_en_todo_su_rango() {
        for sides in [3, 4, 5, 6, 8, 12] {
            let tope = max_twist_turn(sides);
            for turn in [10.0, (10.0 + tope) / 2.0, tope] {
                let doc = round_twist(sides, 0.3, turn, 2.0).unwrap();
                assert!(pliega(&doc), "{sides} lados, {turn}°");
            }
            assert!(round_twist(sides, 0.3, tope + 1.0, 2.0).is_err());
        }
    }
}
