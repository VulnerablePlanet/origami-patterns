//! El DOCUMENTO del editor profesional: estado de verdad de la Fase 6.
//!
//! Generaliza el `EditorSketch` de 4.1 conservando sus invariantes probados y
//! añadiendo la estructura CAD que la investigación exige (§9): capas con
//! visibilidad/bloqueo, grupos, guías, líneas de referencia y IDs estables
//! para todo. Sigue siendo `Clone + PartialEq` para el undo por snapshots con
//! `History<T>` (decisión ADR: el documento es pequeño — cientos de
//! elementos —, clonar es barato y el patrón ya está testeado; el Command
//! pattern de la investigación no paga su complejidad aquí).
//!
//! ## Decisiones semánticas (leídas por todos los módulos de este crate)
//!
//! 1. **El snap ya NO vive en el documento** (cambio deliberado respecto a
//!    4.1). El documento almacena coordenadas f64 crudas (finitas, recortadas
//!    al papel); la cuantización a rejilla y los snaps de objeto son de la
//!    HERRAMIENTA ([`crate::snapping`]). Motivo: un documento que cuantiza al
//!    insertar destruye geometría importada fuera de rejilla (un Miura de la
//!    gramática, un FOLD de ORIPA). La UX de 4.1 ("lo que se guarda es lo que
//!    el preview enseña") se conserva íntegra porque la herramienta de dibujo
//!    snapea ANTES de llamar a [`EditorDocument::add_crease`].
//! 2. **Construir usa TODAS las creases, visibles u ocultas.** La visibilidad
//!    de capa es un asunto de VISTA (despejar el lienzo); si ocultar una capa
//!    cambiara la geometría del 3D, "lo que ves" y "lo que pliega" dejarían
//!    de coincidir en silencio — la sorpresa opuesta a la que el principio nº1
//!    del repo intenta impedir. El BLOQUEO de capa sí gobierna la EDICIÓN
//!    (una capa bloqueada no se muta).
//! 3. **Las líneas de referencia no entran a `planarize`.** Son geometría de
//!    construcción (axiomas de Huzita en 6.6, guías de diseño): visibles,
//!    snapeables, pero jamás pliegues.
//! 4. **IDs estables y NUNCA reutilizados** dentro de un documento (mismo
//!    contrato que 4.1): borrar y recrear produce ID nuevo; el contador es
//!    parte del estado clonado, así que undo/redo mantiene la estabilidad.

use crate::constraints::Constraint;
use crate::curve::Curve;
use crate::flaps::{Flap, FlapMap};
use crate::round::PolarGrid;
use crate::tree_sketch::TreeSketch;
use engine::assignment::role::CreaseRole;
use engine::cp::CreasePattern;
use engine::planar::{planarize, planarize_with_border, PlanarError, Segment, SegmentAssignment};

/// Lado por defecto del papel cuadrado (heredado de 4.1: misma escala que los
/// documentos existentes, cámara y picking en rangos familiares).
pub const DEFAULT_PAPER_SIZE: f64 = 2.0;

/// Divisiones por defecto de la rejilla (octavos: el clásico de los diagramas
/// de origami, heredado de 4.1).
pub const DEFAULT_GRID_DIVISIONS: u32 = 8;

/// Radio de captura por proximidad como fracción del lado (heredado de 4.1).
pub const DELETE_RADIUS_RATIO: f64 = 0.03;

/// Nombre de la capa inicial de todo documento.
pub const DEFAULT_LAYER_NAME: &str = "Base";

pub type ElementId = u64;
pub type LayerId = u64;
pub type GroupId = u64;
pub type GuideId = u64;

/// Un trozo de crease: extremos y asignación (ver [`EditorDocument::split_crease`]).
pub type CreasePiece = ((f64, f64), (f64, f64), SegmentAssignment);

/// Geometría + rol de un elemento del documento.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ElementKind {
    /// Pliegue montaña/valle: entra a `planarize` al construir.
    Crease { p1: (f64, f64), p2: (f64, f64), assignment: SegmentAssignment },
    /// Línea de referencia (construcción): visible y snapeable, NUNCA pliega.
    Reference { p1: (f64, f64), p2: (f64, f64) },
}

impl ElementKind {
    /// Extremos del elemento (toda geometría v1 es un segmento).
    pub fn endpoints(&self) -> ((f64, f64), (f64, f64)) {
        match *self {
            ElementKind::Crease { p1, p2, .. } | ElementKind::Reference { p1, p2 } => (p1, p2),
        }
    }
}

/// Estado de pliegue de un trazo, APARTE de su M/V (`ElementKind::Crease.assignment`).
///
/// - `Assigned`: pliega con el M/V que lleva (lo de siempre).
/// - `Unassigned`: pliega, pero su M/V es solo un marcador (la lectura del color al importar):
///   el patrón que sale es IDÉNTICO al de `Assigned` y espera a que el asignador decida.
/// - `Unfolded`: «sin plegar»: el motor lo ve como `Flat`, pero conserva su identidad de trazo
///   y su rol (una bisagra que Lang y Demaine dejan sin plegar no es una línea auxiliar).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub enum FoldState {
    #[default]
    Assigned,
    Unassigned,
    Unfolded,
}

/// Lo que el documento sabe de un trazo ADEMÁS de su geometría y su M/V: qué es en el dibujo del
/// autor (`role`), su estado de pliegue (`fold`) y si lo puso el cálculo (`computed`).
///
/// `Default` = `MvReal` / `Assigned` / `false`: el trazo dibujado por el usuario y TODO `.origami`
/// anterior. Ese valor no se escribe (`Element::info` lo omite), así que un documento sin roles ni
/// «sin plegar» serializa byte a byte como antes. Es `Copy` porque `Element` lo es.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct StrokeInfo {
    #[serde(default)]
    pub role: CreaseRole,
    #[serde(default)]
    pub fold: FoldState,
    #[serde(default)]
    pub computed: bool,
}

impl StrokeInfo {
    /// ¿Es el valor por defecto (el que no se escribe)?
    pub fn is_default(&self) -> bool {
        *self == StrokeInfo::default()
    }
}

/// Elemento con identidad estable, capa y agrupación opcional.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Element {
    pub id: ElementId,
    pub layer: LayerId,
    pub group: Option<GroupId>,
    pub kind: ElementKind,
    /// Rol, estado de pliegue y «calculado» del trazo. Ausente en los `.origami` antiguos.
    #[serde(default, skip_serializing_if = "StrokeInfo::is_default")]
    pub info: StrokeInfo,
}

/// Capa: organización, visibilidad (solo VISTA) y bloqueo (solo EDICIÓN).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Layer {
    pub id: LayerId,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
}

/// Eje de una guía (líneas infinitas arrastradas desde las reglas, 6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum GuideAxis {
    /// Línea vertical `x = position`.
    Vertical,
    /// Línea horizontal `y = position`.
    Horizontal,
}

/// Eje del VOLTEO del papel (espejo en el plano).
///
/// El nombre va por lo que el usuario ve, que es el convenio de cualquier editor
/// de dibujo y el contrario al que sugiere la geometría: `Horizontal` voltea de
/// IZQUIERDA A DERECHA —espejo respecto a una recta VERTICAL— y `Vertical` de
/// ARRIBA ABAJO. Se dice aquí porque es la confusión clásica.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlipAxis {
    /// Espejo izquierda↔derecha: `x' = ancho − x`.
    Horizontal,
    /// Espejo arriba↔abajo: `y' = alto − y`.
    Vertical,
}

/// Guía de alineación: snapeable, nunca pliega, no pertenece a capas.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Guide {
    pub id: GuideId,
    pub axis: GuideAxis,
    pub position: f64,
}

/// El PAPEL del documento (Fase 6.1). El cuadrado `[0, lado]²` es el caso
/// heredado de 4.1; el polígono simple llega con el importador (los CPs de
/// la gramática Miura tienen contorno en zigzag — sin él, "editar presets"
/// sería mentira). La geometría de borde la resuelve SIEMPRE el engine
/// (`planarize` / `planarize_with_border`); aquí solo se modela la forma.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Paper {
    /// Papel cuadrado `[0, size]²`.
    Square { size: f64 },
    /// Papel rectangular `[0, width] × [0, height]` (Fase 7.0). Se planariza
    /// como un polígono de cuatro esquinas; el cuadrado se conserva como
    /// variante propia por su ruta rápida `planarize(size, …)`.
    Rect { width: f64, height: f64 },
    /// Polígono SIMPLE (sin autointersecciones — precondición de
    /// `planarize_with_border`, del llamador), anclado con su bounding box en
    /// el origen. Puede ser cóncavo.
    Polygon { outline: Vec<(f64, f64)> },
}

impl Paper {
    /// Bounding box (ancho, alto).
    pub fn extent(&self) -> (f64, f64) {
        match self {
            Paper::Square { size } => (*size, *size),
            Paper::Rect { width, height } => (*width, *height),
            Paper::Polygon { outline } => {
                let (mut w, mut h) = (0.0f64, 0.0f64);
                for (x, y) in outline {
                    w = w.max(*x);
                    h = h.max(*y);
                }
                (w, h)
            }
        }
    }

    /// Contorno como lista de esquinas (el cuadrado, sus cuatro).
    pub fn outline(&self) -> Vec<(f64, f64)> {
        match self {
            Paper::Square { size } => {
                vec![(0.0, 0.0), (*size, 0.0), (*size, *size), (0.0, *size)]
            }
            Paper::Rect { width, height } => {
                vec![(0.0, 0.0), (*width, 0.0), (*width, *height), (0.0, *height)]
            }
            Paper::Polygon { outline } => outline.clone(),
        }
    }
}

/// ¿El segmento `p1→p2` yace SOBRE alguna arista del contorno dado?
///
/// Un pliegue así no es un pliegue: ese tramo ya es borde del papel, y `planar`
/// lo rechaza con «asignaciones en conflicto (Mountain sobre Border)». Encima
/// queda INVISIBLE bajo el contorno, así que el error señala un sitio que se ve
/// vacío — de los diagnósticos más desconcertantes que puede dar el editor.
///
/// Vive FUERA de `add_crease` a propósito: el documento es un modelo de datos y
/// no debe rechazar geometría que un importador o un test tengan buenas razones
/// para construir. Quien debe impedir el gesto es la HERRAMIENTA, igual que el
/// snap vive en la herramienta y nunca en el documento.
///
/// Ocurre con facilidad sin que el usuario lo busque: tanto el snap de borde
/// como la REJILLA llevan puntos al contorno (el borde es una línea de rejilla),
/// así que un trazo dibujado cerca del canto acaba con sus dos extremos encima.
pub fn segment_lies_on_border(
    outline: &[(f64, f64)],
    p1: (f64, f64),
    p2: (f64, f64),
    tolerance: f64,
) -> bool {
    if outline.len() < 2 {
        return false;
    }
    let on_edge = |a: (f64, f64), b: (f64, f64), p: (f64, f64)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt();
        if len <= 0.0 {
            return false;
        }
        // Perpendicular a la RECTA del borde Y proyección dentro del tramo: sin
        // lo segundo, una diagonal lejana alineada contaría como borde.
        let cross = ((p.0 - a.0) * dy - (p.1 - a.1) * dx).abs() / len;
        let t = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (len * len);
        let margin = tolerance / len;
        cross <= tolerance && t >= -margin && t <= 1.0 + margin
    };
    (0..outline.len()).any(|i| {
        let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
        on_edge(a, b, p1) && on_edge(a, b, p2)
    })
}

/// Errores de mutación del documento, siempre explicables (nunca panic).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentError {
    /// La capa está bloqueada: la edición se rechaza sin tocar nada.
    LayerLocked(LayerId),
    /// ID inexistente (elemento, capa o guía, según la operación).
    NotFound,
    /// La última capa no puede eliminarse (el documento siempre tiene una).
    LastLayer,
    /// Geometría numérica inválida (inspector, 6.3): coordenada no finita o
    /// segmento degenerado tras el recorte al papel. El elemento queda
    /// intacto.
    InvalidGeometry,
}

/// Extremo de un elemento segmento (para mover con el ratón o el inspector).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum EndpointRef {
    P1,
    P2,
}

/// Contenido del portapapeles del editor (6.3): geometrías ABSOLUTAS de los
/// elementos copiados (sin IDs — pegar siempre crea elementos nuevos, en la
/// capa activa). Puro y clonable: el adaptador decide dónde vive.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Clipboard {
    items: Vec<(ElementKind, StrokeInfo)>,
    /// Las curvas copiadas enteras: se pegan como curvas, no como tramos.
    curves: Vec<Curve>,
}

impl Clipboard {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.curves.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len() + self.curves.len()
    }
}

/// Familias de la rejilla de construcción, cada una con SU PROPIO número de
/// divisiones (0 = familia apagada). Antes eran tres booleanos con una sola
/// cuenta común; el diseño de patrones necesita independencia — es corriente
/// querer 16 columnas con 8 filas, o una malla de diagonales más fina que la
/// ortogonal.
///
/// Cada familia activa aporta VÉRTICES VIRTUALES snapeables, y el snap sigue
/// siendo O(1) por familia (aritmética, sin recorrer líneas):
/// - `vertical`/`horizontal` → los NODOS `round(x/sx)·sx`, `round(y/sy)·sy`.
/// - `diag45` → los CENTROS de su propia celda, donde se cruzan las dos
///   diagonales de esa familia.
///
/// LÍMITE DECLARADO (misma familia de razones que el «no hay rejilla a 22.5°»
/// del ADR-0006): con `vertical != horizontal` la celda ortogonal es un
/// RECTÁNGULO, y entonces las diagonales a 45° NO pasan por los nodos H/V —
/// son un retículo propio e independiente. Es geometría, no un defecto: una
/// diagonal a 45° solo casa con el retículo cuando la celda es cuadrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GridFamilies {
    /// Divisiones a lo ancho: cuántas COLUMNAS (líneas verticales). 0 = apagada.
    pub vertical: u32,
    /// Divisiones a lo alto: cuántas FILAS (líneas horizontales). 0 = apagada.
    pub horizontal: u32,
    /// Divisiones de la familia DIAGONAL a 45°. 0 = apagada.
    pub diag45: u32,
}

impl Default for GridFamilies {
    /// «SIN ESPECIFICAR»: todo a cero. No significa «rejilla apagada» sino
    /// «hereda las divisiones base del documento» — ver
    /// [`EditorDocument::grid_families`]. Es lo que hace que un proyecto guardado
    /// ANTES de las familias independientes abra exactamente como siempre.
    fn default() -> Self {
        GridFamilies { vertical: 0, horizontal: 0, diag45: 0 }
    }
}

impl GridFamilies {
    /// Rejilla ortogonal uniforme (celda cuadrada) sin diagonales.
    pub fn uniform(divisions: u32) -> Self {
        GridFamilies { vertical: divisions, horizontal: divisions, diag45: 0 }
    }

    /// `true` si NO hay ninguna familia activa (rejilla invisible y sin snap).
    pub fn is_empty(self) -> bool {
        self.vertical == 0 && self.horizontal == 0 && self.diag45 == 0
    }
}

/// API pública y HONESTA del estado de la rejilla (Front B, Decisión 1 del
/// diseño). Por debajo se codifica en DOS campos (`grid_families` intacto en
/// la clave serde `grid` + `grid_off` nuevo) por compatibilidad retroactiva
/// no negociable — ver el doc-comment de [`EditorDocument::grid_off`] — pero
/// ese par es un DETALLE DE CODIFICACIÓN: nadie fuera de este módulo debe
/// razonar en términos de "grid_off && familias", solo en estos tres casos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridSpec {
    /// Sin especificar: hereda la rejilla ortogonal uniforme de
    /// `grid_divisions` (comportamiento clásico, 4.1).
    Inherit,
    /// Apagada explícitamente: sin rejilla, sin snap (Front B). NO es lo
    /// mismo que "0 divisiones" — `set_grid_divisions(0)` sigue siendo un
    /// error, apagar es una decisión de `GridSpec`, no una cuenta.
    Off,
    /// Familias explícitas, cada una con su propio número de divisiones.
    Explicit(GridFamilies),
}

/// Paso de cada familia sobre su eje. `None` = familia apagada.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridSteps {
    pub vertical: Option<f64>,
    pub horizontal: Option<f64>,
    pub diag45: Option<f64>,
}

/// El documento del editor. Ver las decisiones semánticas del módulo.
///
/// Serde (6.5): los campos privados viajan en el archivo de proyecto. Un
/// documento DESERIALIZADO puede venir de un archivo editado a mano — la
/// carga de `formats::project` DEBE pasar por [`Self::check_integrity`]
/// antes de usarlo (los constructores normales garantizan los invariantes;
/// serde no).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EditorDocument {
    paper: Paper,
    grid_divisions: u32,
    layers: Vec<Layer>,
    active_layer: LayerId,
    pub(crate) elements: Vec<Element>,
    guides: Vec<Guide>,
    /// Restricciones paramétricas (6.7). `serde(default)`: los proyectos v1
    /// anteriores a esta fase (sin el campo) siguen cargando con lista vacía.
    #[serde(default)]
    constraints: Vec<Constraint>,
    /// Familias de rejilla, cada una con sus divisiones.
    ///
    /// Clave `grid` (no `grid_families`) A PROPÓSITO: en proyectos anteriores
    /// `grid_families` eran BOOLEANOS, y deserializarlos como cuentas reventaría.
    /// Con la clave nueva el campo viejo se ignora y `default` deja la rejilla
    /// «sin especificar», que el accesor resuelve heredando `grid_divisions` — un
    /// proyecto antiguo abre exactamente igual que siempre.
    #[serde(default, rename = "grid")]
    grid_families: GridFamilies,
    /// «Rejilla apagada» explícita (Front B, Decisión 1 del diseño): campo
    /// NUEVO en vez de reinterpretar `grid_families`, porque esa clave YA
    /// significa algo en todo proyecto ≥7.1 (`{0,0,0}` = «sin especificar» →
    /// hereda). Cambiar su significado rompería en SILENCIO. `#[serde(default)]`
    /// hace que la clave ausente lea `false` (heredar): compatibilidad
    /// retroactiva bit a bit. El estado ilegal `grid_off && !grid_families.is_empty()`
    /// es inalcanzable por la API pública ([`EditorDocument::set_grid_spec`])
    /// y lo rechaza [`EditorDocument::check_integrity`] para el archivo
    /// editado a mano.
    #[serde(default)]
    grid_off: bool,
    /// Rejilla RADIAL (radios y anillos). Sin ella no se escribe nada: el archivo queda como antes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    polar: Option<PolarGrid>,
    /// El ÁRBOL del que sale el patrón (`tree_sketch`). Vive en el documento para que se
    /// guarde, se autoguarde y se deshaga con él. En SUS unidades, no en las del papel.
    /// Vacío no se escribe: un proyecto sin árbol produce el mismo archivo que antes. No
    /// entra en [`EditorDocument::validation_hash`]: no cambia los pliegues.
    #[serde(default, skip_serializing_if = "TreeSketch::is_empty")]
    tree: TreeSketch,
    /// Dónde quedó cada punta del árbol en el papel, si el patrón salió de uno. Se lee con
    /// [`EditorDocument::flaps`], que lo ignora cuando los pliegues ya no son aquellos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    flaps: Option<FlapMap>,
    /// Las curvas, y qué elementos son sus tramos. Se leen con [`EditorDocument::curves`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) curves: Vec<Curve>,
    next_id: u64,
}

