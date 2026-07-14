//! Estado de verdad del editor 2D manual de crease patterns (Fase 4.1).
//!
//! El flujo principal del producto desde el pivot de Fase 4: el usuario
//! dibuja el diagrama sobre un papel cuadrado con trazos ROJOS (montaña,
//! pliegue hacia arriba) y AZULES (valle, hacia abajo), y pide "Construir 3D".
//! Este módulo es el DOCUMENTO del editor: un [`EditorSketch`] con el lado del
//! papel (validado), la rejilla de snap y la lista de trazos con IDs estables,
//! más todas las operaciones puras (añadir con snap, borrar por id o
//! proximidad, reasignar montaña↔valle) y la conversión a `CreasePattern`
//! delegada ÍNTEGRA en `engine::planar` — el editor NUNCA reimplementa
//! geometría: planarización, intersecciones, caras y errores estructurales
//! son del engine.
//!
//! Semántica del SNAP (decisión de UX documentada): el snap se aplica AL
//! AÑADIR un trazo — el modelo solo guarda coordenadas ya cuantizadas — y
//! consiste en (1) recortar el punto al papel `[0, lado]²` (dibujar fuera del
//! papel se recorta al borde, nunca es error) y (2) cuantizarlo a la rejilla
//! de `divisiones × divisiones`. Así los extremos "casi iguales" a escala
//! humana colapsan al mismo punto ANTES de llegar a `planar` (cuya rejilla
//! 1e-12 solo absorbe ruido numérico, ver su doc-comment), y un trazo cuyo
//! par de extremos colapsa a la misma celda se rechaza como degenerado en vez
//! de propagarse.
//!
//! Undo/redo (decisión documentada): el sketch se integra con el patrón de
//! `history.rs` mediante un `History<EditorSketch>` SEPARADO del historial de
//! plegado 3D. Motivos: (a) la política de snapshots de `FoldSnapshot`
//! (procedencia trayectoria/proyección, gate 1e-9) es específica del estado
//! físico y no aplica a un documento 2D — aquí el snapshot correcto es el
//! clon literal del sketch; (b) construir el 3D es un "documento nuevo" que
//! RESETEA el historial de plegado (mismo criterio que candidatos/presets),
//! mientras el historial del editor debe sobrevivir para seguir iterando el
//! dibujo; (c) la granularidad de GESTO se conserva idéntica vía
//! `push_if_changed`: una entrada por trazo añadido/borrado/reasignado, nunca
//! por frame de mouse. `EditorSketch` es `Clone + PartialEq` precisamente
//! para ese contrato.
//!
//! El lado del papel y las divisiones de la rejilla son configurables por
//! código ([`DEFAULT_PAPER_SIZE`], [`DEFAULT_GRID_DIVISIONS`] y el constructor
//! validado [`EditorSketch::new`]); la UI fina de medidas queda para 4.2.
//!
//! Puro: sin ECS ni ventana (solo `bevy::math` para los helpers de layout de
//! render, igual que `view_transition`), testeable headless.

use bevy::math::Vec3;
use engine::cp::CreasePattern;
use engine::planar::{planarize, PlanarError, Segment, SegmentAssignment};

/// Lado por defecto del papel cuadrado, en unidades de mundo. 2.0 deja la
/// escena del editor en la misma escala que los documentos existentes (el
/// Miura 3×3 mide ~2.3 de lado): la cámara cenital y los radios de picking
/// siguen en rangos familiares.
pub const DEFAULT_PAPER_SIZE: f64 = 2.0;

/// Divisiones por defecto de la rejilla de snap (n×n). 8 es el compromiso
/// clásico de los diagramas de origami (los pliegues de referencia caen en
/// octavos) y deja el paso de rejilla muy por encima de toda tolerancia
/// numérica del pipeline.
pub const DEFAULT_GRID_DIVISIONS: u32 = 8;

/// Radio de captura para borrar/reasignar por proximidad, como fracción del
/// lado del papel (el adaptador lo multiplica por `paper_size`). 0.03 ≈ un
/// cuarto del paso de la rejilla por defecto: suficiente para "pescar" un
/// trazo sin capturar al vecino de la celda contigua.
pub const DELETE_RADIUS_RATIO: f64 = 0.03;

