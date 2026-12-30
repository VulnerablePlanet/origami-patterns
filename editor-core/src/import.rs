//! Importador `CreasePattern → EditorDocument` (Fase 6.1) — la dirección que
//! NO existía: hasta ahora la conversión era unidireccional (sketch → CP vía
//! `planarize`). Con esto, presets, candidatos del VAE y archivos FOLD (6.5)
//! se abren como documentos EDITABLES.
//!
//! ## Semántica y límites honestos (documentados, con test cada uno)
//!
//! - **Border → papel del documento.** Las creases `Border` deben formar UN
//!   lazo cerrado (cada vértice de borde con exactamente dos aristas Border).
//!   El lazo se simplifica (los vértices colineales — subdivisiones del borde
//!   por contactos de creases — se funden) y se ancla en el origen. Si el
//!   resultado es un cuadrado alineado a ejes, el documento usa el papel
//!   cuadrado clásico de 4.1; si no, papel POLIGONAL
//!   ([`Paper::Polygon`](crate::document::Paper)) — los CPs de la gramática
//!   Miura tienen contorno en zigzag y sin esto no serían editables. Un lazo
//!   DENTRO de otro (agujeros, kirigami) → error tipado
//!   [`ImportError::UnsupportedPaperShape`]: el documento aún no los modela
//!   y se dice, no se disimula. Varios lazos SEPARADOS son varias hojas en el
//!   mismo archivo: con un fichero ajeno se abre la mayor y se avisa
//!   ([`ImportNote::SheetsLeftOut`]).
//! - **Mountain/Valley → elementos crease.** La geometría se conserva CRUDA
//!   (el documento no cuantiza — decisión nº1 de `document`).
//! - **`target_fold_angle` se DESCARTA.** Al reconstruir, `planarize*`
//!   re-deriva los ángulos objetivo desde la asignación (valle +, montaña −,
//!   su convención documentada), exactamente como con un sketch dibujado a
//!   mano: la puerta de `validate_crease_pattern` re-certifica después. Un
//!   CP cuyo plegado dependiera de ángulos objetivo no estándar fallará esa
//!   puerta y el usuario verá el motivo — nunca un plegado silenciosamente
//!   distinto.
//! - **`Flat` → línea de REFERENCIA.** Las aristas auxiliares de
//!   triangulación no son pliegues; se conservan como referencias visibles
//!   (no entran a `planarize`). Si el CP las necesitaba para rigidizar caras
//!   no convexas, la reconstrucción lo dirá en la puerta de validación — el
//!   importador no inventa geometría.

use std::collections::{BTreeMap, HashMap};

use crate::document::{EditorDocument, FoldState, StrokeInfo};
use crate::paper_cut::{area, point_in_polygon};
use engine::assignment::role::CreaseRole;
use engine::cp::{CreaseAssignment, CreasePattern};

/// Tolerancia RELATIVA de las comprobaciones geométricas del importador
/// (colinealidad al simplificar el lazo, cuadratura del papel). Del orden de
/// las tolerancias de validación aguas abajo, no de la rejilla 1e-12 de
/// `planar` (aquí se decide "es el mismo papel", no "es el mismo punto").
pub const RELATIVE_TOLERANCE: f64 = 1e-9;

/// Errores del importador, siempre explicables.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportError {
    /// CP sin vértices: no hay nada que importar.
    EmptyPattern,
    /// Alguna coordenada no finita (el documento jamás almacena NaN/inf).
    NonFiniteCoordinate { vertex: usize },
    /// El borde no forma un papel que el documento pueda representar sin
    /// pérdida (sin lazo Border, lazo abierto/ramificado, varios lazos —
    /// agujeros/kirigami — o degenerado). El mensaje detalla qué falló.
    UnsupportedPaperShape(String),
    /// Los roles no van en paralelo a `cp.creases` (uno por crease): no se reparten a ciegas.
    RolesLengthMismatch { creases: usize, roles: usize },
}

/// Importa un `CreasePattern` como documento editable. `grid_divisions`
/// configura la rejilla del documento resultante (la rejilla es una ayuda de
/// HERRAMIENTA: no toca la geometría importada).
///
/// Envoltorio DELGADO sobre [`document_from_crease_pattern_with`] con
/// `PaperFallback::Strict`: firma y comportamiento intactos a propósito
/// (Decisión 2 del diseño) — presets (`presets.rs`) y candidatos del VAE
/// (`editor_ui.rs`) tratan un CP sin Border como BUG del generador, no como
/// fichero ajeno, y no deben cambiar de comportamiento ni de línea.
pub fn document_from_crease_pattern(
    cp: &CreasePattern,
    grid_divisions: u32,
) -> Result<EditorDocument, ImportError> {
    document_from_crease_pattern_with(
        cp,
        &ImportOptions { grid_divisions, paper_fallback: PaperFallback::Strict, roles: None },
    )
    .map(|outcome| outcome.document)
}

/// Cómo resolver el papel cuando el CP no declara un único lazo `Border`
/// cerrado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaperFallback {
    /// Comportamiento de siempre: sin lazo Border cerrado,
    /// `ImportError::UnsupportedPaperShape`. Es el valor por defecto
    /// (`Default`) para que un `ImportOptions` construido a medias no
    /// infiera nada por sorpresa.
    #[default]
    Strict,
    /// El papel se infiere como la caja envolvente axis-aligned de TODOS los
    /// segmentos del patrón cuando no hay un lazo Border cerrado. La caja
    /// puede ser menor que el papel real si el patrón no llega a sus cuatro
    /// bordes — por eso siempre se acompaña de
    /// [`ImportNote::PaperInferred`], nunca en silencio.
    ///
    /// Si lo que hay son varias hojas separadas, cada una con su lazo cerrado,
    /// no hay nada que inferir: el papel es la mayor
    /// ([`ImportNote::SheetsLeftOut`]).
    BoundingBox,
}

/// Opciones de [`document_from_crease_pattern_with`].
#[derive(Debug, Clone, Copy)]
pub struct ImportOptions<'a> {
    /// Rejilla del documento resultante (ayuda de HERRAMIENTA, no toca la
    /// geometría importada — igual que en `document_from_crease_pattern`).
    pub grid_divisions: u32,
    /// Qué hacer cuando el CP no declara un único lazo Border cerrado.
    pub paper_fallback: PaperFallback,
    /// El ROL de cada crease del CP (en paralelo a `cp.creases`, como `PatternImport.roles` de
    /// `formats`): se guarda en el `info` del trazo (ver [`stroke_info_for`]). `None` = todo con
    /// el valor por defecto (`MvReal`), como antes de los roles.
    pub roles: Option<&'a [CreaseRole]>,
}