impl Default for EditorDocument {
    fn default() -> Self {
        Self::new(DEFAULT_PAPER_SIZE, DEFAULT_GRID_DIVISIONS)
            .expect("las constantes por defecto del editor son válidas")
    }
}

impl EditorDocument {
    /// Constructor VALIDADO (misma política que 4.1): lado finito y positivo,
    /// al menos una división de rejilla. Nace con una capa visible y activa.
    pub fn new(paper_size: f64, grid_divisions: u32) -> Result<Self, String> {
        if !paper_size.is_finite() || paper_size <= 0.0 {
            return Err(format!("lado de papel inválido: {paper_size} (debe ser finito y > 0)"));
        }
        Self::with_paper(Paper::Square { size: paper_size }, grid_divisions)
    }

    /// Constructor con papel POLIGONAL (importador, papeles no cuadrados):
    /// ≥3 esquinas finitas, extensión positiva. El contorno se traslada para
    /// anclar su bounding box en el origen (invariante del documento). La
    /// SIMPLICIDAD del polígono es precondición del llamador (la misma de
    /// `planarize_with_border`, que la hace valer en el build).
    pub fn with_polygon_paper(outline: &[(f64, f64)], grid_divisions: u32) -> Result<Self, String> {
        if outline.len() < 3 {
            return Err(format!("el papel necesita ≥3 esquinas, hay {}", outline.len()));
        }
        if outline.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
            return Err("el contorno del papel tiene coordenadas no finitas".to_string());
        }
        let min_x = outline.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
        let min_y = outline.iter().map(|c| c.1).fold(f64::INFINITY, f64::min);
        let anchored: Vec<(f64, f64)> =
            outline.iter().map(|(x, y)| (x - min_x, y - min_y)).collect();
        let paper = Paper::Polygon { outline: anchored };
        let (w, h) = paper.extent();
        if w <= 0.0 || h <= 0.0 {
            return Err("el contorno del papel es degenerado (extensión ~0)".to_string());
        }
        Self::with_paper(paper, grid_divisions)
    }

    /// Constructor con papel RECTANGULAR (Fase 7.0): ancho y alto finitos y
    /// positivos. Nace vacío, anclado en el origen.
    pub fn with_rect_paper(width: f64, height: f64, grid_divisions: u32) -> Result<Self, String> {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(format!("papel rectangular inválido: {width}×{height}"));
        }
        Self::with_paper(Paper::Rect { width, height }, grid_divisions)
    }

    /// Reemplaza el papel (Fase 7.0: cambiar tamaño/forma en vivo). La
    /// geometría y las guías se RECORTAN al nuevo bounding box (un extremo
    /// fuera se lleva al borde, nunca se borra en silencio); un elemento que
    /// degenerase tras el recorte se conserva tal cual (el usuario lo ve). No
    /// toca la rejilla ni las capas. `Err` si el papel es inválido.
    /// Vuelve a la HOJA EN BLANCO: el papel y la rejilla de una hoja NUEVA
    /// ([`EditorDocument::default`]), sin trazos y sin guías. Es el «empezar de
    /// cero» de una herramienta destructiva — tras unos cuantos recortes, o tras
    /// abrir un patrón ajeno, conviene poder volver al punto de partida sin
    /// deshacer paso a paso ni perder el proyecto.
    ///
    /// Antes conservaba el TAMAÑO del papel actual y la configuración de
    /// rejilla. Con un patrón importado eso no era una hoja en blanco: un PNG
    /// entra a la escala de sus píxeles (483 de lado en el Bookman) y con su
    /// rejilla inferida o apagada, y la «hoja nueva» seguía siendo la suya. El
    /// botón promete el estado inicial, así que devuelve el estado inicial.
    ///
    /// CONSERVA las capas: no son papel, su estructura la creó el usuario y se
    /// vacían solas al borrar los elementos. Las restricciones se podan con los
    /// elementos, así que no quedan colgando de geometría muerta. Entra en el
    /// historial como cualquier edición: `Ctrl+Z` lo revierte.
    pub fn reset_to_blank_sheet(&mut self) -> Result<(), String> {
        let ids: Vec<ElementId> = self.elements.iter().map(|e| e.id).collect();
        self.delete_elements(&ids);
        self.guides.clear();
        self.set_grid_divisions(DEFAULT_GRID_DIVISIONS)?;
        self.set_grid_spec(GridSpec::Inherit);
        self.polar = None;
        self.set_paper(Paper::Square { size: DEFAULT_PAPER_SIZE })
    }

    /// ¿Es ya la hoja que deja [`Self::reset_to_blank_sheet`]? Entonces no hay nada que borrar.
    pub fn is_blank_sheet(&self) -> bool {
        self.elements.is_empty()
            && self.guides.is_empty()
            && self.grid_spec() == GridSpec::Inherit
            && self.polar.is_none()
            && self.grid_divisions() == DEFAULT_GRID_DIVISIONS
            && self.paper == Paper::Square { size: DEFAULT_PAPER_SIZE }
    }

    /// Corta el papel con el segmento `a → b` y CONSERVA EL TROZO MAYOR.
    ///
    /// Es la operación destructiva que hace del papel «lo que queda tras los
    /// cortes»: el contorno pasa a ser un polígono arbitrario (rombo, octógono,
    /// lo que el usuario recorte). Se deshace con el historial como cualquier
    /// otra edición — el documento entero se versiona por instantáneas.
    ///
    /// Conservar el MAYOR es deliberado: cubre el gesto real (recortar esquinas
    /// para llegar a un octógono o un rombo) sin diálogos ni reglas que aprender.
    /// Para quedarse con el trozo pequeño, se recorta lo demás.
    ///
    /// Un corte que NO abarca el papel devuelve
    /// [`paper_cut::CutError::NotBorderToBorder`]: eso NO es un fallo, es una
    /// ranura interior y le toca al kirigami (ADR-0003) — quien llama debe
    /// insertarla como `SegmentAssignment::Cut` de siempre.
    pub fn cut_paper(
        &mut self,
        a: (f64, f64),
        b: (f64, f64),
    ) -> Result<(), crate::paper_cut::CutError> {
        let halves = crate::paper_cut::split_outline(&self.paper.outline(), a, b)?;
        let keep = if crate::paper_cut::area(&halves.left) >= crate::paper_cut::area(&halves.right)
        {
            halves.left
        } else {
            halves.right
        };
        // LA TIJERA SE LLEVA LO DIBUJADO EN EL TROZO QUE CORTA, y esto va ANTES
        // de `set_paper` a propósito: `set_paper` recorta la geometría a la caja
        // envolvente del papel nuevo, y ese recorte machaca justo la información
        // que hace falta aquí. Un trazo del pedazo eliminado quedaría pegado al
        // borde nuevo —dentro del contorno— y se salvaría de la tijera.
        //
        // `set_paper` solo recorta a la CAJA ENVOLVENTE, así que los trazos del
        // pedazo eliminado se quedaban flotando fuera del contorno: se veían,
        // estorbaban y llegaban al plegado como pliegues sobre papel que ya no
        // existe.
        //
        // La política de «nunca se borra geometría al cambiar el papel» sigue
        // intacta para REDIMENSIONAR —ahí encoger y volver a agrandar tiene que
        // recuperar el dibujo, y por eso `set_paper` no toca nada más que el
        // recorte—. Pero un CORTE no es un redimensionado: separa una parte del
        // papel y esa parte se va con lo que llevara encima.
        //
        // Los trazos que CRUZAN el corte no se pierden: se recortan al trozo que
        // se queda, que es lo que hacen unas tijeras de verdad.
        self.keeping_curves(
            |p| p,
            |doc| {
                doc.crop_to(&keep);
                doc.replace_paper(Paper::Polygon { outline: keep })
                    .map_err(|_| crate::paper_cut::CutError::DegenerateResult)
            },
        )
    }

    /// Quita lo dibujado fuera de un contorno CONVEXO y recorta lo que lo cruza. No cambia el papel.
    pub(crate) fn crop_to(&mut self, keep: &[(f64, f64)]) {
        self.elements.retain_mut(|e| match &mut e.kind {
            ElementKind::Crease { p1, p2, .. } | ElementKind::Reference { p1, p2 } => {
                match crate::paper_cut::clip_segment(keep, *p1, *p2) {
                    Some((a, b)) => {
                        *p1 = a;
                        *p2 = b;
                        true
                    }
                    None => false,
                }
            }
        });
        self.prune_constraints();
    }

    /// [`Self::crop_to`] para un contorno cualquiera: de un trazo que sale y vuelve a entrar quedan
    /// sus varios trozos.
    pub(crate) fn crop_strokes(&mut self, keep: &[(f64, f64)]) {
        for mut e in std::mem::take(&mut self.elements) {
            let (a, b) = e.kind.endpoints();
            for (i, (p, q)) in crate::round::inside_paper(keep, a, b).into_iter().enumerate() {
                if i > 0 {
                    e.id = self.fresh_id();
                }
                let (ElementKind::Crease { p1, p2, .. } | ElementKind::Reference { p1, p2 }) =
                    &mut e.kind;
                (*p1, *p2) = (p, q);
                self.elements.push(e);
            }
        }
        self.prune_constraints();
    }

    /// Lleva todo lo dibujado de `p` a `(p − origin) · scale`: trazos, guías y restricciones.
    pub(crate) fn map_geometry(&mut self, scale: f64, origin: (f64, f64)) {
        let en_eje = |axis: GuideAxis, v: f64| match axis {
            GuideAxis::Vertical => (v - origin.0) * scale,
            GuideAxis::Horizontal => (v - origin.1) * scale,
        };
        for e in &mut self.elements {
            let (ElementKind::Crease { p1, p2, .. } | ElementKind::Reference { p1, p2 }) =
                &mut e.kind;
            for p in [p1, p2] {
                *p = ((p.0 - origin.0) * scale, (p.1 - origin.1) * scale);
            }
        }
        for g in &mut self.guides {
            g.position = en_eje(g.axis, g.position);
        }
        for c in &mut self.constraints {
            match c {
                Constraint::Length { length, .. } => *length *= scale,
                Constraint::Symmetric { axis, position, .. } => {
                    *position = en_eje(*axis, *position)
                }
                _ => {}
            }
        }
    }

    pub fn set_paper(&mut self, paper: Paper) -> Result<(), String> {
        self.keeping_curves(|p| p, |doc| doc.replace_paper(paper))
    }

    /// [`Self::set_paper`] sin rehacer las curvas: lo hace quien llama.
    pub(crate) fn replace_paper(&mut self, paper: Paper) -> Result<(), String> {
        let (w, h) = paper.extent();
        if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
            return Err(format!("papel con extensión inválida: {w}×{h}"));
        }
        self.paper = paper;
        let clamp = |p: (f64, f64)| (p.0.clamp(0.0, w), p.1.clamp(0.0, h));
        for e in &mut self.elements {
            e.kind = match e.kind {
                ElementKind::Crease { p1, p2, assignment } => {
                    ElementKind::Crease { p1: clamp(p1), p2: clamp(p2), assignment }
                }
                ElementKind::Reference { p1, p2 } => {
                    ElementKind::Reference { p1: clamp(p1), p2: clamp(p2) }
                }
            };
        }
        for g in &mut self.guides {
            g.position = match g.axis {
                GuideAxis::Vertical => g.position.clamp(0.0, w),
                GuideAxis::Horizontal => g.position.clamp(0.0, h),
            };
        }
        Ok(())
    }

    fn with_paper(paper: Paper, grid_divisions: u32) -> Result<Self, String> {
        if grid_divisions == 0 {
            return Err("la rejilla de snap necesita al menos 1 división".to_string());
        }
        Ok(Self {
            paper,
            grid_divisions,
            layers: vec![Layer {
                id: 0,
                name: DEFAULT_LAYER_NAME.to_string(),
                visible: true,
                locked: false,
            }],
            active_layer: 0,
            elements: Vec::new(),
            guides: Vec::new(),
            constraints: Vec::new(),
            grid_families: GridFamilies::default(),
            grid_off: false,
            polar: None,
            tree: TreeSketch::new(),
            flaps: None,
            curves: Vec::new(),
            next_id: 1,
        })
    }

    // -- lectura -------------------------------------------------------------

    pub fn paper(&self) -> &Paper {
        &self.paper
    }

    /// Extensión MÁXIMA del papel (lado del cuadrado; máx(ancho, alto) del
    /// bounding box si es poligonal). Es la escala de referencia de rejilla,
    /// radios de captura y encuadre de cámara — para el papel cuadrado
    /// coincide bit a bit con el `paper_size` de 4.1.
    pub fn paper_size(&self) -> f64 {
        let (w, h) = self.paper.extent();
        w.max(h)
    }

    /// Bounding box del papel (ancho, alto).
    pub fn paper_extent(&self) -> (f64, f64) {
        self.paper.extent()
    }

    /// Contorno del papel (para pintar y encuadrar; el cuadrado devuelve sus
    /// cuatro esquinas).
    pub fn paper_outline(&self) -> Vec<(f64, f64)> {
        self.paper.outline()
    }

    /// VOLTEA el papel y todo lo dibujado en él, en espejo respecto al centro de
    /// la hoja.
    ///
    /// # Por qué existe
    ///
    /// Porque rotar a mano no es lo mismo: un giro no produce un espejo, y hay
    /// dos necesidades reales que solo el espejo cubre. Reutilizar un patrón
    /// reflejado es una operación de origami de toda la vida (el modelo espejo),
    /// y un patrón que entra de un fichero ajeno puede venir en el sentido
    /// contrario al que se quiere trabajar.
    ///
    /// # Lo que NO hace: cambiar montaña por valle
    ///
    /// El reflejo con las asignaciones INTACTAS da el modelo ESPEJO, que es lo
    /// que un origamista espera al voltear un patrón. Cambiar M/V además sería
    /// DAR LA VUELTA A LA HOJA, que es otra operación distinta: mirar el mismo
    /// modelo por detrás. Son dos cosas y esta es la primera.
    ///
    /// # Lo que hay que voltear y se olvida
    ///
    /// Los trazos son lo evidente. Lo que un volteo a medias se deja:
    ///
    /// - El CONTORNO del papel cortado, y además invertido de orden: un reflejo
    ///   cambia el sentido de giro del polígono, y `paper_cut` recorta por
    ///   semiplanos, que sí depende de él.
    /// - Las GUÍAS, cada una en su eje (una guía vertical se mueve al voltear en
    ///   horizontal; una horizontal, no).
    /// - El ÁNGULO de una restricción `Angle`, que cambia de SIGNO: un reflejo
    ///   invierte los ángulos orientados. Sin esto, voltear dejaría el solver
    ///   persiguiendo un ángulo que ya no existe en el dibujo.
    /// - El EJE de una restricción `Symmetric`, igual que las guías.
    ///
    /// La rejilla no se toca: es una ayuda de dibujo anclada al papel, y el papel
    /// ocupa la misma caja antes y después.
    pub fn flip(&mut self, axis: FlipAxis) {
        let (w, h) = self.paper_extent();
        let espejo = |p: (f64, f64)| match axis {
            FlipAxis::Horizontal => (w - p.0, p.1),
            FlipAxis::Vertical => (p.0, h - p.1),
        };
        self.keeping_curves(espejo, |doc| doc.flip_strokes(axis, w, h, espejo));
    }

    fn flip_strokes(
        &mut self,
        axis: FlipAxis,
        w: f64,
        h: f64,
        espejo: impl Fn((f64, f64)) -> (f64, f64) + Copy,
    ) {
        for e in self.elements.iter_mut() {
            match &mut e.kind {
                ElementKind::Crease { p1, p2, .. } | ElementKind::Reference { p1, p2 } => {
                    *p1 = espejo(*p1);
                    *p2 = espejo(*p2);
                }
            }
        }
        if let Paper::Polygon { outline } = &mut self.paper {
            let mut reflejado: Vec<(f64, f64)> = outline.iter().copied().map(espejo).collect();
            reflejado.reverse();
            *outline = reflejado;
        }
        let en_su_eje = |eje: GuideAxis, posicion: f64| match (axis, eje) {
            (FlipAxis::Horizontal, GuideAxis::Vertical) => w - posicion,
            (FlipAxis::Vertical, GuideAxis::Horizontal) => h - posicion,
            _ => posicion,
        };
        for g in self.guides.iter_mut() {
            g.position = en_su_eje(g.axis, g.position);
        }
        for c in self.constraints.iter_mut() {
            match c {
                Constraint::Angle { degrees, .. } => *degrees = -*degrees,
                Constraint::Symmetric { axis: eje, position, .. } => {
                    *position = en_su_eje(*eje, *position);
                }
                _ => {}
            }
        }
    }

    pub fn grid_divisions(&self) -> u32 {
        self.grid_divisions
    }

    /// Familias de rejilla activas, ya RESUELTAS: si no se ha especificado
    /// ninguna (todo a cero), se hereda la rejilla ortogonal uniforme de
    /// `grid_divisions`. Esa herencia es lo que mantiene el comportamiento
    /// clásico y lo que hace que los proyectos antiguos —que no tienen el campo—
    /// abran igual que siempre.
    pub fn grid_families(&self) -> GridFamilies {
        if self.grid_off {
            // Apagada a propósito (Front B): NUNCA hereda, aunque las
            // familias explícitas estén a cero — es justo la ambigüedad que
            // `grid_off` existe para resolver.
            GridFamilies::default()
        } else if self.grid_families.is_empty() && self.polar.is_none() {
            GridFamilies::uniform(self.grid_divisions)
        } else {
            self.grid_families
        }
    }

    /// La rejilla radial, si la hay y la rejilla no está apagada. Mientras existe, la ortogonal
    /// no se hereda: solo está si se pide.
    pub fn polar_grid(&self) -> Option<PolarGrid> {
        self.polar.filter(|_| !self.grid_off)
    }

    /// Pone o quita la rejilla radial. Una sin radios ni anillos, o desmesurada, la quita.
    pub fn set_polar_grid(&mut self, polar: Option<PolarGrid>) {
        self.polar = polar.filter(|p| p.is_valid());
        if self.polar.is_some() {
            self.grid_off = false;
        }
    }

    /// Reconfigura las familias de rejilla (7.1). Ayuda de HERRAMIENTA/vista:
    /// cambia qué vértices virtuales existen para el snap, no la geometría.
    pub fn set_grid_families(&mut self, families: GridFamilies) {
        self.grid_families = families;
        // Pedir familias ENCIENDE la rejilla (Front B). Sin esto, este setter
        // —público desde 7.1 y llamado por el panel de familias— construiría
        // el estado ilegal `grid_off && familias no-cero` con solo apagar la
        // rejilla y tocar luego una familia: `grid_spec()` seguiría diciendo
        // `Off`, la familia se ignoraría EN SILENCIO, y `check_integrity`
        // rechazaría al guardar un documento hecho con llamadas legítimas.
        // Apagarla tiene una sola vía, `set_grid_spec(GridSpec::Off)`.
        self.grid_off = false;
    }

    /// Estado HONESTO de la rejilla (Front B): resuelve los dos campos de
    /// codificación (`grid_off`, `grid_families`) al tercer estado real que
    /// `grid_families()` por sí sola no puede distinguir — "sin especificar"
    /// (hereda) de "apagada a propósito". `grid_off` manda: la API pública
    /// nunca deja construir la combinación ilegal (ver `set_grid_spec`), así
    /// que aquí basta leerlo primero.
    pub fn grid_spec(&self) -> GridSpec {
        if self.grid_off {
            GridSpec::Off
        } else if self.grid_families.is_empty() {
            GridSpec::Inherit
        } else {
            GridSpec::Explicit(self.grid_families)
        }
    }

    /// Reconfigura la rejilla por el tipo honesto (Front B). Es la ÚNICA vía
    /// pública para apagarla: `set_grid_divisions(0)` sigue siendo `Err`
    /// porque 0 no es una BASE válida para heredar — apagar es una decisión
    /// de `GridSpec`, no una cuenta.
    pub fn set_grid_spec(&mut self, spec: GridSpec) {
        match spec {
            GridSpec::Inherit => {
                self.grid_off = false;
                self.grid_families = GridFamilies::default();
            }
            GridSpec::Off => {
                self.grid_off = true;
                // Ceros por construcción: mantiene la codificación legal
                // (`grid_off && familias no-cero` es inalcanzable desde aquí)
                // y es justo lo que `grid_families()`/`grid_steps()` esperan
                // para no pintar rejilla ni ofrecer snap.
                self.grid_families = GridFamilies::default();
            }
            GridSpec::Explicit(families) => {
                self.grid_off = false;
                self.grid_families = families;
            }
        }
    }

    /// Paso de CADA familia sobre su eje (`None` = apagada). El ancho se parte
    /// en `vertical` columnas y el alto en `horizontal` filas, así que en papel
    /// rectangular con cuentas iguales las celdas siguen el papel; la diagonal
    /// usa el lado mayor, que es su propio retículo.
    pub fn grid_steps(&self) -> GridSteps {
        let (w, h) = self.paper_extent();
        let g = self.grid_families();
        let step = |n: u32, extent: f64| (n > 0).then(|| extent / f64::from(n));
        GridSteps {
            vertical: step(g.vertical, w),
            horizontal: step(g.horizontal, h),
            diag45: step(g.diag45, self.paper_size()),
        }
    }

    /// Paso de la rejilla (extensión máxima / divisiones). Celdas cuadradas
    /// uniformes también en papel rectangular (`divisiones` a lo largo del lado
    /// mayor).
    pub fn grid_step(&self) -> f64 {
        self.paper_size() / f64::from(self.grid_divisions)
    }

    /// Reconfigura la rejilla (6.4). La rejilla es ayuda de HERRAMIENTA: no
    /// toca la geometría existente. 0 divisiones no es una rejilla.
    pub fn set_grid_divisions(&mut self, divisions: u32) -> Result<(), String> {
        if divisions == 0 {
            return Err("la rejilla de snap necesita al menos 1 división".to_string());
        }
        self.grid_divisions = divisions;
        Ok(())
    }

    /// Elementos en orden de creación (IDs crecientes).
    pub fn elements(&self) -> &[Element] {
        &self.elements
    }

    pub fn element(&self, id: ElementId) -> Option<&Element> {
        self.elements.iter().find(|e| e.id == id)
    }

    /// Capas en orden de pintado.
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    pub fn layer(&self, id: LayerId) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }

    pub fn active_layer(&self) -> LayerId {
        self.active_layer
    }

    pub fn guides(&self) -> &[Guide] {
        &self.guides
    }

    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    /// Sin trazos NI árbol: no hay trabajo que perder. [`Self::is_empty`] solo mira los
    /// trazos, que es lo que importa para plegar.
    pub fn is_blank(&self) -> bool {
        self.elements.is_empty() && self.tree.is_empty()
    }

    pub fn tree(&self) -> &TreeSketch {
        &self.tree
    }

    pub fn tree_mut(&mut self) -> &mut TreeSketch {
        &mut self.tree
    }

    pub fn set_tree(&mut self, tree: TreeSketch) {
        self.tree = tree;
    }

    /// Las aletas del patrón; vacío si no salió de un árbol o si sus líneas han cambiado.
    pub fn flaps(&self) -> &[Flap] {
        self.flaps.as_ref().map_or(&[], |map| map.of(self))
    }

    /// Anota las aletas del patrón que hay AHORA.
    pub fn set_flaps(&mut self, flaps: Vec<Flap>) {
        self.flaps = Some(FlapMap::new(self, flaps));
    }

    pub fn len(&self) -> usize {
        self.elements.len()
    }

    /// `true` si el elemento está en una capa visible (para pintar/snapear).
    pub fn element_visible(&self, e: &Element) -> bool {
        self.layer(e.layer).is_some_and(|l| l.visible)
    }

    /// `true` si el elemento puede EDITARSE (capa visible y no bloqueada; lo
    /// invisible tampoco se edita: no se muta lo que no se ve).
    pub fn element_editable(&self, e: &Element) -> bool {
        self.layer(e.layer).is_some_and(|l| l.visible && !l.locked)
    }

    /// Integridad de un documento DESERIALIZADO (6.5): papel válido, rejilla
    /// ≥1, coordenadas finitas dentro del bounding box, capas/elementos
    /// coherentes (capa activa existe, cada elemento apunta a capa real,
    /// IDs sin duplicar y por debajo del contador). `Err` explicable.
    pub fn check_integrity(&self) -> Result<(), String> {
        let (w, h) = self.paper.extent();
        if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
            return Err("papel con extensión inválida".to_string());
        }
        if let Paper::Polygon { outline } = &self.paper {
            if outline.len() < 3 {
                return Err("papel poligonal con menos de 3 esquinas".to_string());
            }
            if outline.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
                return Err("papel poligonal con coordenadas no finitas".to_string());
            }
        }
        if self.grid_divisions == 0 {
            return Err("rejilla con 0 divisiones".to_string());
        }
        if self.grid_off && !self.grid_families.is_empty() {
            return Err("rejilla apagada (grid_off) con familias explícitas no vacías: \
                 combinación ilegal, inalcanzable vía la API pública"
                .to_string());
        }
        if self.polar.is_some_and(|p| !p.is_valid()) {
            return Err("rejilla radial inválida".to_string());
        }
        for c in &self.curves {
            c.check().map_err(|e| format!("curva {}: {e}", c.id))?;
        }
        if self.layers.is_empty() {
            return Err("documento sin capas".to_string());
        }
        if self.layer(self.active_layer).is_none() {
            return Err("la capa activa no existe".to_string());
        }
        let mut seen = std::collections::HashSet::new();
        for l in &self.layers {
            if l.id >= self.next_id || !seen.insert(l.id) {
                return Err(format!("ID de capa inválido o duplicado: {}", l.id));
            }
        }
        for e in &self.elements {
            if e.id >= self.next_id || !seen.insert(e.id) {
                return Err(format!("ID de elemento inválido o duplicado: {}", e.id));
            }
            if self.layer(e.layer).is_none() {
                return Err(format!("el elemento {} apunta a una capa inexistente", e.id));
            }
            let (p1, p2) = e.kind.endpoints();
            for (x, y) in [p1, p2] {
                if !x.is_finite() || !y.is_finite() || x < 0.0 || x > w || y < 0.0 || y > h {
                    return Err(format!("el elemento {} sale del papel o no es finito", e.id));
                }
            }
            if p1 == p2 {
                return Err(format!("el elemento {} es degenerado", e.id));
            }
            // «Sin plegar» es entrada de `planarize`, no un estado del trazo:
            // su sitio es `StrokeInfo`, nunca `ElementKind`.
            if matches!(e.kind, ElementKind::Crease { assignment: SegmentAssignment::Unfolded, .. })
            {
                return Err(format!(
                    "el elemento {} lleva «sin plegar» dentro de su tipo: ese estado va aparte",
                    e.id
                ));
            }
        }
        for c in &self.curves {
            if c.id >= self.next_id || !seen.insert(c.id) {
                return Err(format!("ID de curva inválido o duplicado: {}", c.id));
            }
        }
        for g in &self.guides {
            if g.id >= self.next_id || !seen.insert(g.id) {
                return Err(format!("ID de guía inválido o duplicado: {}", g.id));
            }
            if !g.position.is_finite() {
                return Err(format!("la guía {} no es finita", g.id));
            }
        }
        Ok(())
    }

    // -- inserción -----------------------------------------------------------

    /// Sanea un punto para inserción: coordenadas no finitas → `None` (nunca
    /// entra NaN al modelo); lo demás se recorta al BOUNDING BOX del papel
    /// (la UX de 4.1: dibujar fuera recorta al borde, jamás es error). Con
    /// papel cóncavo un punto puede quedar dentro del bbox pero fuera del
    /// polígono: eso lo detecta `planarize_with_border` en el build
    /// (`OutOfPaper`), la única autoridad de geometría de borde.
    fn sanitize(&self, p: (f64, f64)) -> Option<(f64, f64)> {
        if !p.0.is_finite() || !p.1.is_finite() {
            return None;
        }
        let (w, h) = self.paper.extent();
        Some((p.0.clamp(0.0, w), p.1.clamp(0.0, h)))
    }

    /// Añade una crease en la CAPA ACTIVA. Devuelve el ID, o `None` si el
    /// segmento es degenerado tras el recorte (extremos iguales) o tiene
    /// coordenadas no finitas — gesto sin efecto, no error. `Err` solo si la
    /// capa activa está bloqueada.
    pub fn add_crease(
        &mut self,
        p1: (f64, f64),
        p2: (f64, f64),
        assignment: SegmentAssignment,
    ) -> Result<Option<ElementId>, DocumentError> {
        self.add_segment_element(p1, p2, |a, b| ElementKind::Crease { p1: a, p2: b, assignment })
    }

    /// Añade una línea de referencia en la capa activa (mismas reglas).
    pub fn add_reference(
        &mut self,
        p1: (f64, f64),
        p2: (f64, f64),
    ) -> Result<Option<ElementId>, DocumentError> {
        self.add_segment_element(p1, p2, |a, b| ElementKind::Reference { p1: a, p2: b })
    }

    fn add_segment_element(
        &mut self,
        p1: (f64, f64),
        p2: (f64, f64),
        build: impl FnOnce((f64, f64), (f64, f64)) -> ElementKind,
    ) -> Result<Option<ElementId>, DocumentError> {
        let layer = self.active_layer;
        if self.layer(layer).is_some_and(|l| l.locked) {
            return Err(DocumentError::LayerLocked(layer));
        }
        let (Some(a), Some(b)) = (self.sanitize(p1), self.sanitize(p2)) else {
            return Ok(None);
        };
        if a == b {
            return Ok(None);
        }
        let id = self.fresh_id();
        self.elements.push(Element {
            id,
            layer,
            group: None,
            kind: build(a, b),
            info: StrokeInfo::default(),
        });
        Ok(Some(id))
    }

    pub(crate) fn fresh_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    // -- edición -------------------------------------------------------------

    /// Borra un elemento por ID. `Err(LayerLocked)` si su capa está
    /// bloqueada/oculta; `Err(NotFound)` si no existe.
    pub fn remove_element(&mut self, id: ElementId) -> Result<(), DocumentError> {
        let e = self.element(id).copied().ok_or(DocumentError::NotFound)?;
        if !self.element_editable(&e) {
            return Err(DocumentError::LayerLocked(e.layer));
        }
        self.elements.retain(|el| el.id != id);
        self.prune_constraints();
        Ok(())
    }

    /// ID del elemento EDITABLE más cercano a `p` dentro de `radius`
    /// (distancia punto-segmento; empate → el más antiguo). Las capas
    /// ocultas/bloqueadas no capturan: no se edita lo que no se puede tocar.
    pub fn nearest_editable(&self, p: (f64, f64), radius: f64) -> Option<ElementId> {
        let mut best: Option<(f64, ElementId)> = None;
        for e in &self.elements {
            if !self.element_editable(e) {
                continue;
            }
            let (a, b) = e.kind.endpoints();
            let d = point_segment_distance(p, a, b);
            if d <= radius && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, e.id));
            }
        }
        best.map(|(_, id)| id)
    }

    /// Borra el elemento editable más cercano (RMB del modo editor). Devuelve
    /// el ID borrado, o `None` (gesto sin efecto).
    pub fn remove_near(&mut self, p: (f64, f64), radius: f64) -> Option<ElementId> {
        let id = self.nearest_editable(p, radius)?;
        self.elements.retain(|el| el.id != id);
        self.prune_constraints();
        Some(id)
    }

    /// Fija la asignación de una crease por ID (`NotFound` si no existe o no
    /// es crease; `LayerLocked` si su capa no es editable).
    pub fn set_assignment(
        &mut self,
        id: ElementId,
        assignment: SegmentAssignment,
    ) -> Result<(), DocumentError> {
        let e = self.element(id).copied().ok_or(DocumentError::NotFound)?;
        if !self.element_editable(&e) {
            return Err(DocumentError::LayerLocked(e.layer));
        }
        match self.elements.iter_mut().find(|el| el.id == id) {
            Some(Element { kind: ElementKind::Crease { assignment: a, .. }, .. }) => {
                *a = assignment;
                Ok(())
            }
            _ => Err(DocumentError::NotFound),
        }
    }

    /// Fija el `StrokeInfo` (rol, estado de pliegue, «calculado») de una crease por ID. Solo las
    /// creases lo llevan: sobre una referencia, `NotFound`. `LayerLocked` si su capa no es editable.
    pub fn set_stroke_info(
        &mut self,
        id: ElementId,
        info: StrokeInfo,
    ) -> Result<(), DocumentError> {
        let e = self.element(id).copied().ok_or(DocumentError::NotFound)?;
        if !self.element_editable(&e) {
            return Err(DocumentError::LayerLocked(e.layer));
        }
        match self.elements.iter_mut().find(|el| el.id == id) {
            Some(el @ Element { kind: ElementKind::Crease { .. }, .. }) => {
                el.info = info;
                Ok(())
            }
            _ => Err(DocumentError::NotFound),
        }
    }

    /// Fija el `info` de una REFERENCIA por ID (el gris de un archivo lleva rol `Reference`: es lo
    /// que la hace candidata a pliegue). Sobre una crease, `NotFound` (para eso,
    /// [`Self::set_stroke_info`]); `LayerLocked` si su capa no es editable.
    pub fn set_reference_info(
        &mut self,
        id: ElementId,
        info: StrokeInfo,
    ) -> Result<(), DocumentError> {
        let e = self.element(id).copied().ok_or(DocumentError::NotFound)?;
        if !self.element_editable(&e) {
            return Err(DocumentError::LayerLocked(e.layer));
        }
        match self.elements.iter_mut().find(|el| el.id == id) {
            Some(el @ Element { kind: ElementKind::Reference { .. }, .. }) => {
                el.info = info;
                Ok(())
            }
            _ => Err(DocumentError::NotFound),
        }
    }

    /// Cambia EN SU SITIO (mismo ID, capa, grupo y posición en la lista) el tipo y el `info` de un
    /// elemento: la promoción de una referencia a pliegue. Sin comprobar capas: el llamador ya lo
    /// hizo (o trabaja sobre una copia virtual). `false` si el ID no existe.
    pub(crate) fn replace_element(
        &mut self,
        id: ElementId,
        kind: ElementKind,
        info: StrokeInfo,
    ) -> bool {
        match self.elements.iter_mut().find(|el| el.id == id) {
            Some(el) => {
                el.kind = kind;
                el.info = info;
                true
            }
            None => false,
        }
    }

    /// Fija el `info` de un elemento recién IMPORTADO, crease o referencia (el gris del archivo es
    /// una referencia con rol `Reference`). Solo para el importador: no mira capas (la capa del
    /// import es nueva) y no es una edición del usuario.
    pub(crate) fn set_imported_info(&mut self, id: ElementId, info: StrokeInfo) {
        if let Some(el) = self.elements.iter_mut().find(|el| el.id == id) {
            el.info = info;
        }
    }

    /// Alterna montaña↔valle de la crease editable más cercana (tecla `C`).
    /// Las referencias y los CORTES no capturan (una referencia no tiene
    /// asignación; un corte no tiene dirección de pliegue que alternar).
    pub fn toggle_assignment_near(&mut self, p: (f64, f64), radius: f64) -> Option<ElementId> {
        let mut best: Option<(f64, ElementId)> = None;
        for e in &self.elements {
            if !self.element_editable(e) {
                continue;
            }
            let ElementKind::Crease { p1, p2, assignment } = e.kind else {
                continue;
            };
            if assignment == SegmentAssignment::Cut {
                continue;
            }
            let d = point_segment_distance(p, p1, p2);
            if d <= radius && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, e.id));
            }
        }
        let id = best.map(|(_, id)| id)?;
        if let Some(Element { kind: ElementKind::Crease { assignment, .. }, .. }) =
            self.elements.iter_mut().find(|el| el.id == id)
        {
            *assignment = match *assignment {
                SegmentAssignment::Mountain => SegmentAssignment::Valley,
                SegmentAssignment::Valley => SegmentAssignment::Mountain,
                // Inalcanzable (los cortes no capturan arriba); defensivo.
                SegmentAssignment::Cut => SegmentAssignment::Cut,
                SegmentAssignment::Unfolded => SegmentAssignment::Unfolded,
            };
        }
        Some(id)
    }

    // -- edición geométrica (6.3) ---------------------------------------------

    /// Fija AMBOS extremos de un elemento (edición numérica del inspector).
    /// No finito o degenerado tras el recorte → `InvalidGeometry` sin tocar
    /// nada; capa no editable → `LayerLocked`.
    pub fn set_element_endpoints(
        &mut self,
        id: ElementId,
        p1: (f64, f64),
        p2: (f64, f64),
    ) -> Result<(), DocumentError> {
        let e = self.element(id).copied().ok_or(DocumentError::NotFound)?;
        if !self.element_editable(&e) {
            return Err(DocumentError::LayerLocked(e.layer));
        }
        let (Some(a), Some(b)) = (self.sanitize(p1), self.sanitize(p2)) else {
            return Err(DocumentError::InvalidGeometry);
        };
        if a == b {
            return Err(DocumentError::InvalidGeometry);
        }
        let el =
            self.elements.iter_mut().find(|el| el.id == id).expect("existe: se comprobó arriba");
        el.kind = match el.kind {
            ElementKind::Crease { assignment, .. } => {
                ElementKind::Crease { p1: a, p2: b, assignment }
            }
            ElementKind::Reference { .. } => ElementKind::Reference { p1: a, p2: b },
        };
        Ok(())
    }

    /// Mueve UN extremo (arrastre de handle). Mismas reglas que
    /// [`Self::set_element_endpoints`].
    pub fn move_endpoint(
        &mut self,
        id: ElementId,
        end: EndpointRef,
        pos: (f64, f64),
    ) -> Result<(), DocumentError> {
        let e = self.element(id).copied().ok_or(DocumentError::NotFound)?;
        let (p1, p2) = e.kind.endpoints();
        match end {
            EndpointRef::P1 => self.set_element_endpoints(id, pos, p2),
            EndpointRef::P2 => self.set_element_endpoints(id, p1, pos),
        }
    }

    /// Aplica una transformación puntual a los elementos EDITABLES de `ids`.
    /// Un elemento cuya imagen quede degenerada tras el recorte se SALTA
    /// (conserva su geometría — la transformación nunca destruye elementos).
    /// Devuelve cuántos se transformaron.
    fn transform_elements(
        &mut self,
        ids: &[ElementId],
        f: impl Fn((f64, f64)) -> (f64, f64),
    ) -> usize {
        let mut editable: Vec<ElementId> = ids
            .iter()
            .copied()
            .filter(|id| self.element(*id).is_some_and(|e| self.element_editable(e)))
            .collect();
        // Un tramo no se mueve solo: va la curva entera.
        let curved = self.transform_curves(&editable, &f);
        let mut moved = editable.iter().filter(|id| curved.contains(id)).count();
        editable.retain(|id| !curved.contains(id));
        let (w, h) = self.paper.extent();
        let clamp = |p: (f64, f64)| -> Option<(f64, f64)> {
            if !p.0.is_finite() || !p.1.is_finite() {
                return None;
            }
            Some((p.0.clamp(0.0, w), p.1.clamp(0.0, h)))
        };
        for el in self.elements.iter_mut().filter(|e| editable.contains(&e.id)) {
            let (p1, p2) = el.kind.endpoints();
            let (Some(a), Some(b)) = (clamp(f(p1)), clamp(f(p2))) else {
                continue;
            };
            if a == b {
                continue;
            }
            el.kind = match el.kind {
                ElementKind::Crease { assignment, .. } => {
                    ElementKind::Crease { p1: a, p2: b, assignment }
                }
                ElementKind::Reference { .. } => ElementKind::Reference { p1: a, p2: b },
            };
            moved += 1;
        }
        moved
    }

    /// Traslada los elementos editables de `ids` por `delta`.
    pub fn translate_elements(&mut self, ids: &[ElementId], delta: (f64, f64)) -> usize {
        self.transform_elements(ids, |p| (p.0 + delta.0, p.1 + delta.1))
    }

    /// Rota los elementos editables de `ids` alrededor de `center`.
    pub fn rotate_elements(
        &mut self,
        ids: &[ElementId],
        center: (f64, f64),
        angle_rad: f64,
    ) -> usize {
        let (s, c) = angle_rad.sin_cos();
        self.transform_elements(ids, |p| {
            let (dx, dy) = (p.0 - center.0, p.1 - center.1);
            (center.0 + c * dx - s * dy, center.1 + s * dx + c * dy)
        })
    }

    /// Refleja los elementos editables de `ids` respecto a una recta vertical
    /// (`x = position`) u horizontal (`y = position`) — la simetría especular
    /// que el origami usa constantemente.
    pub fn mirror_elements(&mut self, ids: &[ElementId], axis: GuideAxis, position: f64) -> usize {
        self.transform_elements(ids, |p| match axis {
            GuideAxis::Vertical => (2.0 * position - p.0, p.1),
            GuideAxis::Horizontal => (p.0, 2.0 * position - p.1),
        })
    }

    /// Borra TODOS los elementos editables de `ids`. Devuelve cuántos borró.
    pub fn delete_elements(&mut self, ids: &[ElementId]) -> usize {
        let editable: Vec<ElementId> = ids
            .iter()
            .copied()
            .filter(|id| self.element(*id).is_some_and(|e| self.element_editable(e)))
            .collect();
        let before = self.elements.len();
        self.elements.retain(|e| !editable.contains(&e.id));
        let removed = before - self.elements.len();
        if removed > 0 {
            self.prune_constraints();
        }
        removed
    }

    // -- restricciones paramétricas (6.7) ------------------------------------

    /// Restricciones vigentes, en orden estable (el mismo que consume el
    /// solver y que refleja el panel).
    pub fn constraints(&self) -> &[Constraint] {
        &self.constraints
    }

    /// Añade una restricción. Se ignora (sin efecto) si referencia un elemento
    /// inexistente — nunca cuelga geometría que no existe.
    pub fn add_constraint(&mut self, constraint: Constraint) {
        if constraint.referenced_elements().iter().all(|id| self.element(*id).is_some()) {
            self.constraints.push(constraint);
        }
    }

    /// Elimina la restricción de índice `i` (posición en [`Self::constraints`]).
    /// Devuelve `true` si existía.
    pub fn remove_constraint(&mut self, i: usize) -> bool {
        if i < self.constraints.len() {
            self.constraints.remove(i);
            true
        } else {
            false
        }
    }

    /// Descarta las restricciones que referencian elementos ya inexistentes
    /// (tras borrar geometría o al cargar un proyecto editado a mano).
    pub fn prune_constraints(&mut self) {
        let elements = &self.elements;
        self.constraints.retain(|c| {
            c.referenced_elements().iter().all(|id| elements.iter().any(|e| e.id == *id))
        });
    }

    /// Pasa los elementos a otra capa. Todo o nada: `Err(LayerLocked)` si la de alguno, o la de
    /// destino, no es editable.
    pub fn move_to_layer(&mut self, ids: &[ElementId], to: LayerId) -> Result<(), DocumentError> {
        let editable = |l: &Layer| l.visible && !l.locked;
        if !editable(self.layer(to).ok_or(DocumentError::NotFound)?) {
            return Err(DocumentError::LayerLocked(to));
        }
        for id in ids {
            let e = self.element(*id).ok_or(DocumentError::NotFound)?;
            if !self.element_editable(e) {
                return Err(DocumentError::LayerLocked(e.layer));
            }
        }
        for e in self.elements.iter_mut().filter(|e| ids.contains(&e.id)) {
            e.layer = to;
        }
        Ok(())
    }

    /// Hace pliegue una línea de referencia, con esos extremos y el mismo ID, capa y grupo. Su
    /// monte o valle queda decidido, como el de uno dibujado a mano.
    pub fn fold_reference(
        &mut self,
        id: ElementId,
        p1: (f64, f64),
        p2: (f64, f64),
        assignment: SegmentAssignment,
    ) -> Result<(), DocumentError> {
        let e = *self.element(id).ok_or(DocumentError::NotFound)?;
        if !self.element_editable(&e) {
            return Err(DocumentError::LayerLocked(e.layer));
        }
        if !matches!(e.kind, ElementKind::Reference { .. }) {
            return Err(DocumentError::NotFound);
        }
        if p1 == p2 {
            return Err(DocumentError::InvalidGeometry);
        }
        let kind = ElementKind::Crease { p1, p2, assignment };
        self.replace_element(id, kind, StrokeInfo::default());
        Ok(())
    }

    /// Sustituye la crease `id` por los trozos `pieces` (extremos y asignación),
    /// en su MISMA capa, grupo y posición de la lista. Las restricciones que la
    /// citaban se podan (ese trazo ya no existe). `Err(NotFound)` si no es una
    /// crease o no hay trozos; `Err(LayerLocked)` si su capa no es editable.
    pub fn split_crease(
        &mut self,
        id: ElementId,
        pieces: &[CreasePiece],
    ) -> Result<Vec<ElementId>, DocumentError> {
        let e = self.element(id).copied().ok_or(DocumentError::NotFound)?;
        if !self.element_editable(&e) {
            return Err(DocumentError::LayerLocked(e.layer));
        }
        if !matches!(e.kind, ElementKind::Crease { .. }) || pieces.is_empty() {
            return Err(DocumentError::NotFound);
        }
        let at = self.elements.iter().position(|el| el.id == id).ok_or(DocumentError::NotFound)?;
        let mut new = Vec::with_capacity(pieces.len());
        for &(p1, p2, assignment) in pieces {
            if p1 == p2 {
                continue;
            }
            let nid = self.fresh_id();
            new.push(Element {
                id: nid,
                layer: e.layer,
                group: e.group,
                kind: ElementKind::Crease { p1, p2, assignment },
                info: e.info,
            });
        }
        let ids = new.iter().map(|el| el.id).collect();
        self.elements.splice(at..=at, new);
        self.prune_constraints();
        Ok(ids)
    }

    /// Fija la asignación de TODAS las creases editables de `ids` (cambio en
    /// masa del inspector). Las referencias se ignoran. Devuelve cuántas tocó.
    pub fn set_assignment_bulk(
        &mut self,
        ids: &[ElementId],
        assignment: SegmentAssignment,
    ) -> usize {
        let mut editable: Vec<ElementId> = ids
            .iter()
            .copied()
            .filter(|id| self.element(*id).is_some_and(|e| self.element_editable(e)))
            .collect();
        let mut changed = 0usize;
        if matches!(assignment, SegmentAssignment::Mountain | SegmentAssignment::Valley) {
            let before = self.elements.clone();
            let curved = self.paint_curves(&editable, assignment);
            editable.retain(|id| !curved.contains(id));
            changed += before.iter().filter(|e| self.element(e.id) != Some(e)).count();
        }
        for el in self.elements.iter_mut().filter(|e| editable.contains(&e.id)) {
            if let ElementKind::Crease { assignment: a, .. } = &mut el.kind {
                if *a != assignment {
                    *a = assignment;
                    changed += 1;
                }
            }
        }
        changed
    }

    /// «Invertir todo»: el ESPEJO exacto. Cambia M↔V de TODO lo que se pliega a la vez:
    /// contornos, crestas, bisagras plegadas, M/V reales y marcadores sin asignar (su M/V entra
    /// al patrón igual que la de un asignado). Lo «sin plegar» (`FoldState::Unfolded`: su M/V no
    /// entra al patrón), los cortes y las referencias no se tocan.
    ///
    /// Por qué el espejo y no solo los contornos (11.5, decisión del usuario 2026-12-08): la
    /// paridad de los contornos es UNA elección global (`m = P xor parity`), pero las crestas y
    /// las bisagras se pliegan en función de ella; invertir solo los contornos dejaba el dragón
    /// asignado con 136 vértices que no plegaban. Dar la vuelta al papel cambia TODOS los montes
    /// por valles y conserva la plegabilidad (Kawasaki no mira la M/V; Maekawa y Big-Little-Big
    /// son simétricos; el orden de capas se invierte): lo que plegaba sigue plegando SIN
    /// recalcular.
    ///
    /// Es todo o nada: si algún pliegue está en una capa no editable devuelve
    /// `Err(LayerLocked)` SIN cambiar nada (un espejo a medias no es un espejo). Es una única
    /// llamada sobre el documento, así que el historial por instantáneas la deshace con UN
    /// Ctrl+Z. Devuelve cuántos trazos invirtió.
    pub fn invert_all(&mut self) -> Result<usize, DocumentError> {
        if let Some(e) =
            self.elements.iter().find(|e| Self::invertible(e) && !self.element_editable(e))
        {
            return Err(DocumentError::LayerLocked(e.layer));
        }
        let mut invertidos = 0usize;
        for e in self.elements.iter_mut().filter(|e| Self::invertible(e)) {
            if let ElementKind::Crease { assignment, .. } = &mut e.kind {
                *assignment = match *assignment {
                    SegmentAssignment::Mountain => SegmentAssignment::Valley,
                    _ => SegmentAssignment::Mountain,
                };
                invertidos += 1;
            }
        }
        self.invert_curves();
        Ok(invertidos)
    }

    /// ¿Lo invierte el espejo? Un trazo de pliegue con M/V que se pliega (no «sin plegar»).
    fn invertible(e: &Element) -> bool {
        e.info.fold != FoldState::Unfolded
            && matches!(
                e.kind,
                ElementKind::Crease {
                    assignment: SegmentAssignment::Mountain | SegmentAssignment::Valley,
                    ..
                }
            )
    }

    /// Cuántos trazos invertiría [`Self::invert_all`] (el cliente ofrece «Invertir todo» solo si
    /// hay alguno).
    pub fn invertible_folds(&self) -> usize {
        self.elements.iter().filter(|e| Self::invertible(e)).count()
    }

    // -- portapapeles (6.3) ----------------------------------------------------

    /// Copia las geometrías de los elementos de `ids` (existentes y VISIBLES:
    /// se copia lo que se ve; el bloqueo no impide copiar, solo editar).
    pub fn copy_elements(&self, ids: &[ElementId]) -> Clipboard {
        let curves = self.copied_curves(ids);
        let items = ids
            .iter()
            .filter(|id| !curves.iter().any(|c| c.pieces().contains(id)))
            .filter_map(|&id| self.element(id))
            .filter(|e| self.element_visible(e))
            .map(|e| (e.kind, e.info))
            .collect();
        Clipboard { items, curves }
    }

    /// Pega el portapapeles desplazado por `offset` en la CAPA ACTIVA.
    /// Devuelve los IDs nuevos (los degenerados tras el recorte se saltan).
    /// `Err(LayerLocked)` si la capa activa está bloqueada.
    pub fn paste(
        &mut self,
        clipboard: &Clipboard,
        offset: (f64, f64),
    ) -> Result<Vec<ElementId>, DocumentError> {
        let mut new_ids = Vec::with_capacity(clipboard.items.len());
        for &(kind, info) in &clipboard.items {
            let (p1, p2) = kind.endpoints();
            let (q1, q2) = ((p1.0 + offset.0, p1.1 + offset.1), (p2.0 + offset.0, p2.1 + offset.1));
            let added = match kind {
                ElementKind::Crease { assignment, .. } => self.add_crease(q1, q2, assignment)?,
                ElementKind::Reference { .. } => self.add_reference(q1, q2)?,
            };
            if let Some(id) = added {
                // Pegar conserva el rol y el estado de pliegue del trazo copiado.
                if let Some(el) = self.elements.iter_mut().find(|el| el.id == id) {
                    el.info = info;
                }
                new_ids.push(id);
            }
        }
        for curve in &clipboard.curves {
            new_ids.extend(self.paste_curve(curve, offset));
        }
        Ok(new_ids)
    }

    /// Duplica los elementos de `ids` desplazados por `offset` (Ctrl+D).
    pub fn duplicate_elements(
        &mut self,
        ids: &[ElementId],
        offset: (f64, f64),
    ) -> Result<Vec<ElementId>, DocumentError> {
        let clip = self.copy_elements(ids);
        self.paste(&clip, offset)
    }

    // -- capas ---------------------------------------------------------------

    /// Crea una capa visible y desbloqueada al final del orden de pintado y
    /// devuelve su ID (no la activa: activar es decisión de la herramienta).
    pub fn add_layer(&mut self, name: impl Into<String>) -> LayerId {
        let id = self.fresh_id();
        self.layers.push(Layer { id, name: name.into(), visible: true, locked: false });
        id
    }

    /// Activa una capa existente (las inserciones siguientes caen en ella).
    pub fn set_active_layer(&mut self, id: LayerId) -> Result<(), DocumentError> {
        if self.layer(id).is_none() {
            return Err(DocumentError::NotFound);
        }
        self.active_layer = id;
        Ok(())
    }

    pub fn set_layer_visible(&mut self, id: LayerId, visible: bool) -> Result<(), DocumentError> {
        match self.layers.iter_mut().find(|l| l.id == id) {
            Some(l) => {
                l.visible = visible;
                Ok(())
            }
            None => Err(DocumentError::NotFound),
        }
    }

    pub fn set_layer_locked(&mut self, id: LayerId, locked: bool) -> Result<(), DocumentError> {
        match self.layers.iter_mut().find(|l| l.id == id) {
            Some(l) => {
                l.locked = locked;
                Ok(())
            }
            None => Err(DocumentError::NotFound),
        }
    }

    pub fn rename_layer(
        &mut self,
        id: LayerId,
        name: impl Into<String>,
    ) -> Result<(), DocumentError> {
        match self.layers.iter_mut().find(|l| l.id == id) {
            Some(l) => {
                l.name = name.into();
                Ok(())
            }
            None => Err(DocumentError::NotFound),
        }
    }

    /// Elimina una capa Y sus elementos (operación deliberadamente explícita:
    /// es un snapshot de historial, deshacible). La última capa no se elimina;
    /// si era la activa, la primera restante pasa a activa.
    pub fn remove_layer(&mut self, id: LayerId) -> Result<(), DocumentError> {
        if self.layers.len() == 1 {
            return Err(DocumentError::LastLayer);
        }
        if self.layer(id).is_none() {
            return Err(DocumentError::NotFound);
        }
        self.layers.retain(|l| l.id != id);
        self.elements.retain(|e| e.layer != id);
        self.prune_constraints();
        if self.active_layer == id {
            self.active_layer = self.layers[0].id;
        }
        Ok(())
    }

    // -- grupos --------------------------------------------------------------

    /// Agrupa un conjunto de elementos EDITABLES bajo un grupo nuevo y
    /// devuelve su ID. Los IDs inexistentes o no editables se ignoran; si
    /// ninguno califica, no crea grupo (`None`). v1: grupos PLANOS (agrupar lo
    /// ya agrupado lo mueve al grupo nuevo) — la jerarquía anidada llega si
    /// una fase la necesita (YAGNI documentado).
    pub fn group(&mut self, ids: &[ElementId]) -> Option<GroupId> {
        let editable: Vec<ElementId> = ids
            .iter()
            .copied()
            .filter(|id| self.element(*id).is_some_and(|e| self.element_editable(e)))
            .collect();
        if editable.is_empty() {
            return None;
        }
        let gid = self.fresh_id();
        for e in self.elements.iter_mut().filter(|e| editable.contains(&e.id)) {
            e.group = Some(gid);
        }
        Some(gid)
    }

    /// Desagrupa: limpia el grupo de los elementos indicados (editables).
    pub fn ungroup(&mut self, ids: &[ElementId]) {
        let editable: Vec<ElementId> = ids
            .iter()
            .copied()
            .filter(|id| self.element(*id).is_some_and(|e| self.element_editable(e)))
            .collect();
        for e in self.elements.iter_mut().filter(|e| editable.contains(&e.id)) {
            e.group = None;
        }
    }

    /// Miembros de un grupo (para que seleccionar uno seleccione el grupo).
    pub fn group_members(&self, gid: GroupId) -> Vec<ElementId> {
        self.elements.iter().filter(|e| e.group == Some(gid)).map(|e| e.id).collect()
    }

    // -- guías ---------------------------------------------------------------

    /// Añade una guía; la posición se recorta al bounding box del papel.
    /// `None` si no es finita (gesto sin efecto).
    pub fn add_guide(&mut self, axis: GuideAxis, position: f64) -> Option<GuideId> {
        if !position.is_finite() {
            return None;
        }
        let (w, h) = self.paper.extent();
        let limit = match axis {
            GuideAxis::Vertical => w,
            GuideAxis::Horizontal => h,
        };
        let id = self.fresh_id();
        self.guides.push(Guide { id, axis, position: position.clamp(0.0, limit) });
        Some(id)
    }

    /// Mueve una guía (arrastre desde la regla, 6.4). Posición no finita →
    /// `InvalidGeometry`; se recorta al eje que la guía fija.
    pub fn set_guide_position(&mut self, id: GuideId, position: f64) -> Result<(), DocumentError> {
        if !position.is_finite() {
            return Err(DocumentError::InvalidGeometry);
        }
        let (w, h) = self.paper.extent();
        match self.guides.iter_mut().find(|g| g.id == id) {
            Some(g) => {
                let limit = match g.axis {
                    GuideAxis::Vertical => w,
                    GuideAxis::Horizontal => h,
                };
                g.position = position.clamp(0.0, limit);
                Ok(())
            }
            None => Err(DocumentError::NotFound),
        }
    }

    pub fn remove_guide(&mut self, id: GuideId) -> Result<(), DocumentError> {
        let before = self.guides.len();
        self.guides.retain(|g| g.id != id);
        if self.guides.len() == before {
            return Err(DocumentError::NotFound);
        }
        Ok(())
    }

    // -- construcción --------------------------------------------------------

    /// Convierte el documento en un `CreasePattern` DELEGANDO en
    /// `engine::planar` (`planarize` para el papel cuadrado,
    /// `planarize_with_border` para el poligonal). Entran TODAS las creases
    /// de TODAS las capas (decisión nº2 del módulo: la visibilidad es de la
    /// vista, no de la geometría); las referencias y guías jamás entran. El
    /// resultado aún debe pasar `validate_crease_pattern` (puerta del camino
    /// documento-nuevo del adaptador).
    ///
    /// Un dibujo cerrado que no toca el resto (un óvalo en medio de la hoja) se une a lo que lo
    /// rodea con tramos `Flat`: ver [`engine::islands`].
    pub fn to_crease_pattern(&self) -> Result<CreasePattern, PlanarError> {
        let mut segments: Vec<Segment> = self
            .elements
            .iter()
            .filter_map(|e| match e.kind {
                ElementKind::Crease { p1, p2, assignment } => {
                    // «Sin plegar» entra a `planarize` como `Unfolded` (sale `Flat`);
                    // `Unassigned` usa su marcador M/V: el CP es el de siempre.
                    let assignment = if e.info.fold == FoldState::Unfolded {
                        SegmentAssignment::Unfolded
                    } else {
                        assignment
                    };
                    Some(Segment { p1, p2, assignment })
                }
                ElementKind::Reference { .. } => None,
            })
            .collect();
        let planar = |segments: &[Segment]| match &self.paper {
            Paper::Square { size } => planarize(*size, segments),
            Paper::Rect { .. } => planarize_with_border(&self.paper.outline(), segments),
            Paper::Polygon { outline } => planarize_with_border(outline, segments),
        };
        match planar(&segments) {
            Err(PlanarError::Disconnected) => {
                let links = engine::islands::island_links(&self.paper.outline(), &segments);
                segments.extend(links);
                planar(&segments)
            }
            done => done,
        }
    }

    /// Huella barata de TODO lo que determina [`Self::to_crease_pattern`] —
    /// papel y creases (extremos + asignación + estado de pliegue); las referencias, guías, capas,
    /// restricciones y rejilla NO entran (no afectan al planarizado). Es la
    /// clave de invalidación de la validación en vivo (6.9): comparar un `u64`
    /// por frame en vez del documento entero, y NO recalcular cuando se edita
    /// algo que no cambia la geometría del plegado (mover una guía, renombrar
    /// una capa). Dos documentos con la misma huella producen el MISMO CP; la
    /// colisión de 64 bits es despreciable y, de darse, solo dejaría el overlay
    /// momentáneamente obsoleto (el veredicto de «Simular en 3D» es exacto,
    /// aparte). `f64` se hashea por sus bits (no implementa `Hash`).
    pub fn validation_hash(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        match &self.paper {
            Paper::Square { size } => {
                0u8.hash(&mut h);
                size.to_bits().hash(&mut h);
            }
            Paper::Rect { width, height } => {
                2u8.hash(&mut h);
                width.to_bits().hash(&mut h);
                height.to_bits().hash(&mut h);
            }
            Paper::Polygon { outline } => {
                1u8.hash(&mut h);
                (outline.len() as u64).hash(&mut h);
                for (x, y) in outline {
                    x.to_bits().hash(&mut h);
                    y.to_bits().hash(&mut h);
                }
            }
        }
        for e in &self.elements {
            if let ElementKind::Crease { p1, p2, assignment } = e.kind {
                for c in [p1.0, p1.1, p2.0, p2.1] {
                    c.to_bits().hash(&mut h);
                }
                let tag: u8 = match assignment {
                    SegmentAssignment::Mountain => 0,
                    SegmentAssignment::Valley => 1,
                    SegmentAssignment::Cut => 2,
                    SegmentAssignment::Unfolded => 3,
                };
                tag.hash(&mut h);
                // El estado de pliegue cambia el CP (`Unfolded` sale `Flat`) o lo que se valida;
                // el rol y `computed` no: no entran.
                e.info.fold.hash(&mut h);
            }
        }
        h.finish()
    }
}