/// Trazo del sketch: segmento con asignación montaña/valle e ID ESTABLE (los
/// IDs nunca se reutilizan dentro de un sketch: borrar y redibujar produce un
/// ID nuevo, así que una referencia externa a un trazo jamás apunta a otro).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub id: u64,
    /// Extremos YA cuantizados a la rejilla (invariante del sketch: aquí
    /// nunca entra una coordenada sin pasar por [`EditorSketch::snap`]).
    pub p1: (f64, f64),
    pub p2: (f64, f64),
    pub assignment: SegmentAssignment,
}

/// Documento del editor: papel cuadrado `[0, paper_size]²`, rejilla de snap
/// y trazos. `Clone + PartialEq` para integrarse con `History` (ver el
/// doc-comment del módulo). El contador de IDs forma parte del estado clonado:
/// restaurar un snapshot restaura también qué IDs quedan por emitir, lo que
/// mantiene la estabilidad de IDs bajo undo/redo (la rama invalidada por una
/// acción nueva se descarta entera, como en cualquier historial).
#[derive(Debug, Clone, PartialEq)]
pub struct EditorSketch {
    paper_size: f64,
    grid_divisions: u32,
    strokes: Vec<Stroke>,
    next_id: u64,
}

impl Default for EditorSketch {
    /// Sketch vacío con las constantes por defecto. El `expect` es seguro:
    /// las constantes del programa no son entrada de usuario y están
    /// garantizadas válidas por los tests de este módulo.
    fn default() -> Self {
        Self::new(DEFAULT_PAPER_SIZE, DEFAULT_GRID_DIVISIONS)
            .expect("las constantes por defecto del editor son válidas")
    }
}

impl EditorSketch {
    /// Constructor VALIDADO (la entrada puede venir de configuración de
    /// usuario en 4.2): lado finito y positivo, al menos una división de
    /// rejilla. `Err` con mensaje explicable, nunca panic.
    pub fn new(paper_size: f64, grid_divisions: u32) -> Result<Self, String> {
        if !paper_size.is_finite() || paper_size <= 0.0 {
            return Err(format!(
                "lado de papel inválido: {paper_size} (debe ser finito y > 0)"
            ));
        }
        if grid_divisions == 0 {
            return Err("la rejilla de snap necesita al menos 1 división".to_string());
        }
        Ok(Self { paper_size, grid_divisions, strokes: Vec::new(), next_id: 0 })
    }

    pub fn paper_size(&self) -> f64 {
        self.paper_size
    }

    pub fn grid_divisions(&self) -> u32 {
        self.grid_divisions
    }

    /// Paso de la rejilla de snap (lado / divisiones).
    pub fn grid_step(&self) -> f64 {
        self.paper_size / f64::from(self.grid_divisions)
    }

    /// Trazos actuales, en orden de creación (IDs crecientes).
    pub fn strokes(&self) -> &[Stroke] {
        &self.strokes
    }

    pub fn len(&self) -> usize {
        self.strokes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty()
    }

    /// Snap de un punto: recorte al papel + cuantización a la rejilla (ver la
    /// semántica documentada en el módulo). Coordenadas no finitas colapsan al
    /// origen del papel en vez de propagarse (nunca panic, nunca NaN en el
    /// modelo: la entrada procede del usuario/cursor).
    pub fn snap(&self, p: (f64, f64)) -> (f64, f64) {
        let step = self.grid_step();
        let snap_coord = |c: f64| -> f64 {
            if !c.is_finite() {
                return 0.0;
            }
            let clamped = c.clamp(0.0, self.paper_size);
            // Cuantización a múltiplos del paso; el redondeo puede caer en la
            // división `grid_divisions` exacta, que sigue dentro del papel.
            (clamped / step).round() * step
        };
        (snap_coord(p.0), snap_coord(p.1))
    }