/// El `info` con el que entra un trazo de rol `role`: los roles ESTRUCTURALES (contorno, cresta,
/// bisagra, referencia, completación) quedan `Unassigned` (el M/V del archivo es solo un
/// marcador: el asignador decide); `MvReal`, `Free` y `Border`, `Assigned`. `MvReal` es el valor
/// por defecto, que no se escribe: un archivo con montes y valles reales abre como siempre.
pub fn stroke_info_for(role: CreaseRole) -> StrokeInfo {
    let fold = match role {
        CreaseRole::Contour { .. }
        | CreaseRole::Ridge
        | CreaseRole::Hinge
        | CreaseRole::Reference
        | CreaseRole::Completion => FoldState::Unassigned,
        CreaseRole::MvReal | CreaseRole::Free | CreaseRole::Border => FoldState::Assigned,
    };
    StrokeInfo { role, fold, computed: false }
}

/// Aviso no bloqueante del importador: información que el llamador (la UI)
/// DEBE mostrar, nunca silenciar.
#[derive(Debug, Clone, PartialEq)]
pub enum ImportNote {
    /// El papel no venía marcado por un lazo Border cerrado: se infirió como
    /// la caja envolvente axis-aligned de los segmentos. Puede ser MENOR que
    /// el papel real si el patrón no llega a los cuatro bordes — la UI
    /// decide cómo mostrarlo, el importador solo garantiza que no calla.
    PaperInferred { from_bbox: bool },
    /// El archivo traía varias hojas separadas (un `.cp` de la comunidad con el
    /// patrón y, al lado, la copia de una esquina). El documento tiene UN
    /// papel: es la hoja mayor, y las otras `sheets` se quedan fuera con sus
    /// `creases` trazos.
    SheetsLeftOut { sheets: usize, creases: usize },
    /// El fichero de origen declaraba una unidad física (p. ej. FOLD
    /// `frame_unit: "mm"`). El documento no tiene campo de tamaño físico y
    /// no se reescala la geometría — se REPORTA la unidad declarada, nunca
    /// se aplica en silencio (usado por `formats::fold::from_fold`).
    DeclaredUnit(String),
}

/// Resultado de [`document_from_crease_pattern_with`]: el documento junto
/// con los avisos que la UI debe mostrar.
#[derive(Debug)]
pub struct ImportOutcome {
    pub document: EditorDocument,
    pub notes: Vec<ImportNote>,
}

/// Importa un `CreasePattern` como documento editable, con control explícito
/// sobre cómo resolver el papel cuando no hay un único lazo `Border`
/// cerrado. Ver [`PaperFallback`] y [`ImportNote::PaperInferred`] — la caja
/// envolvente jamás es silenciosa.
pub fn document_from_crease_pattern_with(
    cp: &CreasePattern,
    options: &ImportOptions,
) -> Result<ImportOutcome, ImportError> {
    if cp.vertices.is_empty() {
        return Err(ImportError::EmptyPattern);
    }
    if let Some(roles) = options.roles {
        if roles.len() != cp.creases.len() {
            return Err(ImportError::RolesLengthMismatch {
                creases: cp.creases.len(),
                roles: roles.len(),
            });
        }
    }
    for (i, v) in cp.vertices.iter().enumerate() {
        if !v.position.x.is_finite() || !v.position.y.is_finite() {
            return Err(ImportError::NonFiniteCoordinate { vertex: i });
        }
    }

    let mut notes = Vec::new();
    let mut left_out: Vec<Loop> = Vec::new();
    let outline = match (border_loops(cp), options.paper_fallback) {
        (Ok(mut loops), _) if loops.len() == 1 => loops.remove(0),
        (Ok(loops), PaperFallback::BoundingBox) if are_separate(&loops) => {
            let (paper, others) = largest_sheet(loops);
            left_out = others;
            paper
        }
        (_, PaperFallback::BoundingBox) => {
            notes.push(ImportNote::PaperInferred { from_bbox: true });
            bounding_box_outline(cp)?
        }
        (Ok(loops), PaperFallback::Strict) => return Err(several_loops(&loops)),
        (Err(err), PaperFallback::Strict) => return Err(err),
    };
    let scale = outline_scale(&outline);
    let simplified = simplify_collinear(&outline, RELATIVE_TOLERANCE * scale);
    if simplified.len() < 3 {
        return Err(ImportError::UnsupportedPaperShape(
            "el lazo Border colapsa a menos de 3 esquinas".to_string(),
        ));
    }

    // Ancla del documento: el mínimo del lazo (todo el CP se traslada igual).
    let min_x = simplified.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
    let min_y = simplified.iter().map(|c| c.1).fold(f64::INFINITY, f64::min);

    let mut doc = build_document(&simplified, min_x, min_y, options.grid_divisions, scale)?;

    // Los cortes de un CP operado por la cirugía de `planar` vienen como DOS
    // labios coincidentes: el documento los dedupe a UN elemento (canónico
    // por extremos cuantizados) — al reconstruir, `planarize` vuelve a hacer
    // la cirugía y regenera ambos labios.
    let mut seen_cuts: std::collections::HashSet<((i64, i64), (i64, i64))> =
        std::collections::HashSet::new();
    let qcut = |p: (f64, f64)| ((p.0 / 1e-9).round() as i64, (p.1 / 1e-9).round() as i64);

    let mut creases_left_out = 0usize;
    for (i, c) in cp.creases.iter().enumerate() {
        let a = cp.vertices[c.v0].position;
        let b = cp.vertices[c.v1].position;
        if c.assignment != CreaseAssignment::Border
            && left_out.iter().any(|s| point_in_polygon(s, (0.5 * (a.x + b.x), 0.5 * (a.y + b.y))))
        {
            creases_left_out += 1;
            continue;
        }
        let p1 = (a.x - min_x, a.y - min_y);
        let p2 = (b.x - min_x, b.y - min_y);
        let result = match c.assignment {
            CreaseAssignment::Border => continue, // ya es el papel
            CreaseAssignment::Mountain => {
                doc.add_crease(p1, p2, engine::planar::SegmentAssignment::Mountain)
            }
            CreaseAssignment::Valley => {
                doc.add_crease(p1, p2, engine::planar::SegmentAssignment::Valley)
            }
            CreaseAssignment::Flat => doc.add_reference(p1, p2),
            CreaseAssignment::Cut => {
                let (mut ka, mut kb) = (qcut(p1), qcut(p2));
                if kb < ka {
                    std::mem::swap(&mut ka, &mut kb);
                }
                if !seen_cuts.insert((ka, kb)) {
                    continue; // el otro labio del mismo corte
                }
                doc.add_crease(p1, p2, engine::planar::SegmentAssignment::Cut)
            }
        };
        // La capa recién creada nunca está bloqueada; degenerados no existen
        // en un CP bien formado (CpError los rechaza al cargar).
        debug_assert!(matches!(result, Ok(Some(_))), "crease degenerada en un CP bien formado");
        if let (Ok(Some(id)), Some(roles)) = (result, options.roles) {
            doc.set_imported_info(id, stroke_info_for(roles[i]));
        }
    }
    if !left_out.is_empty() {
        notes.push(ImportNote::SheetsLeftOut { sheets: left_out.len(), creases: creases_left_out });
    }
    Ok(ImportOutcome { document: doc, notes })
}