/// Distancia euclídea de `p` al segmento cerrado `[a, b]` (compartida por
/// documento y snapping; la variante del engine es privada y en tipos de
/// nalgebra — duplicar 8 líneas elementales sigue siendo más barato que abrir
/// esa API, misma decisión que en 4.1).
pub fn point_segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    if l2 == 0.0 {
        return ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0);
    let (px, py) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - px).powi(2) + (p.1 - py).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::cp::CreaseAssignment;

    fn doc() -> EditorDocument {
        EditorDocument::new(2.0, 8).expect("configuración válida")
    }

    /// GARANTIZA: constructor validado (misma política que 4.1) y estado
    /// inicial — una capa visible, desbloqueada y activa; documento vacío.
    #[test]
    fn constructor_validates_and_seeds_base_layer() {
        assert!(EditorDocument::new(0.0, 8).is_err());
        assert!(EditorDocument::new(f64::NAN, 8).is_err());
        assert!(EditorDocument::new(2.0, 0).is_err());
        let d = doc();
        assert_eq!(d.layers().len(), 1);
        let base = &d.layers()[0];
        assert!(base.visible && !base.locked);
        assert_eq!(d.active_layer(), base.id);
        assert!(d.is_empty());
        assert_eq!(d.grid_step(), 0.25);
    }

    /// GARANTIZA la decisión nº1 del módulo: el documento NO cuantiza — las
    /// coordenadas se guardan crudas (solo recorte al papel), de modo que la
    /// geometría fuera de rejilla (importada) sobrevive intacta. NaN/inf son
    /// gesto sin efecto, degenerado tras recorte también.
    #[test]
    fn document_stores_raw_coordinates_without_grid_snap() {
        let mut d = doc();
        let id = d
            .add_crease((0.13, -0.4), (1.87, 2.6), SegmentAssignment::Mountain)
            .expect("capa desbloqueada")
            .expect("no degenerado");
        let (p1, p2) = d.element(id).unwrap().kind.endpoints();
        assert_eq!(p1, (0.13, 0.0), "recorta al papel pero NO cuantiza");
        assert_eq!(p2, (1.87, 2.0));
        assert_eq!(d.add_crease((f64::NAN, 0.0), (1.0, 1.0), SegmentAssignment::Valley), Ok(None));
        assert_eq!(
            d.add_crease((-5.0, 0.5), (-9.0, 0.5), SegmentAssignment::Valley),
            Ok(None),
            "ambos extremos recortan al mismo punto del borde ⇒ degenerado"
        );
        assert_eq!(d.len(), 1);
    }

    /// GARANTIZA: IDs estables, únicos y jamás reutilizados entre TODOS los
    /// tipos de objeto (elementos, capas, grupos, guías comparten contador).
    #[test]
    fn ids_are_stable_and_never_reused() {
        let mut d = doc();
        let a = d.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let layer = d.add_layer("Detalle");
        let b = d.add_crease((0.0, 2.0), (2.0, 0.0), SegmentAssignment::Valley).unwrap().unwrap();
        let guide = d.add_guide(GuideAxis::Vertical, 1.0).unwrap();
        assert!(a < layer && layer < b && b < guide, "contador único monotónico");
        d.remove_element(a).unwrap();
        let c = d.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Mountain).unwrap().unwrap();
        assert!(c > guide, "el ID del borrado no se reutiliza");
    }

    /// GARANTIZA la decisión nº2: construir usa TODAS las creases aunque su
    /// capa esté oculta (visibilidad = vista, no geometría), y las líneas de
    /// referencia JAMÁS entran a planarize.
    #[test]
    fn build_ignores_visibility_and_excludes_references() {
        let mut d = doc();
        d.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        // Referencia cruzada: si entrara a planarize, partiría la diagonal y
        // cambiaría el conteo de caras.
        d.add_reference((0.0, 2.0), (2.0, 0.0)).unwrap().unwrap();
        let hidden = d.add_layer("Oculta");
        d.set_active_layer(hidden).unwrap();
        d.add_crease((0.0, 1.0), (1.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
        d.set_layer_visible(hidden, false).unwrap();

        let cp = d.to_crease_pattern().expect("planariza");
        let mountains =
            cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Mountain).count();
        let valleys =
            cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Valley).count();
        assert_eq!(mountains, 2, "la diagonal quedó partida por la valle oculta (que SÍ entró)");
        assert!(valleys >= 1, "la crease de la capa oculta entró al build");
        // La referencia NO partió nada más: sin ella la diagonal + valle dan
        // exactamente este patrón; una referencia plegante habría añadido
        // vértices interiores extra.
        let interior = cp.vertices.iter().filter(|v| !v.is_boundary).count();
        assert_eq!(
            interior, 1,
            "solo el cruce diagonal×valle; la referencia no existe para planar"
        );
    }

    /// GARANTIZA: el bloqueo de capa gobierna la EDICIÓN — insertar en capa
    /// bloqueada es `Err(LayerLocked)` sin tocar nada; borrar/reasignar
    /// elementos de capa bloqueada u oculta se rechaza; la captura por
    /// proximidad los ignora (no se edita lo que no se puede tocar).
    #[test]
    fn locked_and_hidden_layers_are_not_editable() {
        let mut d = doc();
        let base = d.active_layer();
        let id =
            d.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Mountain).unwrap().unwrap();

        d.set_layer_locked(base, true).unwrap();
        assert_eq!(
            d.add_crease((0.0, 0.5), (2.0, 0.5), SegmentAssignment::Valley),
            Err(DocumentError::LayerLocked(base))
        );
        assert_eq!(d.remove_element(id), Err(DocumentError::LayerLocked(base)));
        assert_eq!(
            d.set_assignment(id, SegmentAssignment::Valley),
            Err(DocumentError::LayerLocked(base))
        );
        assert_eq!(d.nearest_editable((1.0, 1.01), 0.06), None, "bloqueada no captura");
        assert_eq!(d.toggle_assignment_near((1.0, 1.01), 0.06), None);
        assert_eq!(d.remove_near((1.0, 1.01), 0.06), None);

        d.set_layer_locked(base, false).unwrap();
        d.set_layer_visible(base, false).unwrap();
        assert_eq!(d.nearest_editable((1.0, 1.01), 0.06), None, "oculta tampoco captura");

        d.set_layer_visible(base, true).unwrap();
        assert_eq!(d.nearest_editable((1.0, 1.01), 0.06), Some(id), "editable de nuevo");
        d.toggle_assignment_near((1.0, 1.01), 0.06).unwrap();
        match d.element(id).unwrap().kind {
            ElementKind::Crease { assignment, .. } => {
                assert_eq!(assignment, SegmentAssignment::Valley)
            }
            _ => unreachable!(),
        }
    }

    /// GARANTIZA: ciclo de vida de capas — crear, activar, renombrar,
    /// eliminar (arrastra sus elementos, reasigna la activa) y la última capa
    /// es ineliminable.
    #[test]
    fn layer_lifecycle() {
        let mut d = doc();
        let base = d.active_layer();
        assert_eq!(d.remove_layer(base), Err(DocumentError::LastLayer));

        let detail = d.add_layer("Detalle");
        d.set_active_layer(detail).unwrap();
        let in_detail =
            d.add_crease((0.0, 0.0), (1.0, 1.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.rename_layer(detail, "Detalle fino").unwrap();
        assert_eq!(d.layer(detail).unwrap().name, "Detalle fino");

        d.remove_layer(detail).unwrap();
        assert!(d.element(in_detail).is_none(), "eliminar la capa arrastra sus elementos");
        assert_eq!(d.active_layer(), base, "la activa cayó a la primera restante");
        assert_eq!(d.set_active_layer(detail), Err(DocumentError::NotFound));
    }

    /// GARANTIZA: agrupar/desagrupar planos — solo editables califican, el
    /// grupo devuelve sus miembros, y desagrupar limpia.
    #[test]
    fn grouping_is_flat_and_respects_editability() {
        let mut d = doc();
        let a = d.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let b = d.add_crease((0.0, 2.0), (2.0, 0.0), SegmentAssignment::Valley).unwrap().unwrap();
        assert_eq!(d.group(&[]), None);
        assert_eq!(d.group(&[999]), None, "nada editable ⇒ sin grupo");
        let gid = d.group(&[a, b, 999]).expect("dos editables");
        let mut members = d.group_members(gid);
        members.sort_unstable();
        assert_eq!(members, vec![a, b]);
        d.ungroup(&[a]);
        assert_eq!(d.group_members(gid), vec![b], "desagrupar es por elemento");
    }

    /// GARANTIZA: guías — inserción validada (no finito = sin efecto),
    /// recorte al papel, movimiento validado (6.4) y borrado por ID.
    #[test]
    fn guides_lifecycle() {
        let mut d = doc();
        assert_eq!(d.add_guide(GuideAxis::Vertical, f64::NAN), None);
        let g = d.add_guide(GuideAxis::Horizontal, 5.0).unwrap();
        assert_eq!(d.guides()[0].position, 2.0, "recortada al papel");
        d.set_guide_position(g, 0.75).unwrap();
        assert_eq!(d.guides()[0].position, 0.75);
        assert_eq!(d.set_guide_position(g, f64::NAN), Err(DocumentError::InvalidGeometry));
        d.set_guide_position(g, -3.0).unwrap();
        assert_eq!(d.guides()[0].position, 0.0, "el movimiento también recorta");
        d.remove_guide(g).unwrap();
        assert_eq!(d.remove_guide(g), Err(DocumentError::NotFound));
        assert_eq!(d.set_guide_position(g, 1.0), Err(DocumentError::NotFound));
        // La rejilla es reconfigurable (6.4) y validada.
        assert!(d.set_grid_divisions(0).is_err());
        d.set_grid_divisions(16).unwrap();
        assert_eq!(d.grid_step(), 0.125);
    }

    /// GARANTIZA el roundtrip estructural heredado de 4.1: la cruz M/V
    /// produce el mismo CP (4 caras, 1 vértice interior, tramos partidos) —
    /// la delegación en `planar` sobrevivió la generalización del documento.
    #[test]
    fn cross_still_roundtrips_like_phase_41() {
        let mut d = doc();
        d.add_crease((1.0, 0.0), (1.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
        let cp = d.to_crease_pattern().expect("la cruz planariza");
        assert_eq!(cp.vertices.len(), 9);
        assert_eq!(cp.faces.len(), 4);
        let interior = cp.vertices.iter().filter(|v| !v.is_boundary).count();
        assert_eq!(interior, 1);
    }

    /// GARANTIZA (6.3): edición numérica de extremos — set/move validados
    /// (no finito y degenerado → `InvalidGeometry` con el elemento intacto;
    /// capa bloqueada → `LayerLocked`), recorte al papel aplicado.
    #[test]
    fn endpoint_editing_is_validated_and_clamped() {
        let mut d = doc();
        let id =
            d.add_crease((0.5, 0.5), (1.5, 1.5), SegmentAssignment::Mountain).unwrap().unwrap();

        d.set_element_endpoints(id, (0.0, 0.0), (2.5, 2.5)).unwrap();
        assert_eq!(d.element(id).unwrap().kind.endpoints(), ((0.0, 0.0), (2.0, 2.0)), "recorta");

        assert_eq!(
            d.set_element_endpoints(id, (f64::NAN, 0.0), (1.0, 1.0)),
            Err(DocumentError::InvalidGeometry)
        );
        assert_eq!(
            d.set_element_endpoints(id, (2.5, 2.5), (3.0, 3.0)),
            Err(DocumentError::InvalidGeometry),
            "ambos recortan a (2,2): degenerado"
        );
        assert_eq!(d.element(id).unwrap().kind.endpoints(), ((0.0, 0.0), (2.0, 2.0)), "intacto");

        d.move_endpoint(id, EndpointRef::P1, (0.3, 0.7)).unwrap();
        assert_eq!(d.element(id).unwrap().kind.endpoints(), ((0.3, 0.7), (2.0, 2.0)));

        let base = d.active_layer();
        d.set_layer_locked(base, true).unwrap();
        assert_eq!(
            d.move_endpoint(id, EndpointRef::P2, (1.0, 1.0)),
            Err(DocumentError::LayerLocked(base))
        );
    }

    /// GARANTIZA (6.3): trasladar/rotar/reflejar transforman SOLO lo
    /// editable, recortan al papel y jamás destruyen un elemento (la imagen
    /// degenerada se salta conservando el original).
    #[test]
    fn transforms_respect_editability_and_never_destroy() {
        let mut d = doc();
        let a = d.add_crease((0.5, 0.5), (1.0, 0.5), SegmentAssignment::Mountain).unwrap().unwrap();
        let b = d.add_reference((0.5, 1.0), (1.0, 1.0)).unwrap().unwrap();

        assert_eq!(d.translate_elements(&[a, b, 999], (0.5, 0.25)), 2, "inexistentes se ignoran");
        assert_eq!(d.element(a).unwrap().kind.endpoints(), ((1.0, 0.75), (1.5, 0.75)));
        assert_eq!(d.element(b).unwrap().kind.endpoints(), ((1.0, 1.25), (1.5, 1.25)));

        // Rotación de 90° alrededor del centro del papel.
        assert_eq!(d.rotate_elements(&[a], (1.0, 1.0), std::f64::consts::FRAC_PI_2), 1);
        let (p1, p2) = d.element(a).unwrap().kind.endpoints();
        assert!((p1.0 - 1.25).abs() < 1e-12 && (p1.1 - 1.0).abs() < 1e-12);
        assert!((p2.0 - 1.25).abs() < 1e-12 && (p2.1 - 1.5).abs() < 1e-12);

        // Espejo vertical respecto a x = 1: simetría clásica de origami.
        assert_eq!(d.mirror_elements(&[b], GuideAxis::Vertical, 1.0), 1);
        assert_eq!(d.element(b).unwrap().kind.endpoints(), ((1.0, 1.25), (0.5, 1.25)));

        // Una traslación que colapsaría el elemento contra el borde se salta.
        let c = d.add_crease((1.9, 0.0), (2.0, 0.0), SegmentAssignment::Valley).unwrap().unwrap();
        assert_eq!(d.translate_elements(&[c], (5.0, 0.0)), 0, "imagen degenerada: se salta");
        assert_eq!(d.element(c).unwrap().kind.endpoints(), ((1.9, 0.0), (2.0, 0.0)), "intacto");
    }

    /// GARANTIZA (6.3): copiar/pegar/duplicar — el portapapeles guarda
    /// geometría absoluta, pegar crea IDs NUEVOS en la capa activa con el
    /// desplazamiento dado, y el borrado en masa solo toca lo editable.
    #[test]
    fn clipboard_paste_duplicate_and_bulk_ops() {
        let mut d = doc();
        let a =
            d.add_crease((0.25, 0.25), (0.75, 0.25), SegmentAssignment::Mountain).unwrap().unwrap();
        let r = d.add_reference((0.25, 0.5), (0.75, 0.5)).unwrap().unwrap();

        let clip = d.copy_elements(&[a, r, 999]);
        assert_eq!(clip.len(), 2);

        let pasted = d.paste(&clip, (0.5, 0.5)).unwrap();
        assert_eq!(pasted.len(), 2);
        assert!(pasted.iter().all(|id| *id > r), "IDs nuevos, nunca reutilizados");
        let (p1, _) = d.element(pasted[0]).unwrap().kind.endpoints();
        assert_eq!(p1, (0.75, 0.75), "pegado con desplazamiento");

        let dup = d.duplicate_elements(&[a], (0.0, 0.25)).unwrap();
        assert_eq!(dup.len(), 1);
        assert_eq!(d.len(), 5);

        // Asignación en masa: solo creases (la referencia no cuenta).
        let all: Vec<_> = d.elements().iter().map(|e| e.id).collect();
        let changed = d.set_assignment_bulk(&all, SegmentAssignment::Valley);
        assert_eq!(changed, 3, "a + pegada + duplicada; la referencia y la ya-valle no");

        // Borrado en masa.
        assert_eq!(d.delete_elements(&all), 5);
        assert!(d.is_empty());
    }

    /// GARANTIZA: los errores de `planar` se propagan sin disfraz y el
    /// documento queda intacto tras un rechazo (mismo contrato que 4.1).
    #[test]
    fn planar_errors_propagate_and_document_survives() {
        let mut d = doc();
        d.add_crease((0.5, 0.5), (1.5, 1.5), SegmentAssignment::Mountain).unwrap().unwrap();
        let before = d.clone();
        assert!(matches!(d.to_crease_pattern(), Err(PlanarError::DanglingCrease { .. })));
        assert_eq!(d, before);
    }

    /// GARANTIZA (6.7): añadir restricciones referencia geometría existente
    /// (las colgantes se rechazan), y borrar un elemento poda las restricciones
    /// que lo mencionaban — nunca queda una restricción sobre geometría muerta.
    #[test]
    fn constraints_store_and_prune_with_geometry() {
        use crate::constraints::{Constraint, PointRef};
        let mut d = doc();
        let a =
            d.add_crease((0.25, 0.25), (0.75, 0.25), SegmentAssignment::Mountain).unwrap().unwrap();
        let b =
            d.add_crease((0.25, 0.75), (0.75, 0.75), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_constraint(Constraint::Parallel { a, b });
        // Referencia colgante: se ignora.
        d.add_constraint(Constraint::Length { element: 9999, length: 1.0 });
        assert_eq!(d.constraints().len(), 1);
        // Coincidencia entre extremos de a y b.
        d.add_constraint(Constraint::Coincident {
            a: PointRef::new(a, EndpointRef::P2),
            b: PointRef::new(b, EndpointRef::P1),
        });
        assert_eq!(d.constraints().len(), 2);
        // Borrar `a` poda ambas (las dos lo referenciaban).
        d.delete_elements(&[a]);
        assert_eq!(d.constraints().len(), 0, "restricciones colgantes podadas");
    }

    /// GARANTIZA (7.0): un papel RECTANGULAR se crea, acepta geometría y
    /// planariza (mismo camino de borde que el polígono); el snapping recorta
    /// por eje (un punto fuera en X no invade el rango de Y).
    #[test]
    fn rectangular_paper_creates_and_planarizes() {
        let mut d = EditorDocument::with_rect_paper(3.0, 2.0, 8).unwrap();
        assert_eq!(d.paper_extent(), (3.0, 2.0));
        assert_eq!(*d.paper(), Paper::Rect { width: 3.0, height: 2.0 });
        // Una cruz de mediana horizontal y vertical planariza limpio.
        d.add_crease((0.0, 1.0), (3.0, 1.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_crease((1.5, 0.0), (1.5, 2.0), SegmentAssignment::Valley).unwrap().unwrap();
        assert!(d.to_crease_pattern().is_ok(), "el papel rectangular planariza");
    }

    /// GARANTIZA (7.0): `set_paper` recorta la geometría al nuevo bbox sin
    /// borrarla (un extremo fuera se lleva al borde) y ajusta las guías.
    #[test]
    fn set_paper_clamps_geometry_to_new_bounds() {
        let mut d = doc(); // cuadrado lado 2
        let a = d.add_crease((0.2, 0.2), (1.8, 1.8), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_guide(GuideAxis::Vertical, 1.9);
        // Encoger a 1×1: el extremo (1.8,1.8) se recorta a (1.0,1.0), la guía a 1.0.
        d.set_paper(Paper::Rect { width: 1.0, height: 1.0 }).unwrap();
        let (p1, p2) = d.element(a).unwrap().kind.endpoints();
        assert_eq!(p1, (0.2, 0.2), "el extremo dentro no se mueve");
        assert_eq!(p2, (1.0, 1.0), "el extremo fuera se recorta al borde");
        assert_eq!(d.guides()[0].position, 1.0, "la guía se recorta");
        // Papel inválido se rechaza sin tocar nada.
        assert!(d.set_paper(Paper::Rect { width: 0.0, height: 1.0 }).is_err());
    }

    /// GARANTIZA que voltear en horizontal es un ESPEJO izquierda-derecha y que
    /// voltear dos veces devuelve el dibujo intacto.
    ///
    /// La ida y vuelta es la prueba barata que caza media docena de errores de
    /// signo a la vez.
    #[test]
    fn voltear_es_un_espejo_y_dos_veces_no_cambia_nada() {
        let mut d = EditorDocument::new(4.0, 8).unwrap();
        d.add_crease((1.0, 0.5), (3.0, 2.5), SegmentAssignment::Mountain).unwrap().unwrap();
        let antes = d.elements().to_vec();

        d.flip(FlipAxis::Horizontal);
        let ElementKind::Crease { p1, p2, .. } = d.elements()[0].kind else {
            panic!("sigue siendo un pliegue")
        };
        assert_eq!(p1, (3.0, 0.5), "x' = 4 - 1");
        assert_eq!(p2, (1.0, 2.5), "x' = 4 - 3; la y no se toca");

        d.flip(FlipAxis::Horizontal);
        assert_eq!(d.elements(), antes.as_slice(), "ida y vuelta: el dibujo vuelve igual");
    }

    /// GARANTIZA que voltear NO cambia montaña por valle.
    ///
    /// El reflejo con las asignaciones intactas da el modelo ESPEJO, que es lo que
    /// un origamista espera al voltear un patrón. Cambiar M/V sería dar la vuelta
    /// a la HOJA, que es otra operación — y hacerlo aquí, en silencio, convertiría
    /// un volteo de vista en una reasignación del patrón entero.
    #[test]
    fn voltear_no_cambia_montana_por_valle() {
        let mut d = EditorDocument::new(4.0, 8).unwrap();
        d.add_crease((1.0, 0.0), (1.0, 4.0), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_crease((2.0, 0.0), (2.0, 4.0), SegmentAssignment::Valley).unwrap().unwrap();
        d.flip(FlipAxis::Vertical);
        let clases: Vec<SegmentAssignment> = d
            .elements()
            .iter()
            .filter_map(|e| match e.kind {
                ElementKind::Crease { assignment, .. } => Some(assignment),
                _ => None,
            })
            .collect();
        assert_eq!(clases, vec![SegmentAssignment::Mountain, SegmentAssignment::Valley]);
    }

    /// GARANTIZA que las GUÍAS se voltean, y solo las de su eje.
    ///
    /// Es lo primero que un volteo a medias se deja: el dibujo aparece espejado y
    /// las guías se quedan donde estaban, así que dejan de marcar lo que marcaban.
    #[test]
    fn voltear_arrastra_las_guias_de_su_eje_y_deja_las_otras() {
        let mut d = EditorDocument::new(4.0, 8).unwrap();
        let v = d.add_guide(GuideAxis::Vertical, 1.0).unwrap();
        let hh = d.add_guide(GuideAxis::Horizontal, 1.0).unwrap();
        d.flip(FlipAxis::Horizontal);
        let pos = |id| d.guides().iter().find(|g| g.id == id).unwrap().position;
        assert_eq!(pos(v), 3.0, "la guía VERTICAL se mueve al voltear en horizontal");
        assert_eq!(pos(hh), 1.0, "la HORIZONTAL no: el volteo no la cruza");
    }

    /// GARANTIZA que el ángulo de una restricción `Angle` cambia de SIGNO.
    ///
    /// Un reflejo invierte los ángulos ORIENTADOS. Sin esto, voltear deja el
    /// solver persiguiendo un ángulo que ya no existe en el dibujo, y el usuario
    /// ve restricciones violadas sin haber tocado nada.
    #[test]
    fn voltear_invierte_el_signo_del_angulo_de_una_restriccion() {
        use crate::constraints::Constraint;
        let mut d = EditorDocument::new(4.0, 8).unwrap();
        let a = d.add_crease((0.0, 0.0), (1.0, 0.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let b = d.add_crease((0.0, 0.0), (1.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
        d.add_constraint(Constraint::Angle { a, b, degrees: 45.0 });
        d.flip(FlipAxis::Horizontal);
        let Constraint::Angle { degrees, .. } = d.constraints()[0] else {
            panic!("sigue siendo un ángulo")
        };
        assert_eq!(degrees, -45.0, "el reflejo invierte el ángulo orientado");
    }

    /// GARANTIZA (6.9): la huella de validación cambia SOLO con la geometría
    /// del plegado (papel + creases) — invariante ante ediciones que no la
    /// tocan (una guía, una referencia) y sensible a mover un extremo o
    /// cambiar la asignación. Es el contrato del cache O(1) de la validación
    /// en vivo.
    #[test]
    fn validation_hash_tracks_only_fold_geometry() {
        let mut d = doc();
        let a =
            d.add_crease((0.25, 0.25), (0.75, 0.75), SegmentAssignment::Mountain).unwrap().unwrap();
        let base = d.validation_hash();

        // Una guía y una referencia NO cambian el CP → misma huella.
        d.add_guide(GuideAxis::Vertical, 1.0);
        d.add_reference((0.1, 0.9), (0.9, 0.1)).unwrap();
        assert_eq!(d.validation_hash(), base, "guías y referencias no afectan al plegado");

        // Cambiar la asignación de la crease SÍ.
        d.set_assignment_bulk(&[a], SegmentAssignment::Valley);
        let after_assign = d.validation_hash();
        assert_ne!(after_assign, base, "la asignación cambia la huella");

        // Mover un extremo SÍ.
        d.move_endpoint(a, EndpointRef::P1, (0.3, 0.3)).unwrap();
        assert_ne!(d.validation_hash(), after_assign, "mover un extremo cambia la huella");
    }

    /// GARANTIZA: una rejilla «sin especificar» HEREDA las divisiones base —
    /// es lo que hace que un proyecto guardado antes de las familias
    /// independientes abra exactamente igual que siempre.
    #[test]
    fn unspecified_grid_inherits_the_base_divisions() {
        let d = EditorDocument::new(2.0, 16).unwrap();
        let g = d.grid_families();
        assert_eq!((g.vertical, g.horizontal), (16, 16), "hereda la base");
        assert_eq!(g.diag45, 0, "sin diagonales por defecto");
        let s = d.grid_steps();
        assert_eq!(s.vertical, Some(2.0 / 16.0));
        assert_eq!(s.horizontal, Some(2.0 / 16.0));
        assert_eq!(s.diag45, None, "familia apagada = sin paso");
    }

    /// GARANTIZA: cada familia manda sobre SU eje. Con 16 columnas y 4 filas,
    /// los pasos son distintos — la celda deja de ser cuadrada, que es
    /// justamente lo que el diseño de patrones necesita poder pedir.
    #[test]
    fn families_have_independent_steps() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.set_grid_families(GridFamilies { vertical: 16, horizontal: 4, diag45: 8 });
        let s = d.grid_steps();
        assert_eq!(s.vertical, Some(2.0 / 16.0), "columnas mandan en x");
        assert_eq!(s.horizontal, Some(2.0 / 4.0), "filas mandan en y");
        assert_eq!(s.diag45, Some(2.0 / 8.0), "la diagonal es su propio reticulo");
    }

    /// GARANTIZA (Front B, compatibilidad retroactiva no negociable): un
    /// documento sin `grid_off` explícito —el estado de TODO proyecto
    /// guardado desde 7.1, con `grid:{0,0,0}`— se resuelve como HEREDAR,
    /// nunca como «apagada». `grid_off` ausente ⇒ `false` por
    /// `#[serde(default)]`, así que un archivo antiguo abre bit a bit igual.
    #[test]
    fn un_proyecto_sin_grid_off_hereda_como_siempre() {
        let d = doc();
        assert_eq!(d.grid_spec(), GridSpec::Inherit);
    }

    /// GARANTIZA: apagar la rejilla es una decisión de `GridSpec`, NUNCA una
    /// cuenta de divisiones — `set_grid_spec(Off)` deja `grid_families()` en
    /// todo-ceros SIN pasar por `set_grid_divisions(0)` (que sigue siendo
    /// `Err`, intacto por la tarea 2.7) y sin tocar `grid_divisions` (la base
    /// que se heredaría si volviera a `Inherit`).
    #[test]
    fn apagar_la_rejilla_no_es_cero_divisiones() {
        let mut d = doc();
        let base_divisions = d.grid_divisions();
        d.set_grid_spec(GridSpec::Off);
        assert_eq!(d.grid_spec(), GridSpec::Off);
        let g = d.grid_families();
        assert_eq!((g.vertical, g.horizontal, g.diag45), (0, 0, 0), "rejilla apagada: todo cero");
        assert_eq!(d.grid_divisions(), base_divisions, "la base no se toca al apagar");
    }

    /// GARANTIZA: la combinación ilegal `grid_off == true` con
    /// `grid_families` NO vacías —inalcanzable por la API pública, pero
    /// posible en un `.origami` editado a mano— la caza `check_integrity`.
    /// Accede a los campos privados directamente (este módulo de tests es
    /// descendiente de `document`): es EXACTAMENTE lo que un archivo hostil
    /// deserializado con serde produciría, sin pasar por `set_grid_spec`.
    #[test]
    fn grid_off_con_familias_explicitas_es_integridad_rota() {
        let mut d = doc();
        d.grid_off = true;
        d.grid_families = GridFamilies { vertical: 4, horizontal: 4, diag45: 0 };
        assert!(
            d.check_integrity().is_err(),
            "grid_off con familias explícitas es integridad rota"
        );
    }

    /// GARANTIZA que el estado ilegal `grid_off && familias no-cero` es de
    /// verdad INALCANZABLE por la API pública, no solo por `set_grid_spec`:
    /// `set_grid_families` existe desde 7.1, es público y lo llama el panel
    /// de familias (`client/src/editor_panels.rs`). Sin encender la rejilla
    /// al pedir familias, apagarla y ajustar luego una familia dejaba la
    /// petición ignorada en silencio y el documento sin poder guardarse.
    #[test]
    fn pedir_familias_enciende_la_rejilla_apagada() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.set_grid_spec(GridSpec::Off);
        assert_eq!(d.grid_spec(), GridSpec::Off, "apagada de partida");

        let fams = GridFamilies { vertical: 16, horizontal: 16, diag45: 0 };
        d.set_grid_families(fams);

        assert_eq!(
            d.grid_spec(),
            GridSpec::Explicit(fams),
            "pedir familias sobre una rejilla apagada la ENCIENDE, no se ignora"
        );
        assert_eq!(d.grid_families(), fams, "y las familias son las pedidas, no ceros");
        assert!(d.check_integrity().is_ok(), "el documento sigue guardable");
    }

    /// 3.1: `SegmentAssignment::Unfolded` es SOLO entrada de `planarize`; el
    /// estado «sin plegar» vive en `StrokeInfo`, no dentro de `ElementKind`.
    /// Un `.origami` que lo traiga ahí (editado a mano) lo caza la integridad.
    #[test]
    fn check_integrity_rechaza_unfolded_dentro_de_element_kind() {
        let mut d = doc();
        d.add_crease((0.2, 0.2), (0.8, 0.2), SegmentAssignment::Valley).unwrap().unwrap();
        assert!(d.check_integrity().is_ok(), "con un valle normal es íntegro");
        for e in &mut d.elements {
            if let ElementKind::Crease { assignment, .. } = &mut e.kind {
                *assignment = SegmentAssignment::Unfolded;
            }
        }
        let err =
            d.check_integrity().expect_err("Unfolded dentro de ElementKind es integridad rota");
        assert!(err.contains("sin plegar"), "el motivo es explicable: {err}");
    }

    /// GARANTIZA: 0 divisiones APAGA esa familia, sin apagar las demás.
    #[test]
    fn zero_divisions_turns_a_single_family_off() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.set_grid_families(GridFamilies { vertical: 8, horizontal: 0, diag45: 0 });
        let s = d.grid_steps();
        assert!(s.vertical.is_some(), "las columnas siguen");
        assert_eq!(s.horizontal, None, "las filas se apagan");
        assert_eq!(s.diag45, None);
    }

    /// GARANTIZA: cortar una esquina CONSERVA EL TROZO MAYOR y el papel pasa a
    /// ser un polígono — el camino por el que una hoja cuadrada llega a ser un
    /// octógono o un rombo recortando.
    #[test]
    fn cutting_a_corner_keeps_the_larger_piece() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        let before = crate::paper_cut::area(&d.paper_outline());
        d.cut_paper((0.0, 0.5), (0.5, 0.0)).unwrap();
        let after = crate::paper_cut::area(&d.paper_outline());
        assert!(after < before, "el papel se recorta");
        assert!(after > before * 0.5, "se conserva el trozo MAYOR: {after} de {before}");
        assert!(matches!(d.paper(), Paper::Polygon { .. }), "tras cortar, el papel es un poligono");
        // El trozo descartado es exactamente el triangulito de la esquina.
        assert!((before - after - 0.125).abs() < 1e-9, "descarta 0.125");
    }

    /// GARANTIZA: una ranura INTERIOR no recorta el papel — se delega al
    /// kirigami (ADR-0003) y el contorno queda INTACTO.
    #[test]
    fn an_interior_slot_leaves_the_paper_untouched() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        let before = d.paper_outline();
        let err = d.cut_paper((0.5, 0.5), (1.5, 0.5)).unwrap_err();
        assert_eq!(err, crate::paper_cut::CutError::NotBorderToBorder);
        assert_eq!(d.paper_outline(), before, "el contorno no se toca");
    }

    /// GARANTIZA: un corte RECHAZADO (interior o sobre el borde) deja el documento ENTERO igual,
    /// asi que no puede marcar «Sin guardar».
    #[test]
    fn a_rejected_cut_leaves_the_whole_document_equal() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.add_crease((0.2, 0.2), (1.8, 1.8), SegmentAssignment::Mountain).unwrap().unwrap();
        let before = d.clone();
        assert!(d.cut_paper((0.5, 0.5), (1.5, 0.5)).is_err(), "interior");
        assert!(d.cut_paper((0.0, 0.0), (2.0, 0.0)).is_err(), "sobre el borde");
        assert_eq!(d, before, "un intento rechazado no cambia el documento");
    }

    /// GARANTIZA: cortes sucesivos ACUMULAN — cuatro esquinas dan un octógono.
    #[test]
    fn successive_cuts_accumulate_into_an_octagon() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.cut_paper((0.0, 0.5), (0.5, 0.0)).unwrap();
        d.cut_paper((1.5, 0.0), (2.0, 0.5)).unwrap();
        d.cut_paper((2.0, 1.5), (1.5, 2.0)).unwrap();
        d.cut_paper((0.5, 2.0), (0.0, 1.5)).unwrap();
        assert_eq!(d.paper_outline().len(), 8, "cuatro esquinas cortadas = octogono");
        let a = crate::paper_cut::area(&d.paper_outline());
        assert!((a - (4.0 - 4.0 * 0.125)).abs() < 1e-9, "area del octogono: {a}");
    }

    /// GARANTIZA: tras RECORTAR el papel se sigue pudiendo dibujar con
    /// normalidad. Regresión de un síntoma reportado en la prueba web («tras
    /// usar corte no me deja hacer líneas»): había que descartar que el papel
    /// recortado bloqueara el dibujo antes de buscar la causa en la UI.
    #[test]
    fn drawing_still_works_after_cutting_the_paper() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.cut_paper((0.0, 0.5), (0.5, 0.0)).unwrap();
        let m = d.add_crease((0.6, 0.6), (1.6, 1.6), SegmentAssignment::Mountain).unwrap();
        assert!(m.is_some(), "montaña tras recortar");
        let v = d.add_crease((1.8, 0.2), (0.2, 1.8), SegmentAssignment::Valley).unwrap();
        assert!(v.is_some(), "valle tras recortar");
        assert_eq!(d.elements().len(), 2, "ambos trazos entran");
    }

    /// GARANTIZA: lo que se lleva la tijera se lleva también sus restricciones.
    #[test]
    fn cutting_the_paper_prunes_constraints() {
        use crate::constraints::Constraint;
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        let mut add = |a, b| d.add_crease(a, b, SegmentAssignment::Valley).unwrap().unwrap();
        let (gone, stays) = (add((0.0, 0.2), (0.2, 0.0)), add((1.0, 0.0), (1.0, 2.0)));
        d.add_constraint(Constraint::Length { element: gone, length: 0.3 });
        d.add_constraint(Constraint::Length { element: stays, length: 2.0 });
        d.cut_paper((0.0, 0.5), (0.5, 0.0)).unwrap();
        assert!(d.element(gone).is_none());
        assert_eq!(d.constraints(), [Constraint::Length { element: stays, length: 2.0 }]);
    }

    /// GARANTIZA: «empezar de cero» deja la hoja LIMPIA —papel cuadrado, sin
    /// trazos ni guías— pero conserva las capas del usuario, y no deja
    /// restricciones colgando de geometría que ya no existe.
    #[test]
    fn reset_leaves_a_blank_square_sheet() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        d.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap();
        d.add_reference((0.0, 1.0), (2.0, 1.0)).unwrap();
        d.add_guide(GuideAxis::Vertical, 1.0).unwrap();
        d.add_layer("detalle".to_string());
        d.cut_paper((0.0, 0.5), (0.5, 0.0)).unwrap();
        let layers_before = d.layers().len();

        d.reset_to_blank_sheet().unwrap();

        assert!(d.elements().is_empty(), "sin trazos");
        assert!(d.guides().is_empty(), "sin guias");
        assert!(d.constraints().is_empty(), "sin restricciones huerfanas");
        assert!(matches!(d.paper(), Paper::Square { .. }), "papel cuadrado otra vez");
        assert_eq!(d.paper_extent(), (2.0, 2.0), "recupera el tamaño pedido");
        assert_eq!(d.layers().len(), layers_before, "las capas del usuario se conservan");
    }

    /// GARANTIZA: «empezar de cero» deja el PAPEL como el de una hoja NUEVA,
    /// venga de donde venga. Reproduce lo que deja un PNG importado: papel
    /// rectangular a la escala del patrón y la rejilla apagada (o la inferida a
    /// su escala). Antes el reinicio conservaba el tamaño (`w.max(h)`) y la
    /// rejilla, y la hoja «en blanco» seguía siendo la del patrón importado.
    #[test]
    fn reset_returns_the_paper_and_grid_of_a_new_sheet() {
        let nueva = EditorDocument::default();
        for rejilla in [
            GridSpec::Off,
            GridSpec::Explicit(GridFamilies { vertical: 20, horizontal: 20, diag45: 0 }),
        ] {
            let mut d = EditorDocument::with_rect_paper(483.0, 300.0, 1).unwrap();
            d.set_grid_spec(rejilla);
            d.add_crease((0.0, 0.0), (300.0, 300.0), SegmentAssignment::Mountain).unwrap();
            d.flip(FlipAxis::Horizontal);

            assert!(!d.is_blank_sheet(), "hay algo que borrar");
            d.reset_to_blank_sheet().unwrap();

            assert!(d.is_blank_sheet() && nueva.is_blank_sheet(), "ya no queda nada");
            assert!(d.elements().is_empty(), "sin trazos");
            assert!(matches!(d.paper(), Paper::Square { .. }), "papel cuadrado");
            assert_eq!(d.paper_extent(), nueva.paper_extent(), "el tamaño de una hoja nueva");
            assert_eq!(d.grid_divisions(), nueva.grid_divisions(), "las divisiones de siempre");
            assert_eq!(d.grid_spec(), nueva.grid_spec(), "la rejilla de siempre, encendida");
        }
    }

    /// GARANTIZA: se reconoce un trazo que yace sobre el borde (el que `planar`
    /// rechaza y que además queda invisible bajo el contorno), y NO se confunde
    /// con un pliegue interior ni con uno que va de un borde a otro.
    #[test]
    fn border_overlap_is_recognised_without_false_positives() {
        let outline = vec![(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)];
        let tol = 1e-6;
        assert!(
            segment_lies_on_border(&outline, (2.0, 0.5), (2.0, 1.5), tol),
            "un tramo del borde derecho SI yace en el borde"
        );
        assert!(segment_lies_on_border(&outline, (0.5, 0.0), (1.5, 0.0), tol), "borde inferior");
        assert!(
            !segment_lies_on_border(&outline, (0.0, 0.0), (2.0, 2.0), tol),
            "la diagonal NO es borde aunque toque dos esquinas"
        );
        assert!(
            !segment_lies_on_border(&outline, (0.0, 1.0), (2.0, 1.0), tol),
            "un pliegue de borde a borde por el interior NO es borde"
        );
        assert!(!segment_lies_on_border(&outline, (0.5, 0.5), (1.5, 1.5), tol), "interior");
    }

    /// GARANTIZA que la tijera se lleva lo dibujado en el trozo que corta.
    ///
    /// Antes no: `set_paper` recorta la geometría a la CAJA ENVOLVENTE del papel
    /// nuevo, y como el trozo que se queda es un polígono, los trazos del pedazo
    /// eliminado se quedaban flotando fuera del contorno. Se veían en el lienzo,
    /// estorbaban al seguir dibujando y llegaban al plegado como pliegues sobre
    /// papel que ya no existe.
    #[test]
    fn cutting_the_paper_takes_away_what_was_drawn_on_the_removed_piece() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        // Un trazo en cada mitad y uno que las CRUZA.
        let izq =
            d.add_crease((0.25, 0.5), (0.25, 1.5), SegmentAssignment::Mountain).unwrap().unwrap();
        let der =
            d.add_crease((1.75, 0.5), (1.75, 1.5), SegmentAssignment::Valley).unwrap().unwrap();
        let cruza =
            d.add_crease((0.5, 1.0), (1.5, 1.0), SegmentAssignment::Mountain).unwrap().unwrap();

        // Corte vertical por x = 1.25: se conserva el trozo MAYOR, el izquierdo.
        d.cut_paper((1.25, 0.0), (1.25, 2.0)).expect("corte de borde a borde");

        let vivos: Vec<_> = d.elements().iter().map(|e| e.id).collect();
        assert!(vivos.contains(&izq), "lo del trozo que se queda sigue ahi");
        assert!(!vivos.contains(&der), "lo del trozo cortado se va con el");
        assert!(vivos.contains(&cruza), "lo que cruza el corte se recorta, no se borra");

        // Y ninguno se sale del papel nuevo.
        let (w, _) = d.paper_extent();
        for e in d.elements() {
            if let ElementKind::Crease { p1, p2, .. } = e.kind {
                for p in [p1, p2] {
                    assert!(
                        p.0 <= w + 1e-9,
                        "el trazo {:?} sobresale del papel cortado ({} > {w})",
                        e.id,
                        p.0
                    );
                }
            }
        }
    }

    /// GARANTIZA que REDIMENSIONAR sigue sin borrar nada.
    ///
    /// Es la otra mitad, y va aparte porque es la política contraria: encoger el
    /// papel y volver a agrandarlo tiene que devolver el dibujo. Un corte separa
    /// una parte y no vuelve; un cambio de tamaño solo cambia el marco.
    #[test]
    fn resizing_the_paper_still_keeps_every_stroke() {
        let mut d = EditorDocument::new(2.0, 8).unwrap();
        let id =
            d.add_crease((1.5, 1.5), (1.9, 1.9), SegmentAssignment::Mountain).unwrap().unwrap();
        d.set_paper(Paper::Square { size: 1.0 }).expect("encoger");
        assert!(
            d.elements().iter().any(|e| e.id == id),
            "redimensionar NO borra: encoger y volver a agrandar debe recuperar el dibujo"
        );
    }

    /// 6.1: el valor por defecto de `StrokeInfo` (MvReal / Assigned / no calculado) NO se
    /// escribe: un documento sin «sin plegar» ni roles serializa EXACTAMENTE como antes.
    #[test]
    fn stroke_info_default_no_serializa() {
        use engine::assignment::role::CreaseRole;
        let mut d = doc();
        let id =
            d.add_crease((0.25, 0.25), (0.75, 0.75), SegmentAssignment::Mountain).unwrap().unwrap();
        let e = *d.element(id).unwrap();
        assert_eq!(e.info, StrokeInfo::default());
        assert_eq!(e.info.role, CreaseRole::MvReal);
        assert_eq!(e.info.fold, FoldState::Assigned);
        assert!(!e.info.computed);
        let valor = serde_json::to_value(e).unwrap();
        assert!(valor.get("info").is_none(), "el valor por defecto no se escribe: {valor}");

        let raro =
            StrokeInfo { role: CreaseRole::Hinge, fold: FoldState::Unfolded, computed: true };
        d.set_stroke_info(id, raro).unwrap();
        let e2 = *d.element(id).unwrap();
        assert_ne!(e2, e, "PartialEq distingue el info");
        let valor = serde_json::to_value(e2).unwrap();
        assert!(valor.get("info").is_some(), "un info no por defecto SÍ se escribe");
        let vuelta: Element = serde_json::from_value(valor).unwrap();
        assert_eq!(vuelta, e2, "ida y vuelta sin pérdida");
        // Cada campo por separado basta para escribirlo.
        for info in [
            StrokeInfo { role: CreaseRole::Ridge, ..StrokeInfo::default() },
            StrokeInfo { fold: FoldState::Unassigned, ..StrokeInfo::default() },
            StrokeInfo { computed: true, ..StrokeInfo::default() },
        ] {
            d.set_stroke_info(id, info).unwrap();
            let v = serde_json::to_value(*d.element(id).unwrap()).unwrap();
            assert!(v.get("info").is_some(), "{info:?} debe escribirse");
        }
    }

    /// 6.1: un documento y un elemento de antes (sin el campo `info`) abren igual: ningún
    /// trazo queda «sin plegar» y el documento es IGUAL al construido hoy.
    #[test]
    fn json_antiguo_abre_igual() {
        let mut d = doc();
        d.add_crease((0.25, 0.25), (0.75, 0.75), SegmentAssignment::Mountain).unwrap().unwrap();
        d.add_crease((0.1, 0.9), (0.9, 0.9), SegmentAssignment::Valley).unwrap().unwrap();
        d.add_reference((0.1, 0.1), (0.9, 0.2)).unwrap().unwrap();
        let json = serde_json::to_string(&d).unwrap();
        assert!(!json.contains("info"), "un documento de siempre no escribe `info`");
        let abierto: EditorDocument = serde_json::from_str(&json).unwrap();
        assert_eq!(abierto, d);
        assert!(abierto.elements().iter().all(|e| e.info == StrokeInfo::default()));
        // Un elemento escrito a mano con la forma de ANTES.
        let viejo = r#"{"id":3,"layer":0,"group":null,"kind":{"Crease":{"p1":[0.25,0.25],"p2":[0.75,0.75],"assignment":"Valley"}}}"#;
        let e: Element = serde_json::from_str(viejo).unwrap();
        assert_eq!(e.info, StrokeInfo::default());
        assert_eq!(e.info.fold, FoldState::Assigned);
    }

    /// 6.2: partir un trazo y copiarlo/pegarlo/duplicarlo conserva su `StrokeInfo`; mover o
    /// transformar un trazo tampoco lo pierde.
    #[test]
    fn split_crease_y_copiar_conservan_info() {
        use engine::assignment::role::CreaseRole;
        let info =
            StrokeInfo { role: CreaseRole::Hinge, fold: FoldState::Unfolded, computed: true };
        let mut d = doc();
        let id = d.add_crease((0.1, 0.5), (0.9, 0.5), SegmentAssignment::Valley).unwrap().unwrap();
        d.set_stroke_info(id, info).unwrap();

        // Pegar y duplicar: el portapapeles lleva el info.
        let clip = d.copy_elements(&[id]);
        let pegado = d.paste(&clip, (0.0, 0.1)).unwrap();
        let dup = d.duplicate_elements(&[id], (0.0, -0.1)).unwrap();
        for nuevo in pegado.iter().chain(&dup) {
            assert_eq!(d.element(*nuevo).unwrap().info, info, "copiar conserva el info");
        }
        // Una referencia copiada sigue sin info.
        let r = d.add_reference((0.1, 0.9), (0.9, 0.9)).unwrap().unwrap();
        let clip = d.copy_elements(&[r]);
        let pegada = d.paste(&clip, (0.0, -0.05)).unwrap();
        assert_eq!(d.element(pegada[0]).unwrap().info, StrokeInfo::default());

        // Mover un extremo o reflejar no lo pierde.
        d.move_endpoint(id, EndpointRef::P1, (0.2, 0.5)).unwrap();
        assert_eq!(d.element(id).unwrap().info, info, "mover un extremo conserva el info");
        d.mirror_elements(&[id], GuideAxis::Vertical, 1.0);
        assert_eq!(d.element(id).unwrap().info, info, "reflejar conserva el info");

        // Partir: TODOS los trozos heredan el info del trazo original.
        let trozos = d
            .split_crease(
                id,
                &[
                    ((0.2, 0.5), (0.5, 0.5), SegmentAssignment::Valley),
                    ((0.5, 0.5), (0.9, 0.5), SegmentAssignment::Mountain),
                ],
            )
            .unwrap();
        assert_eq!(trozos.len(), 2);
        for t in trozos {
            assert_eq!(d.element(t).unwrap().info, info, "cada trozo conserva el info");
        }
    }

    /// 6.3: `Unassigned` (y cualquier rol) usa el marcador M/V: el patrón que sale es IDÉNTICO
    /// al de hoy. Se compara el CP entero serializado, bit a bit.
    #[test]
    fn to_crease_pattern_unassigned_identico() {
        use engine::assignment::role::CreaseRole;
        let mut base = doc();
        base.add_crease((0.2, 0.0), (0.2, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        base.add_crease((0.0, 0.6), (2.0, 0.6), SegmentAssignment::Valley).unwrap().unwrap();
        base.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let esperado = serde_json::to_string(&base.to_crease_pattern().unwrap()).unwrap();

        let mut marcado = base.clone();
        let ids: Vec<ElementId> = marcado.elements().iter().map(|e| e.id).collect();
        for (i, id) in ids.into_iter().enumerate() {
            let role =
                if i % 2 == 0 { CreaseRole::Contour { parity: 1 } } else { CreaseRole::Ridge };
            marcado
                .set_stroke_info(
                    id,
                    StrokeInfo { role, fold: FoldState::Unassigned, computed: true },
                )
                .unwrap();
        }
        let obtenido = serde_json::to_string(&marcado.to_crease_pattern().unwrap()).unwrap();
        assert_eq!(obtenido, esperado, "Unassigned usa el marcador M/V: CP idéntico");
    }

    /// 6.3: `Unfolded` sale como `Flat` y solo ese trazo; los demás conservan su M/V.
    #[test]
    fn unfolded_sale_como_flat() {
        use engine::cp::CreaseAssignment;
        let mut d = doc();
        d.add_crease((0.5, 0.0), (0.5, 2.0), SegmentAssignment::Mountain).unwrap().unwrap();
        let bisagra =
            d.add_crease((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Valley).unwrap().unwrap();
        d.add_crease((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Valley).unwrap().unwrap();
        let cuenta = |cp: &CreasePattern, a: CreaseAssignment| {
            cp.creases.iter().filter(|c| c.assignment == a).count()
        };
        let antes = d.to_crease_pattern().unwrap();
        assert_eq!(cuenta(&antes, CreaseAssignment::Flat), 0);

        let info = StrokeInfo { fold: FoldState::Unfolded, ..StrokeInfo::default() };
        d.set_stroke_info(bisagra, info).unwrap();
        let cp = d.to_crease_pattern().unwrap();
        // La horizontal cruza la vertical y la diagonal: 3 tramos, todos Flat.
        assert_eq!(cuenta(&cp, CreaseAssignment::Flat), 3, "el trazo sin plegar sale como Flat");
        assert_eq!(
            cuenta(&cp, CreaseAssignment::Mountain),
            3,
            "la vertical (3 tramos) sigue montaña"
        );
        assert_eq!(cuenta(&cp, CreaseAssignment::Valley), 3, "la diagonal (3 tramos) sigue valle");
        // El kind del documento NO cambió: sigue siendo valle (la última lectura M/V).
        assert!(matches!(
            d.element(bisagra).unwrap().kind,
            ElementKind::Crease { assignment: SegmentAssignment::Valley, .. }
        ));
        assert!(d.check_integrity().is_ok());
    }

    /// 6.4: la huella de validación incluye el estado de pliegue (cambia el CP o lo que se
    /// valida) y NO el rol ni `computed` (no cambian el CP).
    #[test]
    fn hash_cambia_con_fold_no_con_rol() {
        use engine::assignment::role::CreaseRole;
        let mut d = doc();
        let id =
            d.add_crease((0.25, 0.25), (0.75, 0.75), SegmentAssignment::Mountain).unwrap().unwrap();
        let base = d.validation_hash();

        for role in [CreaseRole::Hinge, CreaseRole::Ridge, CreaseRole::Contour { parity: 1 }] {
            d.set_stroke_info(id, StrokeInfo { role, ..StrokeInfo::default() }).unwrap();
            assert_eq!(d.validation_hash(), base, "el rol {role:?} no cambia la huella");
        }
        d.set_stroke_info(id, StrokeInfo { computed: true, ..StrokeInfo::default() }).unwrap();
        assert_eq!(d.validation_hash(), base, "`computed` no cambia la huella");

        d.set_stroke_info(id, StrokeInfo { fold: FoldState::Unfolded, ..StrokeInfo::default() })
            .unwrap();
        let sin_plegar = d.validation_hash();
        assert_ne!(sin_plegar, base, "«sin plegar» cambia el CP: cambia la huella");
        d.set_stroke_info(id, StrokeInfo { fold: FoldState::Unassigned, ..StrokeInfo::default() })
            .unwrap();
        let sin_asignar = d.validation_hash();
        assert_ne!(sin_asignar, base, "el estado de pliegue entra a la huella");
        assert_ne!(sin_asignar, sin_plegar, "los tres estados se distinguen");
        // Volver al estado de antes devuelve la huella de antes.
        d.set_stroke_info(id, StrokeInfo::default()).unwrap();
        assert_eq!(d.validation_hash(), base);
    }

    /// 6.7 / 11.5: `invert_all` es el ESPEJO exacto: cambia M↔V de TODO lo que se pliega
    /// (contornos, crestas, bisagras plegadas, M/V reales, marcadores sin asignar), en UNA sola
    /// llamada (un único cambio de documento, un solo Ctrl+Z del historial por instantáneas).
    /// Lo «sin plegar», los cortes y las referencias no se tocan. Aplicarla dos veces devuelve el
    /// documento de antes.
    #[test]
    fn invertir_todo_una_mutacion() {
        use engine::assignment::role::CreaseRole;
        let mut d = doc();
        let mut ids = Vec::new();
        let trazos = [
            (
                (0.1, 0.1),
                (0.9, 0.1),
                SegmentAssignment::Mountain,
                CreaseRole::Contour { parity: 0 },
            ),
            ((0.1, 0.3), (0.9, 0.3), SegmentAssignment::Valley, CreaseRole::Contour { parity: 1 }),
            (
                (0.1, 0.5),
                (0.9, 0.5),
                SegmentAssignment::Mountain,
                CreaseRole::Contour { parity: 0 },
            ),
            ((0.1, 0.7), (0.9, 0.7), SegmentAssignment::Mountain, CreaseRole::Ridge),
            ((0.1, 0.9), (0.9, 0.9), SegmentAssignment::Valley, CreaseRole::MvReal),
            ((0.1, 1.1), (0.9, 1.1), SegmentAssignment::Valley, CreaseRole::Hinge),
        ];
        for (p1, p2, a, role) in trazos {
            let id = d.add_crease(p1, p2, a).unwrap().unwrap();
            d.set_stroke_info(id, StrokeInfo { role, fold: FoldState::Unassigned, computed: true })
                .unwrap();
            ids.push(id);
        }
        // Lo que NO es del espejo: una bisagra «sin plegar» (su M/V no entra al patrón), un corte
        // y una referencia.
        let sin_plegar =
            d.add_crease((0.1, 1.3), (0.9, 1.3), SegmentAssignment::Mountain).unwrap().unwrap();
        d.set_stroke_info(
            sin_plegar,
            StrokeInfo { role: CreaseRole::Hinge, fold: FoldState::Unfolded, computed: true },
        )
        .unwrap();
        ids.push(sin_plegar);
        let corte = d.add_crease((0.1, 1.5), (0.9, 1.5), SegmentAssignment::Cut).unwrap().unwrap();
        ids.push(corte);
        d.add_reference((0.1, 1.7), (0.9, 1.7)).unwrap().unwrap();
        let antes = d.clone();
        let asignacion = |d: &EditorDocument, id| match d.element(id).unwrap().kind {
            ElementKind::Crease { assignment, .. } => assignment,
            _ => unreachable!(),
        };

        assert_eq!(d.invertible_folds(), 6, "lo que se pliega con M/V");
        assert_eq!(d.invert_all(), Ok(6), "los seis pliegues, no solo los tres contornos");
        use SegmentAssignment::{Cut, Mountain, Valley};
        let esperado = [Valley, Mountain, Valley, Valley, Mountain, Mountain, Mountain, Cut];
        for (id, e) in ids.iter().zip(esperado) {
            assert_eq!(asignacion(&d, *id), e, "id {id}");
        }
        // Solo cambió la asignación de los pliegues: nada más del documento.
        for (a, b) in antes.elements().iter().zip(d.elements()) {
            assert_eq!(a.info, b.info);
            assert_eq!(a.kind.endpoints(), b.kind.endpoints());
        }
        assert_ne!(d.validation_hash(), antes.validation_hash(), "el CP cambia");
        // Doble inversión = el documento de antes.
        assert_eq!(d.invert_all(), Ok(6));
        assert_eq!(d, antes);
    }

    /// 11.5: el espejo PLIEGA siempre que el original plegara, sin recalcular. Un Miura que
    /// pliega, con la mitad de sus trazos marcados como contornos y el resto M/V reales:
    /// invertir solo los contornos (lo de antes) rompe vértices; el espejo da el MISMO patrón
    /// con cada M/V cambiada, que es el papel dado la vuelta.
    #[test]
    fn invertir_todo_es_el_espejo_y_sigue_plegando() {
        use engine::assignment::role::CreaseRole;
        use engine::cp::CreaseAssignment;
        use engine::flat_diagnosis::diagnose_flat;
        let mut d = crate::generators::miura(3, 3, 1.2, 0.8, 1.0).expect("Miura válido");
        let ids: Vec<ElementId> = d.elements().iter().map(|e| e.id).collect();
        for (i, id) in ids.iter().enumerate() {
            let role =
                if i % 2 == 0 { CreaseRole::Contour { parity: 0 } } else { CreaseRole::MvReal };
            d.set_stroke_info(*id, StrokeInfo { role, ..StrokeInfo::default() }).unwrap();
        }
        let original = d.to_crease_pattern().unwrap();
        assert!(diagnose_flat(&original, &Default::default()).issues.is_empty(), "pliega");

        let n = d.invert_all().unwrap();
        let espejo = d.to_crease_pattern().unwrap();
        let rotos = diagnose_flat(&espejo, &Default::default()).issues;
        assert!(rotos.is_empty(), "el espejo pliega sin recalcular: {rotos:?}");
        assert_eq!(n, ids.len(), "todos sus trazos se pliegan");
        assert_eq!(espejo.creases.len(), original.creases.len());
        for (a, b) in original.creases.iter().zip(&espejo.creases) {
            assert_eq!((a.v0, a.v1), (b.v0, b.v1), "la geometría no cambia");
            let volteada = match a.assignment {
                CreaseAssignment::Mountain => CreaseAssignment::Valley,
                CreaseAssignment::Valley => CreaseAssignment::Mountain,
                otra => otra,
            };
            assert_eq!(b.assignment, volteada, "cada M/V cambiada; el borde igual");
        }
    }

    /// 6.7 / 11.5: todo o nada. Un pliegue en una capa bloqueada impide la inversión ENTERA (un
    /// espejo a medias no es un espejo: rompería la paridad y el plegado) y no cambia nada.
    #[test]
    fn invertir_todo_con_capa_bloqueada_no_toca_nada() {
        use engine::assignment::role::CreaseRole;
        let mut d = doc();
        let contorno =
            StrokeInfo { role: CreaseRole::Contour { parity: 0 }, ..StrokeInfo::default() };
        let a = d.add_crease((0.1, 0.1), (0.9, 0.1), SegmentAssignment::Mountain).unwrap().unwrap();
        d.set_stroke_info(a, contorno).unwrap();
        let capa = d.add_layer("Bloqueada");
        d.set_active_layer(capa).unwrap();
        let b = d.add_crease((0.1, 0.3), (0.9, 0.3), SegmentAssignment::Valley).unwrap().unwrap();
        d.set_stroke_info(b, contorno).unwrap();
        d.set_layer_locked(capa, true).unwrap();
        let antes = d.clone();
        assert_eq!(d.invert_all(), Err(DocumentError::LayerLocked(capa)));
        assert_eq!(d, antes, "ni siquiera el contorno editable cambió");
        // También una M/V real (no solo un contorno) en la capa bloqueada lo impide.
        let mut d = doc();
        d.add_crease((0.1, 0.1), (0.9, 0.1), SegmentAssignment::Mountain).unwrap().unwrap();
        let capa = d.add_layer("Bloqueada");
        d.set_active_layer(capa).unwrap();
        d.add_crease((0.1, 0.3), (0.9, 0.3), SegmentAssignment::Valley).unwrap().unwrap();
        d.set_layer_locked(capa, true).unwrap();
        let antes = d.clone();
        assert_eq!(d.invert_all(), Err(DocumentError::LayerLocked(capa)));
        assert_eq!(d, antes);
        // Sin nada que invertir: Ok(0) y sin cambios.
        let mut vacio = doc();
        assert_eq!(vacio.invertible_folds(), 0);
        assert_eq!(vacio.invert_all(), Ok(0));
    }

    /// GARANTIZA: el árbol viaja con el documento, un proyecto sin árbol se guarda igual que
    /// antes, y un árbol no cambia la huella de los pliegues.
    #[test]
    fn the_tree_is_saved_with_the_document_without_touching_the_creases() {
        let plain = EditorDocument::default();
        assert!(!serde_json::to_string(&plain).unwrap().contains("\"tree\""));
        let mut doc = plain.clone();
        doc.set_tree(crate::tree_templates::TreeTemplate::Star(4).build());
        assert_eq!(doc.validation_hash(), plain.validation_hash());
        assert!(doc.is_empty() && !doc.is_blank(), "sin trazos, pero con trabajo dentro");
        let json = serde_json::to_string(&doc).unwrap();
        assert_eq!(serde_json::from_str::<EditorDocument>(&json).unwrap(), doc);
    }
}