    /// Añade un trazo: ambos extremos pasan por [`Self::snap`] y el modelo
    /// guarda lo ya cuantizado. Devuelve el ID asignado, o `None` si el trazo
    /// es degenerado tras el snap (ambos extremos en la misma celda) — el
    /// llamador lo trata como gesto sin efecto, no como error.
    pub fn add_stroke(
        &mut self,
        p1: (f64, f64),
        p2: (f64, f64),
        assignment: SegmentAssignment,
    ) -> Option<u64> {
        let a = self.snap(p1);
        let b = self.snap(p2);
        if a == b {
            return None;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.strokes.push(Stroke { id, p1: a, p2: b, assignment });
        Some(id)
    }

    /// Extremos snapeados del trazo EN CURSO (preview del arrastre): enseña
    /// exactamente lo que [`Self::add_stroke`] guardaría al soltar, o `None`
    /// si soltarlo ahora sería degenerado (el adaptador puede atenuar el
    /// preview para avisar).
    pub fn preview_stroke(
        &self,
        p1: (f64, f64),
        p2: (f64, f64),
    ) -> Option<((f64, f64), (f64, f64))> {
        let a = self.snap(p1);
        let b = self.snap(p2);
        (a != b).then_some((a, b))
    }

    /// Borra un trazo por ID. `false` si el ID no existe (p. ej. ya borrado).
    pub fn remove_stroke(&mut self, id: u64) -> bool {
        let before = self.strokes.len();
        self.strokes.retain(|s| s.id != id);
        self.strokes.len() != before
    }

    /// ID del trazo más cercano a `p` dentro de `radius` (distancia
    /// punto-segmento). Empates: gana el más antiguo (orden estable de
    /// creación). `None` si ninguno cae dentro del radio.
    pub fn nearest_stroke(&self, p: (f64, f64), radius: f64) -> Option<u64> {
        let mut best: Option<(f64, u64)> = None;
        for s in &self.strokes {
            let d = point_segment_distance(p, s.p1, s.p2);
            if d <= radius && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, s.id));
            }
        }
        best.map(|(_, id)| id)
    }

    /// Borra el trazo más cercano a `p` dentro de `radius`. Devuelve el ID
    /// borrado, o `None` si no había ninguno al alcance (gesto sin efecto).
    pub fn remove_near(&mut self, p: (f64, f64), radius: f64) -> Option<u64> {
        let id = self.nearest_stroke(p, radius)?;
        self.remove_stroke(id);
        Some(id)
    }

    /// Cambia la asignación de un trazo por ID. `false` si el ID no existe.
    pub fn set_assignment(&mut self, id: u64, assignment: SegmentAssignment) -> bool {
        match self.strokes.iter_mut().find(|s| s.id == id) {
            Some(s) => {
                s.assignment = assignment;
                true
            }
            None => false,
        }
    }

    /// Alterna montaña↔valle del trazo más cercano a `p` dentro de `radius`
    /// (tecla `C` del modo editor). Devuelve el ID afectado, o `None`.
    pub fn toggle_assignment_near(&mut self, p: (f64, f64), radius: f64) -> Option<u64> {
        let id = self.nearest_stroke(p, radius)?;
        let s = self.strokes.iter_mut().find(|s| s.id == id)?;
        s.assignment = match s.assignment {
            SegmentAssignment::Mountain => SegmentAssignment::Valley,
            SegmentAssignment::Valley => SegmentAssignment::Mountain,
        };
        Some(id)
    }

    /// Convierte el sketch en un `CreasePattern` bien formado DELEGANDO en
    /// `engine::planar::planarize` (borde del papel, intersecciones, caras y
    /// todos los errores estructurales son del engine; aquí solo se mapean los
    /// trazos a `Segment`). El resultado aún debe pasar
    /// `validate_crease_pattern` antes de mostrarse plegado — esa puerta es
    /// del camino de documento-nuevo del adaptador, no de este módulo.
    pub fn to_crease_pattern(&self) -> Result<CreasePattern, PlanarError> {
        let segments: Vec<Segment> = self
            .strokes
            .iter()
            .map(|s| Segment { p1: s.p1, p2: s.p2, assignment: s.assignment })
            .collect();
        planarize(self.paper_size, &segments)
    }
}