/// Un lazo cerrado de borde: las esquinas en orden, sin repetir la primera.
type Loop = Vec<(f64, f64)>;

/// ¿Son hojas aparte? Sí si sus cajas no se pisan. Un lazo dentro de otro es un
/// agujero, que el documento no modela.
fn are_separate(loops: &[Loop]) -> bool {
    let boxes: Vec<_> = loops.iter().map(|l| extent(l)).collect();
    boxes.iter().enumerate().all(|(i, (a_min, a_max))| {
        boxes[i + 1..].iter().all(|(b_min, b_max)| {
            a_max.0 <= b_min.0 || b_max.0 <= a_min.0 || a_max.1 <= b_min.1 || b_max.1 <= a_min.1
        })
    })
}

/// La hoja de más área y las demás. A igual área, la primera.
fn largest_sheet(mut loops: Vec<Loop>) -> (Loop, Vec<Loop>) {
    let areas: Vec<f64> = loops.iter().map(|l| area(l)).collect();
    let best = (0..loops.len()).fold(0, |b, i| if areas[i] > areas[b] { i } else { b });
    (loops.remove(best), loops)
}

/// Caja envolvente alineada a ejes de TODOS los segmentos del patrón (no
/// solo del contorno declarado): el fallback cuando no hay un lazo `Border`
/// cerrado. Devuelve las 4 esquinas en sentido antihorario, en el formato
/// que espera `build_document`. Puede ser MENOR que el papel real si el
/// patrón no llega a sus bordes — el llamador debe reportarlo (ver
/// [`ImportNote::PaperInferred`]), esta función no lo sabe ni le compete.
fn bounding_box_outline(cp: &CreasePattern) -> Result<Vec<(f64, f64)>, ImportError> {
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut any = false;
    for c in &cp.creases {
        for v in [c.v0, c.v1] {
            let p = cp.vertices[v].position;
            min_x = min_x.min(p.x);
            max_x = max_x.max(p.x);
            min_y = min_y.min(p.y);
            max_y = max_y.max(p.y);
            any = true;
        }
    }
    if !any {
        return Err(ImportError::UnsupportedPaperShape(
            "el CP no tiene segmentos de los que inferir una caja envolvente".to_string(),
        ));
    }
    Ok(vec![(min_x, min_y), (max_x, min_y), (max_x, max_y), (min_x, max_y)])
}

/// Reconstruye los lazos de borde como polígonos ordenados recorriendo las
/// creases `Border`. El recorrido es por POSICIONES cuantizadas, no por ids
/// de vértice: la cirugía de cortes (6.2) duplica el vértice de la boca de
/// una ranura sobre el borde — dos copias coincidentes con UNA arista Border
/// cada una — y para la FORMA del papel esas copias son el mismo punto (la
/// ranura es un elemento del documento, no un cambio de contorno). Exige lazos
/// cerrados: cada posición con exactamente dos aristas Border. Nunca devuelve
/// una lista vacía; el orden no depende del de las creases.
fn border_loops(cp: &CreasePattern) -> Result<Vec<Loop>, ImportError> {
    // Cuantización de posiciones al orden de la tolerancia relativa.
    let scale = cp
        .vertices
        .iter()
        .flat_map(|v| [v.position.x.abs(), v.position.y.abs()])
        .fold(1.0f64, f64::max);
    let quantum = RELATIVE_TOLERANCE * scale;
    let key = |v: usize| -> (i64, i64) {
        let p = cp.vertices[v].position;
        ((p.x / quantum).round() as i64, (p.y / quantum).round() as i64)
    };

    let mut adjacency: BTreeMap<(i64, i64), Vec<(i64, i64)>> = BTreeMap::new();
    let mut representative: HashMap<(i64, i64), (f64, f64)> = HashMap::new();
    let mut border_edges = 0usize;
    for c in &cp.creases {
        if c.assignment != CreaseAssignment::Border {
            continue;
        }
        border_edges += 1;
        let (ka, kb) = (key(c.v0), key(c.v1));
        let (pa, pb) = (cp.vertices[c.v0].position, cp.vertices[c.v1].position);
        representative.entry(ka).or_insert((pa.x, pa.y));
        representative.entry(kb).or_insert((pb.x, pb.y));
        adjacency.entry(ka).or_default().push(kb);
        adjacency.entry(kb).or_default().push(ka);
    }
    if border_edges == 0 {
        return Err(ImportError::UnsupportedPaperShape(
            "el CP no tiene creases Border: no hay papel que reconstruir".to_string(),
        ));
    }
    for (k, neighbors) in &adjacency {
        if neighbors.len() != 2 {
            return Err(ImportError::UnsupportedPaperShape(format!(
                "la posición de borde ({}, {}) tiene {} aristas Border (un lazo cerrado exige 2): borde abierto o ramificado",
                representative[k].0,
                representative[k].1,
                neighbors.len()
            )));
        }
    }
    // Recorrido determinista: cada lazo arranca en su posición menor, hacia su
    // vecina menor.
    let mut loops = Vec::new();
    while let Some(start) = adjacency.keys().next().copied() {
        let mut ordered = vec![representative[&start]];
        let mut prev = start;
        let mut current = *adjacency[&start].iter().min().expect("grado 2");
        while current != start {
            ordered.push(representative[&current]);
            let neighbors = adjacency.remove(&current).expect("cada posición se visita una vez");
            // sin otro vecino es una línea repetida: vuelve por donde vino
            let next = neighbors.into_iter().find(|&n| n != prev).unwrap_or(prev);
            prev = current;
            current = next;
        }
        adjacency.remove(&start);
        if ordered.len() < 3 {
            return Err(ImportError::UnsupportedPaperShape(format!(
                "la línea de borde en ({}, {}) está repetida o no tiene longitud: no encierra papel",
                ordered[0].0, ordered[0].1
            )));
        }
        loops.push(ordered);
    }
    Ok(loops)
}