/// Distancia euclídea de `p` al segmento cerrado `[a, b]`. Local al editor a
/// propósito: la variante del engine (`planar`) es privada y trabaja en tipos
/// de nalgebra; duplicar 8 líneas de geometría elemental es más barato que
/// abrir la API del engine para esto.
fn point_segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    if l2 == 0.0 {
        return ((p.0 - a.0).powi(2) + (p.1 - a.1).powi(2)).sqrt();
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0);
    let (px, py) = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - px).powi(2) + (p.1 - py).powi(2)).sqrt()
}

// ---------------------------------------------------------------------------
// Layout de render (mismo convenio que `view_transition::flat_layout_positions`:
// papel del engine (x, y) → "suelo" XZ de Bevy con y = 0)
// ---------------------------------------------------------------------------

/// Punto de papel (coordenadas del engine) desde un impacto del rayo del
/// cursor contra el plano y = 0 de render.
pub fn paper_point_from_hit(hit: Vec3) -> (f64, f64) {
    (f64::from(hit.x), f64::from(hit.z))
}

/// Punto de papel → posición de render sobre el plano del suelo.
pub fn paper_point_to_render(p: (f64, f64)) -> Vec3 {
    Vec3::new(p.0 as f32, 0.0, p.1 as f32)
}

/// Esquinas del papel en coordenadas de render (para dibujar el contorno y
/// encuadrar la cámara cenital del modo editor con `top_down_orbit`).
pub fn paper_corners_layout(paper_size: f64) -> [Vec3; 4] {
    let s = paper_size as f32;
    [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(s, 0.0, 0.0),
        Vec3::new(s, 0.0, s),
        Vec3::new(0.0, 0.0, s),
    ]
}

/// Pares (inicio, fin) de las líneas INTERIORES de la rejilla de snap en
/// coordenadas de render (el contorno lo dibujan las esquinas, no la rejilla).
pub fn grid_lines_layout(paper_size: f64, divisions: u32) -> Vec<(Vec3, Vec3)> {
    let s = paper_size as f32;
    let mut lines = Vec::with_capacity(2 * divisions.saturating_sub(1) as usize);
    for i in 1..divisions {
        let c = s * i as f32 / divisions as f32;
        lines.push((Vec3::new(c, 0.0, 0.0), Vec3::new(c, 0.0, s)));
        lines.push((Vec3::new(0.0, 0.0, c), Vec3::new(s, 0.0, c)));
    }
    lines
}

// ---------------------------------------------------------------------------
// Feedback de la construcción 3D
// ---------------------------------------------------------------------------

/// Resultado del último intento de "Construir 3D" (tecla Enter / botón),
/// CONSULTABLE por la UI: la Fase 4.2 pintará aquí el feedback fino por
/// vértice; en 4.1 el adaptador lo expone como log + color del botón. Un
/// rechazo NUNCA cambia de documento: el sketch queda intacto para corregirlo.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum BuildFeedback {
    /// Sin intento pendiente (estado inicial, o el sketch cambió desde el
    /// último intento y el veredicto anterior ya no describe el dibujo).
    #[default]
    Idle,
    /// El intento falló; el motivo es explicable en términos del trazado
    /// (error de `planar`, veredicto de `validate_crease_pattern` o fallo de
    /// trayectoria).
    Rejected(String),
    /// El último intento construyó y cargó el documento 3D.
    Built,
}