/// El error de un CP con más de un lazo cuando se exige uno.
fn several_loops(loops: &[Loop]) -> ImportError {
    ImportError::UnsupportedPaperShape(format!(
        "las creases Border forman más de un lazo ({} posiciones de borde, {} en el primero): solo se importa un papel, sin agujeros",
        loops.iter().map(Vec::len).sum::<usize>(),
        loops[0].len()
    ))
}

/// Las esquinas (mínima, máxima) de la caja que envuelve unos puntos.
fn extent(points: &[(f64, f64)]) -> ((f64, f64), (f64, f64)) {
    points.iter().fold(
        ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY)),
        |(lo, hi), p| ((lo.0.min(p.0), lo.1.min(p.1)), (hi.0.max(p.0), hi.1.max(p.1))),
    )
}

fn outline_scale(outline: &[(f64, f64)]) -> f64 {
    let min_x = outline.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
    let max_x = outline.iter().map(|c| c.0).fold(f64::NEG_INFINITY, f64::max);
    let min_y = outline.iter().map(|c| c.1).fold(f64::INFINITY, f64::min);
    let max_y = outline.iter().map(|c| c.1).fold(f64::NEG_INFINITY, f64::max);
    (max_x - min_x).max(max_y - min_y).max(1.0)
}

/// Funde los vértices colineales del lazo (subdivisiones del borde por
/// contactos de creases): un vértice se elimina si dista ≤ `eps` del segmento
/// entre sus vecinos. Itera hasta estabilizarse (la eliminación puede crear
/// nueva colinealidad).
fn simplify_collinear(outline: &[(f64, f64)], eps: f64) -> Vec<(f64, f64)> {
    let mut points = outline.to_vec();
    loop {
        let n = points.len();
        if n < 4 {
            return points;
        }
        let mut removed = false;
        let mut kept = Vec::with_capacity(n);
        for i in 0..n {
            let a = points[(i + n - 1) % n];
            let b = points[i];
            let c = points[(i + 1) % n];
            if crate::document::point_segment_distance(b, a, c) <= eps {
                removed = true;
                continue;
            }
            kept.push(b);
        }
        if !removed {
            return points;
        }
        points = kept;
    }
}

/// Construye el documento con el papel adecuado: cuadrado alineado a ejes si
/// el lazo simplificado lo es (conserva la semántica 4.1), poligonal si no.
fn build_document(
    simplified: &[(f64, f64)],
    min_x: f64,
    min_y: f64,
    grid_divisions: u32,
    scale: f64,
) -> Result<EditorDocument, ImportError> {
    let eps = RELATIVE_TOLERANCE * scale;
    let anchored: Vec<(f64, f64)> =
        simplified.iter().map(|(x, y)| (x - min_x, y - min_y)).collect();

    let is_square = anchored.len() == 4 && {
        let mut axis_aligned = true;
        for i in 0..4 {
            let a = anchored[i];
            let b = anchored[(i + 1) % 4];
            if (a.0 - b.0).abs() > eps && (a.1 - b.1).abs() > eps {
                axis_aligned = false;
            }
        }
        let w = anchored.iter().map(|c| c.0).fold(f64::NEG_INFINITY, f64::max);
        let h = anchored.iter().map(|c| c.1).fold(f64::NEG_INFINITY, f64::max);
        axis_aligned && (w - h).abs() <= eps
    };

    if is_square {
        let side = anchored.iter().map(|c| c.0).fold(f64::NEG_INFINITY, f64::max);
        EditorDocument::new(side, grid_divisions).map_err(ImportError::UnsupportedPaperShape)
    } else {
        EditorDocument::with_polygon_paper(&anchored, grid_divisions)
            .map_err(ImportError::UnsupportedPaperShape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{ElementKind, Paper};
    use engine::cp::CreasePattern;
    use engine::planar::{planarize, planarize_with_border, Segment, SegmentAssignment};

    /// Forma canónica de un CP para comparar geometría con independencia del
    /// ORDEN de vértices/creases que cada camino produzca: multiconjunto de
    /// creases como (extremos ordenados lexicográficamente, asignación),
    /// redondeado a 1e-9, más el multiconjunto de posiciones de vértices.
    /// Un punto del papel cuantizado a la rejilla de comparacion.
    type Q = (i64, i64);
    /// Una crease canonica: sus dos extremos cuantizados y su asignacion.
    type QCrease = (Q, Q, u8);

    fn canonical(cp: &CreasePattern) -> (Vec<QCrease>, Vec<Q>, usize) {
        let q = |v: f64| (v / 1e-9).round() as i64;
        let mut creases: Vec<QCrease> = cp
            .creases
            .iter()
            .map(|c| {
                let a = cp.vertices[c.v0].position;
                let b = cp.vertices[c.v1].position;
                let (mut pa, mut pb) = ((q(a.x), q(a.y)), (q(b.x), q(b.y)));
                if pb < pa {
                    std::mem::swap(&mut pa, &mut pb);
                }
                let tag = match c.assignment {
                    engine::cp::CreaseAssignment::Mountain => 0,
                    engine::cp::CreaseAssignment::Valley => 1,
                    engine::cp::CreaseAssignment::Border => 2,
                    engine::cp::CreaseAssignment::Flat => 3,
                    engine::cp::CreaseAssignment::Cut => 4,
                };
                (pa, pb, tag)
            })
            .collect();
        creases.sort_unstable();
        let mut vertices: Vec<(i64, i64)> =
            cp.vertices.iter().map(|v| (q(v.position.x), q(v.position.y))).collect();
        vertices.sort_unstable();
        (creases, vertices, cp.faces.len())
    }

    /// GARANTIZA el round-trip del plan (doc → CP → doc → CP idéntico): un
    /// documento con geometría FUERA de rejilla planariza, se importa y
    /// vuelve a planarizar en el MISMO CP canónico — el importador no pierde
    /// ni cuantiza geometría. El papel cuadrado se DETECTA como cuadrado.
    #[test]
    fn roundtrip_doc_cp_doc_cp_is_identity() {
        let mut d1 = EditorDocument::new(2.0, 8).unwrap();
        // Cruce en (0.7, 0.7): nada de esto cae en la rejilla de paso 0.25.
        d1.add_crease((0.7, 0.0), (0.7, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d1.add_crease((0.0, 0.7), (2.0, 0.7), SegmentAssignment::Valley).unwrap().unwrap();
        let cp1 = d1.to_crease_pattern().expect("planariza");

        let d2 = document_from_crease_pattern(&cp1, 8).expect("importa");
        assert_eq!(*d2.paper(), Paper::Square { size: 2.0 }, "el cuadrado se reconoce");
        let cp2 = d2.to_crease_pattern().expect("re-planariza");
        assert_eq!(canonical(&cp1), canonical(&cp2), "round-trip sin pérdida");
        // El documento importado tiene los tramos YA partidos por planarize
        // (4 medias creases), no los 2 trazos originales: la identidad es
        // del CP, no del número de elementos — límite documentado.
        assert_eq!(d2.len(), 4);
    }

    /// GARANTIZA: import traslada el papel a origen (un CP en coordenadas
    /// arbitrarias importa igual), el borde subdividido por contactos de
    /// creases se SIMPLIFICA (colineales fundidos) y Border no genera
    /// elementos.
    #[test]
    fn import_translates_simplifies_and_drops_border() {
        // La cruz subdivide cada lado del borde en dos tramos colineales.
        let segments = [
            Segment { p1: (1.0, 0.0), p2: (1.0, 2.0), assignment: SegmentAssignment::Mountain },
            Segment { p1: (0.0, 1.0), p2: (2.0, 1.0), assignment: SegmentAssignment::Valley },
        ];
        let mut cp = planarize(2.0, &segments).unwrap();
        for v in &mut cp.vertices {
            v.position.x -= 5.0;
            v.position.y += 3.0;
        }
        let d = document_from_crease_pattern(&cp, 8).expect("importa trasladado");
        assert_eq!(*d.paper(), Paper::Square { size: 2.0 }, "8 tramos de borde → 4 esquinas");
        assert_eq!(d.len(), 4, "solo los 4 medios trazos de la cruz");
        assert!(d.elements().iter().all(|e| matches!(e.kind, ElementKind::Crease { .. })));
    }

    /// GARANTIZA (papel poligonal): un CP con borde en L (cóncavo, 6 esquinas)
    /// importa como `Paper::Polygon` y su reconstrucción es canónicamente EL
    /// MISMO CP — la promesa "editar presets Miura (contorno zigzag)" depende
    /// exactamente de esto.
    #[test]
    fn concave_polygon_paper_roundtrips() {
        let border = [(0.0, 0.0), (2.0, 0.0), (2.0, 1.0), (1.0, 1.0), (1.0, 2.0), (0.0, 2.0)];
        let segments =
            [Segment { p1: (0.0, 0.0), p2: (1.0, 1.0), assignment: SegmentAssignment::Mountain }];
        let cp1 = planarize_with_border(&border, &segments).expect("la L planariza");
        let d = document_from_crease_pattern(&cp1, 8).expect("importa la L");
        assert!(matches!(d.paper(), Paper::Polygon { outline } if outline.len() == 6));
        assert_eq!(d.paper_extent(), (2.0, 2.0));
        let cp2 = d.to_crease_pattern().expect("re-planariza");
        assert_eq!(canonical(&cp1), canonical(&cp2), "round-trip poligonal sin pérdida");
    }

    /// GARANTIZA: papel RECTANGULAR (no cuadrado) ya no es error — importa
    /// como polígono de 4 esquinas y reconstruye.
    #[test]
    fn rectangular_paper_imports_as_polygon() {
        let json = r#"{
            "vertices": [
                {"position": [0.0, 0.0], "is_boundary": true},
                {"position": [2.0, 0.0], "is_boundary": true},
                {"position": [2.0, 1.0], "is_boundary": true},
                {"position": [0.0, 1.0], "is_boundary": true}
            ],
            "creases": [
                {"v0": 0, "v1": 1, "assignment": "Border"},
                {"v0": 1, "v1": 2, "assignment": "Border"},
                {"v0": 2, "v1": 3, "assignment": "Border"},
                {"v0": 3, "v1": 0, "assignment": "Border"}
            ],
            "faces": [{"vertices": [0, 1, 2, 3]}]
        }"#;
        let cp = CreasePattern::from_json_str(json).expect("CP válido");
        let d = document_from_crease_pattern(&cp, 8).expect("el rectángulo importa");
        assert!(matches!(d.paper(), Paper::Polygon { outline } if outline.len() == 4));
        assert_eq!(d.paper_extent(), (2.0, 1.0));
        assert_eq!(d.to_crease_pattern().expect("reconstruye").faces.len(), 1);
    }

    /// GARANTIZA: las aristas `Flat` importan como REFERENCIA (visibles, no
    /// pliegan) — y por tanto no vuelven a entrar al planarize del documento.
    #[test]
    fn flat_creases_become_references() {
        let json = r#"{
            "vertices": [
                {"position": [0.0, 0.0], "is_boundary": true},
                {"position": [2.0, 0.0], "is_boundary": true},
                {"position": [2.0, 2.0], "is_boundary": true},
                {"position": [0.0, 2.0], "is_boundary": true}
            ],
            "creases": [
                {"v0": 0, "v1": 1, "assignment": "Border"},
                {"v0": 1, "v1": 2, "assignment": "Border"},
                {"v0": 2, "v1": 3, "assignment": "Border"},
                {"v0": 3, "v1": 0, "assignment": "Border"},
                {"v0": 0, "v1": 2, "assignment": "Flat"}
            ],
            "faces": [
                {"vertices": [0, 1, 2]},
                {"vertices": [0, 2, 3]}
            ]
        }"#;
        let cp = CreasePattern::from_json_str(json).expect("CP válido");
        let d = document_from_crease_pattern(&cp, 8).expect("importa");
        assert_eq!(d.len(), 1);
        assert!(matches!(d.elements()[0].kind, ElementKind::Reference { .. }));
        // La referencia no pliega: reconstruir da el papel liso (1 cara).
        let rebuilt = d.to_crease_pattern().expect("papel liso");
        assert_eq!(rebuilt.faces.len(), 1);
    }

    /// GARANTIZA (regresión, red de seguridad de la Decisión 2 del diseño):
    /// tras convertir `document_from_crease_pattern` en envoltorio delgado
    /// sobre `document_from_crease_pattern_with(.., PaperFallback::Strict)`,
    /// un CP sin Border sigue fallando EXACTAMENTE igual — presets y
    /// candidatos del VAE no cambian de comportamiento ni de línea.
    #[test]
    fn sin_borde_estricto_sigue_fallando() {
        let cp_full = planarize(2.0, &[]).unwrap();
        let mut sin_border = cp_full;
        sin_border.creases.clear();
        assert!(matches!(
            document_from_crease_pattern(&sin_border, 8),
            Err(ImportError::UnsupportedPaperShape(_))
        ));
    }

    /// GARANTIZA la frontera de tipo: un borde ABIERTO (falta una arista
    /// Border) es `UnsupportedPaperShape` explicable, nunca un papel
    /// inventado.
    #[test]
    fn open_border_is_a_typed_error() {
        let cp_full = planarize(2.0, &[]).unwrap();
        let mut cp = cp_full.clone();
        cp.creases.pop(); // rompe el lazo
        assert!(matches!(
            document_from_crease_pattern(&cp, 8),
            Err(ImportError::UnsupportedPaperShape(_))
        ));
        // Sin NINGUNA crease Border tampoco hay papel.
        let mut bare = cp_full;
        bare.creases.clear();
        assert!(matches!(
            document_from_crease_pattern(&bare, 8),
            Err(ImportError::UnsupportedPaperShape(_))
        ));
    }

    /// GARANTIZA (6.2) el round-trip de CORTES: un documento con corte
    /// planariza (cirugía → dos labios), se importa (labios deduplicados a
    /// UN elemento Cut) y re-planariza en el MISMO CP canónico — la cirugía
    /// es reproducible desde el documento importado.
    #[test]
    fn cut_roundtrips_through_import() {
        let mut d1 = EditorDocument::new(2.0, 8).unwrap();
        d1.add_crease((1.0, 0.0), (1.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d1.add_crease((0.0, 1.0), (1.0, 1.0), SegmentAssignment::Cut).unwrap().unwrap();
        let cp1 = d1.to_crease_pattern().expect("el libro con ranura planariza");
        assert_eq!(
            cp1.creases
                .iter()
                .filter(|c| c.assignment == engine::cp::CreaseAssignment::Cut)
                .count(),
            2,
            "la cirugía emitió dos labios"
        );

        let d2 = document_from_crease_pattern(&cp1, 8).expect("importa");
        let cut_elements = d2
            .elements()
            .iter()
            .filter(|e| {
                matches!(e.kind, ElementKind::Crease { assignment: SegmentAssignment::Cut, .. })
            })
            .count();
        assert_eq!(cut_elements, 1, "los dos labios se deduplican a UN elemento de corte");

        let cp2 = d2.to_crease_pattern().expect("re-planariza (la cirugía se repite)");
        assert_eq!(canonical(&cp1), canonical(&cp2), "round-trip de corte sin pérdida");
    }

    /// GARANTIZA el aviso que la spec `paper-inference` declara y que ningún
    /// otro test ejercitaba: cuando el patrón NO llega a los bordes, la caja
    /// envolvente sale ESTRICTAMENTE MENOR que el papel real. Los demás
    /// fixtures parten de un contorno completo, así que su caja coincidía
    /// siempre con el papel y el caso del que avisa `PaperInferred` no se
    /// probaba nunca.
    #[test]
    fn la_caja_envolvente_puede_ser_menor_que_el_papel_real() {
        // Un cuadrado de pliegues de 1x1 dibujado dentro de lo que era un
        // papel de 2x2, SIN contorno declarado. Se construye a mano porque
        // `planarize` rechaza (`Disconnected`) un patrón cuyos pliegues no
        // tocan el borde — y sin contorno es justo lo que llega de un `.cp`
        // de la comunidad.
        let esquinas = [(0.5, 0.5), (1.5, 0.5), (1.5, 1.5), (0.5, 1.5)];
        let sin_borde = CreasePattern {
            vertices: esquinas
                .iter()
                .map(|&(x, y)| engine::cp::Vertex {
                    position: nalgebra::Point2::new(x, y),
                    is_boundary: false,
                })
                .collect(),
            creases: (0..4)
                .map(|i| engine::cp::Crease {
                    v0: i,
                    v1: (i + 1) % 4,
                    assignment: CreaseAssignment::Mountain,
                    target_fold_angle: 0.0,
                })
                .collect(),
            faces: Vec::new(),
        };

        let outcome = document_from_crease_pattern_with(
            &sin_borde,
            &ImportOptions {
                grid_divisions: 8,
                paper_fallback: PaperFallback::BoundingBox,
                roles: None,
            },
        )
        .expect("con caja envolvente abre");

        assert_eq!(
            outcome.document.paper_extent(),
            (1.0, 1.0),
            "la caja es la de los PLIEGUES (1x1), no la del papel original (2x2)"
        );
        assert!(
            outcome.notes.contains(&ImportNote::PaperInferred { from_bbox: true }),
            "y precisamente por eso el aviso NO es opcional: el papel real era mayor"
        );
    }

    /// GARANTIZA (Decisión 2 del diseño, fallback opcional): cuando el CP no
    /// tiene un lazo Border cerrado y se pide `PaperFallback::BoundingBox`,
    /// el documento abre con el papel igual a la caja envolvente
    /// axis-aligned de los segmentos — y SIEMPRE avisa con
    /// `ImportNote::PaperInferred { from_bbox: true }`: la caja no es el
    /// papel real si el patrón no llega al borde, y esto no se disimula.
    #[test]
    fn la_caja_envolvente_avisa_de_que_es_inferida() {
        // Mismo fixture que `open_border_is_a_typed_error` (lazo Border roto
        // quitando una arista): en modo Strict falla; con
        // `PaperFallback::BoundingBox` debe abrir usando la caja envolvente
        // de los segmentos restantes.
        let cp_full = planarize(2.0, &[]).unwrap();
        let mut roto = cp_full;
        roto.creases.pop();

        let outcome = document_from_crease_pattern_with(
            &roto,
            &ImportOptions {
                grid_divisions: 8,
                paper_fallback: PaperFallback::BoundingBox,
                roles: None,
            },
        )
        .expect("con fallback de caja envolvente, un borde roto SÍ abre");

        assert_eq!(
            outcome.document.paper_extent(),
            (2.0, 2.0),
            "la caja envolvente cubre las 4 esquinas que sobreviven en los segmentos restantes"
        );
        assert!(
            outcome.notes.contains(&ImportNote::PaperInferred { from_bbox: true }),
            "el papel inferido SIEMPRE se avisa, nunca en silencio"
        );
    }

    /// Un CP de cuadrados `(x, y, lado)` sueltos, cada uno con su contorno
    /// subdividido por un pliegue vertical que lo cruza por la mitad.
    fn hojas(cuadrados: &[(f64, f64, f64)]) -> CreasePattern {
        let mut out = CreasePattern { vertices: vec![], creases: vec![], faces: vec![] };
        for &(x, y, lado) in cuadrados {
            let medio = Segment::mountain((0.5 * lado, 0.0), (0.5 * lado, lado));
            let hoja = planarize(lado, &[medio]).unwrap();
            let base = out.vertices.len();
            out.vertices.extend(hoja.vertices.into_iter().map(|mut v| {
                v.position += nalgebra::Vector2::new(x, y);
                v
            }));
            out.creases.extend(hoja.creases.into_iter().map(|mut c| {
                (c.v0, c.v1) = (c.v0 + base, c.v1 + base);
                c
            }));
        }
        out
    }

    fn abrir(cp: &CreasePattern) -> ImportOutcome {
        let options = ImportOptions {
            grid_divisions: 8,
            paper_fallback: PaperFallback::BoundingBox,
            roles: None,
        };
        document_from_crease_pattern_with(cp, &options).expect("abre")
    }

    /// GARANTIZA (Ryujin 3.5X de la comunidad): con dos hojas SEPARADAS en el
    /// archivo, el papel es la mayor, los trazos de la otra se quedan fuera y
    /// se dice. Antes el papel era la caja de las dos, sin contornos, y los
    /// pliegues que morían en ellos impedían plegar. Da igual cuál va primero.
    #[test]
    fn varias_hojas_separadas_abren_la_mayor_y_avisan() {
        let (grande, chica) = ((0.0, 0.0, 4.0), (-3.0, 1.0, 1.5));
        for orden in [[grande, chica], [chica, grande]] {
            let out = abrir(&hojas(&orden));
            assert_eq!(*out.document.paper(), Paper::Square { size: 4.0 });
            assert_eq!(out.notes, [ImportNote::SheetsLeftOut { sheets: 1, creases: 1 }]);
            assert_eq!(out.document.len(), 1, "solo el pliegue de la hoja grande");
            let cp = out.document.to_crease_pattern().expect("pliega: nada muere en el aire");
            assert_eq!(cp.faces.len(), 2);
        }
    }

    /// GARANTIZA: los roles siguen en paralelo a `cp.creases` aunque se salten
    /// los trazos de la hoja que se deja fuera.
    #[test]
    fn los_roles_no_se_descolocan_al_dejar_una_hoja_fuera() {
        let cp = hojas(&[(-3.0, 1.0, 1.5), (0.0, 0.0, 4.0)]);
        let mut de_la_grande = false;
        let roles: Vec<CreaseRole> = cp
            .creases
            .iter()
            .map(|c| {
                de_la_grande = cp.vertices[c.v0].position.x >= 0.0;
                if de_la_grande {
                    CreaseRole::Ridge
                } else {
                    CreaseRole::Hinge
                }
            })
            .collect();
        let options = ImportOptions {
            grid_divisions: 8,
            paper_fallback: PaperFallback::BoundingBox,
            roles: Some(&roles),
        };
        let out = document_from_crease_pattern_with(&cp, &options).unwrap();
        assert_eq!(out.document.elements()[0].info.role, CreaseRole::Ridge);
    }

    /// GARANTIZA: un lazo DENTRO de otro es un agujero, no otra hoja: sigue la
    /// caja envolvente con su aviso. Y en modo estricto, dos lazos son error.
    #[test]
    fn un_agujero_no_es_otra_hoja_y_en_estricto_no_se_elige() {
        let agujero = hojas(&[(0.0, 0.0, 4.0), (0.5, 0.5, 1.0)]);
        assert_eq!(abrir(&agujero).notes, [ImportNote::PaperInferred { from_bbox: true }]);
        for cp in [agujero, hojas(&[(0.0, 0.0, 4.0), (5.0, 0.0, 1.0)])] {
            assert!(matches!(
                document_from_crease_pattern(&cp, 8),
                Err(ImportError::UnsupportedPaperShape(_))
            ));
        }
    }

    /// GARANTIZA: una línea de borde repetida o de longitud cero, suelta en el
    /// archivo, no es una hoja ni tumba el programa.
    #[test]
    fn un_borde_repetido_o_sin_longitud_no_es_una_hoja() {
        for (dx, veces) in [(1.0, 2), (0.0, 1)] {
            let mut cp = hojas(&[(0.0, 0.0, 4.0)]);
            let base = cp.vertices.len();
            for x in [6.0, 6.0 + dx] {
                let mut v = cp.vertices[0].clone();
                v.position = nalgebra::Point2::new(x, 1.0);
                cp.vertices.push(v);
            }
            let borde = cp.creases.iter().find(|c| c.assignment == CreaseAssignment::Border);
            let mut suelta = borde.unwrap().clone();
            (suelta.v0, suelta.v1) = (base, base + 1);
            cp.creases.extend(std::iter::repeat_n(suelta, veces));
            assert_eq!(abrir(&cp).notes, [ImportNote::PaperInferred { from_bbox: true }]);
        }
    }

    /// GARANTIZA: CP vacío y coordenadas no finitas son errores tipados (el
    /// documento jamás recibe basura).
    #[test]
    fn empty_and_non_finite_are_typed_errors() {
        let empty = CreasePattern { vertices: vec![], creases: vec![], faces: vec![] };
        assert_eq!(document_from_crease_pattern(&empty, 8), Err(ImportError::EmptyPattern));

        let segments =
            [Segment { p1: (0.0, 0.0), p2: (2.0, 2.0), assignment: SegmentAssignment::Mountain }];
        let mut cp = planarize(2.0, &segments).unwrap();
        cp.vertices[0].position.x = f64::NAN;
        assert!(matches!(
            document_from_crease_pattern(&cp, 8),
            Err(ImportError::NonFiniteCoordinate { .. })
        ));
    }

    /// 8.1 — GARANTIZA: el import guarda el ROL que trae el archivo (en paralelo a `cp.creases`)
    /// en el `info` de cada trazo; los roles estructurales (contorno, cresta, bisagra,
    /// referencia) quedan `Unassigned` (su M/V es solo el marcador leído), `MvReal` queda con el
    /// valor por defecto (el `.origami` no cambia) y `Free`/borde, `Assigned`. La geometría y el
    /// CP son los MISMOS que sin roles; sin roles, todo como hoy; y con una lista de otro largo,
    /// un error tipado (nunca roles cruzados).
    #[test]
    fn import_aplica_roles_y_estado() {
        use crate::document::{FoldState, StrokeInfo};
        use engine::assignment::role::CreaseRole;

        // Siete verticales de borde a borde (no se cruzan) y un corte desde el borde.
        let xs = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75];
        let mut segments: Vec<Segment> = xs
            .iter()
            .map(|&x| Segment {
                p1: (x, 0.0),
                p2: (x, 2.0),
                assignment: if x < 1.0 {
                    SegmentAssignment::Mountain
                } else {
                    SegmentAssignment::Valley
                },
            })
            .collect();
        segments.push(Segment {
            p1: (0.0, 1.0),
            p2: (0.25, 1.0),
            assignment: SegmentAssignment::Cut,
        });
        let mut cp = planarize(2.0, &segments).unwrap();
        let mid_x = |cp: &CreasePattern, i: usize| {
            let c = &cp.creases[i];
            (cp.vertices[c.v0].position.x + cp.vertices[c.v1].position.x) / 2.0
        };
        // La vertical de x = 1,75 es el gris: `Flat` en el archivo.
        for i in 0..cp.creases.len() {
            if cp.creases[i].assignment.is_fold() && (mid_x(&cp, i) - 1.75).abs() < 1e-9 {
                cp.creases[i].assignment = CreaseAssignment::Flat;
            }
        }
        let role_at = |x: f64| match x {
            x if (x - 0.25).abs() < 1e-9 => CreaseRole::Contour { parity: 0 },
            x if (x - 0.5).abs() < 1e-9 => CreaseRole::Contour { parity: 1 },
            x if (x - 0.75).abs() < 1e-9 => CreaseRole::Ridge,
            x if (x - 1.0).abs() < 1e-9 => CreaseRole::Hinge,
            x if (x - 1.25).abs() < 1e-9 => CreaseRole::MvReal,
            x if (x - 1.5).abs() < 1e-9 => CreaseRole::Free,
            _ => CreaseRole::Reference,
        };
        let roles: Vec<CreaseRole> = (0..cp.creases.len())
            .map(|i| match cp.creases[i].assignment {
                CreaseAssignment::Border | CreaseAssignment::Cut => CreaseRole::Border,
                _ => role_at(mid_x(&cp, i)),
            })
            .collect();

        let options = |roles| ImportOptions {
            grid_divisions: 8,
            paper_fallback: PaperFallback::Strict,
            roles,
        };
        let sin = document_from_crease_pattern_with(&cp, &options(None)).unwrap().document;
        let con = document_from_crease_pattern_with(&cp, &options(Some(&roles))).unwrap().document;

        // Sin roles: todo con el valor por defecto, como hoy.
        assert!(sin.elements().iter().all(|e| e.info.is_default()));
        // Misma geometría, mismo orden, mismos tipos: solo cambia el `info`.
        assert_eq!(sin.len(), con.len());
        for (a, b) in sin.elements().iter().zip(con.elements()) {
            assert_eq!((a.id, a.layer, a.kind), (b.id, b.layer, b.kind));
        }
        assert_eq!(
            serde_json::to_string(&sin.to_crease_pattern().unwrap()).unwrap(),
            serde_json::to_string(&con.to_crease_pattern().unwrap()).unwrap(),
            "clasificar no cambia el patrón"
        );

        let info_at = |x: f64| {
            let e = con
                .elements()
                .iter()
                .find(|e| {
                    let (p1, p2) = e.kind.endpoints();
                    (p1.0 - x).abs() < 1e-9 && (p2.0 - x).abs() < 1e-9 && p1.1 != p2.1
                })
                .unwrap_or_else(|| panic!("no hay trazo en x = {x}"));
            (e.kind, e.info)
        };
        let structural = |role| StrokeInfo { role, fold: FoldState::Unassigned, computed: false };
        for (x, role) in [
            (0.25, CreaseRole::Contour { parity: 0 }),
            (0.5, CreaseRole::Contour { parity: 1 }),
            (0.75, CreaseRole::Ridge),
            (1.0, CreaseRole::Hinge),
        ] {
            let (kind, info) = info_at(x);
            assert_eq!(info, structural(role), "x = {x}");
            // El M/V del archivo se queda como MARCADOR (no se inventa ni se borra).
            assert!(matches!(kind, ElementKind::Crease { .. }), "x = {x}");
        }
        assert_eq!(info_at(1.25).1, StrokeInfo::default(), "MvReal no escribe nada");
        assert_eq!(
            info_at(1.5).1,
            StrokeInfo { role: CreaseRole::Free, fold: FoldState::Assigned, computed: false }
        );
        let (kind, info) = info_at(1.75);
        assert!(matches!(kind, ElementKind::Reference { .. }), "el gris sigue siendo referencia");
        assert_eq!(info, structural(CreaseRole::Reference));
        let corte = con
            .elements()
            .iter()
            .find(|e| {
                matches!(e.kind, ElementKind::Crease { assignment: SegmentAssignment::Cut, .. })
            })
            .expect("el corte");
        assert_eq!(
            corte.info,
            StrokeInfo { role: CreaseRole::Border, fold: FoldState::Assigned, computed: false }
        );

        // Roles de otro largo: error tipado, nada a medias.
        let cortos = &roles[..roles.len() - 1];
        assert_eq!(
            document_from_crease_pattern_with(&cp, &options(Some(cortos))).map(|o| o.document),
            Err(ImportError::RolesLengthMismatch {
                creases: cp.creases.len(),
                roles: roles.len() - 1
            })
        );
    }
}