impl BuildFeedback {
    pub fn is_rejected(&self) -> bool {
        matches!(self, BuildFeedback::Rejected(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{History, DEFAULT_CAPACITY};
    use engine::cp::CreaseAssignment;

    /// GARANTIZA: el constructor valida el dominio — lado no finito, cero o
    /// negativo y rejilla sin divisiones se rechazan con `Err` explicable
    /// (nunca panic); una configuración razonable construye.
    #[test]
    fn constructor_validates_domain() {
        assert!(EditorSketch::new(0.0, 8).is_err());
        assert!(EditorSketch::new(-1.0, 8).is_err());
        assert!(EditorSketch::new(f64::NAN, 8).is_err());
        assert!(EditorSketch::new(f64::INFINITY, 8).is_err());
        assert!(EditorSketch::new(2.0, 0).is_err(), "0 divisiones no es una rejilla");
        let sketch = EditorSketch::new(2.0, 8).expect("configuración válida");
        assert_eq!(sketch.paper_size(), 2.0);
        assert_eq!(sketch.grid_divisions(), 8);
        assert_eq!(sketch.grid_step(), 0.25);
        assert!(sketch.is_empty());
        // Las constantes por defecto son válidas (contrato del Default).
        let d = EditorSketch::default();
        assert_eq!(d.paper_size(), DEFAULT_PAPER_SIZE);
        assert_eq!(d.grid_divisions(), DEFAULT_GRID_DIVISIONS);
    }

    /// GARANTIZA la semántica documentada del snap: recorte al papel +
    /// cuantización a la rejilla, y coordenadas no finitas colapsan al origen
    /// en vez de contaminar el modelo.
    #[test]
    fn snap_clamps_and_quantizes() {
        let sketch = EditorSketch::new(2.0, 8).unwrap(); // paso 0.25
        assert_eq!(sketch.snap((0.13, 0.12)), (0.25, 0.0), "cuantiza al múltiplo más cercano");
        assert_eq!(sketch.snap((-0.4, 2.6)), (0.0, 2.0), "fuera del papel se recorta al borde");
        assert_eq!(sketch.snap((1.0, 1.0)), (1.0, 1.0), "un punto de rejilla queda intacto");
        // Contrato documentado: TODA coordenada no finita (NaN o ±inf)
        // colapsa al origen — nunca entra un NaN al modelo.
        assert_eq!(sketch.snap((f64::NAN, f64::INFINITY)), (0.0, 0.0), "no finito ⇒ origen");
    }

    /// GARANTIZA: añadir aplica el snap (el modelo guarda lo cuantizado), los
    /// IDs son estables y crecientes, y un trazo degenerado TRAS el snap se
    /// rechaza como gesto sin efecto (`None`), no como error.
    #[test]
    fn add_snaps_and_rejects_degenerate() {
        let mut sketch = EditorSketch::new(2.0, 8).unwrap();
        let id = sketch
            .add_stroke((0.13, -0.4), (1.87, 2.6), SegmentAssignment::Mountain)
            .expect("trazo no degenerado");
        assert_eq!(id, 0);
        let s = sketch.strokes()[0];
        assert_eq!((s.p1, s.p2), ((0.25, 0.0), (1.75, 2.0)), "se guarda lo YA cuantizado");
        // Ambos extremos colapsan a la misma celda ⇒ degenerado.
        assert_eq!(sketch.add_stroke((0.51, 0.49), (0.49, 0.51), SegmentAssignment::Valley), None);
        assert_eq!(sketch.len(), 1, "el degenerado no dejó rastro");
        // El preview enseña EXACTAMENTE lo que add_stroke guardaría.
        assert_eq!(
            sketch.preview_stroke((0.13, -0.4), (1.87, 2.6)),
            Some(((0.25, 0.0), (1.75, 2.0)))
        );
        assert_eq!(sketch.preview_stroke((0.51, 0.49), (0.49, 0.51)), None);
        // IDs estables: el siguiente trazo continúa la numeración.
        let id2 = sketch.add_stroke((0.0, 0.0), (2.0, 0.5), SegmentAssignment::Valley).unwrap();
        assert_eq!(id2, 1);
    }

    /// GARANTIZA: borrado por ID y por proximidad punto-segmento con radio —
    /// el más cercano gana, fuera de radio no borra nada, y el ID de un trazo
    /// superviviente no cambia al borrar otro.
    #[test]
    fn remove_by_id_and_by_proximity() {
        let mut sketch = EditorSketch::new(2.0, 8).unwrap();
        let horizontal =
            sketch.add_stroke((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Mountain).unwrap();
        let vertical =
            sketch.add_stroke((1.0, 0.0), (1.0, 2.0), SegmentAssignment::Valley).unwrap();

        // Punto pegado al trazo horizontal, lejos del vertical.
        assert_eq!(sketch.nearest_stroke((0.3, 1.02), 0.06), Some(horizontal));
        // Fuera de radio: nadie.
        assert_eq!(sketch.nearest_stroke((0.3, 1.5), 0.06), None);
        assert_eq!(sketch.remove_near((0.3, 1.5), 0.06), None, "fuera de radio no borra");

        assert_eq!(sketch.remove_near((0.3, 1.02), 0.06), Some(horizontal));
        assert_eq!(sketch.len(), 1);
        assert_eq!(sketch.strokes()[0].id, vertical, "el ID del superviviente no cambia");

        assert!(!sketch.remove_stroke(horizontal), "borrar un ID inexistente es no-op");
        assert!(sketch.remove_stroke(vertical));
        assert!(sketch.is_empty());
    }

    /// GARANTIZA: reasignación montaña↔valle por ID y por proximidad (tecla
    /// `C`), ida y vuelta, y no-op explicable con ID inexistente o sin trazo
    /// al alcance.
    #[test]
    fn assignment_toggles_by_id_and_proximity() {
        let mut sketch = EditorSketch::new(2.0, 8).unwrap();
        let id = sketch.add_stroke((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap();

        assert_eq!(sketch.toggle_assignment_near((1.0, 1.0), 0.1), Some(id));
        assert_eq!(sketch.strokes()[0].assignment, SegmentAssignment::Valley);
        assert_eq!(sketch.toggle_assignment_near((1.0, 1.0), 0.1), Some(id), "ida y vuelta");
        assert_eq!(sketch.strokes()[0].assignment, SegmentAssignment::Mountain);

        assert_eq!(sketch.toggle_assignment_near((0.0, 2.0), 0.1), None, "nada al alcance");
        assert!(sketch.set_assignment(id, SegmentAssignment::Valley));
        assert_eq!(sketch.strokes()[0].assignment, SegmentAssignment::Valley);
        assert!(!sketch.set_assignment(999, SegmentAssignment::Mountain), "ID inexistente");
    }

    /// GARANTIZA el roundtrip a `CreasePattern` del caso diagonal: una montaña
    /// de esquina a esquina produce el CP estructural esperado (2 caras
    /// triangulares, 1 crease montaña, borde subdividido por las esquinas) —
    /// la geometría la certifica `planar`; aquí se certifica la DELEGACIÓN.
    #[test]
    fn diagonal_roundtrips_to_crease_pattern() {
        let mut sketch = EditorSketch::new(2.0, 8).unwrap();
        sketch.add_stroke((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap();
        let cp = sketch.to_crease_pattern().expect("la diagonal debe planarizar");
        assert_eq!(cp.vertices.len(), 4);
        assert_eq!(cp.faces.len(), 2);
        let mountains =
            cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Mountain).count();
        let borders =
            cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Border).count();
        assert_eq!(mountains, 1);
        assert_eq!(borders, 4);
    }

    /// GARANTIZA el roundtrip del caso cruz: montaña vertical + valle
    /// horizontal se parten mutuamente en el centro (4 caras, vértice
    /// interior, 2 tramos de cada asignación) — las intersecciones las
    /// resuelve `planar`, el editor solo entrega los trazos crudos.
    #[test]
    fn cross_roundtrips_with_interior_vertex() {
        let mut sketch = EditorSketch::new(2.0, 8).unwrap();
        sketch.add_stroke((1.0, 0.0), (1.0, 2.0), SegmentAssignment::Mountain).unwrap();
        sketch.add_stroke((0.0, 1.0), (2.0, 1.0), SegmentAssignment::Valley).unwrap();
        let cp = sketch.to_crease_pattern().expect("la cruz debe planarizar");
        assert_eq!(cp.vertices.len(), 9, "4 esquinas + 4 contactos de borde + centro");
        assert_eq!(cp.faces.len(), 4);
        let mountains =
            cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Mountain).count();
        let valleys =
            cp.creases.iter().filter(|c| c.assignment == CreaseAssignment::Valley).count();
        assert_eq!((mountains, valleys), (2, 2), "cada trazo quedó partido en el centro");
        let interior = cp.vertices.iter().filter(|v| !v.is_boundary).count();
        assert_eq!(interior, 1, "el cruce es el único vértice interior");
    }

    /// GARANTIZA: los errores estructurales del engine se PROPAGAN sin
    /// disfrazarse (un trazo colgante es `DanglingCrease` de `planar`, no un
    /// panic ni un CP corrupto), y el sketch queda intacto tras el rechazo.
    #[test]
    fn planar_errors_propagate_untouched() {
        let mut sketch = EditorSketch::new(2.0, 8).unwrap();
        sketch.add_stroke((0.5, 0.5), (1.5, 1.5), SegmentAssignment::Mountain).unwrap();
        let before = sketch.clone();
        assert!(matches!(sketch.to_crease_pattern(), Err(PlanarError::DanglingCrease { .. })));
        assert_eq!(sketch, before, "el rechazo no toca el documento");
        // El papel vacío sí planariza (una sola cara): el error del colgante
        // era del trazo, no del pipeline.
        let empty = EditorSketch::new(2.0, 8).unwrap();
        let cp = empty.to_crease_pattern().expect("papel vacío planariza");
        assert_eq!(cp.faces.len(), 1);
    }

    /// GARANTIZA la integración con `history.rs` (patrón de granularidad de
    /// gesto): cada mutación efectiva registra UNA entrada vía
    /// `push_if_changed`, un gesto sin efecto no consume historial, y
    /// undo/redo restauran clones EXACTOS del sketch (trazos e IDs).
    #[test]
    fn history_integration_with_gesture_granularity() {
        let mut sketch = EditorSketch::default();
        let mut history = History::new(sketch.clone(), DEFAULT_CAPACITY);

        sketch.add_stroke((0.0, 0.0), (2.0, 2.0), SegmentAssignment::Mountain).unwrap();
        assert!(history.push_if_changed(sketch.clone()));

        // Gesto sin efecto (degenerado): el sketch no cambió ⇒ sin entrada.
        assert_eq!(sketch.add_stroke((0.1, 0.1), (0.1, 0.1), SegmentAssignment::Valley), None);
        assert!(!history.push_if_changed(sketch.clone()));

        sketch.toggle_assignment_near((1.0, 1.0), 0.1).unwrap();
        assert!(history.push_if_changed(sketch.clone()));

        // Undo: vuelve al estado con la diagonal montaña, bit a bit.
        let restored = history.undo().expect("hay algo que deshacer").clone();
        assert_eq!(restored.strokes()[0].assignment, SegmentAssignment::Mountain);
        // Redo: recupera la reasignación exacta.
        let redone = history.redo().expect("hay rama de redo").clone();
        assert_eq!(redone.strokes()[0].assignment, SegmentAssignment::Valley);
        assert_eq!(redone, sketch, "el snapshot restaurado ES el documento actual");
    }

    /// GARANTIZA: los helpers de layout usan el MISMO convenio de render que
    /// `view_transition::flat_layout_positions` (papel en el plano XZ, y = 0)
    /// y el roundtrip cursor→papel→render es la identidad sobre el plano.
    #[test]
    fn layout_helpers_share_render_convention() {
        let corners = paper_corners_layout(2.0);
        assert!(corners.iter().all(|c| c.y == 0.0), "el papel vive en y = 0");
        assert_eq!(corners[2], Vec3::new(2.0, 0.0, 2.0));
        assert_eq!(paper_point_from_hit(Vec3::new(0.5, 0.0, 1.25)), (0.5, 1.25));
        assert_eq!(paper_point_to_render((0.5, 1.25)), Vec3::new(0.5, 0.0, 1.25));
        // Rejilla 8×8: 7 líneas verticales + 7 horizontales, todas en y = 0.
        let grid = grid_lines_layout(2.0, 8);
        assert_eq!(grid.len(), 14);
        assert!(grid.iter().all(|(a, b)| a.y == 0.0 && b.y == 0.0));
        // Con 1 división no hay líneas interiores (solo el contorno).
        assert!(grid_lines_layout(2.0, 1).is_empty());
    }
}
